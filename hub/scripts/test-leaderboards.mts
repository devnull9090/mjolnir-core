/**
 * The leaderboards (docs/match_stats.md): who places and in what order,
 * against every migration in an in-memory SQLite (hub-harness.mts).
 *
 * Plain script under tsx, like the other hub checks. `pnpm test` runs it.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import { MIN_KD_KILLS, MIN_LINKED_SEATS, MIN_RATE_FINISHED, leaderboard, podiumSpokes } from "../src/lib/api/leaderboards.js";
import { hub } from "./hub-harness.mjs";

const { sqlite, env, account } = hub();
const db = env.DB as never;

for (const id of ["ace", "bee", "cee", "dee", "solo", "banned"]) await account(id);
sqlite.prepare(`UPDATE users SET banned_at = datetime('now') WHERE id = 'banned'`).run();

const daysAgo = (n: number) =>
  new Date(Date.now() - n * 86_400_000).toISOString().slice(0, 19).replace("T", " ");

function match(id: string, ended = daysAgo(1), map = "BGL") {
  sqlite
    .prepare(
      `INSERT INTO matches (id, host_match_id, reporter_user_id, map_code, game_type, started_at, ended_at,
         duration_ms, end_reason, player_count)
       VALUES (?1, ?1, 'ace', ?2, 'slayer', ?3, ?3, 600000, 'game_over', 4)`,
    )
    .run(id, map, ended);
}

/** `kills` is the scoreboard's count; `bots` is how many of those were on bots. */
function seat(
  matchId: string,
  index: number,
  user: string | null,
  kills: number,
  deaths: number,
  outcome: string | null,
  bots = 0,
) {
  sqlite
    .prepare(
      `INSERT INTO match_players (match_id, player_index, name, kills, bot_kills, deaths, place, outcome, user_id)
       VALUES (?1, ?2, ?3, ?4, ?8, ?5, ?2 + 1, ?6, ?7)`,
    )
    .run(matchId, index, user ?? `guest${index}`, kills, deaths, outcome, user, bots);
}

let seq = 0;
function kill(matchId: string, cause: number, effect: number, modifier: number | null, type = "kill") {
  sqlite
    .prepare(
      `INSERT INTO match_events (match_id, seq, t_ms, type, cause, effect, modifier) VALUES (?1, ?2, 0, ?6, ?3, ?4, ?5)`,
    )
    .run(matchId, seq++, cause, effect, modifier, type);
}

// Counts: three linked seats took part. A guest's seat is in it but cannot place.
match("three-linked");
seat("three-linked", 0, "ace", 30, 10, "win");
seat("three-linked", 1, "bee", 10, 30, "loss");
seat("three-linked", 2, "cee", 0, 1, "loss");
seat("three-linked", 3, null, 99, 0, "loss");
seat("three-linked", 4, "dee", 0, 0, "win"); // On ace's side, and never moved.
kill("three-linked", 0, 1, 1);
kill("three-linked", 0, 1, 1);
kill("three-linked", 0, 1, 1, "headshot_kill"); // The medal for the same kill.
kill("three-linked", 0, 1, null); // A kill, but no headshot.
kill("three-linked", 0, 0, 1); // A suicide is no headshot.
kill("three-linked", 1, 0, 1);

// Does not count: two accounts, whoever else they bring along.
match("two-linked");
seat("two-linked", 0, "solo", 500, 0, "win");
seat("two-linked", 1, "bee", 0, 500, "loss");
seat("two-linked", 2, null, 1, 1, "loss");

// Does not count: the third account sat it out.
match("idle-third");
seat("idle-third", 0, "solo", 400, 0, "win");
seat("idle-third", 1, "bee", 0, 400, "loss");
seat("idle-third", 2, "cee", 0, 0, "loss");

// Does not count: they only died, as three friends against Pelican Warfare's AI
// do. A suicide took bee below zero, which is not somebody scoring.
match("only-died");
seat("only-died", 0, "ace", 0, 4, "win");
seat("only-died", 1, "bee", 0, 3, "win");
seat("only-died", 2, "cee", 0, 2, "win");
sqlite.exec("UPDATE match_players SET score = -1 WHERE match_id = 'only-died' AND player_index = 1");

// Counts, but a banned account never shows.
match("with-banned");
seat("with-banned", 0, "banned", 900, 0, "win");
seat("with-banned", 1, "bee", 5, 5, "loss");
seat("with-banned", 2, "cee", 5, 5, "loss");
kill("with-banned", 2, 1, 1);

