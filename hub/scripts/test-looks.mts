/**
 * Shared looks (src/lib/api/looks.ts, migrations/0033, docs/armory.md): the
 * document's limits, who sees what, pictures and their review, search, likes,
 * reports and the moderator's decisions, against the real app.
 */
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { canonicalLook, isExtended, listLooks } from "../src/lib/api/looks";
import { dropIccProfile, imageSize, trimPng } from "../src/lib/image-size";
import { lookPieces, pieceName } from "../src/lib/look-names";
import { hub } from "./hub-harness.mjs";

const { sqlite, env, account, call, raw, settle } = hub();

const objects = new Map<string, { bytes: Uint8Array<ArrayBuffer>; contentType?: string }>();
/** Runs once, as the next picture is stored and before its row is written. */
let duringPut: (() => Promise<unknown>) | null = null;
env.UPLOADS_BUCKET = {
  async put(key: string, value: Uint8Array, opts?: { httpMetadata?: { contentType?: string } }) {
    const meanwhile = duringPut;
    duringPut = null;
    await meanwhile?.();
    objects.set(key, { bytes: new Uint8Array(value), contentType: opts?.httpMetadata?.contentType });
  },
  async get(key: string) {
    const o = objects.get(key);
    return o && { body: new Blob([o.bytes]).stream(), size: o.bytes.length, httpMetadata: { contentType: o.contentType } };
  },
  async delete(keys: string | string[]) {
    for (const k of [keys].flat()) objects.delete(k);
  },
};

const T = "Blam.Customization.";
const scoped = async (id: string, role?: "user" | "moderator" | "admin") => {
  const key = await account(id, role);
  sqlite.prepare(`UPDATE api_keys SET scopes = 'looks:write' WHERE user_id = ?1`).run(id);
  return key;
};
const ann = await scoped("ann");
const ben = await scoped("ben");
const mod = await scoped("mod", "moderator");
const narrow = await account("narrow");

type Json = Record<string, unknown>;
const look = (over: Json = {}): Json => ({
  schema_version: 1,
  armor: { set: `${T}MasterChief.Mkiv_001`, helmet: `${T}MasterChief.Ship_003` },
  weapons: { [`${T}AssaultRifle`]: `${T}AssaultRifle.Ship_001` },
  ...over,
});
/** A look nobody has saved yet. */
let serial = 0;
const fresh = (): Json => look({ armor: { set: `${T}MasterChief.Test_${++serial}` }, weapons: undefined });
const create = async (key: string, over: Json = {}) => {
  const r = await call("POST", "/looks", key, { name: "Test look", visibility: "public", look: fresh(), ...over });
  assert.equal(r.status, 201, JSON.stringify(r.body));
  return r.body as { id: string; code: string; share_url: string; uploads: { image: Json; thumb: Json } };
};
const listed = async (query = "") =>
  ((await call("GET", `/looks${query}`, null)).body.looks as { id: string }[]).map((l) => l.id);
const clearRates = () => sqlite.exec("DELETE FROM rate_counters");

const chunk = (kind: string, data: number[]) => {
  const n = data.length;
  return [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255, ...Buffer.from(kind, "latin1"), ...data, 0, 0, 0, 0];
};
const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const png = (w: number, h: number, extra: number[] = []) =>
  Uint8Array.from([
    ...PNG_MAGIC,
    ...chunk("IHDR", [0, 0, w >> 8, w & 255, 0, 0, h >> 8, h & 255, 8, 6, 0, 0, 0]),
    ...extra,
    ...chunk("IDAT", [1, 2, 3]),
    ...chunk("IEND", []),
  ]);
const jpeg = (w: number, h: number, sof = 0xc0) =>
  Uint8Array.from([
    0xff, 0xd8, 0xff, sof, 0, 11, 8, h >> 8, h & 255, w >> 8, w & 255, 1, 1, 0x11, 0,
    0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 48, 0xff, 0xd9,
  ]);
const put = (id: string, key: string | null, bytes: Uint8Array, variant = "full") =>
  raw("PUT", `/looks/${id}/image?variant=${variant}`, key, bytes, "application/octet-stream");
const errorOf = async (r: Response) => ((await r.json()) as { error: string }).error;

