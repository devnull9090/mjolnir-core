import assert from "node:assert/strict";
import { test } from "node:test";
import { downloads as worker } from "../src/downloads";
import { hub } from "./hub-harness.mjs";

const id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
const release = "releases/" + id + ".mjolnir";
const media = "media/tools/editor/" + id + ".jpg";
const old = "replays/" + id + ".film.gz";
const current = "replays/" + id + "/" + "b".repeat(64) + ".film.gz";

test("picture links and responses stay on the Hub and omit the external account", async (t) => {
  const { account, sqlite, call, raw } = hub();
  const userId = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
  const key = await account(userId);
  sqlite.prepare("UPDATE users SET discord_avatar = ? WHERE id = ?").run("sample-avatar", userId);
  const { body } = await call("GET", "/auth/me", key);
  assert.equal(body.avatar_url, "https://mjolnircore.com/api/v1/users/" + userId + "/avatar");
  assert.ok(!JSON.stringify(body).includes("discord-" + userId));
  assert.ok(!JSON.stringify(body).includes("sample-avatar"));
  const upstream = t.mock.method(globalThis, "fetch", async (url: string) => {
    assert.ok(url.startsWith("https://cdn.discordapp.com/avatars/discord-" + userId + "/sample-avatar.png"));
    return new Response("image", { headers: { "x-upstream": "discord-" + userId } });
  });
  const avatar = await raw("GET", "/users/" + userId + "/avatar", null);
  assert.equal(avatar.status, 200);
  assert.equal(await avatar.text(), "image");
  assert.equal(avatar.headers.get("x-upstream"), null);
  sqlite.exec("UPDATE users SET banned_at = datetime('now')");
  assert.equal((await raw("GET", "/users/" + userId + "/avatar", null)).status, 404);
  assert.equal(upstream.mock.callCount(), 1);
});

test("direct downloads require a published database record and serve its current bytes", async () => {
  const { env, sqlite, account } = hub();
  await account("publisher");
  sqlite.exec(`
    INSERT INTO mods (id, slug, name, owner_id, status) VALUES ('m','example','Example','publisher','published');
    INSERT INTO mod_releases (id, mod_id, version, r2_key, file_size) VALUES ('${id}','m','1.0.0','${release}',6);
    INSERT INTO media (id, tool_slug, uploader_id, r2_key, alt_text, file_size) VALUES ('${id}','editor','publisher','${media}','sample',6);
    INSERT INTO match_replays (id, uploader_user_id, host_match_id, map_code, game_type, film_name, encoding, raw_bytes,
      compressed_bytes, sha256, duration_ms, r2_key, stored_at)
      VALUES ('${id}','publisher','abcd','ABC','ctf','clip.film','gzip',8,6,'digest',1000,'${current}',datetime('now'));
  `);
  const calls: string[] = [];
  const head = (key: string) => {
    calls.push(key);
    return { size: 6, httpEtag: '"test"', uploaded: new Date() };
  };
  env.MODS_BUCKET = {
    head,
    get(key: string, { range }: { range?: { offset: number; length: number } }) {
      const data = range ? "sample".slice(range.offset, range.offset + range.length) : "sample";
      return { ...head(key), body: new Response(data).body };
    },
  };
  const get = (path: string, init?: RequestInit) => worker.fetch(
    new Request("https://user-content.mjolnircore.com/" + path, init), env as never,
  );
  for (const path of [release, media, "logs/test", "crashes/report", "staging/example", "unknown", "releases/%2Ftest"]) {
    assert.equal((await get(path)).status, 404);
  }
  assert.deepEqual(calls, []);
  sqlite.exec("UPDATE mod_releases SET status = 'published'; UPDATE media SET status = 'approved'");
  assert.equal((await get(release, { method: "POST" })).status, 404);
  assert.equal((await get(release, { method: "HEAD" })).headers.get("content-length"), "6");
  assert.equal(await (await get(media)).text(), "sample");
  for (const [range, expected] of [["bytes=1-2", "am"], ["bytes=4-", "le"], ["bytes=-2", "le"]]) {
    const response = await get(release, { headers: { range } });
    assert.equal(response.status, 206);
    assert.equal(await response.text(), expected);
  }
  assert.equal((await get(release, { headers: { range: "bytes=7-" } })).status, 416);
  assert.equal((await get(old)).status, 200);
  assert.equal(calls.at(-1), current);
  assert.equal((await get(current)).status, 200);
  assert.equal((await get(current.replace("b".repeat(64), "c".repeat(64)))).status, 404);
  const upload = "releases/" + id + "/" + id + ".mjolnir";
  const replaced = upload.replace(id + ".mjolnir", "1".repeat(36) + ".mjolnir");
  env.UPLOADS_BUCKET = {
    head,
    get(key: string) {
      return { ...head(key), body: new Response("upload").body };
    },
  };
  sqlite.prepare("UPDATE mod_releases SET r2_key = ?, status = 'pending'").run(upload);
  assert.equal((await get(upload)).status, 404);
  sqlite.exec("UPDATE mod_releases SET status = 'published'");
  assert.equal((await get(release)).status, 404);
  assert.equal((await get(replaced)).status, 404);
  assert.equal(await (await get(upload)).text(), "upload");
  assert.equal((await get("gallery/" + media)).status, 404);
  sqlite.exec("UPDATE mods SET status = 'hidden'; UPDATE media SET status = 'rejected'; UPDATE match_replays SET r2_key = NULL");
  for (const path of [release, upload, media, old, current]) assert.equal((await get(path)).status, 404);
});
