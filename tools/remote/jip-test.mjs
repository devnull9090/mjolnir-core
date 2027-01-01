#!/usr/bin/env node
//
// The two-PC join-in-progress test, with nobody at either PC.
//
// PC 1 is this machine (driven through tools/mcp/game, the MCP server's own
// code), PC 2 runs tools/remote/mjolnir-agent.ps1 (agent 17 for offscreen restarts). Both
// games need MJOLNIRLobby with `mjolnir_auto` and the MJOLNIR bridge, and PC 1
// needs native\join_in_progress.txt = 1.
//
//   node tools/remote/jip-test.mjs [--restart] [--map BGL] [--mode slayer] [--wait 15]
//
//   --restart   close and start both games first (sign-in included)
//   --map/mode  what PC 1 hosts (an installed map's code and a game type)
//   --wait      seconds of match before PC 2 joins
//   --shots     also capture the joiner's window when the game is already windowed
//   --leave     then PC 2 leaves: PC 1's match must go on (the host alone)
//   --arena     with --leave: diff PC 1's game state around the leave
//
// Steps: sign both in with the title widget,
// PC 1 lists the game publicly and starts it, PC 2 joins it from the hub list
// once it is under way, then the test waits for PC 2 to fade in and for PC 1
// to give the joiner a biped (tools/remote/blam-players.py). Exit code 0 when
// the joiner spawned.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { execFileSync } from "node:child_process";
import { commands as pc2, autoState as pc2AutoFile, SIGN_IN_FALLBACK_MS, SIGN_IN_LUA, useTarget } from "./remote.mjs";
import { callTool, bridgeCall, bridgeStatus, paths } from "../mcp/game/game.mjs";

const args = process.argv.slice(2);
const pcFlag = args.indexOf("--pc");
if (pcFlag >= 0) useTarget(args.splice(pcFlag, 2)[1]);
const flag = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const RESTART = args.includes("--restart");
const MAP = flag("map", "BGL");
const MODE = flag("mode", "slayer");
const JOIN_AFTER = Number(flag("wait", "15")) * 1000;
const LEAVE = args.includes("--leave");
const ARENA = args.includes("--arena");

const HERE = path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"));
const started = Date.now();
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const say = (text) => {
  const s = Math.round((Date.now() - started) / 1000);
  console.log(`[${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}] ${text}`);
};

async function waitFor(what, test, timeoutMs, everyMs = 1000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    let value;
    try {
      value = await test();
    } catch {
      value = null;
    }
    if (value) return value;
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await sleep(everyMs);
  }
}

// --- PC 1 (this machine) -----------------------------------------------------

const pc1File = (rel) => path.join(paths().mods, "MJOLNIRLobby", "native", rel);

function readState(text) {
  return Object.fromEntries(text.split(/\r?\n/).filter(Boolean).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));
}

const pc1 = {
  name: "PC 1",
  async auto(...words) {
    const file = pc1File("auto_state.txt");
    const before = fs.existsSync(file) ? readState(fs.readFileSync(file, "utf8")).at : "0";
    const r = await bridgeCall("console", `mjolnir_auto ${words.join(" ")}`.trim());
    if (!r.ok) throw new Error(r.body);
    return waitFor("PC 1's mjolnir_auto answer", () => {
      const state = fs.existsSync(file) ? readState(fs.readFileSync(file, "utf8")) : null;
      return state && state.at !== before ? state : null;
    }, 10000, 250);
  },
  title: () => bridgeCall("lua", SIGN_IN_LUA),
  async restart() {
    await callTool("game_quit", { force: true });
    await sleep(6000);
    const hasEac = fs.existsSync(path.join(paths().install, "start_protected_game.exe"));
    const r = await callTool("game_launch", hasEac ? { via: "exe", noeac: true } : {});
    if (r.isError) throw new Error(r.content?.[0]?.text);
  },
  log() {
    const file = pc1File("fireteam.log");
    return fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
  },
};

// --- PC 2 (the agent) ----------------------------------------------------------

const pc2Side = {
  name: "PC 2",
  async auto(...words) {
    return JSON.parse(await pc2.auto(...words));
  },
  title: () => pc2.lua(SIGN_IN_LUA),
  async restart() {
    await pc2.quit("--force");
    await sleep(6000);
    await waitFor("PC 2's game to start", async () => JSON.parse(await pc2.launch()).ok || null, 60000, 3000);
    await waitFor("PC 2's bridge", async () => JSON.parse(await pc2.status()).bridge?.controller === "yes", 180000, 3000);
  },
  async log() {
    return pc2.get("ue4ss", "Mods/MJOLNIRLobby/native/fireteam.log");
  },
};

// --- Steps -------------------------------------------------------------------

