/**
 * The bio and links on a profile (src/lib/api/profiles.ts, src/kit/profile.ts,
 * migrations/0036): what a pasted link becomes, what is refused, who may edit
 * and who may empty them, against the real app.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { BIO_MAX, cleanBio, parseHandle, PLATFORM_IDS, PLATFORMS, profileLinks, type PlatformId } from "../src/kit/profile";
import { hub } from "./hub-harness.mjs";

const { sqlite, account, call } = hub();
const scoped = async (id: string, role?: "user" | "moderator") => {
  const key = await account(id, role);
  sqlite.prepare(`UPDATE api_keys SET scopes = 'profile:write' WHERE user_id = ?1`).run(id);
  return key;
};
const ann = await scoped("ann");
const ben = await scoped("ben");
const mod = await scoped("mod", "moderator");
const narrow = await account("narrow");

const edit = (key: string | null, patch: unknown) => call("PATCH", "/account/profile", key, patch);
const shown = async (id: string) => (await call("GET", `/users/${id}`, null)).body.user as { bio: string | null; links: unknown[] };
const channel = `UC${"a1_-".repeat(5)}xy`;

test("a handle, an @handle and a pasted address all become the handle", () => {
  const cases: [PlatformId, string, string][] = [
    ["youtube", "@Some.Name", "Some.Name"],
    ["youtube", "https://www.youtube.com/@Some-Name/videos?view=0#x", "Some-Name"],
    ["youtube", "youtube.com/@name", "name"],
    ["youtube", `https://youtube.com/channel/${channel}/about`, `channel/${channel}`],
    ["youtube", "https://www.youtube.com/@%E3%83%9E%E3%82%B9%E3%82%BF%E3%83%BC", "マスター"],
    ["twitch", "https://m.twitch.tv/some_name", "some_name"],
    ["x", " @name ", "name"],
    ["x", "http://twitter.com/name/status/123", "name"],
    ["x", "https://mobile.x.com/name", "name"],
    ["tiktok", "https://www.tiktok.com/@some.name?lang=en", "some.name"],
    ["instagram", "https://www.instagram.com/some.name/", "some.name"],
    ["bluesky", "name", "name.bsky.social"],
    ["bluesky", "https://bsky.app/profile/name.example.com", "name.example.com"],
    ["github", "github.com/some-name/repo", "some-name"],
  ];
  for (const [id, input, handle] of cases) {
    assert.deepEqual(parseHandle(id, input), { handle }, `${id} ${input}`);
    // What is stored is shown in the form, so it must survive another pass.
    assert.deepEqual(parseHandle(id, handle), { handle }, `${id} ${handle} again`);
  }
  for (const id of PLATFORM_IDS) assert.deepEqual(parseHandle(id, "  "), { handle: null });
});

test("nothing else gets through on any platform", () => {
  const hostile = [
    "javascript:alert(1)", "JaVaScRiPt:alert(1)//youtube.com/@name", "data:text/html,x", "//evil.example/@name",
    "https://evil.example/@name", "https://evil.example/profile/name.bsky.social", "a/../b", "..", "../x", "%2e%2e",
    'name"onmouseover="x', "<script>", "na me", "name?next=x", "name#x", "name\u202egnp", "a".repeat(400),
  ];
  for (const id of PLATFORM_IDS) {
    const host = PLATFORMS[id].hosts[0];
    const path = id === "bluesky" ? "profile/name.bsky.social" : id === "youtube" || id === "tiktok" ? "@name" : "name";
    assert.ok("handle" in parseHandle(id, `https://${host}/${path}`), `${id} takes its own address`);
    for (const input of [
      ...hostile, host, `www.${host}`, `https://${host}`, `https://${host}@evil.example/${path}`,
      `https://${host}.evil.example/${path}`, `https://evil${host}/${path}`, `https://user:pw@${host}/${path}`,
      `https://${host}:8443/${path}`, `https://${host}/${path.replace(/name.*/, "..%2f..%2fx")}`,
      `https://${host}/${path.replace(/name.*/, "%zz")}`,
    ]) {
      assert.ok("error" in parseHandle(id, input), `${id} refuses ${input}`);
    }
  }
  for (const [id, input] of [
    ["youtube", "https://www.youtube.com/watch?v=abc"], ["x", "https://x.com/i/lists/1"],
    ["instagram", "https://instagram.com/p/abc"], ["tiktok", "https://www.tiktok.com/foryou"],
  ] as [PlatformId, string][]) assert.ok("error" in parseHandle(id, input), input);
});

test("every link leads to its own platform", () => {
  const names: Record<PlatformId, string> = { youtube: "マスター", twitch: "name", x: "name", tiktok: "name", instagram: "name", bluesky: "name.bsky.social", github: "name" };
  const links = profileLinks(names);
  assert.deepEqual(links.map((l) => l.platform), [...PLATFORM_IDS]);
  for (const l of links) {
    const url = new URL(l.url);
    assert.equal(url.protocol, "https:");
    assert.ok(PLATFORMS[l.platform].hosts.includes(url.hostname.replace(/^www\./, "")), l.url);
    assert.deepEqual(parseHandle(l.platform, l.url), { handle: l.handle }, "the address reads back as the handle");
  }
  assert.deepEqual(profileLinks({ x: "not a handle", myspace: "tom", github: 4 }), []);
});

