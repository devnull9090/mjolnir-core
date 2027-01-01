#!/usr/bin/env node
//
// Drive a second PC's game through tools/remote/mjolnir-agent.ps1.
//
//   node tools/remote/remote.mjs status
//   node tools/remote/remote.mjs memory                    free memory, biggest processes, exhaustion events (agent 9)
//   node tools/remote/remote.mjs lua 'print(1 + 1)'        (or lua @file.lua)
//   node tools/remote/remote.mjs console 'stat fps'
//   node tools/remote/remote.mjs launch [--visible] | quit [--force]
//   node tools/remote/remote.mjs get <root> <path> [local file]
//   node tools/remote/remote.mjs put <local file> <root> <path>
//   node tools/remote/remote.mjs ls <root> [path]
//        roots: ue4ss, saved, agent, paks (game closed to replace a container),
//        launcher (its config folder; agent 5)
//   node tools/remote/remote.mjs move <plan.json>          move files into a backup beside Meteorite (agent 10;
//                                                          game closed; plan: { backup, files: [{root, path}], restore })
//   node tools/remote/remote.mjs shader-caches             move the shader caches aside, for a first-run test (agent 10)
//   node tools/remote/remote.mjs window minimize|restore   minimize the game's window or bring it back (agent 10)
//   node tools/remote/remote.mjs install-bridge
//   node tools/remote/remote.mjs deploy-lobby              the lobby's DLL and games.lua
//   node tools/remote/remote.mjs log [lines]               the tail of MJOLNIRLobby's fireteam.log
//   node tools/remote/remote.mjs crash                     the newest crash report's message and stack
//   node tools/remote/remote.mjs ui postgame scoreboard    use a named in-game control
//   node tools/remote/remote.mjs input '[{"key":"W"}]'      in-game worker, no desktop fallback
//   node tools/remote/remote.mjs game-input '[{"key":"W","hold":800}]'
//                                                          the player's keys from inside the game, no focus
//                                                          (native/test_input's DLL, which this puts on PC 2)
//   node tools/remote/remote.mjs objects [group] [file]    `mjolnir live objects` on PC 2 (agent 11)
//   node tools/remote/remote.mjs teleport <player> x y z   move that player's biped in PC 2's game (agent 11).
//                                                          A host can't: each PC owns its own player's position
//   node tools/remote/remote.mjs signin                    wait for the main menu (MJOLNIRLobby presses start
//                                                          itself; this presses it, with no input, only if not)
//   node tools/remote/remote.mjs auto state|host CODE mode|join [host]|public on|off
//                                                          MJOLNIRLobby's mjolnir_auto, and its answer
//   node tools/remote/remote.mjs probe load|start|snap|mark|stop|dump|clear
//                                                          the audio-role probe (tools/remote/audio-probe.lua)
//   node tools/remote/remote.mjs stage-agent               copy agent 2 into ue4ss/mjolnir-agent (once,
//                                                          through an agent 1; then run it from there)
//   node tools/remote/remote.mjs deploy-agent              replace this agent's files and restart it
//   node tools/remote/remote.mjs launcher [status]         the MJOLNIR launcher's version and last update run (agent 8)
//   node tools/remote/remote.mjs launcher check            what it says is out of date
//   node tools/remote/remote.mjs launcher update           update everything through its Updates screen
//                                                          (itself first), and wait for the end
//   node tools/remote/remote.mjs launcher uninstall <slug> take a hub mod off through the launcher (agent 10), to test
//                                                          an install from the game's map menu
//   node tools/remote/remote.mjs launcher install <slug>   install a hub mod through the launcher, as its Install
//                                                          button does (a map the game cannot take while it runs)
//   node tools/remote/remote.mjs launcher quit             close it
//
//   node tools/remote/remote.mjs desktop [file] [max]      every monitor as a PNG, game or not (agent 13)
//   node tools/remote/remote.mjs run '<powershell>' [waitMs]
//                                                          a PowerShell command in the signed-in desktop session
//                                                          (Steam, launcher windows); waitMs 0 = detached (agent 13)
//
// Several PCs: `--pc <name>` (anywhere on the line) or MJOLNIR_PC picks a
// named target. Without one, the default (PC 2, as before).
//
// The agent's address and token come from MJOLNIR_REMOTE / MJOLNIR_REMOTE_TOKEN,
// or from %USERPROFILE%\.mjolnir-remote.json:
//   {"url": "http://host:47820", "token": "...",               <- the default target
//    "targets": {"pc3": {"url": "http://host:47820", "token": "..."}}}
// Kept out of the repository: the token lets its holder run Lua in that game.
// Setting up a new PC: tools/remote/README.md.

