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

function luaCollectorsSnippet() {
  return [
    "local function jnum(v) return (type(v) == 'number' and v == v and v > -math.huge and v < math.huge) and string.format('%.6f', v) or '0.0' end",
    "local function jstr(s) s = tostring(s or ''):gsub('\\\\', '\\\\\\\\'):gsub('\"', '\\\\\"'):gsub('[\\r\\n]+', ' ') return '\"' .. s .. '\"' end",
    "local function safeFullName(obj) local ok, n = pcall(function() return obj:GetFullName() end) return (ok and type(n) == 'string') and n or tostring(obj) end",
    "local function safeAddr(obj) local ok, a = pcall(function() return obj:GetAddress() end) return (ok and a) or tostring(obj) end",
    "local _blamObjCls, _blamUnitCls, _blamDevCls = nil, nil, nil",
    "pcall(function()",
    "  _blamObjCls = StaticFindObject('/Script/BlamSynchronization.BlamObjectComponent')",
    "  _blamUnitCls = StaticFindObject('/Script/BlamSynchronization.BlamUnitComponent')",
    "  _blamDevCls = StaticFindObject('/Script/BlamSynchronization.BlamDeviceComponent')",
    "end)",
    "local function readBlamHandle(act, fallbackIdx)",
    "  local h = nil",
    "  pcall(function()",
    "    for _, cls in ipairs({ _blamObjCls, _blamUnitCls }) do",
    "      if cls then",
    "        local comp = act:GetComponentByClass(cls)",
    "        if comp and comp:IsValid() then",
    "          local v = nil",
    "          if type(comp.GetObjectDatumIndex) == 'function' then v = comp:GetObjectDatumIndex()",
    "          elseif comp.DatumIndex ~= nil then v = comp.DatumIndex",
    "          elseif comp.ObjectDatumIndex ~= nil then v = comp.ObjectDatumIndex end",
    "          if type(v) == 'number' and v > 0 then h = math.floor(v); break end",
    "        end",
    "      end",
    "    end",
    "  end)",
    "  return h or fallbackIdx",
    "end",
    "local function collectBipeds()",
    "  local out, seen = {}, {}",
    "  for _, clsName in ipairs({'BP_SpartansBipedActor_C', 'BP_MeteoritePawn_C', 'HaloModularPawn', 'Character'}) do",
    "    local list = FindAllOf(clsName)",
    "    if type(list) == 'table' then",
    "      for _, act in ipairs(list) do",
    "        if act and act:IsValid() then",
    "          local k = safeAddr(act)",
    "          if not seen[k] then",
    "            seen[k] = true",
    "            out[#out + 1] = { act = act, name = safeFullName(act), kind = 'biped' }",
    "          end",
    "        end",
    "      end",
    "    end",
    "  end",
    "  table.sort(out, function(a, b) return a.name < b.name end)",
    "  for i, item in ipairs(out) do item.handle = readBlamHandle(item.act, i) end",
    "  return out",
    "end",
    "local function collectMachines()",
    "  local out, seen = {}, {}",
    "  local list = FindAllOf('BlamObjectActor')",
    "  if type(list) == 'table' then",
    "    for _, act in ipairs(list) do",
    "      if act and act:IsValid() then",
    "        local full = safeFullName(act)",
    "        local hasDevComp = false",
    "        if _blamDevCls then pcall(function() local c = act:GetComponentByClass(_blamDevCls); hasDevComp = (c ~= nil and c:IsValid()) end) end",
    "        if hasDevComp or full:find('BP_.*_Machine.*_C') or full:find('_Machine%d') or full:find('BP_.*_Gear%d') or full:find('BP_ElevatorAB40_C') or full:find('BP_FR_ControlPanel_C') then",
    "          local k = safeAddr(act)",
    "          if not seen[k] then",
    "            seen[k] = true",
    "            out[#out + 1] = { act = act, name = full }",
    "          end",
    "        end",
    "      end",
    "    end",
    "  end",
    "  table.sort(out, function(a, b) return a.name < b.name end)",
    "  for i, item in ipairs(out) do item.handle = readBlamHandle(item.act, i) end",
    "  return out",
    "end",
  ];
}

