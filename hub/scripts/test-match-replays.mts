/**
 * Theater match replay size-tiered attachment (migrations/0031,
 * src/lib/api/replays.ts, src/lib/api/matches.ts):
 *   - <= 4 MiB: auto-uploaded at match end
 *   - 4..24 MiB: optional manual share (auto_uploaded=false)
 *   - > 24 MiB: local-only (413)
 * Driven through the real Hono app against in-memory SQLite + stand-in R2.
 */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { gzipSync } from "node:zlib";

import { hub } from "./hub-harness.mjs";
import { AUTO_UPLOAD_MAX_BYTES, MAX_REPLAY_BYTES } from "../src/lib/api/replays";
import { safeReplay } from "../src/lib/api/replay-privacy";

const { sqlite, env, account, call, raw, settle } = hub();

const objects = new Map<string, Uint8Array>();
env.MODS_BUCKET = {
  async put(key: string, bytes: ArrayBuffer | Uint8Array) {
    objects.set(key, new Uint8Array(bytes as ArrayBuffer));
  },
  async get(key: string) {
    const bytes = objects.get(key);
    return bytes ? { body: new Blob([bytes as Uint8Array<ArrayBuffer>]).stream() } : null;
  },
  async delete(keys: string | string[]) {
    for (const k of Array.isArray(keys) ? keys : [keys]) objects.delete(k);
  },
};

const host = await account("replay_host");
const other = await account("replay_other");

const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");

function sampleFilm(cu5 = false) {
  const film = new Uint8Array(0x20400);
  const data = cu5 ? 0x1f1f0 : 0x1f9a8;
  const marker = (offset: number, value: string) => film.set(new TextEncoder().encode(value), offset);
  marker(0, "_blf");
  marker(0x30, "chdr");
  marker(cu5 ? 0x210 : 0x340, "flmh");
  marker(data, "flmd");
  const end = film.length - 21;
  new DataView(film.buffer).setUint32(data + 4, end - data - 4, true);
  marker(end, "_eof");
  return film;
}

function sampleFilmGz(): Uint8Array {
  return new Uint8Array(gzipSync(sampleFilm()));
}

function announcePayload(
  hostMatchId: string,
  bytes: Uint8Array,
  over: Record<string, unknown> = {},
) {
  return {
    host_match_id: hostMatchId,
    map_code: "BGL",
    game_type: "slayer",
    film_name: `match_${hostMatchId}.film`,
    encoding: "gzip",
    raw_bytes: 0x20400,
    compressed_bytes: bytes.length,
    sha256: sha(bytes),
    duration_ms: 185_000,
    tick_count: 11_100,
    tick_rate: 60,
    auto_uploaded: true,
    bookmarks: [
      {
        t_ms: 42_500,
        tick: 2550,
        kind: "kill_multikill",
        label: "Double Kill (Player 0)",
        player_index: 0,
      },
    ],
    ...over,
  };
}