import fs from "node:fs";
import { uiRequest } from "../mcp/game/game_control.mjs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import process from "node:process";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

let target = process.env.MJOLNIR_PC || null;
/** Point this module's commands at a named PC from .mjolnir-remote.json's targets. */
export function useTarget(name) {
  target = name || null;
}

function config() {
  const file = path.join(os.homedir(), ".mjolnir-remote.json");
  const saved = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, "utf8")) : {};
  if (target) {
    const named = saved.targets?.[target] ?? (target === "pc2" && saved.url ? saved : null);
    if (!named?.url || !named?.token) throw new Error(`no target '${target}' in ${file} (targets: ${Object.keys(saved.targets ?? {}).join(", ") || "none"})`);
    return { url: named.url.replace(/\/$/, ""), token: named.token };
  }
  const url = process.env.MJOLNIR_REMOTE ?? saved.url;
  const token = process.env.MJOLNIR_REMOTE_TOKEN ?? saved.token;
  if (!url || !token) throw new Error(`no agent configured: set MJOLNIR_REMOTE and MJOLNIR_REMOTE_TOKEN, or write ${file}`);
  return { url: url.replace(/\/$/, ""), token };
}

async function call(method, endpoint, query = {}, body) {
  const { url, token } = config();
  const search = new URLSearchParams(query).toString();
  const response = await fetch(`${url}${endpoint}${search ? "?" + search : ""}`, {
    method,
    headers: { "X-Mjolnir-Token": token },
    body,
  });
  const bytes = Buffer.from(await response.arrayBuffer());
  if (!response.ok) throw new Error(`${response.status}: ${bytes.toString("utf8")}`);
  return bytes;
}

const json = async (...args) => JSON.parse((await call(...args)).toString("utf8"));

async function bridge(op, body, timeout) {
  const result = await json("POST", "/bridge", { op, timeout: timeout ?? 15000 }, body);
  if (!result.ok) throw new Error(result.body);
  return result.body;
}

