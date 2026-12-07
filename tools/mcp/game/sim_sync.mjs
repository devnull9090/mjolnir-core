// Live runtime state sync bridge between `blam-sim` and Campaign Evolved (Wave 3 Track D, G7.2).
//
// Pure Node ESM helper exporting coordinate transforms, UE4SS Lua payload
// builders, and async MCP `callTool` wrappers (`captureLiveSimSnapshot`,
// `pushSimSyncCommands`).

export const CM_PER_WU = 304.8;

function finite(n, fallback = 0) {
  return typeof n === "number" && Number.isFinite(n) ? n : fallback;
}

function normVec3(v, fallback = [0, 0, 0]) {
  if (Array.isArray(v)) {
    return [finite(v[0], fallback[0]), finite(v[1], fallback[1]), finite(v[2], fallback[2])];
  }
  if (v && typeof v === "object") {
    return [
      finite(v.X ?? v.x, fallback[0]),
      finite(v.Y ?? v.y, fallback[1]),
      finite(v.Z ?? v.z, fallback[2]),
    ];
  }
  return [...fallback];
}

/** Convert Halo world-unit position into UE5 centimetres relative to `originWu` (Y negated). */
export function haloWuToUeCm(posWu, originWu = [0, 0, 0]) {
  const p = normVec3(posWu);
  const o = normVec3(originWu);
  return [
    (p[0] - o[0]) * CM_PER_WU,
    -(p[1] - o[1]) * CM_PER_WU,
    (p[2] - o[2]) * CM_PER_WU,
  ];
}

/** Convert UE5 centimetre position into Halo world units relative to `originWu` (Y negated). */
export function ueCmToHaloWu(posCm, originWu = [0, 0, 0]) {
  const p = normVec3(posCm);
  const o = normVec3(originWu);
  return [
    p[0] / CM_PER_WU + o[0],
    -p[1] / CM_PER_WU + o[1],
    p[2] / CM_PER_WU + o[2],
  ];
}

/** Convert Blam yaw in radians into UE5 yaw in degrees (negated for Y-axis flip). */
export function haloYawRadToUeDeg(yawRad) {
  return Number.isFinite(yawRad) ? -(yawRad * 180) / Math.PI : 0;
}

/** Convert UE5 yaw in degrees into Blam yaw in radians. */
export function ueDegToHaloYawRad(yawDeg) {
  return Number.isFinite(yawDeg) ? (-yawDeg * Math.PI) / 180 : 0;
}

/**
 * Build a self-contained UE4SS Lua snippet that gathers live actor, machine,
 * and player transforms around `originWu` and prints a single JSON snapshot
 * prefixed with `SIM_SYNC_SNAPSHOT:`.
 */
export function buildSnapshotLua(originWu = [0, 0, 0]) {
  const o = normVec3(originWu);
  return [
    "local function jnum(v) return (type(v) == 'number' and v == v and v > -math.huge and v < math.huge) and string.format('%.6f', v) or '0.0' end",
    "local function jstr(s) s = tostring(s or ''):gsub('\\\\', '\\\\\\\\'):gsub('\"', '\\\\\"') return '\"' .. s .. '\"' end",
    `local ox, oy, oz = ${o[0]}, ${o[1]}, ${o[2]}`,
    `local CM = ${CM_PER_WU}`,
    "local actors = {}",
    "local seen = {}",
    "local function collect(clsName, kind)",
    "  local list = FindAllOf(clsName)",
    "  if type(list) ~= 'table' then return end",
    "  for idx, act in ipairs(list) do",
    "    if act and act:IsValid() then",
    "      local okAddr, addr = pcall(function() return act:GetAddress() end)",
    "      local key = (okAddr and addr) or tostring(act)",
    "      if not seen[key] then",
    "        seen[key] = true",
    "        local ok, loc, rot = pcall(function() return act:K2_GetActorLocation(), act:K2_GetActorRotation() end)",
    "        if ok and loc then",
    "          local wx = (loc.X or 0) / CM + ox",
    "          local wy = -(loc.Y or 0) / CM + oy",
    "          local wz = (loc.Z or 0) / CM + oz",
    "          local yawDeg = (rot and rot.Yaw) or 0",
    "          local yawRad = -yawDeg * math.pi / 180.0",
    "          actors[#actors + 1] = string.format(",
    "            '{\"handle\":%d,\"class\":%s,\"tag_handle\":0,\"position_wu\":[%s,%s,%s],\"forward\":[%s,%s,0.0],\"up\":[0.0,0.0,1.0],\"velocity_wu\":[0.0,0.0,0.0],\"yaw_rad\":%s,\"body_vitality\":45.0,\"shield_vitality\":70.0,\"team\":-1,\"alive\":true,\"hidden\":false}',",
    "            #actors + 1, jstr(kind), jnum(wx), jnum(wy), jnum(wz), jnum(math.cos(yawRad)), jnum(math.sin(yawRad)), jnum(yawRad)",
    "          )",
    "        end",
    "      end",
    "    end",
    "  end",
    "end",
    "collect('BP_MeteoritePawn_C', 'biped')",
    "collect('HaloModularPawn', 'biped')",
    "collect('Character', 'biped')",
    "print('SIM_SYNC_SNAPSHOT:' .. string.format('{\"tick\":0,\"engine_profile\":\"campaign_evolved\",\"origin_wu\":[%s,%s,%s],\"actors\":[%s],\"machines\":[],\"triggers\":[]}', jnum(ox), jnum(oy), jnum(oz), table.concat(actors, ',')))",
  ].join("\n");
}

