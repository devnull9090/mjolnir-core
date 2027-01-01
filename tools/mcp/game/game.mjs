//
// MJOLNIR game control
//
// Exposes the running game as a set of tools: launch it, run console commands,
// evaluate Lua inside it, send input, and take screenshots. The point is that
// an experiment which used to be "load the game, alt-tab, type this, read that
// off the screen, tell me what it said" becomes something that can be done
// without a person in the loop for every step.
//
// Three transports, because no single one reaches everything:
//
//   the bridge mod   in-process Lua and console commands, over files in
//                    ue4ss/mjolnir-bridge (see mods/MJOLNIRBridge)
//   capture.ps1      screenshots of the game window
//   the test input   keys, buttons and look for the player, from inside the
//   DLL              game: no OS input, no focus change (see
//                    native/test_input and in_game_input.mjs)
//   game_ui          named buttons and live scoreboard cells through the bridge
//
// Prefer the bridge. A value read by reflection is exact; a value read off a
// screenshot is a guess about pixels.
//
// This module is the tools themselves. `server.mjs` serves them over MCP and
// `cli.mjs` runs them from a shell; both are thin, so anything either one can
// do, the other can too.

import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import process from "node:process";
import { parseAck, toScript, workerReady } from "./in_game_input.mjs";
import { checkBridgeTarget, launchMode, uiRequest, uiScreens, uiActions } from "./game_control.mjs";
import { captureLiveSimSnapshot, pushSimSyncCommands } from "./sim_sync.mjs";

const execFileAsync = promisify(execFile);

// Steam's own appmanifest, apps/launcher and the README's store link agree on
// this.
const STEAM_APP_ID = "2806050";
const EXE_NAME = "HaloCampaignEvolved.exe";
const PROCESS_NAME = "HaloCampaignEvolved";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CAPTURE_SCRIPT = path.join(HERE, "capture.ps1");
const WINDOW_SCRIPT = path.join(HERE, "window.ps1");
const BMP_TO_PNG_SCRIPT = path.join(HERE, "bmp_to_png.ps1");
const SCRATCH = path.join(HERE, ".captures");

// Title-screen click via UE4SS reflection (no OS input, no window focus needed).
const SIGN_IN_LUA =
  'local t = FindFirstOf("WBP_TitleMenu_C") if not (t and t:IsValid()) then print("no title menu") ' +
  'elseif not (t:IsActivated() and t.IsInteractive and not t.IsLoginInProgress) then print("title not taking input") else ' +
  "t:BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature(nil) " +
  'print("clicked") end';
const MOD_PRESSED_START = "title screen: pressed start";

const log = (...args) => console.error("[mjolnir-game]", ...args);

// ─────────────────────────────────────────────────────────────────────────────
// Where the game lives
// ─────────────────────────────────────────────────────────────────────────────

/** Steam library roots, from the library index Steam maintains for itself. */
function steamLibraries() {
  const roots = [
    "C:\\Program Files (x86)\\Steam",
    "C:\\Program Files\\Steam",
    path.join(process.env.LOCALAPPDATA ?? "", "Steam"),
  ];
  const found = new Set();
  for (const root of roots) {
    if (!root) continue;
    if (fs.existsSync(path.join(root, "steamapps"))) found.add(root);
    const index = path.join(root, "steamapps", "libraryfolders.vdf");
    if (!fs.existsSync(index)) continue;
    try {
      const text = fs.readFileSync(index, "utf8");
      for (const match of text.matchAll(/"path"\s+"([^"]+)"/g)) {
        found.add(match[1].replace(/\\\\/g, "\\"));
      }
    } catch (error) {
      log("could not read", index, String(error));
    }
  }
  return [...found];
}

function findInstall() {
  const candidates = [];
  if (process.env.MJOLNIR_GAME_DIR) candidates.push(process.env.MJOLNIR_GAME_DIR);
  for (const library of process.env.MJOLNIR_GAME_DIR ? [] : steamLibraries()) {
    candidates.push(path.join(library, "steamapps", "common", "Halo Campaign Evolved"));
  }
  for (const candidate of candidates) {
    // Steam ships a Win64 build; the Xbox app a WinGDK one, whose install
    // root is the `Content` folder (MJOLNIR_GAME_DIR=...\Halo- Campaign Evolved\Content).
    for (const binaries of ["Win64", "WinGDK"]) {
      if (fs.existsSync(path.join(candidate, "Meteorite", "Binaries", binaries, EXE_NAME))) {
        return { root: candidate, binaries };
      }
    }
  }
  return null;
}

let FOUND = findInstall();
let INSTALL = FOUND?.root ?? null;

/**
 * Point every tool at another copy of the game (tools/remote/instances.mjs
 * runs several on one PC, each with its own install folder and bridge).
 */
function setInstall(root) {
  for (const binaries of ["Win64", "WinGDK"]) {
    if (fs.existsSync(path.join(root, "Meteorite", "Binaries", binaries, EXE_NAME))) {
      FOUND = { root, binaries };
      INSTALL = root;
      return;
    }
  }
  throw new Error(`no ${EXE_NAME} under ${root}`);
}

function paths() {
  if (!INSTALL) {
    throw new Error(
      "Halo Campaign Evolved was not found. Set MJOLNIR_GAME_DIR to the folder " +
        "that contains Meteorite\\Binaries\\Win64\\" + EXE_NAME + "."
    );
  }
  const win64 = path.join(INSTALL, "Meteorite", "Binaries", FOUND.binaries);
  const ue4ss = path.join(win64, "ue4ss");
  // Anything the game writes goes under LOCALAPPDATA, not the install -- the
  // install lives in Program Files and is not writable by the game.
  const saved = path.join(process.env.LOCALAPPDATA ?? "", "Meteorite", "Saved");
  return {
    install: INSTALL,
    exe: path.join(win64, EXE_NAME),
    win64,
    ue4ss,
    mods: path.join(ue4ss, "Mods"),
    modsTxt: path.join(ue4ss, "Mods", "mods.txt"),
    bridgeMod: path.join(ue4ss, "Mods", "MJOLNIRBridge", "Scripts", "main.lua"),
    bridge: path.join(ue4ss, "mjolnir-bridge"),
    lobbyAutoState: path.join(ue4ss, "Mods", "MJOLNIRLobby", "native", "auto_state.txt"),
    testInputDll: path.join(ue4ss, "Mods", "MJOLNIRBridge", "native", "mjolnir_test_input.dll"),
    ue4ssLog: path.join(ue4ss, "UE4SS.log"),
    saved,
    userSettings: path.join(saved, "Config", "Windows", "GameUserSettings.ini"),
    screenshots: path.join(saved, "Screenshots", "WindowsClient"),
  };
}

// ─────────────────────────────────────────────────────────────────────────────
// Display mode
// ─────────────────────────────────────────────────────────────────────────────

// UE's EWindowMode, as GameUserSettings.ini stores it.
const WINDOW_MODES = { fullscreen: 0, borderless: 1, windowed: 2 };

/**
 * Force a display mode by editing GameUserSettings.ini.
 *
 * The alternative is `-windowed -ResX=...` on the command line, but Steam's
 * rungameid URL is not a reliable way to pass arguments and launching the exe
 * directly sidesteps Steam's DRM. The ini is the one lever that works whatever
 * route the game starts by.
 *
 * The original is copied aside once, on the first change, so the user's own
 * settings survive however many times this runs.
 */
function setDisplayMode(mode, width, height) {
  const file = paths().userSettings;
  if (!fs.existsSync(file)) throw new Error(`no GameUserSettings.ini at ${file} — run the game once first.`);

  const backup = file + ".mjolnir-backup";
  if (!fs.existsSync(backup)) fs.copyFileSync(file, backup);

  const value = WINDOW_MODES[mode];
  if (value === undefined) throw new Error(`unknown display mode '${mode}'`);

  const replacements = {
    FullscreenMode: value,
    PreferredFullscreenMode: value,
    LastConfirmedFullscreenMode: value,
  };
  if (width && height) {
    Object.assign(replacements, {
      ResolutionSizeX: width,
      ResolutionSizeY: height,
      LastUserConfirmedResolutionSizeX: width,
      LastUserConfirmedResolutionSizeY: height,
    });
  }

  let text = fs.readFileSync(file, "utf8");
  const changed = [];
  for (const [key, replacement] of Object.entries(replacements)) {
    const pattern = new RegExp(`^${key}=.*$`, "m");
    if (pattern.test(text)) {
      text = text.replace(pattern, `${key}=${replacement}`);
      changed.push(`${key}=${replacement}`);
    }
  }
  fs.writeFileSync(file, text);
  return { file, backup, changed };
}