async function put(local, root, remote) {
  const result = await json("PUT", "/file", { root, path: remote }, fs.readFileSync(local));
  return `${remote}: ${result.note} (${result.bytes} bytes)`;
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const AGENT_FILES = [
  [path.join(REPO, "tools", "remote", "mjolnir-agent.ps1"), "mjolnir-agent.ps1"],
  [path.join(REPO, "tools", "mcp", "game", "capture.ps1"), "capture.ps1"],
  [path.join(REPO, "tools", "remote", "launcher.ps1"), "launcher.ps1"],
  // A start-up stall's dump (hangwatch.ps1, started by POST /launch): hangs\ beside the agent.
  [path.join(REPO, "tools", "remote", "hangwatch.ps1"), "hangwatch.ps1"],
  [path.join(REPO, "tools", "remote", "hangdump.ps1"), "hangdump.ps1"],
  [path.join(REPO, "tools", "remote", "register-agent-task.ps1"), "register-agent-task.ps1"],
  // The bridge mod beside the agent, so `install-bridge` has something to install.
  [path.join(REPO, "mods", "MJOLNIRBridge", "Scripts", "main.lua"), "MJOLNIRBridge/Scripts/main.lua"],
  [path.join(REPO, "mods", "MJOLNIRBridge", "Scripts", "game_ui.lua"), "MJOLNIRBridge/Scripts/game_ui.lua"],
  [path.join(REPO, "mods", "MJOLNIRBridge", "mod.json"), "MJOLNIRBridge/mod.json"],
  // Its named pipe (native/bridge/build.ps1), when built: without it the
  // bridge answers through files.
  ...[path.join(REPO, "mods", "MJOLNIRBridge", "native", "mjolnir_bridge.dll")]
    .filter((dll) => fs.existsSync(dll))
    .map((dll) => [dll, "MJOLNIRBridge/native/mjolnir_bridge.dll"]),
];
// The MJOLNIR CLI beside the agent, for `objects` and `teleport` (agent 11).
// Big, so deploy-agent sends it only when PC 2's copy differs in size.
const AGENT_CLI = path.join(REPO, "target", "release", "mjolnir.exe");
// Only the explicit game-input command can stage this developer DLL when
// missing. Neither deploy-agent nor regular input installs a test worker.
const TEST_INPUT_DLL = "Mods/MJOLNIRBridge/native/mjolnir_test_input.dll";
const PROBE_LUA = path.join(REPO, "tools", "remote", "audio-probe.lua");
/**
 * The title screen's start, pressed by its own click event (no keys). Only a
 * fallback now: MJOLNIRLobby presses start itself (Scripts/title.lua), so this
 * clicks only while the title takes input and no sign-in runs, never on top
 * of the mod's.
 */
export const SIGN_IN_LUA =
  'local t = FindFirstOf("WBP_TitleMenu_C") if not (t and t:IsValid()) then print("no title menu") ' +
  'elseif not (t:IsActivated() and t.IsInteractive and not t.IsLoginInProgress) then print("title not taking input") else ' +
  "t:BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature(nil) " +
  'print("clicked") end';
/** How long the tools wait for MJOLNIRLobby's own press before pressing start themselves. */
export const SIGN_IN_FALLBACK_MS = 45_000;
/** What MJOLNIRLobby logs when it presses start for the player. */
export const MOD_PRESSED = "title screen: pressed start";
const PROBE_LOG = "mjolnir-bridge/audio-probe.log";

/** mjolnir_auto's answer file as an object, or null (reads the file only: safe while the game travels). */
export async function autoState() {
  try {
    const text = (await call("GET", "/file", { root: "ue4ss", path: "Mods/MJOLNIRLobby/native/auto_state.txt" })).toString("utf8");
    return Object.fromEntries(text.split(/\r?\n/).filter(Boolean).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));
  } catch {
    return null;
  }
}

