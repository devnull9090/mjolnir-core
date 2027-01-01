// node --test tools/mcp/game/test_game_control.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { checkBridgeTarget, launchMode, uiRequest, uiScreens, uiActions } from "./game_control.mjs";
import { TOOLS, callTool, sendInputScript } from "./game.mjs";
import { toScript } from "./in_game_input.mjs";

test("launch renders offscreen without window placement or display edits by default", () => {
  const plan = launchMode({});
  assert.deepEqual(plan, {
    offscreen: true, via: "exe", screen: "none", windowed: false,
    flags: ["-RenderOffScreen", "-unattended", "-nosplash", "-nosound"],
  });
  plan.flags.push("-saveddirsuffix=test");
  assert.equal(launchMode({ via: "exe" }).flags.length, 4);
  assert.equal(launchMode({ offscreen: false }).offscreen, false);
  for (const options of [{ via: "steam" }, { screen: "primary" }, { slot: "left" }, { windowed: true }]) {
    assert.equal(launchMode(options).offscreen, false);
    assert.throws(() => launchMode({ offscreen: true, ...options }), /Offscreen/);
  }
  assert.throws(() => launchMode({ offscreen: "false" }), /boolean/);
});

test("a stale heartbeat never routes a call to a different instance", () => {
  const pipe = String.raw`\\.\pipe\mjolnir-bridge-142`;
  checkBridgeTarget(pipe, 142);
  checkBridgeTarget("none", 142);
  checkBridgeTarget(undefined, 142);
  assert.throws(() => checkBridgeTarget(pipe, 42), /another process/);
  assert.throws(() => checkBridgeTarget(pipe, undefined), /not running/);
  assert.throws(() => checkBridgeTarget("none", 0), /not running/);
});

test("every exposed UI operation has an unambiguous wire form", () => {
  const schema = TOOLS.find((t) => t.name === "game_ui").inputSchema;
  assert.deepEqual(schema.properties.screen.enum, uiScreens);
  assert.deepEqual(schema.properties.action.enum, uiActions);
  for (const screen of uiScreens) assert.equal(uiRequest({ screen }), screen + "\tread");
  for (const action of ["overview", "scoreboard", "timeline", "start", "vote1", "vote2", "vote3", "vote4", "lobby"]) {
    assert.equal(uiRequest({ screen: "postgame", action }), "postgame\t" + action);
  }
  assert.equal(uiRequest({ screen: "menu", action: "press", label: "AHORA NO" }), "menu\tpress\tAHORA NO");
  assert.equal(uiRequest({ screen: "dialog", action: "press", label: "Atrás" }), "dialog\tpress\tAtrás");
  assert.equal(uiRequest({ screen: "chat", action: "decline" }), "chat\tdecline");
  assert.equal(uiRequest({ screen: "lobby", action: "back" }), "lobby\tback");
  assert.equal(uiRequest({ screen: "title", action: "start" }), "title\tstart");
  assert.equal(uiRequest({ screen: "menu", action: "back" }), "menu\tback");
  for (const action of ["show", "hide"]) assert.equal(uiRequest({ screen: "scoreboard", action }), "scoreboard\t" + action);
  for (const bad of [ {}, { screen: "lua" }, { screen: "constructor" }, { screen: "lobby", action: "vote1" },
    { screen: "scoreboard", action: "press", label: "QUIT" }, { screen: "postgame", action: "vote5" },
    { screen: "chat", action: "accept" }, { screen: "menu", label: "extra" } ]) {
    assert.throws(() => uiRequest(bad));
  }
  for (const label of [undefined, "", " ", "yes\nno", "a\tb", "\0"]) {
    assert.throws(() => uiRequest({ screen: "dialog", action: "press", label }));
  }
});

test("unknown input methods cannot take the desktop, even through the untyped CLI", async () => {
  assert.deepEqual(TOOLS.find((t) => t.name === "game_input").inputSchema.properties.method.enum, ["game"]);
  for (const method of ["sendinput", "desktop", "gmae", "", null]) {
    const result = await callTool("game_input", { method, steps: [{ key: "W" }] });
    assert.equal(result.isError, true);
    assert.match(result.content[0].text, /Desktop input is disabled/);
  }
});

test("an invalid explicit folder cannot fall back to the Steam install", () => {
  const cwd = fileURLToPath(new URL(".", import.meta.url));
  const output = execFileSync(process.execPath, ["--input-type=module", "-e",
    'import { INSTALL } from "./game.mjs"; console.log(Boolean(INSTALL))'],
  { cwd, windowsHide: true, env: { ...process.env, MJOLNIR_GAME_DIR: path.join(cwd, "missing-install") } });
  assert.equal(output.toString().trim(), "false");
});

test("a worker receives just the in-game script and must acknowledge its own id", async (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "test-input-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const cmd = path.join(dir, "input_cmd.txt");
  const ack = path.join(dir, "input_ack.txt");
  const pending = sendInputScript(dir, toScript([{ key: "W", hold: 25 }, { release: true }], 0));
  for (let i = 0; i < 200 && !fs.existsSync(cmd); i++) await new Promise((r) => setTimeout(r, 5));
  const [id, ...steps] = fs.readFileSync(cmd, "utf8").split("\n");
  assert.match(id, /^id \d+$/);
  assert.deepEqual(steps, ["key 87 1", "wait 25", "key 87 0", "wait 0", "release", "wait 0", ""]);
  fs.writeFileSync(ack, "id -1 ok reads 99 delivered 45");
  await new Promise((r) => setTimeout(r, 50));
  fs.writeFileSync(ack, id + " ok reads 4 delivered 1");
  assert.deepEqual(await pending, { ok: true, reads: 4, delivered: 1 });
});