test("the document is strict, bounded and made of tag names", async () => {
  const cases: [string, Json][] = [
    ["empty", { schema_version: 1 }],
    ["empty weapons", { schema_version: 1, weapons: {} }],
    ["version", look({ schema_version: 2 })],
    ["unknown key", look({ params: {} })],
    ["unknown armor key", look({ armor: { set: `${T}MasterChief.Og_001`, color: "red" } })],
    ["helmet alone", look({ armor: { helmet: `${T}MasterChief.Og_001` } })],
    ["a color in capitals", look({ armor: { set: `${T}MasterChief.Mkiv_001`, color: "#FF0000" } })],
    ["a color by name", look({ armor: { set: `${T}MasterChief.Mkiv_001`, color: "red" } })],
    ["asset path", look({ armor: { set: "/Game/Characters/Spartans/SK_Spartans" } })],
    ["other tag", look({ armor: { set: "Blam.CustomizationPackage.Foundry" } })],
    ["too deep", look({ armor: { set: `${T}MasterChief.Og_001.More` } })],
    ["too long", look({ armor: { set: `${T}MasterChief.${"a".repeat(90)}` } })],
    ["skin of another weapon", look({ weapons: { [`${T}Magnum`]: `${T}Needler.Default` } })],
    ["skin of a longer name", look({ weapons: { [`${T}Needle`]: `${T}Needler.Default` } })],
    ["skin is the weapon", look({ weapons: { [`${T}Magnum`]: `${T}Magnum` } })],
    ["one weapon twice", look({ weapons: { [`${T}Magnum`]: `${T}Magnum.A`, [`${T}magnum`]: `${T}magnum.B` } })],
    ["25 weapons", look({ weapons: Object.fromEntries(Array.from({ length: 25 }, (_, i) => [`${T}W${i}`, `${T}W${i}.A`])) })],
  ];
  for (const [what, doc] of cases) {
    const r = await call("POST", "/looks", ann, { name: "Bad", look: doc });
    assert.equal(r.status, 400, what);
    clearRates();
  }
  for (const [what, body] of [
    ["blank name", { name: "  " }],
    ["long name", { name: "a".repeat(61) }],
    ["control character", { name: "a\u0007b" }],
    ["direction override", { name: "a\u202eb" }],
    ["unknown field", { name: "a", like_count: 9 }],
    ["email", { name: "me@example.org" }],
    ["path in the description", { name: "a", description: ["C:", "Users", "sample", "x"].join("\\") }],
  ] as [string, Json][]) {
    assert.equal((await call("POST", "/looks", ann, { look: look(), ...body })).status, 400, what);
  }
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM looks").all()[0].n, 0);

  // 24 weapons fit, whatever order the keys come in.
  const many = Object.fromEntries(Array.from({ length: 24 }, (_, i) => [`${T}W${23 - i}`, `${T}W${23 - i}.A`]));
  assert.equal((await call("POST", "/looks", ann, { name: "All", look: look({ weapons: many }) })).status, 201);
  assert.equal(canonicalLook({ b: 1, a: { d: 1, c: "x" }, e: undefined }), '{"a":{"c":"x","d":1},"b":1}');
  clearRates();
});

test("saving needs the scope, and the same pieces give back the same look", async () => {
  assert.equal((await call("POST", "/looks", null, { name: "A", look: look() })).status, 401);
  assert.equal((await call("POST", "/looks", narrow, { name: "A", look: look() })).status, 403);

  const first = await call("POST", "/looks", ann, { name: "Cloud save", look: look() });
  assert.equal(first.status, 201);
  assert.equal(first.body.visibility, "private");
  assert.match(first.body.share_url as string, /\/looks\/[A-Z2-9]{8}$/);
  const { weapons, armor } = look();
  const again = await call("POST", "/looks", ann, { name: "Other", visibility: "public", look: { weapons, armor, schema_version: 1 } });
  assert.equal(again.status, 200);
  assert.equal(again.body.id, first.body.id);
  // Unchanged: a second save never publishes a private look.
  assert.equal(again.body.visibility, "private");
  assert.equal(again.body.name, "Cloud save");
  // Another account may save the same pieces.
  assert.equal((await call("POST", "/looks", ben, { name: "Mine", look: look() })).status, 201);

  sqlite.exec(`INSERT INTO looks (id, owner_id, code, name, look_version, look_json, look_sha256)
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100)
    SELECT 'fill-' || i, 'ben', 'fill-' || i, 'x', 1, '{}', 'fill-' || i FROM n`);
  const over = await call("POST", "/looks", ben, { name: "One more", look: fresh() });
  assert.equal(over.status, 400);
  assert.equal(over.body.error, "too_many");
  sqlite.exec("DELETE FROM looks WHERE id LIKE 'fill-%'");
});

test("extended means a helmet that is not the set's own", async () => {
  const set = `${T}MasterChief.Og_001`;
  const doc = (armor: Json) => ({ schema_version: 1, armor }) as never;
  assert.equal(isExtended(doc({ set })), false);
  assert.equal(isExtended(doc({ set, helmet: set })), false);
  assert.equal(isExtended(doc({ set, helmet: set.toLowerCase() })), false);
  assert.equal(isExtended(doc({ set, helmet: `${T}MasterChief.Ship_003` })), true);
  const mixed = await create(ann, { name: "Mixed", look: look({ weapons: undefined }) });
  const plain = await create(ann, { name: "Plain" });
  assert.deepEqual(await listed("?extended=1"), [mixed.id]);
  assert.ok((await listed("?extended=0")).includes(plain.id));
});

