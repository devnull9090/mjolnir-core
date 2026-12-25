/**
 * The combat record (docs/match_stats.md): what lib/api/player-record.ts
 * reads from the match tables, against every migration in an in-memory
 * SQLite (hub-harness.mts), and how players/_components/record.ts words it.
 *
 * Plain script under tsx, like the other hub checks. `pnpm test` runs it.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { nameAccount, playerMapMarks, playerRecord, type RecordMatch } from "../src/lib/api/player-record.js";
import type { MatchDetail, MatchSummary } from "../src/lib/api/matches.js";
import { medalTotal, personalBests, runningRatio, styleShares, styleTitle, winRate } from "../src/app/players/_components/record.js";
import { hub } from "./hub-harness.mjs";

const { sqlite, env, account } = hub();
const db = env.DB as never;

await account("host");
await account("rival");
await account("twin");

function match(id: string, ended: string, map = "BGL") {
  sqlite
    .prepare(
      `INSERT INTO matches (id, host_match_id, reporter_user_id, map_code, game_type, started_at, ended_at,
         duration_ms, end_reason, player_count)
       VALUES (?1, ?1, 'host', ?2, 'slayer', ?3, ?3, 600000, 'game_over', 3)`,
    )
    .run(id, map, ended);
}

function seat(matchId: string, index: number, name: string, over: { kills?: number; deaths?: number; outcome?: string; user?: string } = {}) {
  sqlite
    .prepare(
      `INSERT INTO match_players (match_id, player_index, name, kills, deaths, place, outcome, user_id)
       VALUES (?1, ?2, ?3, ?4, ?5, ?2 + 1, ?6, ?7)`,
    )
    .run(matchId, index, name, over.kills ?? 0, over.deaths ?? 0, over.outcome ?? null, over.user ?? null);
}

let seq = 0;
function event(
  matchId: string,
  type: string,
  cause: number,
  effect: number,
  over: { weapon?: string; modifier?: number; causeAt?: number[]; effectAt?: number[] } = {},
) {
  const [cx, cy, cz] = over.causeAt ?? [null, null, null];
  const [ex, ey, ez] = over.effectAt ?? [null, null, null];
  sqlite
    .prepare(
      `INSERT INTO match_events (match_id, seq, t_ms, type, cause, effect, weapon, modifier,
         cause_x, cause_y, cause_z, effect_x, effect_y, effect_z)
       VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)`,
    )
    .run(matchId, seq++, type, cause, effect, over.weapon ?? null, over.modifier ?? null, cx, cy, cz, ex, ey, ez);
}

// Match one, on Blood Gulch: Chief kills Rival twice, and Rival kills Chief.
match("m1", "2026-10-01 10:00:00");
seat("m1", 0, "Chief", { kills: 2, deaths: 1, outcome: "win" });
seat("m1", 1, "RivalOne", { kills: 1, deaths: 2, outcome: "loss", user: "rival" });
seat("m1", 2, "Idle", { outcome: "loss" });
event("m1", "kill", 0, 1, { weapon: "SniperRifle", modifier: 1, causeAt: [1, 2, 3], effectAt: [4, 5, 6] });
// The run of siblings every kill raises: none of these is a second kill.
event("m1", "sniper_kill", 0, 1, { weapon: "SniperRifle", modifier: 1 });
event("m1", "precision_comm", 0, 1, { weapon: "SniperRifle", modifier: 1 });
event("m1", "headshot_kill", 0, 1, { weapon: "SniperRifle", modifier: 1 });
event("m1", "headshot_comm", 0, 1, { weapon: "SniperRifle", modifier: 1 });
event("m1", "first_blood", 0, 1);
event("m1", "kill", 0, 1, { weapon: "Shotgun", causeAt: [7, 8, 9], effectAt: [1, 1, 1] });
event("m1", "kill", 1, 0, { weapon: "Melee", causeAt: [2, 2, 2], effectAt: [3, 3, 3] });
event("m1", "first_blood", 1, 0); // Someone else's medal.
event("m1", "assist", 0, 1);
// The scoreboard has one more assist than the truncated event log.
sqlite.exec("UPDATE match_players SET assists = 2 WHERE match_id = 'm1' AND player_index = 0");
event("m1", "kill", 0, 0, { weapon: "FragGrenade", causeAt: [0, 0, 0], effectAt: [0, 0, 0] }); // A suicide.

// Match two, on Prisoner, later: the same rival account under another name.
match("m2", "2026-10-02 10:00:00", "PRS");
seat("m2", 3, "Chief", { kills: 1, deaths: 0, outcome: "loss" });
seat("m2", 4, "RivalTwo", { user: "rival", deaths: 1 }); // Dying is taking part.
event("m2", "kill", 3, 4, { weapon: "SniperRifle", causeAt: [9, 9, 9], effectAt: [8, 8, 8] });

// A seat that never fought: counted as a match, not drawn as one.
match("m3", "2026-10-03 10:00:00");
seat("m3", 0, "Chief");

test("spokes are the matches fought in, oldest first", async () => {
  const r = await playerRecord(db, { name: "chief" });
  assert.deepEqual(r.matches.map((m) => m.id), ["m1", "m2"]);
  assert.equal(r.fought, 2);
  assert.equal(r.time_played_ms, 1_800_000);
  assert.equal(r.first_played, "2026-10-01 10:00:00");
});

test("a medal counts once, and only the earner's", async () => {
  const r = await playerRecord(db, { name: "Chief" });
  assert.deepEqual(r.medals, { first_blood: 1, headshot_kill: 1 });
  assert.equal(r.assists, 2);
  assert.equal(medalTotal(r), 2);
});

test("kill assists survive report, detail, history and profile without scoring twice", async () => {
  const h = hub();
  const host = await h.account("helper");
  const report = {
    host_match_id: "0123456789abcdef",
    lobby_id: "lobby-assists",
    map_code: "BGL",
    game_type: "slayer",
    started_at: Math.floor(Date.now() / 1000) - 180,
    duration_ms: 150000,
    end_reason: "game_over",
    host_index: 0,
    players: [
      { index: 0, name: "Helper", score: 0, assists: 4 },
      { index: 1, name: "Killer", score: 1, kills: 1, assists: 0 },
      { index: 2, name: "Victim", score: 0, deaths: 1 },
    ],
    events: [
      { t_ms: 1000, type: "kill", cause: 1, effect: 2 },
      { t_ms: 1000, type: "assist", cause: 0, effect: 2 },
      { t_ms: 1000, type: "assist_5x", cause: 0, effect: 2 },
      { t_ms: 1000, type: "assist_comm", cause: 0, effect: 2 },
      { t_ms: 2000, type: "assist", cause: 0, effect: -1 },
      { t_ms: 3000, type: "assist", cause: 0, effect: 0 },
      { t_ms: 4000, type: "assist", cause: 1, effect: 0 },
    ],
  };
  for (const invalid of [-1, 1.5, 100001]) {
    const bad = { ...report, players: [{ ...report.players[0], assists: invalid }] };
    assert.equal((await h.call("POST", "/matches", host, bad)).status, 400);
  }
  const sent = await h.call("POST", "/matches", host, report);
  assert.equal(sent.status, 201);
  const detail = await h.call("GET", `/matches/${sent.body.id}`, null);
  assert.equal(detail.status, 200);
  const players = (detail.body as MatchDetail).players;
  assert.deepEqual(players.map((p) => [p.index, p.assists, p.score]), [[1, 0, 1], [0, 4, 0], [2, 0, 0]]);
  const history = await h.call("GET", "/matches?user=helper", null);
  const [game] = history.body.matches as MatchSummary[];
  assert.equal(game.player?.assists, 4);
  assert.equal(game.podium[1].assists, 4);
  // A pre-upgrade host only sends events. Same victim, two distinct
  // assists. Ignore spree medals, self and missing seats.
  const legacy = {
    ...report,
    host_match_id: "0123456789abcdea",
    players: report.players.map((p) => ({ ...p, assists: undefined })),
    events: [...report.events, { t_ms: 5000, type: "assist", cause: 0, effect: 2 }],
  };
  assert.equal((await h.call("POST", "/matches", host, legacy)).status, 201);
  assert.equal((await h.call("POST", "/matches", host, legacy)).status, 200);
  assert.equal((await h.call("GET", "/players/Helper/stats", null)).body.assists, 6);
  assert.equal((await h.call("GET", "/users/helper/match-stats", null)).body.assists, 6);
  assert.equal((await h.call("GET", "/players/Killer/stats", null)).body.assists, 1);
  const record = await playerRecord(h.env.DB as never, { user: "helper" });
  assert.equal(record.assists, 6);
  assert.equal(record.medals.assist, undefined);
});

test("kills on bots are their own number, in reports new and old", async () => {
  const h = hub();
  const host = await h.account("hunter");
  const at = { cause_pos: [1, 2, 3], effect_pos: [4, 5, 6] };
  const report = {
    host_match_id: "0123456789abcdef",
    lobby_id: "lobby-bots",
    map_code: "BGL",
    game_type: "slayer",
    started_at: Math.floor(Date.now() / 1000) - 180,
    duration_ms: 150000,
    end_reason: "game_over",
    host_index: 0,
    players: [
      { index: 0, name: "Hunter", score: 7, kills: 7, deaths: 1 },
      { index: 1, name: "Rival", score: 3, kills: 1, deaths: 2 }, // Ahead, but for the bots.
    ],
    events: [
      { t_ms: 1000, type: "kill", cause: 0, effect: 1, weapon: "SniperRifle", ...at },
      { t_ms: 1000, type: "sniper_kill", cause: 0, effect: 1, weapon: "SniperRifle", ...at }, // The same kill again.
      { t_ms: 1500, type: "kill", cause: 0, effect: 0 }, // A suicide.
      { t_ms: 2000, type: "kill", cause: 0, effect: 1, weapon: "SniperRifle", ...at },
      { t_ms: 3000, type: "kill", cause: 1, effect: 0, weapon: "Shotgun", ...at },
      ...[4000, 5000, 6000, 7000, 8000].map((t_ms) => ({
        t_ms, type: "kill", cause: 0, effect: -1, weapon: "AssaultRifle", modifier: 1, ...at,
      })),
      { t_ms: 5000, type: "multikill_x2", cause: 0, effect: -1 }, // A medal earned on bots.
      { t_ms: 9000, type: "kill", cause: -1, effect: -1 }, // One bot on another.
    ],
  };
  const sent = await h.call("POST", "/matches", host, report);
  assert.equal(sent.status, 201);

  const detail = (await h.call("GET", `/matches/${sent.body.id}`, null)).body as MatchDetail;
  assert.deepEqual(detail.players.map((p) => [p.name, p.score, p.kills, p.bot_kills]), [["Hunter", 7, 2, 5], ["Rival", 3, 1, 0]]);
  assert.equal(detail.winner, "0"); // Who won stays as the game had it.
  const [game] = (await h.call("GET", "/matches?user=hunter", null)).body.matches as MatchSummary[];
  assert.deepEqual([game.player?.kills, game.player?.bot_kills], [2, 5]);
  assert.deepEqual(game.podium.map((p) => [p.kills, p.bot_kills]), [[2, 5], [1, 0]]);
  for (const path of ["/players/Hunter/stats", "/users/hunter/match-stats"]) {
    const totals = (await h.call("GET", path, null)).body;
    assert.deepEqual([totals.kills, totals.bot_kills, totals.deaths, totals.wins], [2, 5, 1, 1]);
    assert.deepEqual(totals.weapons, [{ weapon: "SniperRifle", kills: 2 }]);
  }
  const hdb = h.env.DB as never;
  const record = await playerRecord(hdb, { user: "hunter" });
  assert.deepEqual(record.matches.map((m) => [m.kills, m.deaths]), [[2, 1]]);
  assert.deepEqual(record.weapons, [{ weapon: "SniperRifle", kills: 2, headshots: 0 }]);
  assert.deepEqual(record.maps.map((m) => [m.kills, m.wins]), [[2, 1]]);
  assert.equal(record.medals.multikill_x2, 1);
  const marks = await playerMapMarks(hdb, { user: "hunter" }, "BGL");
  assert.equal(marks.filter((m) => m.kind === "kill").length, 2);

  // Pelican Warfare's AI are in the log but were never on the scoreboard.
  const warfare = {
    ...report,
    host_match_id: "0123456789abcdea",
    players: [{ index: 0, name: "Hunter", kills: 2 }, { index: 1, name: "Rival", kills: 1 }],
  };
  assert.equal((await h.call("POST", "/matches", host, warfare)).status, 201);
  assert.equal((await h.call("GET", "/players/Hunter/stats", null)).body.bot_kills, 5);

  // Hunter took over a seat mid-match: the log has two kills on players, his scoreboard one.
  const tookOver = { ...warfare, host_match_id: "0123456789abcdeb", players: [{ index: 0, name: "Hunter", kills: 1 }, { index: 1, name: "Rival", kills: 1 }] };
  assert.equal((await h.call("POST", "/matches", host, tookOver)).status, 201);
  const totals = (await h.call("GET", "/players/Hunter/stats", null)).body;
  assert.deepEqual([totals.kills, totals.bot_kills], [5, 5]);

  // A win over nothing but bots, without dying, is a match on the record and in
  // the run of wins, with no kill in it and no mark on its map.
  const onlyBots = { ...report, host_match_id: "0123456789abcdec", map_code: "PRS", players: [{ index: 0, name: "Hunter", score: 2, kills: 2 }], events: [] };
  assert.equal((await h.call("POST", "/matches", host, onlyBots)).status, 201);
  const manyBots = { ...onlyBots, host_match_id: "0123456789abcded", map_code: "COA", players: [{ index: 0, name: "Hunter", kills: 30, deaths: 1 }] };
  assert.equal((await h.call("POST", "/matches", host, manyBots)).status, 201);
  const career = await playerRecord(hdb, { user: "hunter" });
  assert.deepEqual(career.matches.filter((m) => m.map_code === "PRS").map((m) => [m.kills, m.deaths, m.outcome]), [[0, 0, "win"]]);
  assert.equal(career.fought, career.matches.length);
  assert.deepEqual(career.maps.map((m) => m.code), ["BGL", "COA"]); // The busiest first, bots aside.

  // Migration 0037 fills in the matches stored before it the same way, however
  // many times it runs.
  const stored = () => h.sqlite.prepare("SELECT * FROM match_players ORDER BY match_id, player_index").all();
  const reported = stored();
  assert.deepEqual(reported.map((p) => p.kills as number).sort((a, b) => a - b), [1, 1, 1, 1, 2, 2, 7, 30]); // The column keeps the scoreboard's count.
  const fill = readFileSync(new URL("../migrations/0037_bot_kills.sql", import.meta.url), "utf8").replace(/^ALTER TABLE.*$/m, "");
  h.sqlite.exec("UPDATE match_players SET bot_kills = 0");
  for (let run = 0; run < 2; run++) {
    h.sqlite.exec(fill);
    assert.deepEqual(stored(), reported);
  }
});

test("weapons count kills, not siblings or suicides", async () => {
  const r = await playerRecord(db, { name: "Chief" });
  assert.deepEqual(r.weapons, [
    { weapon: "SniperRifle", kills: 2, headshots: 1 },
    { weapon: "Shotgun", kills: 1, headshots: 0 },
  ]);
});

test("a rival is one row however many names they used", async () => {
  const r = await playerRecord(db, { name: "Chief" });
  assert.equal(r.rivals.length, 1);
  assert.equal(r.rivals[0].user?.id, "rival");
  assert.equal(r.rivals[0].kills, 3);
  assert.equal(r.rivals[0].deaths, 1);
});

test("a record reads the same by account", async () => {
  const r = await playerRecord(db, { user: "rival" });
  assert.deepEqual(r.matches.map((m) => m.id), ["m1", "m2"]);
  assert.equal(r.rivals[0].name, "Chief");
  assert.equal(r.rivals[0].user, null);
  assert.equal(r.rivals[0].kills, 1);
  assert.equal(r.rivals[0].deaths, 3);
});

test("maps come busiest first", async () => {
  const r = await playerRecord(db, { name: "Chief" });
  assert.deepEqual(
    r.maps.map((m) => [m.code, m.matches, m.kills, m.deaths, m.wins]),
    [
      ["BGL", 1, 2, 1, 1],
      ["PRS", 1, 1, 0, 0],
    ],
  );
});

test("a kill marks where the player stood, a death where they fell, on that map only", async () => {
  const marks = await playerMapMarks(db, { name: "Chief" }, "BGL");
  const at = (kind: string) => marks.filter((m) => m.kind === kind).map((m) => [m.x, m.y, m.z]);
  assert.deepEqual(at("kill").sort(), [[1, 2, 3], [7, 8, 9]]);
  assert.deepEqual(at("death"), [[3, 3, 3]]);
  const shot = marks.find((m) => m.weapon === "SniperRifle");
  assert.equal(shot?.other, "RivalOne");
  assert.equal(shot?.headshot, true);
  assert.equal(marks.find((m) => m.kind === "death")?.other, "RivalOne");
});

test("a name names an account only when one account uses it", async () => {
  assert.equal((await nameAccount(db, "rivalone"))?.id, "rival");
  assert.equal(await nameAccount(db, "Chief"), null);
  match("m4", "2026-10-04 10:00:00");
  seat("m4", 0, "RivalOne", { user: "twin" });
  assert.equal(await nameAccount(db, "RivalOne"), null);
});

const played = (kills: number, deaths: number, outcome: RecordMatch["outcome"]): RecordMatch => ({
  id: `${kills}-${deaths}`,
  map_code: "BGL",
  map_title: null,
  game_type: "slayer",
  ended_at: "2026-10-01 10:00:00",
  kills,
  deaths,
  place: 1,
  outcome,
});

test("an abandoned match neither extends a win streak nor ends it", () => {
  const b = personalBests([played(1, 1, "win"), played(1, 1, null), played(1, 1, "win"), played(1, 1, "loss"), played(1, 1, "win")]);
  assert.equal(b.winStreak, 2);
});

test("a best ratio needs enough kills to mean anything", () => {
  const b = personalBests([played(4, 0, "win"), played(10, 5, "win")]);
  assert.equal(b.bestRatio?.kills, 10);
  assert.equal(b.mostKills?.kills, 10);
});

test("the form line is the career to date", () => {
  assert.deepEqual(runningRatio([played(2, 0, null), played(0, 2, null), played(4, 2, null)]), [2, 1, 1.5]);
});

test("win rate is of finished matches", () => {
  assert.equal(winRate(1, 3, 0), "25%");
  assert.equal(winRate(0, 0, 0), "–");
});

test("a style needs enough kills, and a clear lead", () => {
  const w = (weapon: string, kills: number) => ({ weapon, kills, headshots: 0 });
  assert.equal(styleTitle(styleShares([w("SniperRifle", 10)])), null);
  assert.equal(styleTitle(styleShares([w("SniperRifle", 12), w("Shotgun", 6)])), "Marksman");
  assert.equal(
    styleTitle(styleShares([w("SniperRifle", 5), w("Shotgun", 5), w("AssaultRifle", 5), w("Ghost", 5)])),
    "All-rounder",
  );
});
