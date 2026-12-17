import assert from "node:assert/strict";
import { test } from "node:test";
import { hub } from "./hub-harness.mjs";

const { sqlite, account, call, raw } = hub();
const owner = await account("owner");
const other = await account("other");
const players = await Promise.all(Array.from({ length: 16 }, (_, i) => account(`guest${i}`)));
const digest = "A".repeat(64);
const build = "B".repeat(64);
const key = { digest, build };
const tickets = Array.from({ length: 15 }, (_, i) => String.fromCharCode(65 + i).repeat(256));
const request = { ...key, tickets };
const post = (path: string, who: string | null, data: unknown = key) =>
  call("POST", "/private-rooms/" + path, who, data);

test("only explicit, authenticated launcher requests, one build and fifteen distinct tickets", async () => {
  assert.equal((await post("create", null, request)).status, 401);
  assert.equal((await post("claim", null)).status, 401);
  assert.equal((await post("create", owner, { ...key, tickets: tickets.slice(1) })).status, 400);
  assert.equal((await post("create", owner, { ...key, tickets: Array(15).fill(tickets[0]) })).status, 400);
  assert.equal((await post("create", owner, { ...request, connection_string: "unused" })).status, 400);
  const huge = await raw("POST", "/private-rooms/create", owner, new Uint8Array(34000), "application/json");
  assert.equal(huge.status, 413);
  sqlite.exec("UPDATE api_keys SET scopes = 'mods:read' WHERE user_id='other'");
  assert.equal((await post("create", other, request)).status, 403);
  assert.equal((await post("claim", other)).status, 403);
  sqlite.exec("UPDATE api_keys SET scopes = 'lobbies:write' WHERE user_id='other'");
});

test("a private room never appears in PlayFab listings or exposes a second ticket", async () => {
  const created = await post("create", owner, request);
  assert.equal(created.status, 201);
  assert.deepEqual(created.body, { seconds: 900 });
  assert.equal((await post("create", other, request)).status, 409);
  assert.equal((await post("claim", owner)).status, 404);
  assert.equal((await post("claim", players[0], { digest, build: "D".repeat(64) })).status, 404);
  const listed = await call("GET", "/lobbies", null);
  assert.deepEqual(listed.body.lobbies, []);
  const first = await raw("POST", "/private-rooms/claim", players[0],
    new TextEncoder().encode(JSON.stringify(key)), "application/json");
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("cache-control"), "no-store");
  assert.deepEqual(await first.json(), { seat: 1, ticket: tickets[0] });
  assert.equal((await post("create", owner, request)).status, 409);
});

test("each account gets one stable seat even on concurrent retries and a race for the last seat", async () => {
  const repeat = await Promise.all(Array.from({ length: 8 }, () => post("claim", players[0])));
  for (const reply of repeat) assert.deepEqual(reply.body, { seat: 1, ticket: tickets[0] });
  const claims = await Promise.all(players.slice(1, 14).map((who) => post("claim", who)));
  assert.equal(new Set(claims.map((r) => r.body.ticket)).size, 13);
  const final = await Promise.all(players.slice(14).map((who) => post("claim", who)));
  assert.deepEqual(final.map((r) => r.status).sort(), [200, 404]);
  assert.deepEqual(final.find((r) => r.status === 200)?.body, { seat: 15, ticket: tickets[14] });
  assert.deepEqual((await post("claim", players[0])).body, { seat: 1, ticket: tickets[0] });
});

test("guest and owner bans, close authority, replacement and expiry", async () => {
  sqlite.exec("INSERT INTO matchmaking_bans(id,user_id,reason) VALUES ('1','guest0','test')");
  assert.equal((await post("claim", players[0])).status, 403);
  assert.equal((await post("create", players[0], request)).status, 403);
  sqlite.exec("INSERT INTO matchmaking_bans(id,user_id,reason) VALUES ('2','owner','test')");
  assert.equal((await post("claim", players[1])).status, 404);
  assert.equal((await post("close", other, { digest })).status, 404);
  assert.equal((await post("close", owner, { digest })).status, 200);
  sqlite.exec("DELETE FROM matchmaking_bans");
  assert.equal((await post("claim", players[1])).status, 404);
  assert.equal((await post("create", owner, request)).status, 201);
  const next = { digest: "E".repeat(64), build };
  assert.equal((await post("create", owner, { ...next, tickets })).status, 201);
  assert.equal((await post("claim", players[3])).status, 404);
  assert.equal((await post("claim", players[3], next)).status, 200);
  sqlite.exec("UPDATE private_rooms SET expires = unixepoch() - 1");
  assert.equal((await post("claim", players[3], next)).status, 404);
});