test("private stays private, unlisted opens by link, and codes read in any spelling", async () => {
  const hiddenAway = await create(ann, { name: "Secret zebra", visibility: "private" });
  const byLink = await create(ann, { name: "Linked zebra", visibility: "unlisted" });
  const open = await create(ann, { name: "Open zebra" });

  assert.deepEqual(await listed("?q=zebra"), [open.id]);
  assert.ok(!(await listed("?owner=ann")).includes(byLink.id));
  const mine = (await call("GET", "/looks/mine", ann)).body.looks as { id: string }[];
  for (const l of [hiddenAway, byLink, open]) assert.ok(mine.some((m) => m.id === l.id));
  assert.equal((await call("GET", "/looks/mine", null)).status, 401);
  assert.equal((await call("GET", "/looks/mine", narrow)).status, 403);

  for (const key of [hiddenAway.id, hiddenAway.code]) {
    assert.equal((await call("GET", `/looks/${key}`, ann)).status, 200);
    for (const who of [null, ben, mod]) assert.equal((await call("GET", `/looks/${key}`, who)).status, 404);
  }
  const spelled = `${byLink.code.slice(0, 4)}-${byLink.code.slice(4)}`.toLowerCase();
  const found = await call("GET", `/looks/${spelled}`, null);
  assert.equal(found.status, 200);
  assert.equal(found.body.id, byLink.id);
  assert.equal((found.body.look as Json).schema_version, 1);
  assert.equal((await call("GET", `/looks/${byLink.id}`, null)).status, 200);
  assert.equal((await call("PUT", `/looks/${hiddenAway.id}/like`, ben)).status, 404);
  assert.equal((await call("POST", `/looks/${hiddenAway.id}/reports`, ben, { reason: "spam" })).status, 404);

  // Wrong codes run out, and do not use up the lobby's own allowance.
  clearRates();
  for (let i = 0; i < 20; i++) assert.equal((await call("GET", "/looks/ABCDEFGH", null)).status, 404);
  assert.equal((await call("GET", `/looks/${open.code}`, null)).status, 429);
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM rate_counters WHERE key LIKE '%lobby_lookup%'").all()[0].n, 0);
  clearRates();
});

test("search finds whole words, a last word by its start, items and objects", async () => {
  const w = `${T}Shotgun`;
  const a = await create(ann, { name: "Crimson Night Raid", look: look({ weapons: { [w]: `${w}.Plagueship_001` } }) });
  const b = await create(ann, { name: "Crimson dawn 100%", look: look({ weapons: { [w]: `${w}.Damascus_001` } }) });
  sqlite.prepare("UPDATE looks SET published_at = '2030-01-01 00:00:00' WHERE id = ?1").run(a.id);
  sqlite.prepare("UPDATE look_terms SET published_at = '2030-01-01 00:00:00' WHERE look_id = ?1").run(a.id);

  assert.deepEqual(await listed("?q=crimson"), [a.id, b.id]);
  assert.deepEqual(await listed("?q=CRIM"), [a.id, b.id]);
  assert.deepEqual(await listed("?q=crimson+ni"), [a.id]);
  assert.deepEqual(await listed("?q=night+crimson"), [a.id]);
  // Every word but the last is whole.
  assert.deepEqual(await listed("?q=nig+crimson"), []);
  assert.deepEqual(await listed("?q=rimson"), []);
  assert.deepEqual(await listed("?q=%25"), []);
  assert.deepEqual(await listed(`?item=${w}.plagueship_001`), [a.id]);
  assert.deepEqual(await listed(`?item=${w}.Damascus_001&q=dawn`), [b.id]);
  assert.deepEqual(await listed(`?subject=${w}`), [a.id, b.id]);
  assert.deepEqual(await listed(`?subject=${w}&q=crimson`), [a.id, b.id]);
  assert.deepEqual((await listed(`?subject=${w}&sort=liked`)).sort(), [a.id, b.id].sort());
  assert.equal((await call("GET", "/looks?item=/Game/Thing", null)).status, 400);

  // A rename, a change of pieces and a change of visibility all move the terms.
  assert.equal((await call("PATCH", `/looks/${b.id}`, ann, { name: "Teal dusk" })).status, 200);
  assert.deepEqual(await listed("?q=dawn"), []);
  assert.deepEqual(await listed("?q=teal"), [b.id]);
  const gun = `${T}Magnum`;
  assert.equal((await call("PATCH", `/looks/${b.id}`, ann, { look: look({ weapons: { [gun]: `${gun}.Keyes_001` } }) })).status, 200);
  assert.deepEqual(await listed(`?item=${w}.Damascus_001`), []);
  assert.deepEqual(await listed(`?subject=${gun}`), [b.id]);
  assert.equal((await call("PATCH", `/looks/${b.id}`, ann, { visibility: "unlisted" })).status, 200);
  assert.deepEqual(await listed("?q=teal"), []);
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM look_terms WHERE look_id = ?1").all(b.id)[0].n, 0);
  assert.equal((await call("PATCH", `/looks/${b.id}`, ann, { visibility: "public" })).status, 200);
  assert.deepEqual(await listed("?q=teal"), [b.id]);
});

