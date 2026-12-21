/**
 * Gallery media uploads (src/lib/api/community.ts, src/kit/client.ts): raw
 * `application/octet-stream` uploads with `alt_text` in the query string
 * (which bypass Cloudflare WAF multipart inspection on compressed binary
 * bytes), backwards-compatible `multipart/form-data` uploads, tool previews,
 * and HubClient/HubError behaviour.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import { app } from "../src/lib/api/app";
import { createHubClient, HubError } from "../src/kit/client";
import { cleanScreenshot, prepareMedia } from "../src/lib/image-privacy";
import { hub } from "./hub-harness.mjs";

const { sqlite, env, account, call, raw, settle } = hub();

const objects = new Map<string, { bytes: Uint8Array; contentType?: string }>();
env.UPLOADS_BUCKET = {
  async put(
    key: string,
    value: Blob | ArrayBuffer | Uint8Array,
    opts?: { httpMetadata?: { contentType?: string } },
  ) {
    const bytes =
      value instanceof Blob
        ? new Uint8Array(await value.arrayBuffer())
        : value instanceof Uint8Array
          ? new Uint8Array(value)
          : new Uint8Array(value);
    objects.set(key, { bytes, contentType: opts?.httpMetadata?.contentType });
  },
  async get(key: string) {
    const entry = objects.get(key);
    if (!entry) return null;
    return {
      body: new Blob([entry.bytes as Uint8Array<ArrayBuffer>]).stream(),
      size: entry.bytes.length,
      httpMetadata: entry.contentType ? { contentType: entry.contentType } : {},
    };
  },
  async delete(keys: string | string[]) {
    for (const k of Array.isArray(keys) ? keys : [keys]) objects.delete(k);
  },
};

const userKey = await account("player", "user");
const modKey = await account("moderator", "moderator");
const narrowKey = await account("narrow", "user");

// Grant mods:write to user and moderator; leave narrow with only lobbies:write.
sqlite.prepare(`UPDATE api_keys SET scopes = 'mods:write' WHERE user_id IN ('player', 'moderator')`).run();

// Seed a published mod for gallery tests.
const createdMod = await call("POST", "/mods", modKey, {
  slug: "hud-color",
  name: "MJOLNIRHudColor",
  category: "tools",
});
assert.equal(createdMod.status, 201);

function sample(magic: number[], size = 64): Uint8Array {
  const b = new Uint8Array(size);
  b.set(magic);
  return b;
}

const PNG = Uint8Array.from(Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=", "base64",
));
const JPEG = Uint8Array.of(255, 216, 255, 218, 0, 8, 1, 1, 0, 0, 63, 0, 48, 255, 217);
const WEBP = Uint8Array.from(Buffer.from(
  "5249464610000000574542505650384c040000002f000000", "hex",
));
const MP4 = sample([0, 0, 0, 0x18, 0x66, 0x74, 0x79, 0x70]);
const WEBM = sample([0x1a, 0x45, 0xdf, 0xa3]);

test("raw binary uploads store validated media and preserve unicode alt_text", async () => {
  const alt = "Updated HUD color — neon green (#00FF88) in-game!";
  const res = await raw(
    "POST",
    `/mods/hud-color/media?alt_text=${encodeURIComponent(alt)}`,
    userKey,
    PNG,
    "application/octet-stream",
  );
  assert.equal(res.status, 201);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.alt_text, alt);
  assert.equal(body.kind, "screenshot");
  assert.equal(body.status, "pending");

  // Moderator submission publishes immediately and sniffs every supported format.
  const formats: [Uint8Array, string, string][] = [
    [JPEG, "image/jpeg", "screenshot"],
    [WEBP, "image/webp", "screenshot"],
    [MP4, "video/mp4", "video"],
    [WEBM, "video/webm", "video"],
  ];
  for (const [bytes, expectedMime, expectedKind] of formats) {
    const r = await raw(
      "POST",
      `/mods/hud-color/media?alt_text=${encodeURIComponent(expectedMime)}`,
      modKey,
      bytes,
      "application/octet-stream",
    );
    assert.equal(r.status, 201);
    const m = (await r.json()) as { id: string; kind: string; status: string };
    assert.equal(m.kind, expectedKind);
    assert.equal(m.status, "approved");

    const served = await raw("GET", `/media/${m.id}`, null);
    assert.equal(served.status, 200);
    assert.equal(served.headers.get("content-type"), expectedMime);
    assert.deepEqual(new Uint8Array(await served.arrayBuffer()), bytes);
  }
  await settle();
});

test("raw binary uploads enforce auth, scope, alt_text, magic bytes and size caps", async () => {
  assert.equal(
    (await raw("POST", "/mods/hud-color/media?alt_text=ok", null, PNG, "application/octet-stream")).status,
    401,
  );

  const badScope = await raw("POST", "/mods/hud-color/media?alt_text=ok", narrowKey, PNG, "application/octet-stream");
  assert.equal(badScope.status, 403);
  assert.equal(((await badScope.json()) as { error: string }).error, "insufficient_scope");

  const noAlt = await raw("POST", "/mods/hud-color/media", userKey, PNG, "application/octet-stream");
  assert.equal(noAlt.status, 400);
  assert.equal(((await noAlt.json()) as { error: string }).error, "alt_text_required");

  const blankAlt = await raw("POST", "/mods/hud-color/media?alt_text=%20%20", userKey, PNG, "application/octet-stream");
  assert.equal(blankAlt.status, 400);
  assert.equal(((await blankAlt.json()) as { error: string }).error, "alt_text_required");

  const longAlt = await raw(
    "POST",
    `/mods/hud-color/media?alt_text=${"a".repeat(501)}`,
    userKey,
    PNG,
    "application/octet-stream",
  );
  assert.equal(longAlt.status, 400);

  const empty = await raw("POST", "/mods/hud-color/media?alt_text=ok", userKey, new Uint8Array(0), "application/octet-stream");
  assert.equal(empty.status, 400);
  assert.equal(((await empty.json()) as { error: string }).error, "no_file");

  const badMagic = await raw("POST", "/mods/hud-color/media?alt_text=ok", userKey, sample([1, 2, 3, 4]), "application/octet-stream");
  assert.equal(badMagic.status, 400);
  assert.equal(((await badMagic.json()) as { error: string }).error, "unsupported_type");

  const oversizedImage = sample([0x89, 0x50, 0x4e, 0x47], 8 * 1024 * 1024 + 1);
  const tooBigImg = await raw("POST", "/mods/hud-color/media?alt_text=ok", userKey, oversizedImage, "application/octet-stream");
  assert.equal(tooBigImg.status, 413);

  // Declared Content-Length past the 64 MiB video cap is rejected without reading the body.
  const tooBigDeclared = await app.request(
    "/api/v1/mods/hud-color/media?alt_text=ok",
    {
      method: "POST",
      headers: {
        authorization: `Bearer ${userKey}`,
        "content-type": "application/octet-stream",
        "content-length": String(65 * 1024 * 1024),
      },
      body: PNG as BodyInit,
    },
    env,
    { waitUntil() {}, passThroughOnException() {}, props: {} } as never,
  );
  assert.equal(tooBigDeclared.status, 413);
  await settle();
});

test("legacy multipart/form-data uploads remain accepted and tool previews enforce moderator role", async () => {
  const form = new FormData();
  form.set("file", new File([PNG as Uint8Array<ArrayBuffer>], "shot.png", { type: "image/png" }));
  form.set("alt_text", "Multipart fallback screenshot");
  const modRes = await app.request(
    "/api/v1/mods/hud-color/media",
    { method: "POST", headers: { authorization: `Bearer ${modKey}` }, body: form },
    env,
    { waitUntil() {}, passThroughOnException() {}, props: {} } as never,
  );
  assert.equal(modRes.status, 201);
  assert.equal(((await modRes.json()) as { alt_text: string }).alt_text, "Multipart fallback screenshot");

  const userTool = await raw(
    "POST",
    "/tools/tag-editor/media?alt_text=Editor",
    userKey,
    PNG,
    "application/octet-stream",
  );
  assert.equal(userTool.status, 403);
  assert.equal(((await userTool.json()) as { error: string }).error, "forbidden");

  const modTool = await raw(
    "POST",
    "/tools/tag-editor/media?alt_text=Editor",
    modKey,
    PNG,
    "application/octet-stream",
  );
  assert.equal(modTool.status, 201);
  assert.equal(((await modTool.json()) as { status: string }).status, "approved");
  await settle();
});

test("HubClient.uploadMedia sends raw application/octet-stream and HubError.needsAuth ignores non-auth 403s", async () => {
  let seenContentType: string | null = null;
  let seenUrl = "";
  const client = createHubClient({
    token: modKey,
    fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
      seenUrl = String(input);
      seenContentType = new Headers(init?.headers).get("content-type");
      return app.request(
        seenUrl,
        init,
        env,
        { waitUntil() {}, passThroughOnException() {}, props: {} } as never,
      );
    }) as typeof fetch,
  });

  const file = new File([PNG as Uint8Array<ArrayBuffer>], "image_hud_color.png", { type: "image/png" });
  await assert.rejects(client.uploadMedia({ type: "mod", slug: "hud-color" }, file, "user@example.org"), HubError);
  await assert.rejects(client.postComment("hud-color", "user@example.org"), HubError);
  await assert.rejects(client.putRating("hud-color", 4, "user@example.org"), HubError);
  assert.equal(seenUrl, "");
  const uploaded = await client.uploadMedia({ type: "mod", slug: "hud-color" }, file, "Client upload test");
  assert.equal(seenContentType, "application/octet-stream");
  assert.match(seenUrl, /^\/api\/v1\/mods\/hud-color\/media\?alt_text=Client\+upload\+test$/);
  assert.equal(uploaded.alt_text, "Client upload test");
  assert.equal(uploaded.status, "approved");

  assert.equal(new HubError(401, "unauthenticated", "unauthenticated").needsAuth, true);
  assert.equal(new HubError(403, "insufficient_scope", "Needs mods:write.").needsAuth, true);
  assert.equal(new HubError(403, "forbidden", "Tool previews are curated by moderators.").needsAuth, false);
  assert.equal(new HubError(403, "http_error", "Hub returned 403").needsAuth, false);
  await settle();
});

test("block embedded media metadata and private captions before storage for any role", async () => {
  const before = objects.size;
  for (const key of [userKey, modKey]) {
    for (const [alt, extra] of [["scene", "Exif\0\0"], ["scene", "\0\0\0\x0atEXtFile\0"], ["test@example.org", ""]]) {
      const file = new Uint8Array([...PNG, ...new TextEncoder().encode(extra)]);
      const response = await raw("POST", "/mods/hud-color/media?alt_text=" + encodeURIComponent(alt), key, file, "application/octet-stream");
      assert.equal(response.status, 400);
      assert.equal((await response.json() as { error: string }).error, "private_metadata");
    }
  }
  assert.equal(objects.size, before);
});

test("remove metadata locally and on the server without changing coded image bytes", async () => {
  const tag = new TextEncoder().encode("Author\0sample-profile");
  const png = Uint8Array.of(...PNG.slice(0, 33), 0, 0, 0, tag.length, 116, 69, 88, 116,
    ...tag, 0, 0, 0, 0, ...PNG.slice(33));
  const jpeg = Uint8Array.of(255, 216, 255, 254, 0, tag.length + 2, ...tag, ...JPEG.slice(2));
  const webp = Uint8Array.of(...WEBP, 88, 77, 80, 32, tag.length, 0, 0, 0, ...tag, ...Array(tag.length % 2).fill(0));
  new DataView(webp.buffer).setUint32(4, webp.length - 8, true);
  for (const [original, expected] of [[png, PNG], [jpeg, JPEG], [webp, WEBP]]) {
    const clean = await prepareMedia(new Blob([original]));
    assert.ok(clean);
    assert.deepEqual(new Uint8Array(await clean.arrayBuffer()), expected);
    const res = await raw("POST", "/mods/hud-color/media?alt_text=Gameplay", modKey, original, "application/octet-stream");
    assert.equal(res.status, 201);
    const { id } = await res.json() as { id: string };
    const saved = await raw("GET", "/media/" + id, null);
    assert.deepEqual(new Uint8Array(await saved.arrayBuffer()), expected);
  }
});

test("reject a rotation that would be lost, a bad size or trailing bytes", async () => {
  const tiff = [73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0];
  const camera = () => new Blob([Uint8Array.of(255, 216, 255, 225, 0, tiff.length + 8, 69, 120, 105, 102,
    0, 0, ...tiff, ...JPEG.slice(2))]);
  assert.equal(await cleanScreenshot(camera(), "jpg"), null);
  tiff[18] = 1;
  assert.deepEqual(new Uint8Array(await (await cleanScreenshot(camera(), "jpg"))!.arrayBuffer()), JPEG);
  for (const bytes of [PNG, JPEG, WEBP]) {
    assert.equal(await prepareMedia(new Blob([bytes, "trailing"])), null);
    assert.equal(await prepareMedia(new Blob([bytes.slice(0, -1)])), null);
  }
});

test("do not publish local details in comments or ratings", async () => {
  const key = await account("reviewer", "user");
  sqlite.prepare("UPDATE api_keys SET scopes = 'ratings:write comments:write' WHERE user_id = 'reviewer'").run();
  for (const value of ["user@example.org", ["C:", "Users", "sample", "home"].join("\\")]) {
    const comment = await call("POST", "/mods/hud-color/comments", key, { body_md: value });
    const rating = await call("PUT", "/mods/hud-color/ratings/me", key, { score: 4, review_md: value });
    for (const res of [comment, rating]) {
      assert.equal(res.status, 400);
      assert.equal(res.body.error, "private_metadata");
      assert.equal(JSON.stringify(res.body).includes(value), false);
    }
  }
  assert.equal((await call("POST", "/mods/hud-color/comments", key, { body_md: "Great map." })).status, 201);
  assert.equal((await call("PUT", "/mods/hud-color/ratings/me", key, { score: 4, review_md: "Looks good." })).status, 200);
});
