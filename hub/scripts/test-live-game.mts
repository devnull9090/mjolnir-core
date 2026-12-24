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

const { env, account, call } = hub();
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
    "bots=4;bot_type=1;bot_level=1;kit=1;map_flags=22;respawn_seconds=0;score.ctf=5;sprint=0;suicide_seconds=10;" +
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