test("pages follow on without gaps or repeats, in every sort", async () => {
  for (let i = 0; i < 5; i++) await create(ben);
  sqlite.exec("UPDATE looks SET like_count = length(id) % 3, save_count = rowid % 4");
  for (const query of ["sort=newest", "sort=liked", "sort=saved", "q=test", `subject=${T}MasterChief`]) {
    const all = await listed(`?${query}&limit=48`);
    const paged: string[] = [];
    let cursor: string | null = "";
    while (cursor !== null) {
      const r = await call("GET", `/looks?${query}&limit=2${cursor && `&cursor=${cursor}`}`, null);
      assert.equal(r.status, 200);
      paged.push(...(r.body.looks as { id: string }[]).map((l) => l.id));
      cursor = r.body.next_cursor as string | null;
    }
    assert.ok(all.length > 2, query);
    assert.deepEqual(paged, all, query);
  }
  assert.equal((await call("GET", "/looks?cursor=nonsense", null)).status, 400);
  const row = ((await call("GET", "/looks?limit=1", null)).body.looks as Json[])[0];
  assert.equal("look" in row, false);
});

test("no listing scans the table or sorts it", async () => {
  const seen: string[] = [];
  const db = {
    prepare: (sql: string) => ({
      bind: (...binds: unknown[]) => ({
        all: async () => {
          const plan = sqlite.prepare(`EXPLAIN QUERY PLAN ${sql}`).all(...binds).map((r) => r.detail).join("; ");
          seen.push(plan);
          return { results: [] };
        },
      }),
    }),
  } as never;
  await listLooks(db, {});
  await listLooks(db, { sort: "liked" });
  await listLooks(db, { sort: "saved", subject: `${T}Magnum` });
  await listLooks(db, { item: `${T}Magnum.Keyes_001` });
  await listLooks(db, { q: "two words" });
  assert.match(seen[0], /idx_looks_new/);
  assert.match(seen[1], /idx_looks_liked/);
  assert.match(seen[2], /idx_looks_saved/);
  // SQLite says SCAN for an ordered walk of an index, which LIMIT stops.
  for (const plan of seen) {
    assert.doesNotMatch(plan, /SCAN (?!l USING INDEX idx_looks_)/, plan);
    assert.doesNotMatch(plan, /TEMP B-TREE/, plan);
  }
  // A lone prefix sorts, but only the looks the prefix found.
  await listLooks(db, { q: "wor" });
  assert.match(seen[5], /look_terms/);
  assert.doesNotMatch(seen[5], /SCAN l/);
});

test("only the owner changes or deletes a look", async () => {
  const l = await create(ann, { name: "Owned" });
  for (const [who, status] of [[null, 401], [narrow, 403], [ben, 404], [mod, 404]] as const) {
    assert.equal((await call("PATCH", `/looks/${l.id}`, who, { name: "Stolen" })).status, status);
    assert.equal((await call("DELETE", `/looks/${l.id}`, who)).status, status);
    assert.equal((await put(l.id, who, png(1280, 720))).status, status);
  }
  assert.equal((await call("PATCH", `/looks/${l.id}`, ann, { status: "published" })).status, 400);
  assert.equal((await call("PATCH", `/looks/${l.id}`, ann, { name: "me@example.org" })).status, 400);
  const other = await create(ann, { name: "Twin" });
  const twin = (await call("GET", `/looks/${other.id}`, null)).body.look;
  const clash = await call("PATCH", `/looks/${l.id}`, ann, { look: twin });
  assert.equal(clash.status, 409);
  const described = await call("PATCH", `/looks/${l.id}`, ann, { description: "Words" });
  assert.equal(described.body.description, "Words");
  assert.equal((await call("PATCH", `/looks/${l.id}`, ann, { description: null })).body.description, null);
});

test("a remix names a look its maker could open", async () => {
  const secret = await create(ann, { visibility: "private" });
  const open = await create(ann);
  const from = async (id: string) => {
    const made = await create(ben, { remix_of: id });
    return (await call("GET", `/looks/${made.id}`, null)).body.remix_of;
  };
  assert.equal(await from(open.id), open.id);
  assert.equal(await from(secret.id), null);
  clearRates();
});