test("replay announcements enforce auth, schema, and size tiers", async () => {
  const gz = sampleFilmGz();
  const matchA = "a1a1a1a1a1a1a1a1a1a1";

  // Unauthenticated
  assert.equal((await call("POST", "/matches/replays", null, announcePayload(matchA, gz))).status, 401);

  // Invalid sha256 / path-traversal film name
  assert.equal(
    (await call("POST", "/matches/replays", host, announcePayload(matchA, gz, { sha256: "bad" }))).status,
    400,
  );
  assert.equal(
    (await call("POST", "/matches/replays", host, announcePayload(matchA, gz, { film_name: "../evil.film" }))).status,
    400,
  );
  assert.equal(
    (await call("POST", "/matches/replays", host, announcePayload(matchA, gz, { film_name: "." }))).status,
    400,
  );
  assert.equal(
    (await call("POST", "/matches/replays", host, announcePayload(matchA, gz, { film_name: ".." }))).status,
    400,
  );

  // < 30 s auto-upload refused -> manual share succeeds
  assert.equal(
    (await call("POST", "/matches/replays", host, announcePayload(matchA, gz, { duration_ms: 15_000 }))).status,
    400,
  );
  const shortManual = await call(
    "POST",
    "/matches/replays",
    host,
    announcePayload("a9a9a9a9a9a9a9a9a9a9", gz, { duration_ms: 15_000, auto_uploaded: false }),
  );
  assert.equal(shortManual.status, 201, JSON.stringify(shortManual.body));
  assert.equal(shortManual.body.policy, "optional_manual_share");

  // > 24 MiB hard ceiling (local-only tier)
  assert.equal(
    (
      await call(
        "POST",
        "/matches/replays",
        host,
        announcePayload(matchA, gz, {
          compressed_bytes: MAX_REPLAY_BYTES + 1,
          auto_uploaded: false,
        }),
      )
    ).status,
    413,
  );

  // > 4 MiB with auto_uploaded=true refused -> retry with auto_uploaded=false accepted as optional share
  assert.equal(
    (
      await call(
        "POST",
        "/matches/replays",
        host,
        announcePayload(matchA, gz, {
          compressed_bytes: AUTO_UPLOAD_MAX_BYTES + 1024,
          auto_uploaded: true,
        }),
      )
    ).status,
    413,
  );

  const manual = await call(
    "POST",
    "/matches/replays",
    host,
    announcePayload("b2b2b2b2b2b2b2b2b2b2", gz, {
      compressed_bytes: AUTO_UPLOAD_MAX_BYTES + 1024,
      auto_uploaded: false,
    }),
  );
  assert.equal(manual.status, 201, JSON.stringify(manual.body));
  assert.equal(manual.body.policy, "optional_manual_share");
});

