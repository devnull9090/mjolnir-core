/** Voice preferences on the real Hub routes and all D1 migrations, in memory. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { hub } from "./hub-harness.mjs";

const path = "/players/voice-blocks";
const stats = "/moderation/voice-blocks";
const one = crypto.randomUUID(), two = crypto.randomUUID(), player = crypto.randomUUID();

async function setup() {
  const ctx = hub();
  const a = await ctx.account(one);
  const b = await ctx.account(two);
  const target = await ctx.account(player);
  const mod = await ctx.account("moderator", "moderator");
  const choice = (blocked: boolean, listener_id = one, subject_id = player) => ({ listener_id, subject_id, blocked });
  return { ...ctx, a, b, target, mod, choice };
}

test("only the signed-in listener owns the preference", async () => {
  const { call, a, b, choice } = await setup();
  assert.equal((await call("GET", path, null)).status, 401);
  assert.equal((await call("POST", path, null, choice(true))).status, 401);
  assert.equal((await call("POST", path, b, choice(true))).status, 403);
  assert.equal((await call("POST", path, a, choice(true, one, one))).status, 400);
  assert.deepEqual(await call("POST", path, a, choice(true, one, crypto.randomUUID())), {
    status: 404, body: { error: "subject_not_found" },
  });
  assert.equal((await call("POST", path, a, choice(true, one, "display name"))).status, 400);
  assert.equal((await call("GET", stats, null)).status, 401);
  assert.equal((await call("GET", stats, a)).status, 403);
  assert.deepEqual((await call("GET", path, a)).body, { listener_id: one, subjects: [] });
});

test("distinct current blocks, private lists, idempotent changes and no automatic reports", async () => {
  const { call, raw, a, b, target, mod, choice, sqlite } = await setup();
  for (const key of [a, a, b]) {
    assert.deepEqual(await call("POST", path, key, choice(true, key === a ? one : two)),
      { status: 200, body: { blocked: true } });
  }
  assert.deepEqual((await call("GET", path, target)).body, { listener_id: player, subjects: [] });
  assert.deepEqual((await call("GET", path, a)).body, { listener_id: one, subjects: [player] });
  const profiles = path + "?profiles=1";
  assert.equal((await call("GET", profiles, null)).status, 401);
  assert.deepEqual((await call("GET", profiles, target)).body.players, []);
  const mine = (await call("GET", profiles, a)).body;
  assert.equal(mine.listener_id, one);
  assert.ok(Array.isArray(mine.players));
  assert.deepEqual(mine.players.map((p: { id: string }) => p.id), [player]);
  assert.equal(typeof mine.players[0].name, "string");
  assert.equal(mine.players[0].voice_blocks, undefined);
  assert.match((await raw("GET", profiles, a)).headers.get("Cache-Control") ?? "", /no-store/);
  for (const [url, key] of [[stats, mod], [path, a], ["/moderation/player-reports", mod]]) {
    assert.match((await raw("GET", url, key)).headers.get("Cache-Control") ?? "", /no-store/);
  }
  const counts = async () => {
    const r = await call("GET", stats, mod);
    assert.equal(r.status, 200);
    const json = JSON.stringify(r.body);
    assert.ok(!json.includes(one) && !json.includes(two));
    return (r.body.players as { player: { id: string }, voice_blocks: number }[]).map(p => [p.player.id, p.voice_blocks]);
  };
  assert.deepEqual(await counts(), [[player, 2]]);
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM player_reports").all()[0].n, 0);
  assert.equal(sqlite.prepare("SELECT COUNT(*) AS n FROM matchmaking_bans").all()[0].n, 0);
  assert.equal((await call("POST", "/players/reports", a, { subject_id: player, reason: "harassment" })).status, 201);
  const reports = await call("GET", "/moderation/player-reports", mod);
  assert.equal(reports.status, 200);
  const byPlayer = reports.body.players as { counted_reports: number, voice_blocks: number }[];
  assert.equal(byPlayer[0].voice_blocks, 2);
  assert.equal(byPlayer[0].counted_reports, 1);
  for (let i = 0; i < 2; i++) assert.equal((await call("POST", path, a, choice(false))).status, 200);
  assert.deepEqual(await counts(), [[player, 1]]);
  assert.deepEqual((await call("GET", path, a)).body.subjects, []);
  await call("POST", path, b, choice(false, two));
  assert.deepEqual(await counts(), []);
});

test("deleting an account clears its blocks in both directions", async () => {
  const { call, a, b, mod, choice, sqlite } = await setup();
  await call("POST", path, a, choice(true));
  await call("POST", path, b, choice(true, two, one));
  sqlite.prepare("DELETE FROM users WHERE id = ?1").run(one);
  assert.deepEqual((await call("GET", stats, mod)).body.players, []);
});