test("pictures are PNG or JPEG of the right size, without padding or metadata", async () => {
  const l = await create(ann, { name: "Pictured" });
  assert.deepEqual(l.uploads.thumb, { method: "PUT", url: `/looks/${l.id}/image?variant=thumb`, max_bytes: 512 * 1024 });

  const webp = Uint8Array.from(Buffer.from("5249464610000000574542505650384c040000002f000000", "hex"));
  for (const [what, bytes, variant, error] of [
    ["webp", webp, "full", "unsupported_type"],
    ["text", new TextEncoder().encode("<svg></svg>"), "full", "unsupported_type"],
    ["nothing", new Uint8Array(0), "full", "unsupported_type"],
    ["small", png(640, 360), "full", "bad_dimensions"],
    ["huge", png(30720, 17280), "full", "bad_dimensions"],
    ["wrong shape", png(1920, 1200), "full", "bad_dimensions"],
    ["thumb size", png(1280, 720), "thumb", "bad_dimensions"],
    ["huge jpeg", jpeg(65520, 36855), "full", "bad_dimensions"],
    ["animated", png(1280, 720, chunk("acTL", [0, 0, 0, 2, 0, 0, 0, 0])), "full", "bad_dimensions"],
    ["colour profile", png(1280, 720, chunk("iCCP", [65, 0, 0, 1])), "full", "private_metadata"],
    ["cut short", png(1280, 720).slice(0, -6), "full", "private_metadata"],
  ] as [string, Uint8Array, string, string][]) {
    const r = await put(l.id, ann, bytes, variant);
    assert.equal(r.status, 400, what);
    assert.equal(await errorOf(r), error, what);
  }
  assert.equal((await put(l.id, ann, new Uint8Array(4 * 1024 * 1024 + 1))).status, 413);
  assert.equal((await put(l.id, ann, new Uint8Array(512 * 1024 + 1), "thumb")).status, 413);
  assert.equal(objects.size, 0);

  // What the game writes: padded past IEND, sometimes with left-over memory.
  const exact = png(1920, 1080);
  const secret = new TextEncoder().encode("left-over memory");
  const tag = chunk("tEXt", [...Buffer.from("Author\0sample")]);
  const padded = Uint8Array.from([...png(1920, 1080, tag), ...secret, ...Array(200).fill(0)]);
  const stored = await put(l.id, ann, padded);
  assert.equal(stored.status, 200);
  const info = (await stored.json()) as Json;
  assert.deepEqual([info.width, info.height, info.bytes, info.image_status], [1920, 1080, exact.length, "pending"]);
  assert.deepEqual([...objects.values()][0].bytes, exact);
  assert.deepEqual(trimPng(exact), exact);

  assert.deepEqual(imageSize(jpeg(1920, 1080), "jpg"), { width: 1920, height: 1080 });
  assert.deepEqual(imageSize(jpeg(640, 360, 0xc2), "jpg"), { width: 640, height: 360 });
  assert.equal(imageSize(jpeg(640, 360, 0xc3), "jpg"), null);
  assert.equal(imageSize(jpeg(640, 360).slice(0, 2), "jpg"), null);
  // What a browser's canvas writes: refused with its profile, taken without.
  const plain = jpeg(640, 360);
  const icc = [...Buffer.from("ICC_PROFILE\0", "latin1"), 1, 1, 7, 7];
  const canvas = Uint8Array.from([0xff, 0xd8, 0xff, 0xe2, 0, icc.length + 2, ...icc, ...plain.slice(2)]);
  assert.equal(await errorOf(await put(l.id, ann, canvas, "thumb")), "private_metadata");
  assert.deepEqual(dropIccProfile(canvas), plain);
  assert.deepEqual(dropIccProfile(plain), plain);
  assert.equal((await put(l.id, ann, dropIccProfile(canvas), "thumb")).status, 200);
  assert.equal(objects.size, 2);
  clearRates();
});