async function waitShaders(side) {
  for (let w = 0; w < 300; w += 5) {
    const code = "local s = FindFirstOf('MeteoriteInstallPSOProgressSubsystem'); return (s and s:IsValid() and tonumber(s.PSOProgress)) or 0";
    const res = side === pc1
      ? (await bridgeCall("lua", code, 5000).catch(() => null))?.body ?? "0"
      : await pc2.lua(code, 5000).catch(() => "0");
    const val = Number(res.match(/=\s*(-?\d+)/)?.[1] ?? "0");
    if (!Number.isFinite(val) || val <= 0) return;
    await sleep(5000);
  }
}

async function signIn(side) {
  const started = Date.now();
  const state = await waitFor(`${side.name} to sign in`, async () => {
    const state = await side.auto("state");
    if (state.signed_in === "1") return state;
    // Give MJOLNIRLobby time to sign in, then target only the live title widget.
    if (Date.now() - started < SIGN_IN_FALLBACK_MS) return null;
    say(`${side.name}: at the title screen; pressing start`);
    await side.title();
    await sleep(4000);
    return null;
  }, 120000, 2000);
  await waitShaders(side);
  return state;
}

async function main() {
  say(`join in progress: PC 1 hosts ${MAP} ${MODE}, PC 2 joins ${JOIN_AFTER / 1000} s in`);
  // Lobby lines before the restart are the old game's. Without --restart,
  // PC 2 may have signed in (and made its lobby) before the run: read it all.
  const pc2Mark = RESTART ? (await pc2Side.log()).length : 0;
  if (RESTART) {
    say("restarting both games");
    await Promise.all([pc1.restart(), pc2Side.restart()]);
  }
  const [host, joiner] = await Promise.all([signIn(pc1), signIn(pc2Side)]);
  say(`signed in: PC 1 ${host.name} (${host.world}), PC 2 ${joiner.name} (${joiner.world})`);
  if (joiner.frontend !== "1") throw new Error("PC 2 is in a match; leave it first (or --restart)");
  // A join waits for the joiner's own PlayFab lobby, made ~30 s after sign-in
  // (a join sent sooner sat for 79 s, 2026-10-03).
  await waitFor("PC 2's lobby", async () => {
    const lines = (await pc2Side.log()).slice(pc2Mark).split("\n");
    const signedInAt = lines.findLastIndex((l) => /lobby: (created|left)/.test(l));
    return signedInAt >= 0 && lines[signedInAt].includes("lobby: created") ? true : null;
  }, 90000, 2000);
  say("PC 2: its lobby is up");

  const hosting = await pc1.auto("host", MAP, MODE, "public");
  say(`PC 1: ${hosting.result}`);
  if (!hosting.result?.startsWith("hosting")) throw new Error("PC 1 did not start hosting");
  // While a map loads, ask the game nothing: polling mjolnir_auto through the
  // travel went with PC 1's game dying at map load (2026-10-03). The bridge's
  // heartbeat file says where it is without touching the game thread.
  await sleep(10000);
  await waitFor("PC 1's match", () => {
    const beat = bridgeStatus();
    return beat && beat.world?.includes(`/${MAP}/`) && /MeteoritePawn/.test(beat.pawn ?? "") ? beat : null;
  }, 120000, 2000);
  say(`PC 1: in the match; PC 2 joins in ${JOIN_AFTER / 1000} s`);
  await sleep(JOIN_AFTER);

  const pc1LogStart = pc1.log().length;
  const pc2LogStart = (await pc2Side.log()).length;
  const join = await pc2Side.auto("join", host.name);
  say(`PC 2: ${join.result}`);
  const joined = await waitFor("PC 2's join", async () => {
    const s = await pc2AutoFile();
    return /^(joined|error)/.test(s?.result ?? "") ? s : null;
  }, 30000, 1000);
  say(`PC 2: ${joined.result}`);
  if (joined.result.startsWith("error")) throw new Error(joined.result);

  const injected = await waitFor("PC 1 to put the joiner in its game", () => {
    // CU4 injects the player from the lobby; CU5's simulation adds the peer itself.
    const line = pc1.log().slice(pc1LogStart).split("\n").find((l) =>
      /inject: player \d+ .* created|inject: machines .*players .*\b1@1\b/.test(l)
    );
    return line ?? null;
  }, 90000, 1000);
  say(`PC 1: ${injected.trim()}`);
  const faded = await waitFor("PC 2 to reach the match", async () => {
    const log = (await pc2Side.log()).slice(pc2LogStart);
    const line = log.split("\n").find((l) => l.includes("the host has put this machine in its game"));
    if (line) return line;
    const beat = JSON.parse(await pc2.status()).bridge;
    return beat?.world?.includes(`/${MAP}/`) && /MeteoritePawn/.test(beat.pawn ?? "") ? `in ${beat.world}` : null;
  }, 120000, 2000);
  say(`PC 2: ${faded.trim()}`);

  // CU5's native join does not set the "joined in progress" flag the CU4
  // injection did: the joiner is the player on another machine with a unit.
  const readPlayers = () => JSON.parse(execFileSync("python", [path.join(HERE, "blam-players.py"), "--json"], { encoding: "utf8" }));
  const spawned = await waitFor("PC 1 to give the joiner a biped", () => {
    const out = readPlayers();
    return (out.players ?? []).find((p) => p.machine > 0 && p.unit !== -1) ?? null;
  }, 60000, 2000).catch((e) => {
    let seen = "unreadable";
    try {
      seen = JSON.stringify(readPlayers().players ?? []);
    } catch {}
    throw new Error(`${e.message}; the players: ${seen}`);
  });
  say(`PC 1: joiner player ${spawned.index} has a biped (flags ${spawned.flags.toString(16)})`);
  // A private developer copy can render without any desktop window.
  if (args.includes("--shots")) {
    for (const wait of [2000, 4000]) {
      await sleep(wait);
      const file = path.join(os.tmpdir(), `jip-pc2-${Date.now()}.png`);
      await pc2.shot(file).then(() => say(`PC 2: screenshot ${file}`), (e) => say(`PC 2: no screenshot (${e.message})`));
    }
  } else {
    await pc2.ui("scoreboard", "show");
    try {
      for (const delay of [2000, 4000]) {
        await sleep(delay);
        say(`Joiner's live scoreboard\n${await pc2.ui("scoreboard")}`);
      }
    } finally {
      await pc2.ui("scoreboard", "hide");
    }
  }
  const beat = JSON.parse(await pc2.status()).bridge ?? {};
  say(`PC 2: ${beat.world}, ${beat.pawn}`);
  say("PASS: the joiner is in the match");
  // The anti-cheat check fires ~2-4 s after joining: both must stay past its 10 s window.
  await sleep(12000);
  const stay = JSON.parse(await pc2.status()).bridge ?? {};
  const hostStay = bridgeStatus();
  if (!stay.world?.includes(`/${MAP}/`) || !hostStay?.world?.includes(`/${MAP}/`)) {
    throw new Error(`the join did not hold: PC 1 ${hostStay?.world}, PC 2 ${stay.world}`);
  }
  say("PASS: both stay in the match past the anti-cheat window");
  if (LEAVE) await leave();
  if (args.includes("--host")) await hostActions(host.name, joiner.name);
}