export const commands = {
  async status() {
    return JSON.stringify(await json("GET", "/status"), null, 1);
  },
  async memory() {
    return JSON.stringify(await json("GET", "/memory"), null, 1);
  },
  async lua(code, timeout) {
    if (code?.startsWith("@")) code = fs.readFileSync(code.slice(1), "utf8");
    return bridge("lua", code, timeout && Number(timeout));
  },
  async console(command) {
    return bridge("console", command);
  },
  async ui(screen, action, ...label) {
    return bridge("ui", uiRequest({ screen, action, label: label.join(" ") || undefined }));
  },
  async launch(option) {
    if (option && option !== "--visible" && option !== "--offscreen") throw new Error("Use --offscreen or --visible.");
    // A separate route makes an older agent refuse, never launch visibly.
    const route = option === "--visible" ? "/launch" : "/launch-offscreen";
    return JSON.stringify(await json("POST", route));
  },
  async quit(flag) {
    return JSON.stringify(await json("POST", "/quit", flag === "--force" ? { force: "1" } : {}));
  },
  async move(plan) {
    return JSON.stringify(await json("POST", "/move", {}, fs.readFileSync(plan)));
  },
  async "shader-caches"() {
    return JSON.stringify(await json("POST", "/shader-caches"));
  },
  async window(state = "minimize") {
    return JSON.stringify(await json("POST", "/window", { state }));
  },
  async get(root, remote, local) {
    const bytes = await call("GET", "/file", { root, path: remote });
    if (!local) return bytes.toString("utf8");
    fs.writeFileSync(local, bytes);
    return `${local}: ${bytes.length} bytes`;
  },
  put,
  async ls(root, remote = "") {
    const { items } = await json("GET", "/list", { root, path: remote });
    return items.map((i) => `${i.modified}  ${i.dir ? "<dir>" : String(i.size).padStart(10)}  ${i.name}`).join("\n");
  },
  async "install-bridge"() {
    return JSON.stringify(await json("POST", "/install-bridge"));
  },
  async "deploy-lobby"() {
    const lobby = path.join(REPO, "mods", "MJOLNIRLobby");
    return [
      await put(path.join(lobby, "native", "mjolnir_lobby.dll"), "ue4ss", "Mods/MJOLNIRLobby/native/mjolnir_lobby.dll"),
      await put(path.join(lobby, "Scripts", "games.lua"), "ue4ss", "Mods/MJOLNIRLobby/Scripts/games.lua"),
    ].join("\n");
  },
  async log(lines = "80") {
    const text = (await call("GET", "/file", { root: "ue4ss", path: "Mods/MJOLNIRLobby/native/fireteam.log" })).toString("utf8");
    return text.split("\n").filter((l) => !/ (search |lobby |create (search |lobby ))?property /.test(l)).slice(-Number(lines)).join("\n");
  },
  async input(steps, gap) {
    return commands["game-input"](steps, gap, false);
  },
  /**
   * The player's keys, buttons and look from inside PC 2's game, as game_input's
   * in-game route does on PC 1: no OS input, so the window needs no focus. The
   * DLL goes on PC 2 the first time (take it back out after the test), and the
   * script is written and renamed into place by the bridge's Lua, so the DLL
   * never reads half a file.
   */
  async "game-input"(stepsJson, gap = "60", allowInstall = true) {
    const { toScript, parseAck, workerReady } = await import("../mcp/game/in_game_input.mjs");
    const script = toScript(JSON.parse(stepsJson), Number(gap));
    const { install, pid } = await json("GET", "/status");
    if (!pid) throw new Error("The selected game is not running.");
    const listed = (await json("GET", "/list", { root: "ue4ss", path: path.posix.dirname(TEST_INPUT_DLL) }).catch(() => ({ items: [] }))).items;
    if (!listed.some((item) => item.name === path.posix.basename(TEST_INPUT_DLL))) {
      if (!allowInstall) throw new Error("Install the game input worker first, or use ui for menu buttons.");
      const local = path.join(REPO, "mods", "MJOLNIRBridge", "native", "mjolnir_test_input.dll");
      if (!fs.existsSync(local)) throw new Error(`${local} is missing: run native/test_input/build.ps1`);
      await put(local, "ue4ss", TEST_INPUT_DLL);
    }
    const ue4ss = `${install}\\Meteorite\\Binaries\\Win64\\ue4ss`;
    const dll = `${ue4ss}\\${TEST_INPUT_DLL.replaceAll("/", "\\")}`;
    const dir = `${ue4ss}\\mjolnir-bridge\\`;
    const id = Date.now() % 1_000_000_000;
    const lua = (text) => `[==[${text}]==]`;
    // A new worker deletes any script waiting as it starts, so it has to say
    // it is up before the first one goes. Current workers publish the pid
    // themselves. Keep a per-target hint for earlier workers.
    const enabledFor = path.join(os.tmpdir(), `mjolnir-test-input-${(target ?? "default").replace(/[^a-z0-9_-]/gi, "_")}.txt`);
    const readStatus = () => call("GET", "/file", { root: "ue4ss", path: "mjolnir-bridge/input_status.txt" }).then((b) => b.toString("utf8").trim()).catch(() => null);
    const current = await readStatus();
    const legacy = current?.startsWith("ok ") && !current.includes(" pid ") &&
      fs.existsSync(enabledFor) && fs.readFileSync(enabledFor, "utf8").trim() === String(pid);
    if (!workerReady(current, pid) && !legacy) {
      await bridge("lua",
        `os.remove(${lua(dir + "input_status.txt")})\n` +
        `local enable, err = package.loadlib(${lua(dll)}, "mjolnir_test_input_enable")\n` +
        `if not enable then error(err) end\nenable()\nprint("enabled")`);
      let status = null;
      for (let i = 0; i < 40 && !status; i++) {
        await sleep(150);
        status = await readStatus();
      }
      if (!status?.startsWith("ok")) throw new Error(`the test input DLL did not start: ${status ?? "no input_status.txt"}`);
      if (!workerReady(status, pid)) fs.writeFileSync(enabledFor, String(pid));
    }
    const enabled = await bridge("lua",
      `os.remove(${lua(dir + "input_ack.txt")})\n` +
      `local f = assert(io.open(${lua(dir + "input_cmd.tmp")}, "w"))\n` +
      `f:write(${lua([`id ${id}`, ...script.lines, ""].join("\n"))})\nf:close()\n` +
      `assert(os.rename(${lua(dir + "input_cmd.tmp")}, ${lua(dir + "input_cmd.txt")}))\nprint("sent")`);
    if (!enabled.includes("sent")) throw new Error(`could not send the script: ${enabled}`);
    const deadline = Date.now() + script.duration + 8000;
    while (Date.now() < deadline) {
      await sleep(150);
      const text = await call("GET", "/file", { root: "ue4ss", path: "mjolnir-bridge/input_ack.txt" }).then((b) => b.toString("utf8")).catch(() => null);
      const ack = text && parseAck(text, id);
      if (ack) {
        if (!ack.ok) throw new Error(`input failed: ${ack.error}`);
        return `${script.done.join("\n")}\nsimulation reads so far: ${ack.reads}, carrying our input: ${ack.delivered}`;
      }
    }
    const status = await call("GET", "/file", { root: "ue4ss", path: "mjolnir-bridge/input_status.txt" }).then((b) => b.toString("utf8")).catch(() => "none");
    throw new Error(`the test input worker did not answer (input_status.txt: ${status.trim()})`);
  },
  /** `mjolnir live objects` in PC 2's game, as TSV (agent 11). */
  async objects(group = "", local) {
    const text = (await call("GET", "/objects", { group })).toString("utf8");
    if (local) {
      fs.writeFileSync(local, text);
      return `${local}: ${text.split("\n").filter(Boolean).length} objects`;
    }
    return text;
  },
  /** Move player N's biped in PC 2's own game (agent 11). */
  async teleport(player, x, y, z) {
    return JSON.stringify(await json("POST", "/teleport", { player, x, y, z }));
  },
  /** Run `mjolnir_auto ...` in the game and wait for its answer (a newer `at`). */
  async auto(...words) {
    const before = (await autoState())?.at ?? "0";
    await bridge("console", `mjolnir_auto ${words.join(" ")}`.trim());
    for (let i = 0; i < 40; i++) {
      await sleep(250);
      const state = await autoState();
      if (state && state.at !== before) return JSON.stringify(state);
    }
    throw new Error("mjolnir_auto did not answer (is MJOLNIRLobby loaded?)");
  },
  /**
   * The audio-role probe (tools/remote/audio-probe.lua) in PC 2's game:
   *   probe load                      define AudioProbe in the bridge's sandbox
   *   probe start [label] [seconds]   one sample a second (default 60 s)
   *   probe snap [label]              one sample, printed
   *   probe mark <text>               a marker line in the log
   *   probe stop
   *   probe dump [local file]         the log so far (ue4ss/mjolnir-bridge/audio-probe.log)
   *   probe clear                     empty the log
   */
  async probe(verb = "snap", ...rest) {
    const loaded = async () => {
      const ok = await bridge("lua", "print(AudioProbe and 'yes' or 'no')");
      if (!ok.includes("yes")) await bridge("lua", fs.readFileSync(PROBE_LUA, "utf8"));
    };
    switch (verb) {
      case "load":
        return bridge("lua", fs.readFileSync(PROBE_LUA, "utf8"));
      case "start":
        await loaded();
        return bridge("lua", `print(AudioProbe.start(${JSON.stringify(rest[0] ?? "run")}, ${Number(rest[1] ?? 60)}, 1000))`);
      case "snap":
        await loaded();
        return bridge("lua", `AudioProbe.snapshot(${JSON.stringify(rest[0] ?? "snapshot")}, true)`, 30000);
      case "mark":
        await loaded();
        return bridge("lua", `AudioProbe.mark(${JSON.stringify(rest.join(" "))})`);
      case "stop":
        return bridge("lua", "if AudioProbe then AudioProbe.stop() end print('stopped')");
      case "dump": {
        const bytes = await call("GET", "/file", { root: "ue4ss", path: PROBE_LOG });
        if (!rest[0]) return bytes.toString("utf8");
        fs.writeFileSync(rest[0], bytes);
        return `${rest[0]}: ${bytes.length} bytes`;
      }
      case "clear":
        return JSON.stringify(await json("PUT", "/file", { root: "ue4ss", path: PROBE_LOG }, ""));
      default:
        throw new Error(`probe: unknown verb '${verb}' (load, start, snap, mark, stop, dump, clear)`);
    }
  },
  /**
   * Wait for MJOLNIRLobby's "MULTIPLAYER is on the main menu". The lobby mod
   * presses start at the title screen itself; after SIGN_IN_FALLBACK_MS
   * without the menu, this presses it with the title menu's own click event
   * (docs/multiplayer_servers.md), for a lobby mod without that or with it
   * turned off. Keys need the game window in the foreground, which Windows
   * refuses while PC 2's desktop is locked.
   */
  async signin() {
    const log = async () => (await call("GET", "/file", { root: "ue4ss", path: "UE4SS.log" })).toString("utf8");
    const ready = async () => /MULTIPLAYER (is on|added to) the main menu/.test(await log());
    const by = async () => ((await log()).includes(MOD_PRESSED) ? "MJOLNIRLobby pressed start" : "no press logged");
    const waitShaders = async () => {
      for (let w = 0; w < 300; w += 5) {
        const res = await bridge("lua", "local s = FindFirstOf('MeteoriteInstallPSOProgressSubsystem'); return (s and s:IsValid() and tonumber(s.PSOProgress)) or 0", 5000).catch(() => "0");
        const val = Number(res.match(/=\s*(-?\d+)/)?.[1] ?? "0");
        if (!Number.isFinite(val) || val <= 0) return;
        await sleep(5000);
      }
    };
    for (let waited = 0; waited < SIGN_IN_FALLBACK_MS; waited += 3000) {
      if (await ready()) {
        await waitShaders();
        return `at the main menu (${await by()}, shaders ready)`;
      }
      await sleep(3000);
    }
    for (let i = 0; i < 40; i++) {
      if (await ready()) {
        await waitShaders();
        return "at the main menu (start pressed by this tool: the lobby mod did not; shaders ready)";
      }
      await bridge("lua", SIGN_IN_LUA).catch(() => null);
      await sleep(3000);
    }
    throw new Error(`${target ?? "PC 2"} did not reach the main menu`);
  },
  /** The game window as a PNG (agent 4). */
  async shot(local = "pc2.png", max = "1280") {
    const bytes = await call("GET", "/screenshot-background", { max });
    if (bytes[0] !== 0x89) throw new Error(bytes.toString("utf8"));
    fs.writeFileSync(local, bytes);
    return `${local}: ${bytes.length} bytes`;
  },
  /** Every monitor as a PNG, game running or not (agent 13). */
  async desktop(local = `${target ?? "pc2"}-desktop.png`, max = "1920") {
    const bytes = await call("GET", "/screenshot", { max, desktop: "1" });
    if (bytes[0] !== 0x89) throw new Error(bytes.toString("utf8"));
    fs.writeFileSync(local, bytes);
    return `${local}: ${bytes.length} bytes`;
  },
  /** A PowerShell command in the agent's desktop session (agent 13). */
  async run(command, wait = "60000") {
    if (command?.startsWith("@")) command = fs.readFileSync(command.slice(1), "utf8");
    const result = await json("POST", "/run", { wait }, command);
    if (result.timedOut) throw new Error(`timed out after ${wait} ms\n${result.output ?? ""}`);
    if (result.pid) return `started pid ${result.pid}`;
    if (!result.ok) throw new Error(`exit ${result.exit}\n${result.output}`);
    return result.output;
  },
  async "stage-agent"() {
    const out = [];
    for (const [local, name] of AGENT_FILES) out.push(await put(local, "ue4ss", `mjolnir-agent/${name}`));
    const tokenFile = path.join(os.tmpdir(), "mjolnir-agent-token.txt");
    fs.writeFileSync(tokenFile, config().token);
    out.push(await put(tokenFile, "ue4ss", "mjolnir-agent/agent-token.txt"));
    fs.unlinkSync(tokenFile);
    return out.join("\n");
  },
  async "deploy-agent"() {
    const out = [];
    for (const [local, name] of AGENT_FILES) out.push(await put(local, "agent", name));
    if (fs.existsSync(AGENT_CLI)) {
      const listed = (await json("GET", "/list", { root: "agent", path: "" })).items ?? [];
      const there = listed.find((item) => item.name === "mjolnir.exe");
      if (!there || there.size !== fs.statSync(AGENT_CLI).size) out.push(await put(AGENT_CLI, "agent", "mjolnir.exe"));
    }
    out.push(JSON.stringify(await json("POST", "/restart-agent")));
    await sleep(4000);
    out.push(JSON.stringify(await json("GET", "/status")));
    return out.join("\n");
  },
  /**
   * The MJOLNIR launcher on PC 2 (agent 8, tools/remote/launcher.ps1). `update`
   * presses its own Update all, so it updates itself first and then the core,
   * the code mods and the hub mods; one-off files put afterwards stay until the
   * next update. The game must be closed.
   */
  async launcher(verb = "status", minutes = "90") {
    const summary = (check) => {
      const items = (check.items ?? []).map((i) => `  ${i.name}: ${i.installed ?? "?"} -> ${i.latest}`);
      const lines = [items.length ? `${items.length} out of date:` : "nothing out of date", ...items];
      if (check.unreachable?.length) lines.push(`could not check: ${check.unreachable.join(", ")}`);
      return lines.join("\n");
    };
    switch (verb) {
      case "status":
        return JSON.stringify(await json("GET", "/launcher"), null, 1);
      case "check": {
        const check = await json("POST", "/launcher/check");
        if (check.error) throw new Error(check.error);
        return summary(check);
      }
      case "quit":
        return JSON.stringify(await json("POST", "/launcher/quit"));
      case "install":
      case "uninstall":
      case "update": {
        const uninstall = verb === "uninstall" || verb === "install";
        const started = await json("POST", `/launcher/${verb}`, uninstall ? { slug: minutes } : {});
        if (!started.ok) throw new Error(started.error);
        console.log(started.note);
        const deadline = Date.now() + (verb === "uninstall" ? 5 : verb === "install" ? 30 : Number(minutes)) * 60000;
        let last = "";
        while (Date.now() < deadline) {
          await sleep(10000);
          const status = await json("GET", "/launcher").catch(() => null);
          const run = status?.run;
          if (!run) continue;
          const line = `${run.state}: ${run.step}`;
          if (line !== last) console.log(`${new Date().toLocaleTimeString()} ${line}`);
          last = line;
          if (!status.updating && run.state !== "running") {
            const log = (await call("GET", "/file", { root: "agent", path: "launcher-update.log" })).toString("utf8");
            if (run.state !== "done") throw new Error(`${run.step}\n--- launcher-update.log\n${log}`);
            return `${status.exe} is ${status.version}\n${run.check ? summary(run.check) : ""}`;
          }
        }
        throw new Error("still updating; `launcher status` shows how far it got");
      }
      default:
        throw new Error(`launcher: unknown verb '${verb}' (status, check, update, quit)`);
    }
  },
  async crash() {
    const { items } = await json("GET", "/list", { root: "saved", path: "Crashes" });
    const newest = items.find((i) => i.dir);
    if (!newest) return "no crash reports";
    const xml = (await call("GET", "/file", { root: "saved", path: `Crashes/${newest.name}/CrashContext.runtime-xml` })).toString("utf8");
    const message = xml.match(/<ErrorMessage>([\s\S]*?)<\/ErrorMessage>/)?.[1] ?? "?";
    const stack = xml.match(/<PCallStack>([\s\S]*?)<\/PCallStack>/)?.[1]?.trim() ?? "";
    return `${newest.name} (${newest.modified})\n${message}\n${stack}`;
  },
};

// Run as a command unless imported (tools/remote/jip-test.mjs).
if (path.resolve(process.argv[1] ?? "") === path.resolve(fileURLToPath(import.meta.url))) {
  const argv = process.argv.slice(2);
  const pcFlag = argv.indexOf("--pc");
  if (pcFlag >= 0) useTarget(argv.splice(pcFlag, 2)[1]);
  const [name, ...args] = argv;
  if (!commands[name]) {
    console.error(`usage: remote.mjs <${Object.keys(commands).join("|")}> ...`);
    process.exit(2);
  }
  commands[name](...args).then(
    (out) => console.log(out),
    (error) => {
      console.error(String(error.message ?? error));
      process.exit(1);
    }
  );
}