test("a picture waits for a moderator, who approves exactly what they saw", async () => {
  const l = await create(ann, { name: "Reviewed" });
  assert.equal((await put(l.id, ann, png(1280, 720))).status, 200);
  assert.equal((await put(l.id, ann, png(640, 360), "thumb")).status, 200);
  const image = `/looks/${l.id}/image?variant=full`;

  for (const [who, status] of [[null, 404], [ben, 404], [ann, 200], [mod, 200]] as const) {
    assert.equal((await raw("GET", image, who)).status, status);
  }
  assert.equal((await raw("GET", image, ann)).headers.get("cache-control"), "private, no-store");
  const publicly = (await call("GET", `/looks/${l.id}`, ben)).body;
  assert.deepEqual([publicly.image_url, publicly.thumb_url, publicly.image_status], [null, null, "none"]);
  assert.equal(publicly.name, "Reviewed");
  const own = (await call("GET", `/looks/${l.id}`, ann)).body;
  assert.equal(own.image_status, "pending");
  assert.match(own.thumb_url as string, /variant=thumb&rev=[A-Z2-9]{8}$/);

  assert.equal((await call("GET", "/moderation/looks", ann)).status, 403);
  const queued = async () =>
    ((await call("GET", "/moderation/looks", mod)).body.looks as Json[]).find((q) => q.id === l.id);
  const seen = (await queued())!;
  assert.equal((await put(l.id, ann, png(2560, 1440))).status, 200);
  const decide = (q: Json, action = "approve_image") =>
    call("POST", `/moderation/looks/${l.id}`, mod, { action, image_rev: q.image_rev, thumb_rev: q.thumb_rev });
  assert.equal((await call("POST", `/moderation/looks/${l.id}`, ann, { action: "approve_image" })).status, 403);
  assert.equal((await decide(seen)).status, 409);
  assert.equal((await call("POST", `/moderation/looks/${l.id}`, mod, { action: "approve_image" })).status, 409);
  assert.equal((await decide((await queued())!)).status, 200);
  assert.equal(await queued(), undefined);

  const now = (await call("GET", `/looks/${l.id}`, null)).body;
  assert.equal(now.image_status, "approved");
  const served = await raw("GET", (now.image_url as string).replace("/api/v1", ""), null);
  assert.equal(served.status, 200);
  assert.equal(served.headers.get("content-type"), "image/png");
  assert.equal(served.headers.get("x-content-type-options"), "nosniff");
  assert.match(served.headers.get("cache-control")!, /immutable/);
  assert.deepEqual(new Uint8Array(await served.arrayBuffer()), png(2560, 1440));
  assert.doesNotMatch((await raw("GET", image, null)).headers.get("cache-control")!, /immutable/);
  assert.equal((await raw("GET", `${image}&rev=${seen.image_rev}`, null)).status, 404);
  await settle();
  // The replaced picture is gone from storage.
  assert.equal([...objects.keys()].filter((k) => k.startsWith(`looks/${l.id}/`)).length, 2);

  // A new thumbnail sends the pair back to review; a rejection keeps it from everyone else.
  assert.equal((await put(l.id, ann, png(640, 360), "thumb")).status, 200);
  assert.equal((await raw("GET", image, null)).status, 404);
  assert.equal((await decide((await queued())!, "reject_image")).status, 200);
  assert.equal((await raw("GET", image, null)).status, 404);
  assert.equal((await call("GET", `/looks/${l.id}`, ann)).body.image_status, "rejected");

  // New pieces take the old picture with them.
  assert.equal((await call("PATCH", `/looks/${l.id}`, ann, { look: fresh() })).body.image_status, "none");
  await settle();
  assert.equal([...objects.keys()].filter((k) => k.startsWith(`looks/${l.id}/`)).length, 0);

  // A private look's picture is nobody's to review, and nobody's to open.
  const own2 = await create(ann, { visibility: "private" });
  assert.equal((await put(own2.id, ann, png(1280, 720))).status, 200);
  assert.ok(!((await call("GET", "/moderation/looks", mod)).body.looks as Json[]).some((q) => q.id === own2.id));
  assert.equal((await raw("GET", `/looks/${own2.id}/image`, mod)).status, 404);
  assert.equal((await raw("GET", `/looks/${own2.id}/image`, ann)).status, 200);

  // A moderator's own picture skips the queue, as in the gallery.
  const theirs = await create(mod, { name: "Staff" });
  assert.equal(((await (await put(theirs.id, mod, png(1280, 720))).json()) as Json).image_status, "approved");
  clearRates();
});

test("a write in the middle of another leaves no wrong picture, stray file or undone change", async () => {
  const l = await create(ann, { name: "Raced" });
  const files = () => [...objects.keys()].filter((k) => k.startsWith(`looks/${l.id}/`)).length;

  // New pieces while the picture of the old ones is on its way.
  duringPut = () => call("PATCH", `/looks/${l.id}`, ann, { look: fresh() });
  const late = await put(l.id, ann, png(1280, 720));
  assert.equal(late.status, 409);
  assert.equal(await errorOf(late), "changed");
  await settle();
  assert.equal(files(), 0);
  assert.equal((await call("GET", `/looks/${l.id}`, ann)).body.image_url, null);

  // Two uploads of the same picture at once: one stays.
  duringPut = () => put(l.id, ann, png(1280, 720));
  assert.equal((await put(l.id, ann, png(1920, 1080))).status, 200);
  await settle();
  assert.equal(files(), 1);
  const kept = (await call("GET", `/looks/${l.id}`, ann)).body.image_url as string;
  assert.deepEqual(new Uint8Array(await (await raw("GET", kept.replace("/api/v1", ""), ann)).arrayBuffer()), png(1920, 1080));

  // The row cannot be written: the file goes again, and the old one stays.
  sqlite.exec("CREATE TRIGGER broken BEFORE UPDATE ON looks BEGIN SELECT RAISE(ABORT, 'no'); END");
  assert.equal((await put(l.id, ann, png(2560, 1440))).status, 500);
  sqlite.exec("DROP TRIGGER broken");
  await settle();
  assert.equal(files(), 1);
  assert.equal((await raw("GET", kept.replace("/api/v1", ""), ann)).status, 200);

  // A rename that read the row before it was made private does not reopen it.
  const db = env.DB as { batch: (s: unknown[]) => Promise<unknown> };
  const batch = db.batch;
  db.batch = (s) => {
    db.batch = batch;
    sqlite.prepare("UPDATE looks SET visibility = 'private' WHERE id = ?1").run(l.id);
    return batch(s);
  };
  assert.equal((await call("PATCH", `/looks/${l.id}`, ann, { name: "Raced again" })).body.visibility, "private");
  assert.deepEqual(await listed("?q=raced"), []);
  clearRates();
});