function restoreDisplayMode() {
  const file = paths().userSettings;
  const backup = file + ".mjolnir-backup";
  if (!fs.existsSync(backup)) throw new Error("nothing to restore: no backup was ever taken.");
  fs.copyFileSync(backup, file);
  return { file, backup };
}

// ─────────────────────────────────────────────────────────────────────────────
// Bridge protocol — the mirror of mods/MJOLNIRBridge/Scripts/main.lua
// ─────────────────────────────────────────────────────────────────────────────

function encodeMessage(headers, body) {
  const payload = Buffer.from(body ?? "", "utf8");
  const head = ["mjolnir-bridge 1"];
  for (const [key, value] of Object.entries(headers)) head.push(`${key} ${value}`);
  head.push(`bytes ${payload.length}`, "--", "");
  return Buffer.concat([Buffer.from(head.join("\n"), "utf8"), payload]);
}

/** Decode a message, or null if the writer has not finished writing it. */
function decodeMessage(buffer) {
  if (!buffer) return null;
  const separator = buffer.indexOf("\n--\n");
  if (separator < 0) return null;
  const headers = {};
  for (const line of buffer.subarray(0, separator).toString("utf8").split("\n")) {
    const match = line.match(/^(\S+)\s*(.*)$/);
    if (match) headers[match[1]] = match[2];
  }
  const body = buffer.subarray(separator + 4);
  const want = Number(headers.bytes ?? 0);
  if (body.length < want) return null;
  return { headers, body: body.subarray(0, want).toString("utf8") };
}

function readMessage(file) {
  try {
    return decodeMessage(fs.readFileSync(file));
  } catch {
    return null;   // missing, or being rewritten right now
  }
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Publish one already-encoded request without resending it on a file lock.
 * Windows can refuse replacement while the game's reader has the old target
 * open. Retry only that rename, keeping the same temporary file and payload.
 * This does not coordinate multiple callers of the single-request mailbox.
 */
async function publishRequestFile(temporary, target, payload, {
  writeFile = fs.promises.writeFile,
  rename = fs.promises.rename,
  unlink = fs.promises.unlink,
  wait = sleep,
  now = () => performance.now(),
} = {}) {
  try {
    await writeFile(temporary, payload);
    const deadline = now() + 500;
    while (true) {
      try {
        await rename(temporary, target);
        return;
      } catch (error) {
        const remaining = deadline - now();
        if (!['EPERM', 'EBUSY'].includes(error.code) || remaining <= 0) throw error;
        await wait(Math.min(20, remaining));
        if (now() >= deadline) throw error;
      }
    }
  } catch (error) {
    // Never delete the live target to work around a failed replacement.
    try { await unlink(temporary); }
    catch (cleanupError) {
      if (cleanupError.code !== 'ENOENT') log('could not clean unpublished request', temporary, String(cleanupError));
    }
    throw error;
  }
}

let nextId = Date.now() % 1_000_000;

/** Read the heartbeat the mod writes about once a second. */
function bridgeStatus() {
  const message = readMessage(paths().bridge + path.sep + "status.txt");
  if (!message) return null;
  const fields = {};
  for (const line of message.body.split("\n")) {
    const match = line.match(/^(\S+)\s+(.*)$/);
    if (match) fields[match[1]] = match[2];
  }
  return fields;
}

/** One call over the bridge's named pipe (native/bridge/mjolnir_bridge.c).
 * Resolves null when nothing was sent (no pipe, or it would not connect), so
 * the caller can use the files without running the request twice. Once the
 * request is written, any failure is an error: it may have run already.
 * `connect` is for tests. */
export function pipeCall(pipe, request, id, timeoutMs, { connect = net.connect } = {}) {
  return new Promise((resolve, reject) => {
    let sent = false, settled = false, received = Buffer.alloc(0);
    const socket = connect(pipe);
    const finish = (fn, value) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      fn(value);
    };
    const timer = setTimeout(() => {
      if (!sent) finish(resolve, null);
      else finish(reject, new Error(`the bridge did not answer on its pipe within ${timeoutMs} ms`));
    }, timeoutMs);
    socket.on("connect", () => {
      sent = true;
      socket.write(request);
    });
    socket.on("data", (chunk) => {
      received = Buffer.concat([received, chunk]);
      const message = decodeMessage(received);
      if (!message) return;
      if (Number(message.headers.id) !== id) {
        finish(reject, new Error(`the bridge answered request ${message.headers.id} on its pipe, not ${id}`));
        return;
      }
      finish(resolve, { ok: message.headers.ok === "1", body: message.body });
    });
    socket.on("error", (error) => {
      if (!sent) finish(resolve, null);
      else finish(reject, new Error(`the bridge's pipe failed mid-call (${error.code ?? error.message}); the game may have closed`));
    });
    socket.on("close", () => {
      if (!sent) finish(resolve, null);
      else finish(reject, new Error("the bridge closed its pipe without an answer; the game may have closed or reloaded the mod"));
    });
  });
}

async function bridgeCall(op, body, timeoutMs = 15_000, pid) {
  const { bridge } = paths();
  // The pipe first, when the heartbeat names one: no files, no polls.
  const pipe = bridgeStatus()?.pipe;
  if (process.platform === "win32") checkBridgeTarget(pipe, pid ?? (await gameProcess())?.pid);
  if (pipe && pipe !== "none") {
    const id = ++nextId;
    const answer = await pipeCall(pipe, encodeMessage({ id, op }, body), id, timeoutMs);
    if (answer) return answer;
  }

  fs.mkdirSync(bridge, { recursive: true });
  const requestFile = path.join(bridge, "request.txt");
  const responseFile = path.join(bridge, "response.txt");
  const id = ++nextId;

  try { fs.unlinkSync(responseFile); } catch { /* first call of the session */ }

  const temporary = path.join(bridge, `request.${id}.tmp`);
  await publishRequestFile(temporary, requestFile, encodeMessage({ id, op }, body));

  const deadline = Date.now() + timeoutMs;
  let nextProcessCheck = Date.now() + 2_000;
  while (Date.now() < deadline) {
    const message = readMessage(responseFile);
    if (message && Number(message.headers.id) === id) {
      return { ok: message.headers.ok === "1", body: message.body };
    }
    // A crashed game never answers; do not sit out the whole timeout for it.
    if (Date.now() >= nextProcessCheck) {
      nextProcessCheck = Date.now() + 2_000;
      if (!(await gameProcess())) {
        throw new Error(
          `the game process is gone (it crashed or was closed) while waiting for the bridge. ` +
            "Check Meteorite/Saved/Crashes for a report, then game_launch again."
        );
      }
    }
    await sleep(50);
  }

  const status = bridgeStatus();
  const age = status ? Math.round(Date.now() / 1000 - Number(status.now)) : null;
  throw new Error(
    `the bridge did not answer within ${timeoutMs} ms. ` +
      (status
        ? `Its last heartbeat was ${age}s ago (world ${status.world}). ` +
          "A game thread busy loading a level can outlast the timeout; retry with a larger one."
        : "It has never written a heartbeat, so the mod is probably not loaded — " +
          "run scripts/install-bridge.ps1 and restart the game.")
  );
}

// ─────────────────────────────────────────────────────────────────────────────
// Process control
// ─────────────────────────────────────────────────────────────────────────────

// Every child process gets a deadline: a capture or input script blocked on a
// hung game window, or a stuck tasklist, otherwise holds the tool call (and
// the agent waiting on it) indefinitely.
const PROCESS_TIMEOUT_MS = 10_000;
const CAPTURE_TIMEOUT_MS = 20_000;

// A game thread that has not ticked for this long is hung or deep in a load.
// The window belongs to that thread, so PrintWindow and focus changes would
// block on it: screenshots and input fail fast instead.
const HUNG_THREAD_SECONDS = 15;

function gameThreadLag() {
  const status = bridgeStatus();
  if (!status) return null;
  const heartbeatAge = Date.now() / 1000 - Number(status.now);
  // A stale heartbeat means the bridge itself stopped; nothing to judge by.
  if (!(heartbeatAge < 10)) return null;
  return Number(status.now) - Number(status.refreshed);
}

function hungThreadError(what) {
  const lag = gameThreadLag();
  if (lag === null || lag < HUNG_THREAD_SECONDS) return null;
  return {
    content: [{
      type: "text",
      text: `${what} skipped: the game thread has not ticked for ${lag}s (hung, or busy loading a level), ` +
        "and the window it owns would block the call. Check game_status again in a moment; if the lag keeps " +
        "growing, game_quit force and relaunch.",
    }],
    isError: true,
  };
}

