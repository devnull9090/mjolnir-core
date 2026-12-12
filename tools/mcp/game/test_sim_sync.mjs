// node --test tools/mcp/game/test_sim_sync.mjs
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CM_PER_WU,
  buildApplySyncCommandsLua,
  buildSnapshotLua,
  captureLiveSimSnapshot,
  haloWuToUeCm,
  haloYawRadToUeDeg,
  pushSimSyncCommands,
  ueCmToHaloWu,
  ueDegToHaloYawRad,
} from "./sim_sync.mjs";

test("coordinate and yaw conversions roundtrip accurately", () => {
  const origin = [5, -3, 1.5];
  const wu = [11.25, 2.5, -0.5];
  const cm = haloWuToUeCm(wu, origin);
  assert.ok(Math.abs(cm[0] - 6.25 * CM_PER_WU) < 1e-4);
  assert.ok(Math.abs(cm[1] - -5.5 * CM_PER_WU) < 1e-4);
  assert.ok(Math.abs(cm[2] - -2.0 * CM_PER_WU) < 1e-4);

  const back = ueCmToHaloWu(cm, origin);
  for (let i = 0; i < 3; i++) {
    assert.ok(Math.abs(back[i] - wu[i]) < 1e-6);
  }

  const yawRad = Math.PI / 4;
  const yawDeg = haloYawRadToUeDeg(yawRad);
  assert.ok(Math.abs(yawDeg - -45) < 1e-6);
  assert.ok(Math.abs(ueDegToHaloYawRad(yawDeg) - yawRad) < 1e-6);
});

test("buildSnapshotLua & captureLiveSimSnapshot parse UE4SS snapshot with CM conversion", async () => {
  const calls = [];
  const mockCallTool = async (name, args) => {
    calls.push({ name, args });
    const fakePayload = {
      tick: 120,
      engine_profile: "halo3_mcc",
      origin_wu: [1, 2, 0],
      actors: [
        {
          handle: 7,
          class: "biped",
          tag_handle: 101,
          position_cm: [304.8, -609.6, 304.8],
          yaw_deg: -90,
          body_vitality: 45,
          shield_vitality: 70,
          team: 0,
          alive: true,
          hidden: false,
        },
      ],
      machines: [
        {
          handle: 1,
          name: "BP_LST_Machine0_C",
          tag_handle: 0,
          position_wu: [1.0, 2.0, 3.0],
          device_position: 0.25,
          target_position: 0.25,
          power: 1.0,
          phase_secs: 0.0,
          current_angle_deg: 90.0,
        },
      ],
      triggers: [{ index: 0, name: "hill_a", is_kill: false, is_safe: true, kill_enabled: false, occupant_handles: [7] }],
      zone_sets: { initialized: true, active_zone: 0, active_bsps: [0], transitions: 0 },
    };
    return { body: `log line\nSIM_SYNC_SNAPSHOT:${JSON.stringify(fakePayload)}` };
  };

  const snap = await captureLiveSimSnapshot(mockCallTool, { originWu: [1, 2, 0] });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].name, "game_lua");
  const snapLua = buildSnapshotLua([1, 2, 0]);
  assert.match(calls[0].args.code, /FindAllOf\('BlamObjectActor'\)/);
  assert.match(calls[0].args.code, /BP_SpartansBipedActor_C/);
  assert.match(calls[0].args.code, /BP_MeteoritePawn_C/);
  assert.match(calls[0].args.code, /Character/);
  assert.match(calls[0].args.code, /BlamDeviceComponent/);
  assert.match(calls[0].args.code, /GetObjectDatumIndex/);
  assert.match(calls[0].args.code, /MJOLNIR\.triggers/);
  assert.match(calls[0].args.code, /table\.sort/);
  assert.match(calls[0].args.code, /device_position/);
  assert.match(calls[0].args.code, /MJOLNIR\.ZoneSets/);
  assert.match(calls[0].args.code, /GetSharedVariable\('MJOLNIR\.zonesets'\)/);
  assert.match(snapLua, /SIM_SYNC_SNAPSHOT:/);

  assert.equal(snap.tick, 120);
  assert.equal(snap.actors.length, 1);
  assert.equal(snap.machines.length, 1);
  assert.equal(snap.machines[0].name, "BP_LST_Machine0_C");
  assert.equal(snap.zone_sets.initialized, true);
  assert.deepEqual(snap.zone_sets.active_bsps, [0]);
  assert.ok(Math.abs(snap.actors[0].position_wu[0] - 2.0) < 1e-5);
  assert.ok(Math.abs(snap.actors[0].position_wu[1] - 4.0) < 1e-5);
  assert.ok(Math.abs(snap.actors[0].position_wu[2] - 1.0) < 1e-5);
  assert.ok(Math.abs(snap.actors[0].yaw_rad - Math.PI / 2) < 1e-5);
});

test("buildApplySyncCommandsLua & pushSimSyncCommands dispatch structured commands", async () => {
  const commands = [
    {
      kind: "SetActorPose",
      handle: 3,
      position_wu: [4, -2, 1],
      forward: [1, 0, 0],
      up: [0, 0, 1],
      yaw_rad: Math.PI / 2,
    },
    {
      kind: "SetMachinePosition",
      handle: 9,
      position: 0.75,
      power: 1.0,
      current_angle_deg: 45.0,
    },
    {
      kind: "TriggerVolumeEvent",
      volume_name: "safe_zone",
      volume_index: 0,
      actor_handle: 3,
      inside: true,
      is_kill: false,
    },
    {
      kind: "SwitchZoneSet",
      zone_set: "bsp_02",
    },
  ];

  const lua = buildApplySyncCommandsLua(commands, [0, 0, 0]);
  assert.doesNotMatch(lua, /FindAllOf\('Actor'\)/);
  assert.match(lua, /local bipeds = collectBipeds\(\)/);
  assert.match(lua, /local machines = collectMachines\(\)/);
  assert.match(lua, /applyPose\(3, 1219\.2000, 609\.6000, 304\.8000, -90\.0000\)/);
  assert.match(lua, /applyMachine\(9, 0\.7500\)/);
  assert.match(lua, /MJOLNIR\.Triggers\.onEvent\("safe_zone", true\)/);
  assert.match(lua, /ZoneSets\.activate\("bsp_02"\)/);
  assert.match(lua, /SetSharedVariable\('MJOLNIR\.zonesets\.activate', "bsp_02"\)/);

  const mockCallTool = async (name, args) => {
    assert.equal(name, "game_lua");
    assert.ok(args.code.includes("SIM_SYNC_APPLIED:"));
    return { content: [{ text: "SIM_SYNC_APPLIED:4" }] };
  };

  const res = await pushSimSyncCommands(mockCallTool, commands, { originWu: [0, 0, 0] });
  assert.equal(res.ok, true);
  assert.equal(res.applied, 4);
  assert.equal(res.dispatched, 4);
});