test("one like an account, and a save counts once a day", async () => {
  const l = await create(ann, { name: "Liked" });
  assert.equal((await call("PUT", `/looks/${l.id}/like`, null)).status, 401);
  assert.equal((await call("PUT", `/looks/${l.id}/like`, narrow)).status, 403);
  assert.deepEqual((await call("PUT", `/looks/${l.id}/like`, ben)).body, { liked: true, like_count: 1 });
  assert.deepEqual((await call("PUT", `/looks/${l.id}/like`, ben)).body, { liked: true, like_count: 1 });
  assert.equal((await call("GET", `/looks/${l.id}`, ben)).body.liked, true);
  assert.equal((await call("GET", `/looks/${l.id}`, null)).body.liked, false);
  assert.deepEqual((await call("PUT", `/looks/${l.id}/like`, mod)).body, { liked: true, like_count: 2 });
  assert.deepEqual((await call("DELETE", `/looks/${l.id}/like`, ben)).body, { liked: false, like_count: 1 });
  assert.deepEqual((await call("DELETE", `/looks/${l.id}/like`, ben)).body, { liked: false, like_count: 1 });
  for (let i = 0; i < 3; i++) assert.equal((await call("POST", `/looks/${l.id}/saved`, null)).status, 200);
  assert.equal((await call("GET", `/looks/${l.id}`, null)).body.save_count, 1);
});

test("three accounts' reports hide a look until a moderator decides", async () => {
  const l = await create(ann, { name: "Reported walrus" });
  const report = (who: string | null) => call("POST", `/looks/${l.id}/reports`, who, { reason: "name", detail: "Rude" });
  assert.equal((await report(null)).status, 401);
  assert.equal((await report(ann)).status, 400);
  const accounts = [ben, await scoped("cat"), await scoped("dan"), await scoped("eve"), await scoped("fay")];
  // Any signed-in account may report: a narrow key is enough.
  sqlite.exec("UPDATE api_keys SET scopes = 'mods:read' WHERE user_id = 'cat'");
  assert.equal((await report(accounts[0])).status, 201);
  assert.equal((await report(accounts[0])).status, 200);
  assert.equal((await report(accounts[1])).status, 201);
  assert.deepEqual(await listed("?q=walrus"), [l.id]);
  assert.equal((await report(accounts[2])).status, 201);
  assert.deepEqual(await listed("?q=walrus"), []);
  assert.equal((await call("GET", `/looks/${l.id}`, null)).status, 404);
  assert.equal((await call("GET", `/looks/${l.id}`, ann)).body.status, "hidden");
  assert.equal((await call("GET", `/looks/${l.id}`, mod)).status, 200);
  // Renaming or resharing it does not bring it back.
  await call("PATCH", `/looks/${l.id}`, ann, { name: "Polite walrus", visibility: "public" });
  assert.deepEqual(await listed("?q=walrus"), []);

  const queue = async (name: string) =>
    ((await call("GET", `/moderation/looks?queue=${name}`, mod)).body.looks as Json[]).filter((q) => q.id === l.id);
  assert.equal(((await queue("hidden"))[0].reports as Json[]).length, 3);
  assert.equal((await queue("reports")).length, 1);
  const decide = (action: string) => call("POST", `/moderation/looks/${l.id}`, mod, { action });
  assert.equal((await decide("restore")).status, 200);
  assert.equal((await decide("restore")).status, 404);
  assert.deepEqual(await listed("?q=walrus"), [l.id]);
  assert.equal((await queue("reports")).length, 0);
  // Decided reports no longer count towards hiding it.
  assert.equal((await report(accounts[3])).status, 201);
  assert.deepEqual(await listed("?q=walrus"), [l.id]);
  assert.equal((await decide("dismiss_reports")).status, 200);
  assert.equal((await decide("dismiss_reports")).status, 404);
  assert.equal((await decide("hide")).status, 200);
  assert.deepEqual(await listed("?q=walrus"), []);

  assert.equal((await put(l.id, ann, png(1280, 720))).status, 200);
  assert.equal((await decide("remove")).status, 200);
  await settle();
  assert.equal([...objects.keys()].some((k) => k.startsWith(`looks/${l.id}/`)), false);
  for (const who of [null, ann, mod]) assert.equal((await call("GET", `/looks/${l.id}`, who)).status, 404);
  assert.equal((await put(l.id, ann, png(1280, 720))).status, 404);
  const actions = sqlite.prepare("SELECT action FROM audit_log WHERE subject_id = ?1 ORDER BY rowid").all(l.id);
  assert.deepEqual(actions.map((a) => a.action),
    ["look_auto_hidden", "look_restore", "look_dismiss_reports", "look_hide", "look_remove"]);
  clearRates();
});

