// Shared by the MCP server, the CLI and the multiplayer test tools.
export const offscreenFlags = ["-RenderOffScreen", "-unattended", "-nosplash", "-nosound"];

// A copied or stale status file can still name a different, live test process.
// Use the file transport only when the selected Bridge explicitly has no pipe.
export function checkBridgeTarget(pipe, pid) {
  if (!Number.isInteger(pid) || pid <= 0) throw new Error("The selected game is not running.");
  if (pipe && pipe !== "none" && pipe !== "\\\\.\\pipe\\mjolnir-bridge-" + pid) {
    throw new Error("Bridge heartbeat belongs to another process. Wait for the selected game to load.");
  }
}

// Preserve explicit visible launches. An unattended run does not edit the
// player's display settings or ask Steam to select an existing game window.
export function launchMode(args) {
  if (args.offscreen !== undefined && typeof args.offscreen !== "boolean") {
    throw new Error("offscreen must be a boolean");
  }
  const place = args.screen !== undefined && args.screen !== "none";
  const offscreen = args.offscreen ?? !(place || args.slot || args.windowed !== undefined || args.via === "steam");
  const via = args.via ?? (offscreen ? "exe" : "steam");
  if (via !== "steam" && via !== "exe") throw new Error("unknown launch route");
  if (offscreen && (via !== "exe" || place || args.slot || args.windowed !== undefined)) {
    throw new Error("Offscreen launch uses the direct executable without window placement.");
  }
  return {
    offscreen, via, screen: offscreen ? "none" : args.screen ?? "secondary",
    windowed: !offscreen && args.windowed !== false,
    flags: offscreen ? [...offscreenFlags] : [],
  };
}

const actions = {
  title: ["start"],
  scoreboard: ["show", "hide"],
  postgame: ["overview", "scoreboard", "timeline", "lobby", "start", "vote1", "vote2", "vote3", "vote4"],
  lobby: ["start", "back"],
  chat: ["decline"],
  menu: ["press", "back"],
  dialog: ["press"],
};
export const uiScreens = Object.keys(actions);
export const uiActions = [...new Set(["read", ...Object.values(actions).flat()])];

export function uiRequest({ screen, action = "read", label }) {
  if (!uiScreens.includes(screen) || (action !== "read" && !actions[screen].includes(action))) {
    throw new Error("Invalid game_ui screen or action");
  }
  const fields = [screen, action];
  if (action === "press") {
    if (!["menu", "dialog"].includes(screen) || typeof label !== "string" ||
        !label.trim() || /[\x00-\x1f]/.test(label)) {
      throw new Error("press needs a menu or dialog and one exact button label");
    }
    fields.push(label);
  } else if (label !== undefined) {
    throw new Error("Only press takes a button label");
  }
  return fields.join("\t");
}