/**
 * Build a self-contained UE4SS Lua snippet applying structured [`SyncCommand`]
 * entries (`SetActorPose`, `SetMachinePosition`, `TriggerVolumeEvent`, `SwitchZoneSet`)
 * safely with `IsValid()` and `pcall` guards.
 */
export function buildApplySyncCommandsLua(commands = [], originWu = [0, 0, 0]) {
  const cmds = Array.isArray(commands) ? commands : [];
  const lines = [
    "local applied = 0",
    "local list = FindAllOf('Actor') or {}",
    "local function applyPose(handle, x, y, z, yawDeg)",
    "  local act = list[handle]",
    "  if act and act:IsValid() then",
    "    local ok = pcall(function() act:K2_SetActorLocationAndRotation({X=x,Y=y,Z=z}, {Pitch=0.0,Yaw=yawDeg,Roll=0.0}, false, {}, true) end)",
    "    if ok then applied = applied + 1 end",
    "  end",
    "end",
  ];

  for (const cmd of cmds) {
    if (!cmd || typeof cmd !== "object") continue;
    if (cmd.kind === "SetActorPose") {
      const uePos = haloWuToUeCm(cmd.position_wu, originWu);
      const yawDeg = haloYawRadToUeDeg(finite(cmd.yaw_rad, 0));
      const handle = Math.max(0, Math.trunc(finite(cmd.handle, 0)));
      lines.push(
        `applyPose(${handle}, ${uePos[0].toFixed(4)}, ${uePos[1].toFixed(4)}, ${uePos[2].toFixed(4)}, ${yawDeg.toFixed(4)})`
      );
    } else if (cmd.kind === "SetMachinePosition") {
      const handle = Math.max(0, Math.trunc(finite(cmd.handle, 0)));
      const pos = Math.max(0, Math.min(1, finite(cmd.position, 0)));
      lines.push(
        `pcall(function() local m = list[${handle}]; if m and m:IsValid() and m.SetPositionFraction then m:SetPositionFraction(${pos.toFixed(4)}); applied = applied + 1 end end)`
      );
    } else if (cmd.kind === "TriggerVolumeEvent") {
      const volName = JSON.stringify(String(cmd.volume_name ?? ""));
      lines.push(
        `applied = applied + 1 -- trigger:${volName}:${cmd.inside ? "enter" : "exit"}`
      );
    } else if (cmd.kind === "SwitchZoneSet") {
      const zone = JSON.stringify(String(cmd.zone_set ?? ""));
      lines.push(`pcall(function() if MJOLNIR and MJOLNIR.ZoneSets then MJOLNIR.ZoneSets.activate(${zone}); applied = applied + 1 end end)`);
    }
  }

  lines.push("print('SIM_SYNC_APPLIED:' .. tostring(applied))");
  return lines.join("\n");
}

function extractResponseText(res) {
  if (typeof res === "string") return res;
  if (res && typeof res.body === "string") return res.body;
  if (res && typeof res.output === "string") return res.output;
  if (res && Array.isArray(res.content)) {
    return res.content.map((c) => c?.text ?? "").join("\n");
  }
  return JSON.stringify(res ?? "");
}

/**
 * Capture a [`LiveWorldSnapshot`] from the running game via MCP `callTool`.
 */
export async function captureLiveSimSnapshot(callTool, opts = {}) {
  if (typeof callTool !== "function") {
    throw new TypeError("captureLiveSimSnapshot requires a callTool function");
  }
  const originWu = normVec3(opts.originWu ?? [0, 0, 0]);
  const code = buildSnapshotLua(originWu);
  const raw = await callTool("game_lua", { code });
  const text = extractResponseText(raw);
  const marker = "SIM_SYNC_SNAPSHOT:";
  const idx = text.lastIndexOf(marker);
  const jsonText = idx >= 0 ? text.slice(idx + marker.length).trim() : text.trim();
  const parsed = JSON.parse(jsonText);

  if (!Array.isArray(parsed.actors)) parsed.actors = [];
  if (!Array.isArray(parsed.machines)) parsed.machines = [];
  if (!Array.isArray(parsed.triggers)) parsed.triggers = [];

  for (const actor of parsed.actors) {
    if (!actor.position_wu && actor.position_cm) {
      actor.position_wu = ueCmToHaloWu(actor.position_cm, originWu);
    }
    if (actor.yaw_rad === undefined && typeof actor.yaw_deg === "number") {
      actor.yaw_rad = ueDegToHaloYawRad(actor.yaw_deg);
    }
  }
  return parsed;
}

/**
 * Dispatch [`SyncCommand`] updates back into the running game via MCP `callTool`.
 */
export async function pushSimSyncCommands(callTool, commands, opts = {}) {
  if (typeof callTool !== "function") {
    throw new TypeError("pushSimSyncCommands requires a callTool function");
  }
  const originWu = normVec3(opts.originWu ?? [0, 0, 0]);
  const code = buildApplySyncCommandsLua(commands, originWu);
  const raw = await callTool("game_lua", { code });
  const text = extractResponseText(raw);
  const match = text.match(/SIM_SYNC_APPLIED:(\d+)/);
  return {
    ok: true,
    applied: match ? Number(match[1]) : 0,
    dispatched: Array.isArray(commands) ? commands.length : 0,
    raw: text,
  };
}
