/**
 * Share links and join codes (migrations/0028): what a host's registration
 * returns, what a code or an id finds, and where a private game must never
 * show. Driven through the real Hono app against every migration in an
 * in-memory SQLite (hub-harness.mts). `pnpm test` runs it.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import { hub } from "./hub-harness.mjs";
import { CODE_LENGTH, newJoinCode, parseJoinCode, showJoinCode } from "../src/lib/api/lobby";

const { sqlite, account, call } = hub();

const host = await account("host");
const friend = await account("friend");
const other = await account("other");

const game = (over: Record<string, unknown> = {}) => ({
  name: "Friday night",
  map_code: "BGL",
  game_type: "slayer",
  players: 1,
  max_players: 8,
  client_version: "0.38.0",
  connection_string: "cv2:test-connection",
  ...over,
});

const listed = async () => ((await call("GET", "/lobbies", null)).body.lobbies as Record<string, unknown>[]) ?? [];
/** Lookups that miss are counted per address; the harness has one address. */
const forgetMisses = () => sqlite.exec(`DELETE FROM rate_counters`);

// ── The code itself ───────────────────────────────────────────────────

test("a code is eight characters with no look-alikes", () => {
  for (let i = 0; i < 500; i++) {
    const code = newJoinCode();
    assert.match(code, /^[ABCDEFGHJKMNPQRSTUVWXYZ2-9]{8}$/, code);
    assert.equal(code.length, CODE_LENGTH);
  }
});

test("a code reads back however it was typed, and an id is not a code", () => {
  assert.equal(parseJoinCode("K7QF-2M9X"), "K7QF2M9X");
  assert.equal(parseJoinCode(" k7qf 2m9x "), "K7QF2M9X");
  assert.equal(parseJoinCode("k7qf2m9x"), "K7QF2M9X");
  assert.equal(showJoinCode("K7QF2M9X"), "K7QF-2M9X");
  // Too short, too long, a look-alike letter, a lobby id.
  assert.equal(parseJoinCode("K7QF2M9"), null);
  assert.equal(parseJoinCode("K7QF2M9XX"), null);
  assert.equal(parseJoinCode("K7QF2M90"), null);
  assert.equal(parseJoinCode("KIQF2M9X"), null);
  assert.equal(parseJoinCode("0b6f3c1e-9a2d-4c7e-8f10-2a3b4c5d6e7f"), null);
});

// ── A public game ─────────────────────────────────────────────────────

test("a public game gets a code and a share page, and its listing does not carry the code", async () => {
  const r = await call("POST", "/lobbies", host, game());
  assert.equal(r.status, 201, JSON.stringify(r.body));
  assert.equal(r.body.unlisted, false);
  assert.match(r.body.code as string, /^[A-Z2-9]{8}$/);
  assert.equal(r.body.share_url, `http://localhost/join/${r.body.code}`);

  const rows = await listed();
  assert.equal(rows.length, 1);
  assert.equal(rows[0].id, r.body.id);
  assert.equal("code" in rows[0], false, "the list never shows a code");
  assert.equal("unlisted" in rows[0], false);

  // The code, typed any way, and the id both find it. No sign-in needed:
  // this is what the share page and Discord's preview read.
  const code = r.body.code as string;
  for (const key of [code, code.toLowerCase(), showJoinCode(code), r.body.id as string]) {
    const found = await call("GET", `/lobbies/${encodeURIComponent(key)}`, null);
    assert.equal(found.status, 200, key);
    const lobby = found.body.lobby as Record<string, unknown>;
    assert.equal(lobby.id, r.body.id);
    assert.equal(lobby.code, code);
    assert.equal(lobby.unlisted, false);
    assert.equal(lobby.name, "Friday night");
    assert.equal(lobby.host, "host display");
    assert.equal("connection_string" in lobby, false, "a lookup never carries the connection string");
  }
});

// ── A private game ────────────────────────────────────────────────────