/** PC 2 leaves the way its pause menu does (BlamCampaignFlowGameSubsystem
 *  LeaveGame); PC 1 must stay in its match. --arena snapshots PC 1's game
 *  state before and after (tools/remote/blam-arena.py) and prints the diff,
 *  with MJOLNIRHud's hold_match.txt keeping a finished match in place. */
async function leave() {
  const arena = (...a) => execFileSync("python", [path.join(HERE, "blam-arena.py"), ...a], { encoding: "utf8" });
  const ue4ssLog = path.join(paths().ue4ss, "UE4SS.log");
  const ue4ssStart = fs.statSync(ue4ssLog).size;
  const logStart = pc1.log().length;
  if (ARENA) {
    say(arena("snap", "a1").trim());
    await sleep(2000);
    say(arena("snap", "a2").trim());
  }
  // A hardware write watch on the field a finished game sets (G+0x1ebcc, from
  // a --arena diff), logged by PC 1's lobby DLL as "watch:" lines.
  fs.writeFileSync(pc1File("watch_write.txt"), `${flag("watch", "1ebcc")} 1\n`);
  const dll = pc1File("mjolnir_lobby.dll").split(path.sep).join("/");
  await bridgeCall("lua", `local fn = package.loadlib([[${dll}]], "mjolnir_sim_watch_write") print(fn and pcall(fn))`);
  const pc2LogStart = (await pc2Side.log()).length;
  say("PC 2: leaving the game (LeaveGame)");
  try {
    await pc2.lua('local s = FindFirstOf("BlamGameFlowSubsystem") if not (s and s:IsValid()) then s = FindFirstOf("BlamCampaignFlowGameSubsystem") end s:LeaveGame()');
  } catch {
    // The bridge does not answer while the game leaves.
  }
  const inFrontend = await waitFor("PC 2 to reach the frontend", async () => {
    try {
      const beat = JSON.parse(await pc2.status()).bridge;
      return beat?.world?.includes("Frontend") || null;
    } catch {
      return null;
    }
  }, 60000, 2000).catch(() => null);
  if (!inFrontend) throw new Error("PC 2 did not leave the match");
  const leftAt = (await pc2Side.log()).slice(pc2LogStart).split("\n").findLast((l) => l.includes("session: LeaveSession asked"));
  if (!leftAt) throw new Error("PC 2's LeaveGame did not call LeaveSession");
  say(`PC 2: ${leftAt.trim()}`);
  const newLines = () => fs.readFileSync(ue4ssLog, "utf8").slice(ue4ssStart).split("\n");
  await waitFor("PC 1 to see the joiner leave", () => newLines().some((l) => l.includes("incident player_quit")) || null, 60000, 250)
    .catch(() => say("PC 1 never logged player_quit"));
  if (ARENA) {
    // At once: the engine takes a finished game back to the frontend 8 s on.
    say(arena("snap", "b").trim());
    const out = path.join(os.tmpdir(), "blam-arena-diff.txt");
    fs.writeFileSync(out, arena("diff", "a1", "a2", "b", "--max", "100000"));
    say(`diff: ${out}`);
  }
  await sleep(8000);
  const beat = bridgeStatus();
  const native = pc1.log().slice(logStart).split("\n").filter((l) => /watch:|inject:/.test(l));
  const incidents = newLines().filter((l) => /incident (player_quit|game_over)|game over|the match is over|hold_match/.test(l));
  for (const l of [...native, ...incidents]) say(`PC 1: ${l.trim()}`);
  const over = incidents.some((l) => l.includes("incident game_over"));
  const still = beat && beat.world?.includes(`/${MAP}/`) && /MeteoritePawn/.test(beat.pawn ?? "");
  if (over || !still) throw new Error(`PC 1's match ended when the joiner left (${over ? "game_over" : beat?.world})`);
  say("PASS: PC 1 plays on alone after the joiner left");
}