test("a bio is a few lines of plain text", () => {
  assert.equal(cleanBio("  one \r\n\r\n\r\n\r\ntwo\u202e\u0007  "), "one\n\ntwo");
  assert.equal(cleanBio(" \n \u202e "), "");
  assert.equal(cleanBio("👩‍🚀 ok"), "👩‍🚀 ok");
  assert.equal(cleanBio("a\n".repeat(20)).split("\n").length, 8);
});

test("an edit changes only what it names, and shows on the profile", async () => {
  assert.deepEqual(await shown("ann").then(({ bio, links }) => ({ bio, links })), { bio: null, links: [] });
  let r = await edit(ann, { bio: " Hello\nthere ", links: { x: "@ann", youtube: "https://youtube.com/@annplays" } });
  assert.equal(r.status, 200, JSON.stringify(r.body));
  const x = { platform: "x", handle: "ann", url: "https://x.com/ann" };
  const youtube = { platform: "youtube", handle: "annplays", url: "https://www.youtube.com/@annplays" };
  assert.deepEqual(r.body, { bio: "Hello\nthere", links: [youtube, x] });

  r = await edit(ann, { links: { youtube: null } });
  assert.deepEqual(r.body, { bio: "Hello\nthere", links: [x] });
  r = await edit(ann, { bio: "" });
  assert.deepEqual(r.body, { bio: null, links: [x] });
  assert.deepEqual((await shown("ann")).links, [x]);
  assert.deepEqual((await edit(ann, {})).body, { bio: null, links: [x] });

  await edit(ann, { links: { x: "" } });
  assert.equal(sqlite.prepare("SELECT links FROM users WHERE id = 'ann'").all()[0].links, null);
  assert.deepEqual((await shown("ben")).links, []);
});

test("a refused edit saves nothing", async () => {
  await edit(ben, { bio: "Before" });
  for (const [patch, error] of [
    [{ bio: "x".repeat(BIO_MAX + 1) }, "bio_too_long"],
    [{ bio: "write to me@example.com" }, "private_metadata"],
    [{ bio: "Xbox username: ben, mail me@example.com" }, "private_metadata"],
    [{ bio: "After", links: { x: "https://evil.example/ben" } }, "bad_link"],
    [{ links: { myspace: "tom" } }, "validation"],
    [{ display_name: "Someone else" }, "validation"],
  ] as const) {
    const r = await edit(ben, patch);
    assert.equal(r.status, 400, error);
    assert.equal(r.body.error, error);
  }
  assert.equal((await shown("ben")).bio, "Before");
  // Ordinary things to say about yourself.
  assert.equal((await edit(ben, { bio: `Xbox username: ben\n${"x".repeat(200)}` })).status, 200);
});

test("only you edit yours, with a key that may", async () => {
  assert.equal((await edit(null, { bio: "x" })).status, 401);
  const r = await edit(narrow, { bio: "x" });
  assert.equal(r.status, 403);
  assert.equal(r.body.error, "insufficient_scope");
});

test("a moderator empties a reported profile, and what it said is kept", async () => {
  await edit(ben, { bio: "Rude", links: { x: "ben" } });
  const path = "/moderation/users/ben/profile";
  assert.equal((await call("DELETE", path, null)).status, 401);
  assert.equal((await call("DELETE", path, ann)).status, 403);
  assert.equal((await call("DELETE", "/moderation/users/nobody/profile", mod)).status, 404);
  assert.equal((await call("DELETE", path, mod)).status, 200);
  assert.equal((await call("DELETE", path, mod)).status, 200);
  const { bio, links } = await shown("ben");
  assert.deepEqual({ bio, links }, { bio: null, links: [] });
  const log = sqlite.prepare("SELECT actor_id, detail FROM audit_log WHERE action = 'profile_clear' AND subject_id = 'ben'").all();
  assert.equal(log.length, 1);
  assert.equal(log[0].actor_id, "mod");
  assert.match(String(log[0].detail), /Rude/);
});

test("the migration widens launcher keys only, once", () => {
  const sql = readFileSync(new URL("../migrations/0036_user_profiles.sql", import.meta.url), "utf8");
  const update = sql.slice(sql.indexOf("UPDATE api_keys"));
  const add = sqlite.prepare(
    `INSERT INTO api_keys (id, user_id, name, key_hash, key_prefix, scopes, revoked_at) VALUES (?1, 'ben', ?2, ?1, 'mig_', 'mods:read', ?3)`,
  );
  add.run("live", "MJOLNIR Launcher", null);
  add.run("gone", "MJOLNIR Launcher", "2026-01-01");
  add.run("tool", "my tool", null);
  sqlite.exec(update);
  sqlite.exec(update);
  const rows = sqlite.prepare("SELECT id, scopes FROM api_keys WHERE key_prefix = 'mig_'").all();
  assert.deepEqual(Object.fromEntries(rows.map((r) => [r.id, r.scopes])), {
    live: "mods:read profile:write", gone: "mods:read", tool: "mods:read",
  });
});
