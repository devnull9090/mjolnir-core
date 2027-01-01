// Exercise the CLI against an isolated loopback agent. No game or remote config required.
import assert from "node:assert/strict";
import { test } from "node:test";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { createServer } from "node:http";
import { once } from "node:events";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

test("remote commands use only game routes, even when an agent is too old", async (t) => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-remote-"));
  const requests = [];
  const server = createServer(async (req, res) => {
    let body = "";
    req.setEncoding("utf8");
    for await (const chunk of req) body += chunk;
    const url = new URL(req.url, "http://localhost");
    requests.push([req.method, url.pathname, url.searchParams.get("op"), body]);
    if (url.pathname === "/bridge" && url.searchParams.get("op") === "ui") {
      res.end(JSON.stringify({ ok: true, body: "screen\tpostgame" }));
    } else if (url.pathname === "/status") {
      res.end(JSON.stringify({ pid: 120, install: "test" }));
    } else if (url.pathname === "/list") {
      res.end(JSON.stringify({ items: [] }));
    } else {
      res.writeHead(404);
      res.end("unsupported route");
    }
  });
  t.after(() => { server.close(); fs.rmSync(tmp, { recursive: true, force: true }); });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const exec = promisify(execFile);
  const script = fileURLToPath(new URL("./remote.mjs", import.meta.url));
  const remote = (...args) => exec(process.execPath, [script, ...args], {
    cwd: tmp, windowsHide: true,
    env: { ...process.env, HOME: tmp, USERPROFILE: tmp, MJOLNIR_PC: "",
      MJOLNIR_REMOTE: `http://127.0.0.1:${server.address().port}`, MJOLNIR_REMOTE_TOKEN: "test-only" },
  });
  assert.equal((await remote("ui", "postgame", "scoreboard")).stdout.trim(), "screen\tpostgame");
  await remote("ui", "menu", "press", "NOT", "NOW");
  await assert.rejects(remote("launch"), /unsupported route/);
  await assert.rejects(remote("shot"), /unsupported route/);
  await assert.rejects(remote("input", '[{"key":"W"}]'), /Install the game input worker/);
  await assert.rejects(remote("input", '[{"click":[10,10]}]'), /Coordinate clicks/);
  await assert.rejects(remote("ui", "menu", "press", "BAD\tLABEL"), /exact button label/);
  assert.deepEqual(requests, [
    ["POST", "/bridge", "ui", "postgame\tscoreboard"],
    ["POST", "/bridge", "ui", "menu\tpress\tNOT NOW"],
    ["POST", "/launch-offscreen", null, ""],
    ["GET", "/screenshot-background", null, ""],
    ["GET", "/status", null, ""],
    ["GET", "/list", null, ""],
  ]);
  assert.deepEqual(fs.readdirSync(tmp), []);
});

test("deploy updates an enabled mirror's Bridge without introducing test DLLs or enabling mods", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bridge mirror-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (file, content) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
  };
  const repo = fileURLToPath(new URL("../../", import.meta.url));
  for (const file of ["remote/instances.mjs", "remote/remote.mjs", "mcp/game/game.mjs",
    "mcp/game/game_control.mjs", "mcp/game/in_game_input.mjs", "mcp/game/sim_sync.mjs"]) {
    write(path.join(root, "tools", file), fs.readFileSync(path.join(repo, "tools", file)));
  }
  const game = path.join(root, "MJOLNIR", "instances", "1", "Halo Campaign Evolved");
  const mods = path.join(game, "Meteorite", "Binaries", "Win64", "ue4ss", "Mods");
  const manifest = path.join(mods, "mods.txt");
  const bridge = path.join(mods, "MJOLNIRBridge");
  const ui = path.join(bridge, "Scripts", "game_ui.lua");
  const worker = path.join(bridge, "native", "mjolnir_test_input.dll");
  write(path.join(root, "install", "Meteorite", "Binaries", "Win64", "HaloCampaignEvolved.exe"), "");
  for (const mod of ["MJOLNIRLobby", "MJOLNIRBridge"]) {
    const source = path.join(root, "mods", mod);
    write(path.join(source, "Scripts", "main.lua"), "new");
    write(path.join(source, "mod.json"), "{}");
    fs.mkdirSync(path.join(mods, mod, "Scripts"), { recursive: true });
    fs.mkdirSync(path.join(mods, mod, "native"), { recursive: true });
  }
  write(path.join(root, "mods", "MJOLNIRLobby", "native", "mjolnir_lobby.dll"), "lobby fixture");
  write(path.join(root, "mods", "MJOLNIRBridge", "native", "mjolnir_test_input.dll"), "new worker");
  write(path.join(root, "mods", "MJOLNIRBridge", "Scripts", "game_ui.lua"), "new ui");
  const exec = promisify(execFile);
  const deploy = () => exec(process.execPath, ["tools/remote/instances.mjs", "deploy", "1"], {
    cwd: root, windowsHide: true,
    env: { ...process.env, LOCALAPPDATA: root, MJOLNIR_GAME_DIR: path.join(root, "install") },
  });
  write(manifest, "MJOLNIRBridge : 0\r\n");
  await deploy();
  assert.equal(fs.existsSync(ui), false);
  assert.equal(fs.readFileSync(manifest, "utf8"), "MJOLNIRBridge : 0\r\n");
  write(manifest, "MJOLNIRBridge : 1\r\n");
  await deploy();
  assert.equal(fs.readFileSync(ui, "utf8"), "new ui");
  assert.equal(fs.existsSync(worker), false);
  write(worker, "old worker");
  await deploy();
  assert.equal(fs.readFileSync(worker, "utf8"), "new worker");
});