test("a private game with a code is in no listing, and its code finds it", async () => {
  const r = await call("POST", "/lobbies", friend, game({ name: "Just us", unlisted: true }));
  assert.equal(r.status, 201, JSON.stringify(r.body));
  assert.equal(r.body.unlisted, true);
  const code = r.body.code as string;

  const rows = await listed();
  assert.deepEqual(rows.map((l) => l.name), ["Friday night"], "only the public game is listed");
  for (const query of ["?map=BGL", "?game_type=slayer", "?has_space=1", "?version=0.38.0"]) {
    const filtered = (await call("GET", `/lobbies${query}`, null)).body.lobbies as Record<string, unknown>[];
    assert.equal(filtered.some((l) => l.id === r.body.id), false, query);
  }

  const found = await call("GET", `/lobbies/${code}`, null);
  assert.equal(found.status, 200);
  const lobby = found.body.lobby as Record<string, unknown>;
  assert.equal(lobby.unlisted, true);
  assert.equal(lobby.name, "Just us");
  assert.equal(lobby.id, r.body.id);

  // Joining still needs a sign-in, and takes the id the code gave.
  assert.equal((await call("GET", `/lobbies/${r.body.id}/join`, null)).status, 401);
  const join = await call("GET", `/lobbies/${r.body.id}/join`, other);
  assert.equal(join.status, 200, JSON.stringify(join.body));
  assert.equal(join.body.connection_string, "cv2:test-connection");
});

test("a private game's match never reaches the public history", async () => {
  const mine = sqlite.prepare(`SELECT id FROM lobbies WHERE host_user_id = 'friend'`).all()[0];
  const report = {
    host_match_id: "c0dec0dec0dec0dec0de",
    lobby_id: mine.id,
    map_code: "BGL",
    game_type: "slayer",
    team_game: false,
    started_at: Math.floor(Date.now() / 1000) - 600,
    duration_ms: 300_000,
    end_reason: "game_over",
    host_index: 0,
    players: [{ index: 0, name: "FriendSteam", score: 5, kills: 5 }],
  };
  const r = await call("POST", "/matches", friend, report);
  assert.equal(r.status, 403, JSON.stringify(r.body));
  assert.equal(sqlite.prepare(`SELECT COUNT(*) AS n FROM matches`).all()[0].n, 0);
});

test("the host's next registration replaces the game, and its old code stops working", async () => {
  const before = sqlite.prepare(`SELECT join_code FROM lobbies WHERE host_user_id = 'friend'`).all()[0];
  const again = await call("POST", "/lobbies", friend, game({ name: "Just us", unlisted: true }));
  assert.equal(again.status, 201);
  assert.notEqual(again.body.code, before.join_code);
  forgetMisses();
  assert.equal((await call("GET", `/lobbies/${before.join_code}`, null)).status, 404);
  assert.equal((await call("GET", `/lobbies/${again.body.code}`, null)).status, 200);
  assert.equal(sqlite.prepare(`SELECT COUNT(*) AS n FROM lobbies WHERE host_user_id = 'friend'`).all()[0].n, 1);
});

test("a game that stopped heartbeating is gone to its code and its id", async () => {
  const row = sqlite.prepare(`SELECT id, join_code FROM lobbies WHERE host_user_id = 'friend'`).all()[0];
  sqlite.prepare(`UPDATE lobbies SET last_heartbeat = datetime('now', '-91 seconds') WHERE id = ?1`).run(row.id);
  forgetMisses();
  assert.equal((await call("GET", `/lobbies/${row.join_code}`, null)).status, 404);
  assert.equal((await call("GET", `/lobbies/${row.id}`, null)).status, 404);
  assert.equal((await call("GET", `/lobbies/${row.id}/join`, other)).status, 404);
  sqlite.prepare(`UPDATE lobbies SET last_heartbeat = datetime('now') WHERE id = ?1`).run(row.id);
  assert.equal((await call("GET", `/lobbies/${row.join_code}`, null)).status, 200);
});

