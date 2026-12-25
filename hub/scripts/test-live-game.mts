/**
 * A live game's own page (/games/<id>): which keys find a game, the matches
 * it lists as played in the lobby, and the host's rules in words. Against
 * every migration in an in-memory SQLite (hub-harness.mts).
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import { hub } from "./hub-harness.mjs";
import { findListedLobby } from "../src/lib/api/lobby";
import { listMatches } from "../src/lib/api/matches";
import { matchRules } from "../src/lib/match-rules";

const { env, sqlite, account, call } = hub();
const db = env.DB as never;
const nowhere = { latitude: null, longitude: null };
const host = await account("host");
const other = await account("other");

const game = (over: Record<string, unknown> = {}) => ({
  name: "Friday night",
  map_code: "BGL",
  game_type: "slayer",
  players: 2,
  max_players: 8,
  client_version: "0.51.2",
  connection_string: "cv2:test-connection",
  ...over,
});

test("a public game is found by its id, and never by its join code", async () => {
  const { body } = await call("POST", "/lobbies", host, game());
  assert.equal((await findListedLobby(db, body.id as string, nowhere))?.name, "Friday night");
  assert.equal(await findListedLobby(db, body.code as string, nowhere), null);
  assert.equal(await findListedLobby(db, "not-an-id", nowhere), null);
  assert.equal(await findListedLobby(db, crypto.randomUUID(), nowhere), null);
});

test("a private game has no page, by id or by code", async () => {
  const { body } = await call("POST", "/lobbies", other, game({ unlisted: true }));
  assert.equal(await findListedLobby(db, body.id as string, nowhere), null);
  assert.equal(await findListedLobby(db, body.code as string, nowhere), null);
});

test("a lobby's finished matches are its own, and recent", async () => {
  const { body } = await call("POST", "/lobbies", host, game());
  const report = (lobby_id: string, digit: string) =>
    call("POST", "/matches", host, {
      host_match_id: digit.repeat(16),
      lobby_id,
      map_code: "BGL",
      game_type: "slayer",
      started_at: Math.floor(Date.now() / 1000) - 600,
      duration_ms: 300_000,
      end_reason: "game_over",
      players: [{ index: 0, name: "host", score: 5, kills: 5 }],
    });
  assert.equal((await report(body.id as string, "a")).status, 201);
  assert.equal((await report(crypto.randomUUID(), "b")).status, 201);
  const lobby = body.id as string;
  assert.equal((await listMatches(db, { lobby, since: "2000-01-01 00:00:00" })).matches.length, 1);
  assert.equal((await listMatches(db, { lobby, since: "2999-01-01 00:00:00" })).matches.length, 0);
});

const LIVE = {
  elapsed_s: 252,
  team_scores: { red: 12, blue: 9 },
  players: [
    { name: "Red One", team: "red", score: 12, kills: 13, assists: 2, deaths: 4 },
    { name: "Blue One", team: "blue", score: 9, kills: 9, assists: 0, deaths: 13 },
  ],
};
const live = async (id: unknown) => (await findListedLobby(db, id as string, nowhere))?.live;
const stored = (id: unknown) => sqlite.prepare(`SELECT live FROM lobbies WHERE id = ?1`).all(id)[0].live;

test("a heartbeat's scoreboard shows on the game's page, and goes with the match", async () => {
  const { body } = await call("POST", "/lobbies", host, game());
  const beat = (over: Record<string, unknown>) =>
    call("POST", `/lobbies/${body.id}/heartbeat`, null, { token: body.token, players: 2, ...over });
  assert.equal(await live(body.id), null, "none at first");
  assert.equal((await beat({ state: "in_game", live: LIVE })).status, 200);
  assert.deepEqual(await live(body.id), LIVE);
  // A full game says "full" with its match still under way.
  await beat({ state: "full", live: { ...LIVE, elapsed_s: 282 } });
  assert.equal((await live(body.id))?.elapsed_s, 282);

  // The list everyone polls does not carry it.
  const listed = (await call("GET", "/lobbies", null)).body.lobbies as Record<string, unknown>[];
  assert.equal(listed.some((l) => "live" in l), false);
  const found = (await call("GET", `/lobbies/${body.id}`, null)).body.lobby as Record<string, unknown>;
  assert.equal((found.live as typeof LIVE).elapsed_s, 282);

  // What an old host sends, and any host between matches.
  assert.equal((await beat({ state: "open" })).status, 200);
  assert.equal(await live(body.id), null);
  assert.equal(stored(body.id), null);
});

test("a scoreboard out of bounds is dropped, and the heartbeat still counts", async () => {
  const { body } = await call("POST", "/lobbies", host, game());
  const p = LIVE.players[0];
  for (const bad of [
    "text",
    null,
    [],
    {},
    { ...LIVE, elapsed_s: -1 },
    { ...LIVE, players: [] },
    { ...LIVE, players: Array(17).fill(p) },
    { ...LIVE, players: [{ ...p, name: "x".repeat(65) }] },
    { ...LIVE, players: [{ ...p, kills: 1.5 }] },
    { ...LIVE, team_scores: { red: -1, blue: 0 } },
  ]) {
    const r = await call("POST", `/lobbies/${body.id}/heartbeat`, null, { token: body.token, players: 3, live: bad });
    assert.equal(r.status, 200, JSON.stringify(bad));
    assert.equal(stored(body.id), null, JSON.stringify(bad));
  }
  assert.equal((await findListedLobby(db, body.id as string, nowhere))?.players, 3);
  // Fields a newer mod adds are not kept.
  await call("POST", `/lobbies/${body.id}/heartbeat`, null, { token: body.token, live: { ...LIVE, secret: "x" } });
  assert.equal(String(stored(body.id)).includes("secret"), false);
  // How a hub from before `live` meets it: an unknown field is ignored.
  const newer = await call("POST", `/lobbies/${body.id}/heartbeat`, null, { token: body.token, players: 4, future: { a: 1 } });
  assert.equal(newer.status, 200);
  assert.equal((await findListedLobby(db, body.id as string, nowhere))?.players, 4);
});

test("a private game's scoreboard is neither stored nor shown", async () => {
  const { body } = await call("POST", "/lobbies", other, game({ unlisted: true }));
  const r = await call("POST", `/lobbies/${body.id}/heartbeat`, null, { token: body.token, live: LIVE });
  assert.equal(r.status, 200);
  assert.equal(stored(body.id), null);
  // Were one in the row all the same, its code does not show it.
  sqlite.prepare(`UPDATE lobbies SET live = ?1 WHERE id = ?2`).run(JSON.stringify(LIVE), body.id);
  const found = (await call("GET", `/lobbies/${body.code}`, null)).body.lobby as Record<string, unknown>;
  assert.equal(found.unlisted, true);
  assert.equal(found.live, null);
});

const DEFAULTS =
  "bot_level=2;bot_type=0;bots=0;map_flags=31;respawn_seconds=5;score.ctf=3;score.slayer=25;" +
  "suicide_seconds=5;time_limit=0;trait.camo=0;trait.shields=0;vehicles.blue=0;vehicles.red=0";

test("default rules are the score and the time limit alone", () => {
  assert.deepEqual(matchRules(DEFAULTS, "slayer"), [
    { label: "Kills to win", value: "25" },
    { label: "Time limit", value: "None" },
  ]);
  assert.deepEqual(matchRules(DEFAULTS, "oddball"), [{ label: "Time limit", value: "None" }]);
  // Pelican Warfare plays its own fixed rules, not the line's.
  assert.deepEqual(matchRules(DEFAULTS, "warfare"), [
    { label: "Control to win", value: "500" },
    { label: "Time limit", value: "20 min of combat" },
  ]);
  assert.deepEqual(matchRules(null, "slayer"), []);
  assert.deepEqual(matchRules("", "slayer"), []);
});

test("changed rules are named, and unknown keys and values are left out", () => {
  const rules = matchRules(
    "bots=4;bot_type=1;bot_level=1;kit=1;map_flags=22;respawn_seconds=0;score.ctf=5;score.jump_height=100;sprint=0;suicide_seconds=10;" +
      "time_limit=15;trait.camo=4;trait.primary_weapon=4;trait.secondary_weapon=99;trait.shields=1;" +
      "vehicles.blue=8;vehicles.red=1;future.key=7",
    "ctf",
  );
  assert.deepEqual(Object.fromEntries(rules.map((r) => [r.label, r.value])), {
    "Captures to win": "5",
    "Time limit": "15 min",
    Respawn: "Instant",
    "Suicide penalty": "10 s",
    Shields: "Off",
    Sprint: "Off",
    "Jump height": "Original",
    "Invisible players": "Yes",
    Bots: "4 Elites (Heroic)",
    "Starting equipment": "Generic",
    "Primary weapon": "Sniper rifle",
    "Grenades on map": "No",
    "Powerups on map": "No",
    "Red vehicles": "None",
    "Blue vehicles": "Custom",
  });
});