// Counts all time, and not this week.
match("old", daysAgo(20), "PRS");
seat("old", 0, "cee", 40, 2, "win");
seat("old", 1, "ace", 2, 40, "loss");
seat("old", 2, "bee", 0, 1, "loss");

const ids = (board: Awaited<ReturnType<typeof leaderboard>>) => board.standings.map((s) => s.user.id);
const values = (board: Awaited<ReturnType<typeof leaderboard>>) =>
  Object.fromEntries(board.standings.map((s) => [s.user.id, s.value]));

test("a match needs three accounts that took part, and a guest never places", async () => {
  assert.equal(MIN_LINKED_SEATS, 3);
  const b = await leaderboard(db, "kills", "all");
  assert.deepEqual(ids(b), ["cee", "ace", "bee"]);
  assert.deepEqual(values(b), { cee: 45, ace: 32, bee: 15 });
  assert.equal(b.matches, 3);
});

test("an account that sat a match out gets nothing from it", async () => {
  assert.deepEqual(values(await leaderboard(db, "wins", "all")), { ace: 1, cee: 1 });
});

test("a period keeps only its matches", async () => {
  const week = await leaderboard(db, "kills", "7d");
  assert.deepEqual(ids(week), ["ace", "bee", "cee"]);
  const month = await leaderboard(db, "kills", "30d");
  assert.equal(month.standings[0].user.id, "cee");
});

test("K/D needs enough kills and matches to place", async () => {
  // ace has the kills but only two matches; bee has the matches but only 15 kills.
  assert.ok(15 < MIN_KD_KILLS);
  assert.deepEqual(ids(await leaderboard(db, "kd", "all")), ["cee"]);
  // Nor is a match of nothing but bot kills ace's third.
  match("kd-bots");
  seat("kd-bots", 0, "ace", 9, 0, null, 9);
  seat("kd-bots", 1, "bee", 1, 0, null, 1);
  seat("kd-bots", 2, "cee", 1, 0, null, 1);
  assert.deepEqual(ids(await leaderboard(db, "kd", "all")), ["cee"]);
  match("third-kd");
  seat("third-kd", 0, "ace", 0, 1, null);
  seat("third-kd", 1, "cee", 0, 1, null);
  seat("third-kd", 2, "bee", 0, 1, null);
  seat("third-kd", 3, null, 3, 0, null);
  const b = await leaderboard(db, "kd", "all");
  assert.deepEqual(ids(b), ["cee", "ace"]);
  assert.deepEqual(values(b), { cee: 45 / 9, ace: 32 / 51 });
});

test("win rate needs enough finished matches to place", async () => {
  assert.equal(MIN_RATE_FINISHED, 3);
  // ace has finished two: the third was abandoned.
  assert.deepEqual(ids(await leaderboard(db, "win_rate", "all")), ["cee", "bee"]);
  match("fourth");
  seat("fourth", 0, "ace", 1, 0, "win");
  seat("fourth", 1, "cee", 0, 1, "loss");
  seat("fourth", 2, "bee", 0, 1, "loss");
  const after = await leaderboard(db, "win_rate", "all");
  assert.deepEqual(values(after), { ace: 2 / 3, cee: 1 / 4, bee: 0 });
  assert.equal(after.standings[1].wins, 1);
  assert.equal(after.standings[1].finished, 4);
});

test("headshots are kills by modifier, not suicides, medals or body shots", async () => {
  const b = await leaderboard(db, "headshots", "all");
  assert.deepEqual(b.standings.map((s) => [s.user.id, s.value]), [["ace", 2], ["cee", 1], ["bee", 1]]);
});

test("best match names the match it was", async () => {
  const b = await leaderboard(db, "best_match", "all");
  assert.equal(b.standings[0].user.id, "cee");
  assert.equal(b.standings[0].value, 40);
  assert.equal(b.standings[0].best_match?.id, "old");
  assert.equal(b.standings[1].user.id, "ace");
  assert.equal(b.standings[1].best_match?.id, "three-linked");
});