test("a heartbeat keeps the code, and cannot make a private game listed", async () => {
  const fresh = await call("POST", "/lobbies", friend, game({ name: "Just us", unlisted: true }));
  const beat = await call("POST", `/lobbies/${fresh.body.id}/heartbeat`, null, {
    token: fresh.body.token,
    players: 3,
    state: "in_game",
    unlisted: false,
  });
  assert.equal(beat.status, 200, JSON.stringify(beat.body));
  const lobby = (await call("GET", `/lobbies/${fresh.body.code}`, null)).body.lobby as Record<string, unknown>;
  assert.equal(lobby.players, 3);
  assert.equal(lobby.state, "in_game");
  assert.equal(lobby.unlisted, true);
  assert.equal((await listed()).some((l) => l.id === fresh.body.id), false);
});

// ── Rows from before codes, and collisions ────────────────────────────

test("a game the previous hub registered still lists, and is found by its id with no code", async () => {
  // The INSERT the deployed hub runs: it names no code and no unlisted.
  sqlite
    .prepare(
      `INSERT INTO lobbies (id, host_user_id, host_token_hash, name, map_code, game_type,
         players, max_players, client_version, connection_string)
       VALUES ('old-row', 'other', 'x', 'Old hub game', 'BGL', 'slayer', 1, 4, '0.36.0', 'cv2:old')`,
    )
    .run();
  assert.equal((await listed()).some((l) => l.id === "old-row"), true);
  const found = await call("GET", "/lobbies/old-row", null);
  assert.equal(found.status, 200);
  assert.equal((found.body.lobby as Record<string, unknown>).code, null);
  assert.equal((found.body.lobby as Record<string, unknown>).unlisted, false);
  sqlite.prepare(`DELETE FROM lobbies WHERE id = 'old-row'`).run();
});

test("a code already in use is drawn again, and the game that had it keeps it", async () => {
  const taken = sqlite.prepare(`SELECT id, join_code FROM lobbies WHERE host_user_id = 'host'`).all()[0];
  const alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
  const bytesFor = (code: string) => [...code].map((ch) => alphabet.indexOf(ch));
  const real = crypto.getRandomValues.bind(crypto);
  let draws = 0;
  // newJoinCode asks for 16 bytes; the token asks for 32.
  (crypto as { getRandomValues: unknown }).getRandomValues = (array: Uint8Array) => {
    if (array.length === 16 && draws++ === 0) {
      array.fill(0);
      array.set(bytesFor(taken.join_code as string));
      return array;
    }
    return real(array);
  };
  try {
    const r = await call("POST", "/lobbies", other, game({ name: "Second game" }));
    assert.equal(r.status, 201, JSON.stringify(r.body));
    assert.equal(draws >= 2, true, "the taken code was drawn first");
    assert.notEqual(r.body.code, taken.join_code);
  } finally {
    (crypto as { getRandomValues: unknown }).getRandomValues = real;
  }
  const still = sqlite.prepare(`SELECT id FROM lobbies WHERE join_code = ?1`).all(taken.join_code);
  assert.deepEqual(still.map((r) => r.id), [taken.id]);
});

// ── Guessing ──────────────────────────────────────────────────────────

test("wrong codes are counted, and then lookups stop answering for the hour", async () => {
  forgetMisses();
  const right = sqlite.prepare(`SELECT join_code FROM lobbies WHERE host_user_id = 'friend'`).all()[0].join_code;
  for (let i = 0; i < 20; i++) {
    assert.equal((await call("GET", "/lobbies/ZZZZZZZZ", null)).status, 404, `miss ${i + 1}`);
  }
  assert.equal((await call("GET", "/lobbies/ZZZZZZZZ", null)).status, 429);
  // A right code is refused too: the limit must not turn into an oracle.
  assert.equal((await call("GET", `/lobbies/${right}`, null)).status, 429);
  // Right codes never count.
  forgetMisses();
  for (let i = 0; i < 30; i++) {
    assert.equal((await call("GET", `/lobbies/${right}`, null)).status, 200);
  }
});