async function gameProcess() {
  // A running Steam copy and every test instance share the image name.
  // Scope input, captures and quit to the selected install, even without a window.
  if (!INSTALL) return null;
  const { stdout } = await execFileAsync("powershell.exe", [
    "-NoProfile", "-NonInteractive", "-Command",
    "Get-Process -Name HaloCampaignEvolved -ErrorAction SilentlyContinue | " +
      "Where-Object { $_.Path -eq $env:MJOLNIR_TARGET_EXE } | ForEach-Object { $_.Id }; exit 0",
  ], {
    timeout: PROCESS_TIMEOUT_MS, windowsHide: true,
    env: { ...process.env, MJOLNIR_TARGET_EXE: path.resolve(paths().exe) },
  });
  if (!stdout.trim()) return null;
  if (!/^\d+$/.test(stdout.trim())) throw new Error("Multiple processes for this install. Use separate game folders.");
  return { name: EXE_NAME, pid: Number(stdout.trim()) };
}

async function powershell(script, args, timeoutMs = CAPTURE_TIMEOUT_MS) {
  let stdout, stderr;
  try {
    ({ stdout, stderr } = await execFileAsync(
      "powershell",
      ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", script, ...args],
      { windowsHide: true, maxBuffer: 64 * 1024 * 1024, timeout: timeoutMs, killSignal: "SIGKILL" }
    ));
  } catch (error) {
    if (error.killed || error.signal) {
      throw new Error(
        `${path.basename(script)} did not finish within ${timeoutMs} ms and was stopped. ` +
          "A hung game window blocks capture and input; check game_status."
      );
    }
    throw error;
  }
  const line = stdout.trim().split("\n").filter(Boolean).pop();
  try {
    return JSON.parse(line);
  } catch {
    throw new Error(`${path.basename(script)} returned unparseable output: ${stdout.trim()}\n${stderr.trim()}`);
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tools
// ─────────────────────────────────────────────────────────────────────────────

// Verified CU3 root world packages, same list the multiplayer mod carries.
const MAPS = {
  a15: "/Game/Levels/Halo1/Solo/A15/A15",
  a30: "/Game/Levels/Halo1/Solo/A30/A30",
  a50: "/Game/Levels/Halo1/Solo/A50/A50",
  b30: "/Game/Levels/Halo1/Solo/B30/B30",
  b40: "/Game/Levels/Halo1/Solo/B40/B40",
  c10: "/Game/Levels/Halo1/Solo/C10/C10",
  c20: "/Game/Levels/Halo1/Solo/C20/C20",
  c45: "/Game/Levels/Halo1/Solo/C45/C45",
  d20: "/Game/Levels/Halo1/Solo/D20/D20",
  d40: "/Game/Levels/Halo1/Solo/D40/D40",
  e10: "/Game/Levels/Halo1/Solo/Extra/E10/E10",
  e20: "/Game/Levels/Halo1/Solo/Extra/E20/E20",
  e30: "/Game/Levels/Halo1/Solo/Extra/E30/E30",
};

const text = (body) => ({ content: [{ type: "text", text: body }] });

export const TOOLS = [];
const define = (tool) => TOOLS.push(tool);

define({
  name: "game_status",
  description:
    "Where the game is installed, whether it is running, and whether the in-game bridge is answering. " +
    "Start here: every other tool depends on some part of this being true.",
  inputSchema: { type: "object", properties: {} },
  async run() {
    const p = paths();
    const running = await gameProcess();
    const status = bridgeStatus();
    const lines = [
      `install      ${p.install}`,
      `process      ${running ? `running, pid ${running.pid}` : "not running"}`,
      `bridge mod   ${fs.existsSync(p.bridgeMod) ? "installed" : "NOT INSTALLED — run scripts/install-bridge.ps1"}`,
    ];

    if (status) {
      const now = Math.floor(Date.now() / 1000);
      lines.push(
        `heartbeat    ${now - Number(status.now)}s ago`,
        `game thread  ${Number(status.now) - Number(status.refreshed)}s behind the poll thread`,
        `controller   ${status.controller}`,
        `world        ${status.world}`,
        `pawn         ${status.pawn}`
      );
    } else {
      lines.push("heartbeat    none — the bridge has not run in this install");
    }

    if (running) {
      try {
        const ping = await bridgeCall("ping", "", 5_000, running.pid);
        lines.push("", "ping:", ping.body);
      } catch (error) {
        lines.push("", `ping failed: ${error.message}`);
      }
    }
    return text(lines.join("\n"));
  },
});

/** Read MJOLNIRLobby's `native/auto_state.txt` key=value status file (safe while loading). */
function readAutoState() {
  const file = paths().lobbyAutoState;
  if (!fs.existsSync(file)) return null;
  try {
    const raw = fs.readFileSync(file, "utf8");
    const out = {};
    for (const line of raw.split(/\r?\n/)) {
      const eq = line.indexOf("=");
      if (eq > 0) out[line.slice(0, eq).trim()] = line.slice(eq + 1).trim();
    }
    return out;
  } catch {
    return null;
  }
}

/** Move/size Campaign Evolved and/or MCC without stealing focus.
 *  When moving Campaign Evolved and the in-game bridge is answering, prefers
 *  the in-process `window` op (which runs on the game's own interactive desktop,
 *  so headless shells and SSH sessions work identically). */
async function positionWindow({
  target = "game",
  screen = "secondary",
  slot = "right",
  width = 1906,
  height = 1072,
  top = 300,
  pid = 0,
} = {}) {
  if (target === "game") {
    try {
      const reply = await bridgeCall("window", `${screen} ${slot} ${width} ${height} ${top}`, 6_000);
      if (reply.ok) {
        const w = JSON.parse(reply.body);
        if (w.ok) {
          return {
            ok: true,
            monitor: w.monitor,
            windows: [{ process: PROCESS_NAME, ...w }],
          };
        }
      }
    } catch { /* fall back to external window.ps1 */ }
  }
  const args = [
    "-Target", target,
    "-Screen", screen,
    "-Slot", slot,
    "-ClientWidth", String(width),
    "-ClientHeight", String(height),
    "-Top", String(top),
  ];
  if (pid > 0) args.push("-ProcessId", String(pid));
  return await powershell(WINDOW_SCRIPT, args, PROCESS_TIMEOUT_MS);
}

/** Capture Campaign Evolved via the in-process bridge (`mjolnir_bridge_capture`),
 *  converting the written BMP to a scaled PNG without needing desktop window access. */
async function inProcessCapture({ maxWidth = 800 } = {}) {
  fs.mkdirSync(SCRATCH, { recursive: true });
  const stamp = Date.now();
  const bmpPath = path.join(SCRATCH, `bridge-${stamp}.bmp`);
  const pngPath = path.join(SCRATCH, `shot-${stamp}.png`);
  try {
    const reply = await bridgeCall("capture", `1 ${bmpPath}`, CAPTURE_TIMEOUT_MS);
    if (!reply.ok) return null;
    const cap = JSON.parse(reply.body);
    if (!cap.ok || !fs.existsSync(bmpPath)) return null;
    const conv = await powershell(
      BMP_TO_PNG_SCRIPT,
      ["-InFile", bmpPath, "-OutFile", pngPath, "-MaxWidth", String(maxWidth)],
      CAPTURE_TIMEOUT_MS
    );
    if (!conv.ok) return null;
    return {
      ok: true,
      method: `InProcess:${cap.method}`,
      path: conv.path,
      width: conv.width,
      height: conv.height,
      source: conv.source,
      blank: Boolean(cap.blank),
    };
  } catch {
    return null;
  } finally {
    try { fs.rmSync(bmpPath, { force: true }); } catch {}
  }
}

define({
  name: "game_launch",
  description:
    "Start the game and wait for the bridge. Defaults to offscreen rendering for unattended tests. " +
    "Use game_ui to inspect menus and standings. Request offscreen:false for a visible game.",
  inputSchema: {
    type: "object",
    properties: {
      offscreen: { type: "boolean", description: "Run directly without a game window, sound, display edits or placement. Defaults to true unless Steam or window options are requested." },
      windowed: { type: "boolean", description: "Windowed mode for a visible launch." },
      width: { type: "number", description: "Window width, default 1280 (or 1906 when placed on screen 2)." },
      height: { type: "number", description: "Window height, default 720 (or 1072 when placed on screen 2)." },
      screen: {
        type: "string",
        enum: ["secondary", "primary", "none"],
        description: "Which monitor to place the window on without stealing focus (default 'secondary').",
      },
      slot: {
        type: "string",
        enum: ["right", "left", "center", "full"],
        description: "Horizontal placement slot on the chosen screen (default 'right', paired with MCC on 'left').",
      },
      wait_seconds: { type: "number", description: "How long to wait for startup, default 240." },
      wait_for_bridge: { type: "boolean", description: "Wait for the Bridge to answer (default). Set false for a test profile without the developer Bridge." },
      via: { type: "string", enum: ["steam", "exe"], description: "Default exe offscreen, steam for visible launches." },
      noeac: { type: "boolean", description: "Pass -noeac on direct exe launch (disables EAC and protected matchmaking for offline mod testing)." },
      save_suffix: { type: "string", pattern: "^[A-Za-z0-9_-]{1,48}$",
        description: "Use a separate Unreal Saved directory for a rehearsal. Window settings then apply only to this launch." },
    },
  },
  async run(args) {
    const p = paths();
    const existing = await gameProcess();
    if (existing) return text(`already running, pid ${existing.pid}. Use game_quit first to restart it.`);

    const notes = [];
    const { offscreen, via, windowed, screen, flags: launchArgs } = launchMode(args);
    const slot = args.slot ?? "right";
    const isolated = args.save_suffix !== undefined;
    if (isolated && (typeof args.save_suffix !== "string" || !/^[A-Za-z0-9_-]{1,48}$/.test(args.save_suffix))) {
      return { ...text("Invalid save_suffix."), isError: true };
    }
    const width = args.width ?? 1280;
    const height = args.height ?? 720;
    if (isolated) launchArgs.push(`-saveddirsuffix=${args.save_suffix}`);
    if (offscreen) notes.push("Offscreen rendering. Inspect the game with game_ui.");
    if (windowed && isolated) {
      if (![width, height].every((n) => Number.isInteger(n) && n > 0 && n <= 16384)) {
        return { ...text("Invalid window dimensions."), isError: true };
      }
      launchArgs.push("-windowed", `-ResX=${width}`, `-ResY=${height}`);
    } else if (windowed) {
      const display = setDisplayMode("windowed", width, height);
      notes.push(`display: ${display.changed.join(" ")} (original saved to ${path.basename(display.backup)})`);
    }

    if (via === "exe" && args.noeac === true) {
      launchArgs.push("-noeac");
    }
    if (via === "steam" && isolated) {
      const steam = steamLibraries().map((root) => path.join(root, "steam.exe")).find((file) => fs.existsSync(file));
      if (!steam) return { ...text("Steam executable unavailable for isolated launch."), isError: true };
      spawn(steam, ["-applaunch", STEAM_APP_ID, ...launchArgs], { detached: true, stdio: "ignore", windowsHide: true }).unref();
    } else if (via === "steam") {
      spawn("cmd", ["/c", "start", "", `steam://rungameid/${STEAM_APP_ID}`], {
        detached: true,
        stdio: "ignore",
      }).unref();
    } else {
      spawn(p.exe, launchArgs, {
        cwd: p.win64,
        detached: true,
        windowsHide: offscreen,
        stdio: "ignore",
        env: { ...process.env, SteamAppId: STEAM_APP_ID, SteamGameId: STEAM_APP_ID },
      }).unref();
    }

    const waitSeconds = args.wait_seconds ?? 240;
    const deadline = Date.now() + waitSeconds * 1000;
    let seen = null;
    let movedOnce = false;
    const placeOpts = {
      target: "game",
      screen,
      slot,
      width: args.width ?? 1906,
      height: args.height ?? 1072,
    };

    while (Date.now() < deadline) {
      await sleep(1500);
      seen = await gameProcess();
      if (seen) {
        if (screen !== "none" && !movedOnce) {
          const moved = await positionWindow({ ...placeOpts, pid: seen.pid }).catch(() => null);
          if (moved?.ok) {
            movedOnce = true;
            const w = moved.windows?.[0];
            if (w) notes.push(`window: moved to ${w.monitor} at (${w.x}, ${w.y}), client ${w.clientWidth}x${w.clientHeight}`);
          }
        }
        if (args.wait_for_bridge === false) {
          notes.push(`launched via ${via}, pid ${seen.pid}. Skipped the Bridge check.`);
          return text(notes.join("\n"));
        }
        try {
          const ping = await bridgeCall("ping", "", 3_000, seen.pid);
          if (!ping.ok) continue;
          if (screen !== "none") {
            const settled = await positionWindow({ ...placeOpts, pid: seen.pid }).catch(() => null);
            if (settled?.ok && !movedOnce) {
              const w = settled.windows?.[0];
              if (w) notes.push(`window: moved to ${w.monitor} at (${w.x}, ${w.y}), client ${w.clientWidth}x${w.clientHeight}`);
            }
          }
          notes.push(`launched via ${via}, pid ${seen.pid}, bridge answering.`, "", ping.body);
          return text(notes.join("\n"));
        } catch { /* mods load a few seconds after the process appears */ }
      }
    }

    notes.push(
      seen
        ? `the process started (pid ${seen.pid}) but the bridge did not answer within ${waitSeconds}s. ` +
            `Check ${p.ue4ssLog} — UE4SS may not have injected, or MJOLNIRBridge may not be enabled in mods.txt.`
        : `no ${EXE_NAME} process appeared within ${waitSeconds}s. Steam may be showing a prompt, ` +
            "or the app id may be wrong."
    );
    return { ...text(notes.join("\n")), isError: true };
  },
});

define({
  name: "game_window",
  description:
    "Move and resize Campaign Evolved and/or MCC onto the secondary monitor (default) without stealing focus " +
    "or touching mouse/keyboard. Uses per-monitor DPI awareness and finds UnrealWindow by class.",
  inputSchema: {
    type: "object",
    properties: {
      target: { type: "string", enum: ["game", "mcc", "both"], description: "Which window(s) to place (default 'game')." },
      screen: { type: "string", enum: ["secondary", "primary"], description: "Monitor choice (default 'secondary')." },
      slot: { type: "string", enum: ["right", "left", "center", "full"], description: "Slot on monitor (default 'right')." },
      width: { type: "number", description: "Client width in physical pixels (default 1906)." },
      height: { type: "number", description: "Client height in physical pixels (default 1072)." },
      top: { type: "number", description: "Top inset in pixels for left/right slots (default 300)." },
    },
  },
  async run(args) {
    const running = await gameProcess();
    if ((args.target ?? "game") !== "mcc" && !running) {
      return { ...text("The selected game is not running."), isError: true };
    }
    const res = await positionWindow({
      target: args.target ?? "game",
      screen: args.screen ?? "secondary",
      slot: args.slot ?? "right",
      width: args.width ?? 1906,
      height: args.height ?? 1072,
      top: args.top ?? 300,
      pid: running?.pid ?? 0,
    });
    if (!res.ok) return { ...text(JSON.stringify(res)), isError: true };
    const lines = (res.windows ?? []).map((w) =>
      w.ok
        ? `${w.process} (pid ${w.pid}): ${w.clientWidth}x${w.clientHeight} at (${w.x}, ${w.y}) on ${w.monitor}`
        : `${w.process}: ${w.error}`
    );
    return text(lines.join("\n"));
  },
});

define({
  name: "game_menu",
  description:
    "Wait for the game to finish title sign-in and reach the MULTIPLAYER main menu without OS input or focus steal. " +
    "Waits for MJOLNIRLobby's own auto-press first, then clicks the title widget via UE4SS Lua if needed.",
  inputSchema: {
    type: "object",
    properties: {
      wait_seconds: { type: "number", description: "How long to wait for MJOLNIRLobby before Lua click fallback (default 45)." },
    },
  },
  async run(args) {
    if (!(await gameProcess())) return { ...text("The selected game is not running."), isError: true };
    const logFile = paths().ue4ssLog;
    const readLog = () => (fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8") : "");
    const ready = () => /MULTIPLAYER (is on|added to) the main menu/.test(readLog());
    const fallbackMs = (args.wait_seconds ?? 45) * 1000;

    for (let waited = 0; waited < fallbackMs && !ready(); waited += 1000) {
      await sleep(1000);
    }
    let how = readLog().includes(MOD_PRESSED_START) ? "MJOLNIRLobby pressed start" : "already at menu";
    if (!ready()) {
      how = "title button clicked via Lua (no mouse/focus)";
      for (let i = 0; i < 12 && !ready(); i++) {
        const title = await bridgeCall("ui", "title\tstart", 10_000).catch(() => null);
        // Only older Bridges lack ui. A refused or timed-out press must not be replayed.
        if (title && !title.ok && /unknown op: ui/.test(title.body)) {
          await bridgeCall("lua", SIGN_IN_LUA, 10_000).catch(() => null);
        }
        for (let j = 0; j < 8 && !ready(); j++) await sleep(1000);
      }
    }
    if (!ready()) {
      return { ...text("did not reach the MULTIPLAYER main menu; check game_log and auto_state.txt"), isError: true };
    }
    const shaderLimitMs = (args.shader_wait_seconds ?? 240) * 1000;
    let shaderNote = "";
    const shaderDeadline = Date.now() + shaderLimitMs;
    while (Date.now() < shaderDeadline) {
      const remRes = await bridgeCall(
        "lua",
        "local s = FindFirstOf('MeteoriteInstallPSOProgressSubsystem'); return (s and s:IsValid() and tonumber(s.PSOProgress)) or 0",
        5_000,
      ).catch(() => null);
      const val = Number((remRes?.body ?? "").match(/=\s*(-?\d+)/)?.[1] ?? "0");
      if (!Number.isFinite(val) || val <= 0) {
        shaderNote = "shaders ready (PSOProgress=0)";
        break;
      }
      shaderNote = `shaders still compiling (${val} remaining)`;
      await sleep(2000);
    }
    const auto = readAutoState();
    return text(`at the main menu (${how}; ${shaderNote || "shaders ready"})${auto ? `\nauto_state: ${JSON.stringify(auto)}` : ""}`);
  },
});

define({
  name: "game_host",
  description:
    "Host a multiplayer map via `mjolnir_auto host <map> <mode> [private|public]`, verify MJOLNIRLobby's " +
    "`native/auto_state.txt` answer immediately so errors fail fast, and optionally wait until the map loads.",
  inputSchema: {
    type: "object",
    properties: {
      map: { type: "string", description: "3-letter map code (e.g. RVW, GRD, BGL, ZAN, SBX)." },
      mode: { type: "string", description: "Game mode slug (default 'slayer')." },
      visibility: { type: "string", enum: ["private", "public"], description: "Session visibility (default 'private')." },
      wait: { type: "boolean", description: "Wait until the map world and live pawn load (default true)." },
      wait_seconds: { type: "number", description: "Load timeout in seconds (default 180)." },
    },
    required: ["map"],
  },
  async run(args) {
    const code = String(args.map).trim().toUpperCase();
    const mode = String(args.mode ?? "slayer").trim();
    const visibility = args.visibility ?? "private";
    const before = readAutoState();
    const prevAt = Number(before?.at ?? 0);

    const status = bridgeStatus();
    if (status?.world && !status.world.includes("Frontend") && status.world !== "none") {
      return {
        ...text(`cannot host ${code} from inside a running match (${status.world}); quit and relaunch to the main menu first.`),
        isError: true,
      };
    }

    const cmd = `mjolnir_auto host ${code} ${mode} ${visibility}`;
    const res = await bridgeCall("console", cmd, 15_000);
    if (!res.ok) return { ...text(`${cmd} failed: ${res.body}`), isError: true };

    // Wait up to 15s for MJOLNIRLobby to write a fresh auto_state.txt entry.
    let fresh = null;
    for (let i = 0; i < 30; i++) {
      await sleep(500);
      const st = readAutoState();
      if (st && Number(st.at ?? 0) > prevAt) {
        fresh = st;
        break;
      }
    }
    if (!fresh) {
      return {
        ...text(`sent '${cmd}' (${res.body}), but auto_state.txt did not update within 15s (last: ${JSON.stringify(before)}).`),
        isError: true,
      };
    }
    if (String(fresh.result ?? "").toLowerCase().startsWith("error")) {
      return {
        ...text(`host ${code} failed: ${fresh.result}\nauto_state: ${JSON.stringify(fresh)}`),
        isError: true,
      };
    }
    if (args.wait === false) {
      return text(`hosting started (${fresh.result})\nauto_state: ${JSON.stringify(fresh)}`);
    }

    const deadline = Date.now() + (args.wait_seconds ?? 180) * 1000;
    while (Date.now() < deadline) {
      await sleep(2000);
      const st = bridgeStatus();
      const auto = readAutoState();
      if (auto && String(auto.result ?? "").toLowerCase().startsWith("error")) {
        return { ...text(`host ${code} failed during load: ${auto.result}`), isError: true };
      }
      if (
        st &&
        st.controller === "yes" &&
        st.world &&
        st.world.toUpperCase().includes(code) &&
        st.pawn &&
        st.pawn !== "none"
      ) {
        return text(`loaded ${code} (${mode}, ${visibility})\nworld: ${st.world}\npawn:  ${st.pawn}`);
      }
    }
    const st = bridgeStatus();
    return {
      ...text(`timed out waiting for ${code} to load (last world: ${st?.world ?? "unknown"}, auto_state: ${JSON.stringify(readAutoState())})`),
      isError: true,
    };
  },
});

define({
  name: "game_camera",
  description:
    "Position the in-game FlyCam (`mjolnir_camera`) cleanly in one call without mouse/keyboard input. " +
    "Coordinates are Unreal cm ([x, y, z]) and degrees ([pitch, yaw, roll]).",
  inputSchema: {
    type: "object",
    properties: {
      enabled: { type: "boolean", description: "Turn FlyCam on/off (default true)." },
      hide_body: { type: "boolean", description: "Hide local Spartan body (default true when enabled)." },
      fov: { type: "number", description: "Horizontal FOV in degrees (optional, e.g. 83 or 90)." },
      pos: { type: "array", items: { type: "number" }, minItems: 3, maxItems: 3, description: "Unreal cm [x, y, z]." },
      rot: { type: "array", items: { type: "number" }, minItems: 3, maxItems: 3, description: "Degrees [pitch, yaw, roll]." },
      settle_ms: { type: "number", description: "Pause after moving camera for texture/LOD streaming (default 800)." },
    },
  },
  async run(args) {
    const enabled = args.enabled !== false;
    const cmds = [];
    if (!enabled) {
      cmds.push("mjolnir_camera off");
    } else {
      cmds.push("mjolnir_camera on");
      if (args.hide_body !== false) cmds.push("mjolnir_camera body hide");
      else cmds.push("mjolnir_camera body show");
      if (typeof args.fov === "number") cmds.push(`mjolnir_camera fov ${args.fov}`);
      const pos = Array.isArray(args.pos) && args.pos.length === 3
        ? args.pos
        : (typeof args.x === "number" && typeof args.y === "number" && typeof args.z === "number"
            ? [args.x, args.y, args.z] : null);
      const rot = Array.isArray(args.rot) && args.rot.length === 3
        ? args.rot
        : (typeof args.pitch === "number" || typeof args.yaw === "number" || typeof args.roll === "number"
            ? [args.pitch ?? 0, args.yaw ?? 0, args.roll ?? 0] : null);
      if (pos) cmds.push(`mjolnir_camera pos ${pos[0]} ${pos[1]} ${pos[2]}`);
      if (rot) cmds.push(`mjolnir_camera rot ${rot[0]} ${rot[1]} ${rot[2]}`);
    }
    const out = [];
    for (const cmd of cmds) {
      const r = await bridgeCall("console", cmd, 10_000);
      if (!r.ok) return { ...text(`${cmd} failed: ${r.body}`), isError: true };
      out.push(`${cmd}: ${r.body}`);
    }
    if (enabled && (args.settle_ms ?? 800) > 0) await sleep(args.settle_ms ?? 800);
    return text(out.join("\n"));
  },
});

define({
  name: "game_display",
  description:
    "Set the game's window mode, or put the user's own settings back. Windowed is what screenshots need: " +
    "borderless and exclusive fullscreen both take over the display. Takes effect on the next launch.",
  inputSchema: {
    type: "object",
    properties: {
      mode: {
        type: "string",
        enum: ["windowed", "borderless", "fullscreen", "restore"],
        description: "'restore' puts back the settings as they were before the first change.",
      },
      width: { type: "number" },
      height: { type: "number" },
    },
    required: ["mode"],
  },
  async run(args) {
    if (args.mode === "restore") {
      const { file } = restoreDisplayMode();
      return text(`restored ${file} from the backup.`);
    }
    const result = setDisplayMode(args.mode, args.width, args.height);
    return text(
      `${result.file}\n${result.changed.join("\n")}\n\n` +
        `original saved to ${path.basename(result.backup)}; takes effect on the next launch.`
    );
  },
});

define({
  name: "game_quit",
  description: "Ask the selected game to close. A timeout leaves it running unless force is explicitly requested.",
  inputSchema: {
    type: "object",
    properties: { force: { type: "boolean", description: "Kill rather than asking it to close." } },
  },
  async run(args) {
    const running = await gameProcess();
    if (!running) return text("not running.");
    const force = args.force === true;
    const flags = ["/PID", String(running.pid)];
    if (force) flags.push("/F");
    // An offscreen process has no top-level window to receive WM_CLOSE.
    if (!force && bridgeStatus()) {
      const { bridge } = paths();
      const status = path.join(bridge, "input_status.txt");
      if (fs.existsSync(status) && workerReady(fs.readFileSync(status, "utf8"), running.pid)) {
        // Let go of held inputs before the game starts tearing down the simulation.
        const ack = await sendInputScript(bridge, { lines: ["off"], duration: 0 });
        if (!ack.ok) return { ...text(`Could not stop game input: ${ack.error}`), isError: true };
        testInputPid = null;
        fs.rmSync(status, { force: true });
      }
      await bridgeCall("console", "quit", 2_000, running.pid).catch(() => null);
    } else {
      await execFileAsync("taskkill", flags, { timeout: PROCESS_TIMEOUT_MS, windowsHide: true });
    }
    const deadline = Date.now() + 12_000;
    do {
      const still = await gameProcess();
      if (!still || still.pid !== running.pid) {
        return text(`closed pid ${running.pid}${force ? " (forced)" : ""}.`);
      }
      await sleep(300);
    } while (Date.now() < deadline);
    return { ...text(`The selected game (pid ${running.pid}) did not exit within 12 seconds.`), isError: true };
  },
});

define({
  name: "game_console",
  description:
    "Run a UE console command through the local PlayerController — 'stat fps', 'open <level>', cheats. " +
    "Needs a live PlayerController, so it fails at the main menu.",
  inputSchema: {
    type: "object",
    properties: { command: { type: "string", description: "The command, without a leading tilde." } },
    required: ["command"],
  },
  async run(args) {
    const result = await bridgeCall("console", args.command);
    return { content: [{ type: "text", text: result.body }], isError: !result.ok };
  },
});

define({
  name: "game_lua",
  description:
    "Evaluate Lua on the game thread and return what it printed. This is the precise way to read game " +
    "state — ammo, health, tag properties — because it reads the objects rather than the screen. " +
    "Helpers: mj.pc(), mj.pawn(), mj.world(), mj.find(class), mj.props(obj), mj.name(obj), mj.console(cmd). " +
    "UE4SS reflection is available: FindAllOf, StaticFindObject, FName. The sandbox persists between calls, " +
    "so a helper defined once stays defined.",
  inputSchema: {
    type: "object",
    properties: {
      code: { type: "string", description: "Lua source. Use print() for output; a returned value is shown too." },
      timeout_ms: { type: "number", description: "Default 15000. Raise it if a level is loading." },
    },
    required: ["code"],
  },
  async run(args) {
    const result = await bridgeCall("lua", args.code, args.timeout_ms ?? 15_000);
    return { content: [{ type: "text", text: result.body || "(no output)" }], isError: !result.ok };
  },
});

define({
  name: "game_travel",
  description:
    "Load a level with `open`. Takes a short key (a30, b30, ...) or a full /Game/... package path. " +
    "WARNING: doing this from the frontend menu crashes the game — verified 2026-07-27, access violation " +
    "a couple of minutes into the load. `open` skips the mission setup the campaign flow performs, so use " +
    "game_ui to start a mission through an available menu button and keep this for level-to-level travel once in game.",
  inputSchema: {
    type: "object",
    properties: {
      map: { type: "string", description: "Short key or full package path." },
      listen: { type: "boolean", description: "Append ?listen to host." },
      wait: { type: "boolean", description: "Wait for a PlayerController to exist afterwards (default true)." },
      force: { type: "boolean", description: "Travel from the frontend anyway, knowing it has crashed before." },
    },
    required: ["map"],
  },
  async run(args) {
    const status = bridgeStatus();
    if (status?.world?.includes("Frontend") && !args.force) {
      return {
        content: [{
          type: "text",
          text: "refusing to `open` from the frontend menu: that crashed the game on 2026-07-27. " +
            "Start a mission through the in-game menu first. Pass force:true to try anyway.",
        }],
        isError: true,
      };
    }

    const key = args.map.toLowerCase();
    let url = MAPS[key] ?? (args.map.startsWith("/") ? args.map : null);
    if (!url) {
      return {
        content: [{ type: "text", text: `unknown map '${args.map}'. Known keys: ${Object.keys(MAPS).join(", ")}` }],
        isError: true,
      };
    }
    if (args.listen) url += "?listen";

    const result = await bridgeCall("console", `open ${url}`);
    if (!result.ok) return { content: [{ type: "text", text: result.body }], isError: true };
    if (args.wait === false) return text(result.body);

    // A travel tears down the world and builds a new one; the game thread is
    // unresponsive throughout, so poll the heartbeat rather than the bridge.
    const deadline = Date.now() + 180_000;
    await sleep(3000);
    while (Date.now() < deadline) {
      const status = bridgeStatus();
      if (status && status.controller === "yes" && status.world.toLowerCase().includes(key)) {
        return text(`${result.body}\n\narrived: world ${status.world}, pawn ${status.pawn}`);
      }
      await sleep(2000);
    }
    return text(`${result.body}\n\nstill loading after 180s; check game_status.`);
  },
});

define({
  name: "game_ui",
  description:
    "Read a live widget or activate a named control through MJOLNIRBridge, even when rendering offscreen. " +
    "Read first to see the available actions or button labels. For menu and dialog, press requires an exact " +
    "visible label. Use title start, menu back, or scoreboard show/hide. Read scoreboard for player markers, " +
    "names, scores, kills, assists and deaths. Postgame standings also include medals. " +
    "Open a postgame tab, then read postgame to inspect the displayed rows. No cursor or focus changes.",
  inputSchema: {
    type: "object",
    properties: {
      screen: { type: "string", enum: uiScreens },
      action: { type: "string", enum: uiActions, description: "Defaults to read." },
      label: { type: "string", description: "Exact button text for press." },
    },
    required: ["screen"],
    additionalProperties: false,
  },
  async run(args) {
    const payload = uiRequest(args);
    const running = await gameProcess();
    if (!running) return { ...text("The selected game is not running."), isError: true };
    const hung = hungThreadError("ui");
    if (hung) return hung;
    const result = await bridgeCall("ui", payload, 15_000, running.pid);
    return { ...text(result.body), isError: !result.ok };
  },
});

define({
  name: "game_screenshot",
  description:
    "Photograph the game window. Use it to see what is on screen — menus, HUD, whether a weapon looks right. " +
    "For numbers, prefer game_lua: reflection is exact where pixels are not.",
  inputSchema: {
    type: "object",
    properties: {
      max_width: {
        type: "number",
        description:
          "Downscale to this width, default 800. Cost scales with area, so doubling the width " +
          "quadruples the tokens; raise it only when reading small text off the HUD.",
      },
      background_only: { type: "boolean", const: true, description: "Only capture a readable game window. Offscreen games use game_ui." },
      no_focus: { type: "boolean", const: true, description: "Always true. Kept for older clients." },
    },
  },
  async run(args) {
    const running = await gameProcess();
    if (!running) return { content: [{ type: "text", text: "the game is not running." }], isError: true };

    const hung = hungThreadError("capture");
    if (hung) return hung;

    if (args.foreground || args.background_only === false || args.no_focus === false) {
      return { ...text("Desktop capture is disabled. Use game_ui to inspect an offscreen game."), isError: true };
    }
    const maxWidth = args.max_width ?? 800;
    let result = await inProcessCapture({ maxWidth });
    if (!result) {
      fs.mkdirSync(SCRATCH, { recursive: true });
      const file = path.join(SCRATCH, `shot-${Date.now()}.png`);
      result = await powershell(CAPTURE_SCRIPT, [
        "-ProcessId", String(running.pid), "-OutFile", file, "-MaxWidth", String(maxWidth), "-BackgroundOnly",
      ]);
    }
    if (!result.ok) return { ...text(`capture failed: ${result.error}. For offscreen tests use game_ui.`), isError: true };

    const note = `${result.method}, ${result.source} -> ${result.width}x${result.height}` +
      (result.blank ? " — the frame came back blank, which usually means exclusive fullscreen; relaunch windowed" : "");
    return {
      content: [
        { type: "text", text: note },
        { type: "image", data: fs.readFileSync(result.path).toString("base64"), mimeType: "image/png" },
      ],
    };
  },
});

// The test input DLL's worker, started if it is not running. Returns an error
// for the caller, or null. Never falls back to SendInput: that would take the
// user's mouse and keyboard without being asked to.
let testInputPid = null;
let testInputCounts = { reads: 0, delivered: 0 };

async function enableTestInput(pid) {
  if (testInputPid === pid) return null;
  const { bridge, testInputDll } = paths();
  if (!fs.existsSync(testInputDll)) {
    return `${testInputDll} is not installed. Run native/test_input/build.ps1, then scripts/install-bridge.ps1 ` +
      "with the game closed.";
  }
  const status = path.join(bridge, "input_status.txt");
  if (fs.existsSync(status) && workerReady(fs.readFileSync(status, "utf8"), pid)) {
    testInputPid = pid;
    testInputCounts = { reads: 0, delivered: 0 };
    return null;
  }
  fs.rmSync(status, { force: true });
  const dll = testInputDll.replaceAll("\\", "/");
  const reply = await bridgeCall(
    "lua",
    `local enable, err = package.loadlib([[${dll}]], "mjolnir_test_input_enable")\n` +
      `if not enable then error(err) end\nenable()`
  );
  if (!reply.ok) return `could not load the test input DLL: ${reply.body}`;
  // A worker that was already running has no news; a new one scans the exe.
  const deadline = Date.now() + 3_000;
  while (Date.now() < deadline) {
    if (fs.existsSync(status)) {
      const line = fs.readFileSync(status, "utf8").trim();
      if (!line.startsWith("ok")) return `the test input DLL refused: ${line}`;
      testInputPid = pid;
      testInputCounts = { reads: 0, delivered: 0 };
      return null;
    }
    await sleep(20);
  }
  // An older worker may already be running and only report on startup.
  // Let its acknowledgment confirm delivery before caching this pid.
  testInputCounts = { reads: 0, delivered: 0 };
  return null;
}

async function inGameInput(steps, gapMs, pid) {
  let script;
  try {
    script = toScript(steps, gapMs);
  } catch (error) {
    return { content: [{ type: "text", text: `input failed: ${error.message}` }], isError: true };
  }
  const refused = await enableTestInput(pid);
  if (refused) return { content: [{ type: "text", text: `input failed: ${refused}` }], isError: true };

  const ack = await sendInputScript(paths().bridge, script);
  if (!ack.ok) return { ...text(`input failed: ${ack.error}`), isError: true };
  testInputPid = pid;
  const reads = ack.reads - testInputCounts.reads;
  const delivered = ack.delivered - testInputCounts.delivered;
  testInputCounts = ack;
  return text(`${script.done.join("\n")}\nsimulation reads since last report: ${reads}, carrying our input: ${delivered}`);
}

// Shared by the developer Bridge and isolated tests with an already started worker.
export async function sendInputScript(bridge, script) {
  const ackFile = path.join(bridge, "input_ack.txt");
  const id = Date.now() % 1_000_000_000;
  fs.rmSync(ackFile, { force: true });
  const temporary = path.join(bridge, `input_cmd.${id}.tmp`);
  await publishRequestFile(temporary, path.join(bridge, "input_cmd.txt"),
    [`id ${id}`, ...script.lines, ""].join("\n"));

  const deadline = Date.now() + script.duration + 5_000;
  while (Date.now() < deadline) {
    const ack = fs.existsSync(ackFile) ? parseAck(fs.readFileSync(ackFile, "utf8"), id) : null;
    if (ack) return ack;
    await sleep(20);
  }
  return { ok: false, error: "the test input worker did not answer. Is the game still running?" };
}

define({
  name: "game_input",
  description:
    "Drive the player: keys, mouse buttons and look reach the simulation from inside the game, with no OS " +
    "input and no focus change, so the game can sit in the background and the desktop's mouse and keyboard " +
    "are untouched. Reaches the player only, not menus. Needs mjolnir_test_input.dll in the bridge mod. " +
    "Steps: {key:'E',hold:800}, {key:'Shift',down:true}, {key:'Shift',up:true}, {mouse:'left',hold:60}, " +
    "{mouse:'left',down:true}, {move:[dx,dy]} (mouse counts), {release:true} (everything up), {wait:500}. " +
    "The reply counts the simulation's reads during the call: zero means no simulation is running, or the " +
    "hook is not on the object it reads. For menus and dialogs use game_ui.",
  inputSchema: {
    type: "object",
    properties: {
      steps: {
        type: "array",
        description: "Ordered input steps.",
        items: { type: "object" },
      },
      gap_ms: { type: "number", description: "Pause between steps, default 60." },
      method: {
        type: "string",
        enum: ["game"],
        description: "Only in-game input is supported.",
      },
    },
    required: ["steps"],
  },
  async run(args) {
    if (args.method !== undefined && args.method !== "game") {
      return { ...text("Desktop input is disabled. Use game_input for play or game_ui for menus."), isError: true };
    }
    const running = await gameProcess();
    if (!running) return { ...text("The selected game is not running."), isError: true };
    const hung = hungThreadError("input");
    if (hung) return hung;
    return inGameInput(args.steps, args.gap_ms ?? 60, running.pid);
  },
});

define({
  name: "game_log",
  description: "Tail UE4SS.log — mod load failures, Lua errors, and anything a mod printed.",
  inputSchema: {
    type: "object",
    properties: {
      lines: { type: "number", description: "How many lines from the end, default 60." },
      filter: { type: "string", description: "Only lines containing this substring." },
    },
  },
  async run(args) {
    const file = paths().ue4ssLog;
    if (!fs.existsSync(file)) return { content: [{ type: "text", text: `no log at ${file}` }], isError: true };
    let lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
    if (args.filter) lines = lines.filter((line) => line.includes(args.filter));
    return text(lines.slice(-(args.lines ?? 60)).join("\n") || "(nothing matched)");
  },
});

// ─────────────────────────────────────────────────────────────────────────────
// The Master Chief Collection, for side-by-side comparison
// ─────────────────────────────────────────────────────────────────────────────
//
// MCC's Halo 3 is only read: its camera comes out of process memory through
// `mjolnir live mcc` (crates/blam-live/src/mcc.rs), and its window is
// captured like ours. Nothing is written into MCC. Run MCC with anti-cheat off.

const MCC_PROCESS = "MCC-Win64-Shipping";
const REPO = path.resolve(HERE, "..", "..", "..");
// MCC's horizontal field of view (MCC default settings, 1.94 aspect), measured
// on Guardian by scaling our frame until its edges best matched MCC's
// (docs/game_automation.md).
const MCC_FOV = 83;

function mjolnirCli() {
  const candidates = [process.env.MJOLNIR_CLI, path.join(REPO, "target", "release", "mjolnir.exe"),
    path.join(REPO, "target", "debug", "mjolnir.exe")].filter(Boolean);
  const found = candidates.find((file) => fs.existsSync(file));
  if (!found) throw new Error("mjolnir.exe not found: cargo build -p blam-cli --release, or set MJOLNIR_CLI.");
  return found;
}

async function mccPose() {
  const { stdout } = await execFileAsync(mjolnirCli(), ["live", "mcc"], { timeout: 30_000 });
  return JSON.parse(stdout.trim());
}

async function capture(processName, maxWidth, tag) {
  let target = ["-ProcessName", processName];
  if (processName === PROCESS_NAME) {
    const game = await gameProcess();
    if (!game) throw new Error("The selected game is not running.");
    target = ["-ProcessId", String(game.pid)];
    const inProc = await inProcessCapture({ maxWidth });
    if (inProc?.ok) {
      return { type: "image", data: fs.readFileSync(inProc.path).toString("base64"), mimeType: "image/png" };
    }
  }
  fs.mkdirSync(SCRATCH, { recursive: true });
  const file = path.join(SCRATCH, `${tag}-${Date.now()}.png`);
  const result = await powershell(CAPTURE_SCRIPT, [...target, "-OutFile", file, "-MaxWidth", String(maxWidth), "-BackgroundOnly"]);
  if (!result.ok) throw new Error(`${processName} capture failed: ${result.error}`);
  return { type: "image", data: fs.readFileSync(result.path).toString("base64"), mimeType: "image/png" };
}

define({
  name: "mcc_pose",
  description:
    "Where MCC's Halo 3 or Halo 4 player/held camera stands and looks, read from MCC's memory: Halo world units (eye, look, origin), " +
    "the same pose in Unreal units for our FlyCam (pos in cm, pitch and yaw in degrees), and FOV (setting, vertical, unreal_hfov). " +
    "A Halo 3 or Halo 4 game must be running in MCC, with the player alive.",
  inputSchema: { type: "object", properties: {} },
  async run() {
    return text(JSON.stringify(await mccPose(), null, 1));
  },
});

define({
  name: "mcc_camera",
  description:
    "Drive MCC's Halo 3 or Halo 4 camera from saved MJOLNIRFlyCam shots (--map/--shots-file/--shot/--list-shots/--save-shot), " +
    "Unreal FlyCam coordinates (ue_pos, ue_yaw, ue_pitch, ue_fov), or Halo world coordinates (goto, yaw, pitch, fov, vfov), " +
    "with hold/release control.",
  inputSchema: {
    type: "object",
    properties: {
      map: { type: "string", description: "Campaign Evolved map code (e.g. RVW, V4H, ZAN) for MJOLNIR_FlyCam_shots_<MAP>.json." },
      shots_file: { type: "string", description: "Explicit path to a MJOLNIRFlyCam shots JSON file." },
      shot: { type: ["string", "number"], description: "Saved shot number or name to hold MCC's camera at (moves pose + FOV)." },
      list_shots: { type: "boolean", description: "List saved shots in both Unreal and Halo coordinates without attaching." },
      save_shot: { type: ["string", "number"], description: "Save MCC's current view and FOV into the shots JSON as this number or name." },
      ue_pos: { type: "array", items: { type: "number" }, description: "Unreal FlyCam position [x, y, z] in centimetres." },
      ue_yaw: { type: "number", description: "Unreal FlyCam yaw in degrees." },
      ue_pitch: { type: "number", description: "Unreal FlyCam pitch in degrees." },
      ue_fov: { type: "number", description: "Unreal horizontal FOV in degrees (converted using aspect)." },
      goto: { type: "array", items: { type: "number" }, description: "Halo world coordinates [x, y, z]." },
      yaw: { type: "number", description: "Halo yaw in degrees." },
      pitch: { type: "number", description: "Halo pitch in degrees." },
      fov: { type: "number", description: "MCC FOV setting in degrees." },
      vfov: { type: "number", description: "Target rendered vertical FOV in degrees." },
      aspect: { type: "number", description: "Viewport aspect ratio (default 16/9)." },
      delta: { type: "array", items: { type: "number" }, description: "Conversion Halo world-unit delta [dx, dy, dz]." },
      transform: { type: "string", description: "Path to *.sbsp.transform.json supplying delta." },
      hold: { type: "boolean", description: "Hold a still detached camera with no HUD/gun." },
      release: { type: "boolean", description: "Release held camera and restore HUD." },
    },
  },
  async run(args) {
    const cliArgs = ["live", "mcc"];
    if (args.map != null) cliArgs.push("--map", String(args.map));
    if (args.shots_file != null) cliArgs.push("--shots-file", String(args.shots_file));
    if (args.shot != null) cliArgs.push("--shot", String(args.shot));
    if (args.list_shots) cliArgs.push("--list-shots");
    if (args.save_shot != null) cliArgs.push("--save-shot", String(args.save_shot));
    if (Array.isArray(args.ue_pos) && args.ue_pos.length === 3) cliArgs.push("--ue-pos", ...args.ue_pos.map(String));
    if (args.ue_yaw != null) cliArgs.push("--ue-yaw", String(args.ue_yaw));
    if (args.ue_pitch != null) cliArgs.push("--ue-pitch", String(args.ue_pitch));
    if (args.ue_fov != null) cliArgs.push("--ue-fov", String(args.ue_fov));
    if (Array.isArray(args.goto) && args.goto.length === 3) cliArgs.push("--goto", ...args.goto.map(String));
    if (args.yaw != null) cliArgs.push("--yaw", String(args.yaw));
    if (args.pitch != null) cliArgs.push("--pitch", String(args.pitch));
    if (args.fov != null) cliArgs.push("--fov", String(args.fov));
    if (args.vfov != null) cliArgs.push("--vfov", String(args.vfov));
    if (args.aspect != null) cliArgs.push("--aspect", String(args.aspect));
    if (Array.isArray(args.delta) && args.delta.length === 3) cliArgs.push("--delta", ...args.delta.map(String));
    if (args.transform != null) cliArgs.push("--transform", String(args.transform));
    if (args.hold) cliArgs.push("--hold");
    if (args.release) cliArgs.push("--release");
    const { stdout } = await execFileAsync(mjolnirCli(), cliArgs, { timeout: 30_000 });
    return text(stdout.trim());
  },
});

define({
  name: "mcc_screenshot",
  description: "Photograph MCC's window, without touching its input or memory.",
  inputSchema: {
    type: "object",
    properties: { max_width: { type: "number", description: "Downscale to this width, default 800." } },
  },
  async run(args) {
    return { content: [await capture(MCC_PROCESS, args.max_width ?? 800, "mcc")] };
  },
});

define({
  name: "match_view",
  description:
    "Compare a converted Halo 3 or Halo 4 map with MCC from the same spot: reads MCC's camera, puts our FlyCam there " +
    "(body hidden, matching horizontal field of view), and returns our frame then MCC's. Both games must be in the same map; " +
    "walk MCC's player or hold MCC's camera at the spot to compare. Our game must be in a match (the FlyCam needs a pawn). " +
    "Near objects only line up when both run the same map variant: Forge variants move the blocks.",
  inputSchema: {
    type: "object",
    properties: {
      fov: { type: "number", description: `Override our horizontal FOV (defaults to MCC pose's converted unreal_hfov, else ${MCC_FOV}).` },
      max_width: { type: "number", description: "Width of each frame, default 800." },
      settle_ms: { type: "number", description: "Wait after moving the camera, default 2500 (streaming)." },
    },
  },
  async run(args) {
    const pose = await mccPose();
    const [x, y, z] = pose.unreal.pos;
    const hfov = args.fov ?? pose.fov?.unreal_hfov ?? MCC_FOV;
    for (const command of ["mjolnir_camera on", "mjolnir_camera body hide", `mjolnir_camera fov ${hfov}`,
      `mjolnir_camera pos ${x} ${y} ${z}`, `mjolnir_camera rot ${pose.unreal.pitch} ${pose.unreal.yaw} 0`]) {
      const result = await bridgeCall("console", command);
      if (!result.ok) throw new Error(`${command}: ${result.body}`);
    }
    await sleep(args.settle_ms ?? 2500);
    const width = args.max_width ?? 800;
    return {
      content: [
        { type: "text", text: `MCC pose ${JSON.stringify(pose)}\nfirst image: ours; second: MCC` },
        await capture(PROCESS_NAME, width, "ours"),
        await capture(MCC_PROCESS, width, "mcc"),
      ],
    };
  },
});

define({
  name: "game_sim_sync",
  description:
    "Capture a LiveWorldSnapshot (actors/machines/triggers in Halo wu + UE cm) from the running game or push SyncCommand updates via UE4SS.",
  inputSchema: {
    type: "object",
    properties: {
      origin_wu: {
        type: "array",
        items: { type: "number" },
        description: "Optional [x, y, z] world origin in Halo world units (default [0,0,0]).",
      },
      commands: {
        type: "array",
        description: "Optional SyncCommand list to apply inside UE5.",
      },
    },
  },
  async run(args) {
    const running = await gameProcess();
    if (!running) {
      return { content: [{ type: "text", text: "the game is not running." }], isError: true };
    }
    const callFn = async (name, params) => callTool(name, params);
    const originWu = Array.isArray(args.origin_wu) && args.origin_wu.length === 3 ? args.origin_wu : [0, 0, 0];
    if (Array.isArray(args.commands) && args.commands.length > 0) {
      const pushRes = await pushSimSyncCommands(callFn, args.commands, { originWu });
      return text(JSON.stringify(pushRes, null, 2));
    }
    const snapshot = await captureLiveSimSnapshot(callFn, { originWu });
    return text(JSON.stringify(snapshot, null, 2));
  },
});

/** Run a tool by name. Errors come back as a result, not a throw. */
export async function callTool(name, args = {}) {
  const tool = TOOLS.find((candidate) => candidate.name === name);
  if (!tool) {
    return {
      content: [{ type: "text", text: `unknown tool '${name}'. Known: ${TOOLS.map((t) => t.name).join(", ")}` }],
      isError: true,
    };
  }
  try {
    return await tool.run(args);
  } catch (error) {
    // A failed call is a result to read and react to, not a stack trace.
    return { content: [{ type: "text", text: String(error.message ?? error) }], isError: true };
  }
}

export { INSTALL, paths, setInstall, bridgeCall, bridgeStatus, gameProcess, log, publishRequestFile };