test("small replay auto-attaches to reported match and downloads cleanly", async () => {
  const gz = sampleFilmGz();
  const hostMatchId = "c3c3c3c3c3c3c3c3c3c3";

  const created = await call("POST", "/matches/replays", host, announcePayload(hostMatchId, gz));
  assert.equal(created.status, 201, JSON.stringify(created.body));
  assert.equal(created.body.policy, "auto_upload");
  const replayId = created.body.id as string;

  // Cross-account conflict & same-account idempotency
  assert.equal(
    (await call("POST", "/matches/replays", other, announcePayload(hostMatchId, gz))).status,
    409,
  );
  const idem = await call("POST", "/matches/replays", host, announcePayload(hostMatchId, gz));
  assert.equal(idem.status, 200);
  assert.equal(idem.body.id, replayId);

  // Upload guards: ownership, gzip magic, size mismatch, hash mismatch
  assert.equal(
    (await raw("PUT", `/matches/replays/${replayId}/file`, other, gz, "application/octet-stream")).status,
    404,
  );
  assert.equal(
    (
      await raw(
        "PUT",
        `/matches/replays/${replayId}/file`,
        host,
        new Uint8Array(gz.length).fill(0x55),
        "application/octet-stream",
      )
    ).status,
    400,
  );
  assert.equal(
    (
      await raw(
        "PUT",
        `/matches/replays/${replayId}/file`,
        host,
        gz.subarray(0, gz.length - 1),
        "application/octet-stream",
      )
    ).status,
    400,
  );
  const corrupt = new Uint8Array(gz);
  corrupt[corrupt.length - 1] ^= 0xff;
  assert.equal(
    (await raw("PUT", `/matches/replays/${replayId}/file`, host, corrupt, "application/octet-stream")).status,
    400,
  );

  // Valid PUT
  const putRes = await raw("PUT", `/matches/replays/${replayId}/file`, host, gz, "application/octet-stream");
  assert.equal(putRes.status, 200);
  assert.ok(objects.has(`replays/${replayId}/${sha(gz)}.film.gz`));
  assert.equal(sqlite.prepare("SELECT film_name FROM match_replays WHERE id = ?1").all(replayId)[0].film_name,
    "replay-" + hostMatchId.slice(0, 12) + ".film");

  // Report public match using same host_match_id and check match detail attaches replay
  const reported = await call("POST", "/matches", host, {
    host_match_id: hostMatchId,
    lobby_id: `lobby-${hostMatchId}`,
    map_code: "BGL",
    game_type: "slayer",
    team_game: true,
    started_at: Math.floor(Date.now() / 1000) - 400,
    duration_ms: 185_000,
    end_reason: "game_over",
    host_index: 0,
    players: [
      { index: 0, name: "HostPlayer", team: "blue", score: 15, kills: 15 },
      { index: 1, name: "GuestPlayer", team: "red", score: 10, kills: 10 },
    ],
  });
  assert.equal(reported.status, 201, JSON.stringify(reported.body));
  const matchId = reported.body.id as string;

  const detail = await call("GET", `/matches/${matchId}`, null);
  assert.equal(detail.status, 200);
  const replay = detail.body.replay as {
    id: string;
    auto_uploaded: boolean;
    bookmarks: { kind: string; label: string }[];
    download_url: string;
  };
  assert.ok(replay);
  assert.equal(replay.id, replayId);
  assert.equal(replay.auto_uploaded, true);
  assert.equal(replay.bookmarks.length, 1);
  assert.equal(replay.bookmarks[0].kind, "kill_multikill");
  assert.equal(replay.download_url, `/api/v1/matches/replays/${replayId}/download`);

  // Metadata + binary download increment downloads count
  const meta = await call("GET", `/matches/replays/${replayId}`, null);
  assert.equal(meta.status, 200);

  const dl = await raw("GET", `/matches/replays/${replayId}/download`, null);
  assert.equal(dl.status, 200);
  assert.match(dl.headers.get("content-disposition") ?? "", /\.film\.gz"/);
  const downloaded = new Uint8Array(await dl.arrayBuffer());
  assert.deepEqual(downloaded, gz);
  await settle();

  const row = sqlite.prepare(`SELECT downloads FROM match_replays WHERE id = ?1`).all(replayId)[0] as {
    downloads: number;
  };
  assert.equal(row.downloads, 1);

  // A replay uploaded by another user for a match reported by `host` must never attach to `host`'s match.
  const spoofId = "d4d4d4d4d4d4d4d4d4d4";
  const spoofCreate = await call("POST", "/matches/replays", other, announcePayload(spoofId, gz));
  assert.equal(spoofCreate.status, 201);
  const spoofReplayId = spoofCreate.body.id as string;
  assert.equal(
    (await raw("PUT", `/matches/replays/${spoofReplayId}/file`, other, gz, "application/octet-stream")).status,
    200,
  );
  const hostMatch = await call("POST", "/matches", host, {
    host_match_id: spoofId,
    lobby_id: `lobby-${spoofId}`,
    map_code: "BGL",
    game_type: "slayer",
    team_game: true,
    started_at: Math.floor(Date.now() / 1000) - 300,
    duration_ms: 185_000,
    end_reason: "game_over",
    host_index: 0,
    players: [
      { index: 0, name: "HostPlayer", team: "blue", score: 15, kills: 15 },
      { index: 1, name: "OtherPlayer", team: "red", score: 10, kills: 10 },
    ],
  });
  assert.equal(hostMatch.status, 201);
  const spoofCheck = await call("GET", `/matches/${hostMatch.body.id as string}`, null);
  assert.equal(spoofCheck.status, 200);
  assert.equal(spoofCheck.body.replay, null);

  // Match summary listing carries `has_replay: true` only for host-owned attached replays.
  const listRes = await call("GET", "/matches", null);
  assert.equal(listRes.status, 200);
  const matches = listRes.body.matches as { id: string; has_replay: boolean }[];
  const byMatchId = new Map(matches.map((m) => [m.id, m.has_replay]));
  assert.equal(byMatchId.get(matchId), true);
  assert.equal(byMatchId.get(hostMatch.body.id as string), false);
});

test("replay gallery lists standalone and match-linked replays with filters", async () => {
  const gz = sampleFilmGz();
  const standaloneId = "e5e5e5e5e5e5e5e5e5e5";

  const createStandalone = await call(
    "POST",
    "/matches/replays",
    host,
    announcePayload(standaloneId, gz, {
      map_code: "SDW",
      game_type: "ctf",
      film_name: "saturday_sidewinder.film",
      auto_uploaded: false,
    }),
  );
  assert.equal(createStandalone.status, 201);
  const sId = createStandalone.body.id as string;
  assert.equal(
    (await raw("PUT", `/matches/replays/${sId}/file`, host, gz, "application/octet-stream")).status,
    200,
  );

  // List all replays
  const all = await call("GET", "/matches/replays", null);
  assert.equal(all.status, 200);
  const replays = all.body.replays as {
    id: string;
    map_code: string;
    game_type: string;
    match_id: string | null;
    uploader: { id: string; name: string } | null;
  }[];
  assert.ok(replays.length >= 2);
  const standalone = replays.find((r) => r.id === sId);
  assert.ok(standalone);
  assert.equal(standalone.map_code, "SDW");
  assert.equal(standalone.game_type, "ctf");
  assert.equal(standalone.match_id, null);
  assert.ok(standalone.uploader);

  // Linked replay carries match_id
  const linked = replays.find((r) => r.map_code === "BGL" && r.match_id !== null);
  assert.ok(linked);

  // Filter by map & mode
  const filtered = await call("GET", "/matches/replays?map=SDW&game_type=ctf", null);
  assert.equal(filtered.status, 200);
  const fList = filtered.body.replays as { id: string }[];
  assert.equal(fList.length, 1);
  assert.equal(fList[0].id, sId);

  // Single replay detail returns enriched fields
  const one = await call("GET", `/matches/replays/${sId}`, null);
  assert.equal(one.status, 200);
  assert.equal(one.body.map_code, "SDW");
  assert.equal(one.body.match_id, null);
});

test("reject unsafe raw and compressed films before storage, allow a clean retry", async () => {
  for (const cu5 of [false, true]) {
    const match = (cu5 ? "57" : "49").repeat(10);
    const clean = sampleFilm(cu5);
    const original = clean.slice();
    original.set(new TextEncoder().encode("test-stamp"), (cu5 ? 0x210 : 0x340) + 0x94);
    const encoding = cu5 ? "raw" : "gzip";
    async function share(data: Uint8Array, extra: Record<string, unknown> = {}) {
      const b = cu5 ? data : new Uint8Array(gzipSync(data));
      const announced = await call("POST", "/matches/replays", host, announcePayload(match, b, { encoding, ...extra }));
      assert.equal(announced.status, 201);
      return raw("PUT", "/matches/replays/" + announced.body.id + "/file", host, b, "application/octet-stream");
    }
    const before = objects.size;
    assert.equal((await share(original)).status, 400);
    assert.equal((await share(clean, { raw_bytes: clean.length + 1 })).status, 400);
    const path = clean.slice();
    path.set(new TextEncoder().encode("D:" + "/Users/" + "fixture/track"), 0x20100);
    assert.equal((await share(path)).status, 400);
    assert.equal(objects.size, before);
    assert.equal((await share(clean)).status, 200);
  }
});

test("a film may end in our own match stamp and nothing else", async () => {
  const ends = (tail: string) => {
    const bytes = new Uint8Array(gzipSync(Buffer.concat([sampleFilm(true), Buffer.from(tail, "latin1")])));
    return safeReplay(bytes, "gzip", 0x20400 + tail.length);
  };
  const stamp = (settings: string, more = "") =>
    `\n#MJOLNIR-MATCH {"v":1,"map":"BGL","game_type":"slayer","settings":"${settings}"${more}}\n`;
  assert.ok(await ends(""));
  assert.ok(await ends(stamp("sprint=0;trait.primary_weapon=11", ',"runtime":"1.37.0"')));
  assert.ok(await ends(stamp("")));
  assert.ok(await ends(stamp("a=1;".repeat(500))));
  for (const bad of [
    "\nhello\n",
    stamp("a=x/y"),
    stamp("a b"),
    stamp("a=1", ',"note":"x"'),
    stamp("a=1") + "x",
    stamp("a=1") + stamp("a=1"),
    stamp("a=1").trimEnd(),
    "\0".repeat(20) + stamp("a=1"),
    stamp("a=1;".repeat(2000)),
  ]) {
    assert.equal(await ends(bad), false, JSON.stringify(bad.slice(0, 70)));
  }
});