/**
 * Build a self-contained UE4SS Lua snippet that gathers live actor, machine,
 * trigger, and zone-set state around `originWu` and prints a single JSON
 * snapshot prefixed with `SIM_SYNC_SNAPSHOT:`.
 */
export function buildSnapshotLua(originWu = [0, 0, 0]) {
  const o = normVec3(originWu);
  return [
    ...luaCollectorsSnippet(),
    `local ox, oy, oz = ${o[0]}, ${o[1]}, ${o[2]}`,
    `local CM = ${CM_PER_WU}`,
    "local actors = {}",
    "for _, item in ipairs(collectBipeds()) do",
    "  local act = item.act",
    "  local ok, loc, rot = pcall(function() return act:K2_GetActorLocation(), act:K2_GetActorRotation() end)",
    "  local wx = (ok and loc and loc.X or 0) / CM + ox",
    "  local wy = -(ok and loc and loc.Y or 0) / CM + oy",
    "  local wz = (ok and loc and loc.Z or 0) / CM + oz",
    "  local yawDeg = (ok and rot and rot.Yaw) or 0",
    "  local yawRad = -yawDeg * math.pi / 180.0",
    "  local vx, vy, vz = 0.0, 0.0, 0.0",
    "  pcall(function()",
    "    local vel = act:GetVelocity()",
    "    if vel then vx = (tonumber(vel.X) or 0) / CM; vy = -(tonumber(vel.Y) or 0) / CM; vz = (tonumber(vel.Z) or 0) / CM end",
    "  end)",
    "  local bodyVit, shieldVit, teamIdx, alive = 45.0, 70.0, -1, true",
    "  pcall(function()",
    "    if _blamUnitCls then",
    "      local unit = act:GetComponentByClass(_blamUnitCls)",
    "      if unit and unit:IsValid() then",
    "        if type(unit.GetBodyVitality) == 'function' then bodyVit = tonumber(unit:GetBodyVitality()) or bodyVit",
    "        elseif unit.BodyVitality ~= nil then bodyVit = tonumber(unit.BodyVitality) or bodyVit end",
    "        if type(unit.GetShieldVitality) == 'function' then shieldVit = tonumber(unit:GetShieldVitality()) or shieldVit",
    "        elseif unit.ShieldVitality ~= nil then shieldVit = tonumber(unit.ShieldVitality) or shieldVit end",
    "        if type(unit.GetTeamIndex) == 'function' then teamIdx = tonumber(unit:GetTeamIndex()) or teamIdx",
    "        elseif unit.TeamIndex ~= nil then teamIdx = tonumber(unit.TeamIndex) or teamIdx end",
    "        if type(unit.IsDead) == 'function' then alive = not unit:IsDead() end",
    "      end",
    "    end",
    "  end)",
    "  actors[#actors + 1] = string.format(",
    "    '{\"handle\":%d,\"class\":%s,\"tag_handle\":0,\"position_wu\":[%s,%s,%s],\"forward\":[%s,%s,0.0],\"up\":[0.0,0.0,1.0],\"velocity_wu\":[%s,%s,%s],\"yaw_rad\":%s,\"body_vitality\":%s,\"shield_vitality\":%s,\"team\":%d,\"alive\":%s,\"hidden\":false}',",
    "    item.handle, jstr(item.kind), jnum(wx), jnum(wy), jnum(wz), jnum(math.cos(yawRad)), jnum(math.sin(yawRad)), jnum(vx), jnum(vy), jnum(vz), jnum(yawRad), jnum(bodyVit), jnum(shieldVit), math.floor(teamIdx), alive and 'true' or 'false'",
    "  )",
    "end",
    "local machines = {}",
    "for _, item in ipairs(collectMachines()) do",
    "  local act = item.act",
    "  local ok, loc, rot = pcall(function() return act:K2_GetActorLocation(), act:K2_GetActorRotation() end)",
    "  local wx = (ok and loc and loc.X or 0) / CM + ox",
    "  local wy = -(ok and loc and loc.Y or 0) / CM + oy",
    "  local wz = (ok and loc and loc.Z or 0) / CM + oz",
    "  local frac = 0.0",
    "  pcall(function()",
    "    if _blamDevCls then",
    "      local comp = act:GetComponentByClass(_blamDevCls)",
    "      if comp and comp:IsValid() and type(comp.GetPositionFraction) == 'function' then",
    "        frac = tonumber(comp:GetPositionFraction()) or frac",
    "      end",
    "    end",
    "    if type(act.GetPositionFraction) == 'function' then frac = tonumber(act:GetPositionFraction()) or frac",
    "    elseif act.PositionFraction ~= nil then frac = tonumber(act.PositionFraction) or frac end",
    "  end)",
    "  local angleDeg = -((ok and rot and rot.Yaw) or 0)",
    "  machines[#machines + 1] = string.format(",
    "    '{\"handle\":%d,\"name\":%s,\"tag_handle\":0,\"position_wu\":[%s,%s,%s],\"device_position\":%s,\"target_position\":%s,\"power\":1.0,\"phase_secs\":0.0,\"current_angle_deg\":%s}',",
    "    item.handle, jstr(item.name), jnum(wx), jnum(wy), jnum(wz), jnum(frac), jnum(frac), jnum(angleDeg)",
    "  )",
    "end",
    "local triggersJson = '[]'",
    "local triggers = {}",
    "pcall(function()",
    "  if MJOLNIR and MJOLNIR.Triggers and type(MJOLNIR.Triggers.snapshot) == 'function' then",
    "    for idx, tr in ipairs(MJOLNIR.Triggers.snapshot() or {}) do",
    "      local occ = {}",
    "      for _, h in ipairs(tr.occupant_handles or {}) do occ[#occ + 1] = tostring(math.floor(tonumber(h) or 0)) end",
    "      triggers[#triggers + 1] = string.format(",
    "        '{\"index\":%d,\"name\":%s,\"is_kill\":%s,\"is_safe\":%s,\"kill_enabled\":%s,\"occupant_handles\":[%s]}',",
    "        tonumber(tr.index) or (idx - 1), jstr(tr.name or ''), tr.is_kill and 'true' or 'false', tr.is_safe and 'true' or 'false', (tr.kill_enabled ~= false) and 'true' or 'false', table.concat(occ, ',')",
    "      )",
    "    end",
    "    triggersJson = '[' .. table.concat(triggers, ',') .. ']'",
    "  else",
    "    local modRef = rawget(_G, 'ModRef')",
    "    if modRef then",
    "      local shared = modRef:GetSharedVariable('MJOLNIR.triggers')",
    "      if type(shared) == 'string' and shared:match('^%s*%[') then triggersJson = shared end",
    "    end",
    "  end",
    "end)",
    "local zsJson = 'null'",
    "pcall(function()",
    "  if MJOLNIR and MJOLNIR.ZoneSets and type(MJOLNIR.ZoneSets.state) == 'function' then",
    "    local st = MJOLNIR.ZoneSets.state()",
    "    if type(st) == 'table' then",
    "      local bsps = {}",
    "      for _, b in ipairs(st.activeBsps or {}) do bsps[#bsps + 1] = tostring(math.floor(tonumber(b) or 0)) end",
    "      local az = (type(st.activeZone) == 'number') and tostring(math.floor(st.activeZone)) or 'null'",
    "      zsJson = string.format('{\"initialized\":%s,\"active_zone\":%s,\"active_bsps\":[%s],\"transitions\":%d}', st.initialized and 'true' or 'false', az, table.concat(bsps, ','), math.floor(tonumber(st.transitions) or 0))",
    "    end",
    "  else",
    "    local modRef = rawget(_G, 'ModRef')",
    "    if modRef then",
    "      local shared = modRef:GetSharedVariable('MJOLNIR.zonesets')",
    "      if type(shared) == 'string' and shared:match('^%s*{') then zsJson = shared end",
    "    end",
    "  end",
    "end)",
    "print('SIM_SYNC_SNAPSHOT:' .. string.format('{\"tick\":0,\"engine_profile\":\"campaign_evolved\",\"origin_wu\":[%s,%s,%s],\"actors\":[%s],\"machines\":[%s],\"triggers\":%s,\"zone_sets\":%s}', jnum(ox), jnum(oy), jnum(oz), table.concat(actors, ','), table.concat(machines, ','), triggersJson, zsJson))",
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
    ...luaCollectorsSnippet(),
    "local bipeds = collectBipeds()",
    "local bipedsByHandle = {}",
    "for i, item in ipairs(bipeds) do bipedsByHandle[i] = item; if item.handle then bipedsByHandle[item.handle] = item end end",
    "local machines = collectMachines()",
    "local machinesByHandle = {}",
    "for i, item in ipairs(machines) do machinesByHandle[i] = item; if item.handle then machinesByHandle[item.handle] = item end end",
    "local function applyPose(handle, x, y, z, yawDeg)",
    "  local entry = bipedsByHandle[handle] or bipeds[handle]",
    "  local act = entry and entry.act or nil",
    "  if act and act:IsValid() then",
    "    local ok = pcall(function() act:K2_SetActorLocationAndRotation({X=x,Y=y,Z=z}, {Pitch=0.0,Yaw=yawDeg,Roll=0.0}, false, {}, true) end)",
    "    if ok then applied = applied + 1 end",
    "  end",
    "end",
    "local function applyMachine(handle, posFrac)",
    "  local entry = machinesByHandle[handle] or machines[handle]",
    "  local m = entry and entry.act or nil",
    "  if m and m:IsValid() then",
    "    local ok = pcall(function()",
    "      local done = false",
    "      if _blamDevCls then",
    "        local comp = m:GetComponentByClass(_blamDevCls)",
    "        if comp and comp:IsValid() and type(comp.SetPositionFraction) == 'function' then comp:SetPositionFraction(posFrac); done = true end",
    "      end",
    "      if not done then",
    "        if type(m.SetPositionFraction) == 'function' then m:SetPositionFraction(posFrac)",
    "        elseif m.PositionFraction ~= nil then m.PositionFraction = posFrac end",
    "      end",
    "    end)",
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
      lines.push(`applyMachine(${handle}, ${pos.toFixed(4)})`);
    } else if (cmd.kind === "TriggerVolumeEvent") {
      const volName = JSON.stringify(String(cmd.volume_name ?? ""));
      const inside = cmd.inside ? "true" : "false";
      lines.push(
        `pcall(function() if MJOLNIR and MJOLNIR.Triggers and type(MJOLNIR.Triggers.onEvent) == 'function' then MJOLNIR.Triggers.onEvent(${volName}, ${inside}) end end); applied = applied + 1`
      );
    } else if (cmd.kind === "SwitchZoneSet") {
      const zone = JSON.stringify(String(cmd.zone_set ?? ""));
      lines.push(
        `pcall(function() if MJOLNIR and MJOLNIR.ZoneSets then MJOLNIR.ZoneSets.activate(${zone}); applied = applied + 1 else local modRef = rawget(_G, 'ModRef'); if modRef then modRef:SetSharedVariable('MJOLNIR.zonesets.activate', ${zone}); applied = applied + 1 end end end)`
      );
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