/** The host menu's actions, through mjolnir_auto (the same functions its
 *  buttons call): kick, rejoin, ban, a banned rejoin, unban, end game. */
async function hostActions(hostName, joinerName) {
  const pc2World = async () => JSON.parse(await pc2.status()).bridge?.world ?? "";
  const pc1InMatch = () => {
    const beat = bridgeStatus();
    return beat && beat.world?.includes(`/${MAP}/`) && /MeteoritePawn/.test(beat.pawn ?? "");
  };
  const pc1Responding = () => execFileSync("powershell", ["-NoProfile", "-Command", "(Get-Process HaloCampaignEvolved).Responding"], { encoding: "utf8" }).trim() === "True";
  const toFrontend = (what) => waitFor(what, async () => (await pc2World()).includes("Frontend") || null, 60000, 2000);
  const toMatch = (what) => waitFor(what, async () => (await pc2World()).includes(`/${MAP}/`) || null, 120000, 2000);
  const who = joinerName.split(/\s/)[0];

  say(`host: ${(await pc1.auto("kick", who)).result}`);
  await toFrontend("PC 2 to be sent back by the kick");
  if (!pc1Responding() || !pc1InMatch()) throw new Error("PC 1 left its match or stopped responding after the kick");
  say("PASS: kick (PC 2 at its menu, PC 1 plays on)");

  // The host holds a kicked player's old connection for a while: a rejoin
  // 12 s on was dropped, one 2 min on worked (2026-10-03).
  await sleep(30000);
  say(`PC 2: ${(await pc2Side.auto("join", hostName)).result}`);
  await toMatch("PC 2 to rejoin after the kick");
  say("PASS: rejoin after a kick");

  await sleep(5000);
  say(`host: ${(await pc1.auto("ban", who)).result}`);
  await toFrontend("PC 2 to be sent back by the ban");
  say("PASS: ban");

  await sleep(30000);
  say(`PC 2: ${(await pc2Side.auto("join", hostName)).result} (banned)`);
  await waitFor("PC 2 to reach the match", async () => (await pc2World()).includes(`/${MAP}/`) || null, 120000, 2000).catch(() => null);
  await toFrontend("the banned PC 2 to be sent back");
  say("PASS: a banned player is sent back when they join");
  say(`host: ${(await pc1.auto("unban", joinerName.toLowerCase())).result}`);

  const ue4ssLog = path.join(paths().ue4ss, "UE4SS.log");
  const start = fs.statSync(ue4ssLog).size;
  say(`host: ${(await pc1.auto("endgame")).result}`);
  await waitFor("the match to end", () => fs.readFileSync(ue4ssLog, "utf8").slice(start).includes("incident game_over") || null, 30000, 1000);
  say("PASS: end game (game_over)");
}

main().then(
  () => process.exit(0),
  (error) => {
    say(`FAIL: ${error.message ?? error}`);
    process.exit(1);
  }
);