test("a kill on a bot moves nobody up any board", async () => {
  const boards = async () => ({
    kills: await leaderboard(db, "kills", "all"),
    kd: await leaderboard(db, "kd", "all"),
    wins: await leaderboard(db, "wins", "all"),
    win_rate: await leaderboard(db, "win_rate", "all"),
    headshots: await leaderboard(db, "headshots", "all"),
    best_match: await leaderboard(db, "best_match", "all"),
  });
  const before = await boards();
  // 70 on the scoreboard for ace, 60 of them bots; cee and dee killed nothing else.
  match("bots");
  seat("bots", 0, "ace", 70, 2, "win", 60);
  seat("bots", 1, "bee", 43, 1, "loss", 40);
  seat("bots", 2, "cee", 1, 1, "loss", 1);
  seat("bots", 3, "dee", 9, 0, "loss", 9);
  kill("bots", 0, -1, 1);
  kill("bots", 0, 1, 1); // On a player, so this headshot counts.
  // One bot kill is enough, here a guest's among 19 on players. All cee did was score.
  match("guest-bots");
  seat("guest-bots", 0, "ace", 0, 1, "win");
  seat("guest-bots", 1, "bee", 0, 1, "loss");
  seat("guest-bots", 2, "cee", 0, 0, "loss");
  seat("guest-bots", 3, null, 20, 0, "loss", 1);
  sqlite.exec("UPDATE match_players SET score = 3 WHERE match_id = 'guest-bots' AND player_index = 2");
  // Only the winner's kill, on a bot: no win, and nothing for the other boards.
  match("winner-bots");
  seat("winner-bots", 0, "ace", 1, 0, "win", 1);
  seat("winner-bots", 1, "bee", 0, 7, "loss");
  seat("winner-bots", 2, "cee", 0, 7, "loss");
  const after = await boards();

  const was = values(before.kills);
  assert.deepEqual(values(after.kills), { ace: was.ace + 10, bee: was.bee + 3, cee: was.cee });
  assert.equal(values(after.kd).ace, (32 + 1 + 10) / (51 + 2 + 1));
  assert.equal(values(after.kd).bee, undefined); // 58 on the scoreboard, 18 on players.
  const shots = values(before.headshots);
  assert.deepEqual(values(after.headshots), { ...shots, ace: shots.ace + 1 });
  assert.deepEqual(ids(after.headshots), ids(before.headshots)); // Nor do they settle a tie.
  for (const b of ["kills", "kd", "headshots", "best_match"] as const) {
    assert.equal(after[b].matches, before[b].matches + 2);
    // The kills beside a row's headline leave them out as well.
    assert.equal(after[b].standings.find((s) => s.user.id === "ace")?.kills, was.ace + 10);
  }
  // The kills left in it make no best match, so ace's stays the one it was.
  assert.deepEqual(values(after.best_match), values(before.best_match));
  // The bots may have decided who won, so it is nobody's win or loss.
  assert.deepEqual(after.wins, before.wins);
  assert.deepEqual(after.win_rate, before.win_rate);
  assert.equal(after.wins.matches, 5); // Nor is an abandoned one with bots, kd-bots, among them.
});

test("a tie shares its place", async () => {
  const wins = async () => (await leaderboard(db, "wins", "all")).standings.map((s) => [s.user.id, s.value, s.rank]);
  const won = (id: string, user: string) =>
    sqlite.prepare(`UPDATE match_players SET outcome = 'win' WHERE match_id = ?1 AND user_id = ?2`).run(id, user);
  won("with-banned", "bee");
  assert.deepEqual(await wins(), [["ace", 2, 1], ["cee", 1, 2], ["bee", 1, 2]]);
  won("fourth", "bee");
  // Two share first, so whoever comes next is third.
  assert.deepEqual(await wins(), [["ace", 2, 1], ["bee", 2, 1], ["cee", 1, 3]]);
});

test("a hill held without a kill is a win, and nothing on the boards about kills", async () => {
  const before = await leaderboard(db, "kills", "all");
  match("hill");
  seat("hill", 0, "dee", 0, 0, "win");
  seat("hill", 1, "bee", 0, 1, "loss");
  seat("hill", 2, "cee", 0, 1, "loss");
  sqlite.exec("UPDATE match_players SET score = 60 WHERE match_id = 'hill' AND player_index = 0");
  assert.equal(values(await leaderboard(db, "wins", "all")).dee, 1);
  assert.deepEqual(await leaderboard(db, "kills", "all"), before);
});

test("podium rings run oldest first, and only matches fought in with players", async () => {
  match("idle");
  seat("idle", 0, "cee", 0, 0, "loss");
  match("only-bots");
  seat("only-bots", 0, "cee", 25, 0, "win", 25);
  const rings = await podiumSpokes(db, ["ace", "cee"]);
  const seen = rings.cee.map((m) => m.id);
  assert.equal(seen[0], "old");
  assert.ok(!seen.includes("idle"));
  assert.ok(!seen.includes("only-bots"));
  assert.equal(rings.ace.find((m) => m.id === "bots")?.kills, 10);
  assert.deepEqual(await podiumSpokes(db, []), {});
});