test("deleting a look takes its picture, terms, likes and reports; a ban hides an account's looks", async () => {
  const l = await create(ann, { name: "Goner quokka" });
  await put(l.id, ann, png(1280, 720));
  await call("PUT", `/looks/${l.id}/like`, ben);
  await call("POST", `/looks/${l.id}/reports`, ben, { reason: "other" });
  assert.equal((await call("DELETE", `/looks/${l.id}`, ann)).status, 200);
  await settle();
  assert.equal([...objects.keys()].some((k) => k.startsWith(`looks/${l.id}/`)), false);
  for (const table of ["look_terms", "look_likes", "look_reports"]) {
    assert.equal(sqlite.prepare(`SELECT COUNT(*) AS n FROM ${table} WHERE look_id = ?1`).all(l.id)[0].n, 0, table);
  }

  const kept = await create(ann, { name: "Banned quokka" });
  assert.equal((await put(kept.id, ann, png(1280, 720))).status, 200);
  const waiting = async () =>
    ((await call("GET", "/moderation/looks", mod)).body.looks as Json[]).some((q) => q.id === kept.id);
  assert.equal(await waiting(), true);
  sqlite.exec("UPDATE users SET banned_at = datetime('now') WHERE id = 'ann'");
  assert.deepEqual(await listed("?q=quokka"), []);
  assert.deepEqual(await listed("?owner=ann"), []);
  assert.equal((await call("GET", `/looks/${kept.code}`, null)).status, 404);
  assert.equal((await call("PUT", `/looks/${kept.id}/like`, ben)).status, 404);
  // Nobody can open it, so there is nothing for a moderator to look at.
  assert.equal(await waiting(), false);
});

test("the migration widens launcher keys only", async () => {
  const dir = join(dirname(fileURLToPath(import.meta.url)), "..", "migrations");
  const sql = readFileSync(join(dir, readdirSync(dir).find((f) => f.startsWith("0033"))!), "utf8");
  const update = sql.slice(sql.indexOf("UPDATE api_keys"));
  const add = sqlite.prepare(
    `INSERT INTO api_keys (id, user_id, name, key_hash, key_prefix, scopes, revoked_at) VALUES (?1, 'ben', ?2, ?1, 'mjc_', ?3, ?4)`,
  );
  add.run("live", "MJOLNIR Launcher", "mods:read lobbies:write", null);
  add.run("gone", "MJOLNIR Launcher", "mods:read", "2026-01-01");
  add.run("tool", "my tool", "mods:read", null);
  sqlite.exec(update);
  sqlite.exec(update);
  const scopes = Object.fromEntries(sqlite.prepare("SELECT id, scopes FROM api_keys WHERE key_prefix = 'mjc_'").all().map((r) => [r.id, r.scopes]));
  assert.equal(scopes.live, "mods:read lobbies:write looks:write");
  assert.equal(scopes.gone, "mods:read");
  assert.equal(scopes.tool, "mods:read");
});

test("pieces read as names, from the catalog when there is one", () => {
  assert.equal(pieceName(`${T}MasterChief.MKV_Black_001`), "MKV Black");
  assert.equal(pieceName(`${T}MasterChief.Ship_003`), "Ship 3");
  assert.equal(pieceName(`${T}AssaultRifle`), "Assault Rifle");
  assert.equal(pieceName(`${T}SMG`), "SMG");
  assert.equal(pieceName(`${T}Magnum.Default`), "Default");
  const catalog = { [`${T}MasterChief.Ship_003`]: { name: "Sentry", package: "AlphaHalo" } };
  assert.equal(pieceName(`${T}masterchief.ship_003`, catalog), "Sentry");
  const pieces = lookPieces(look() as never, catalog);
  assert.deepEqual(pieces.map((p) => [p.slot, p.name, p.unlock]), [
    ["Armor set", "Mkiv", null],
    ["Helmet", "Sentry", "Alpha Halo pack"],
    ["Assault Rifle", "Ship", null],
  ]);
});
