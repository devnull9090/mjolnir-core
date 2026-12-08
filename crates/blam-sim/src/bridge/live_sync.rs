//! Live runtime state sync bridge between `blam-sim` and Campaign Evolved (Wave 3 Track D, G7.2).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::sim_core::{DatumHandle, SimulationWorld};
use crate::world::ObjectClass;

/// Unreal centimetres per Blam world unit (`1 wu = 10 ft = 304.8 cm`).
pub const CM_PER_WU: f32 = 304.8;

/// Convert a Halo world-unit position into UE5 centimetres relative to `origin_wu`.
/// UE5 negates the Blam `Y` axis (`[+X, -Y, +Z] * 304.8`).
#[inline]
pub fn halo_wu_to_ue_cm(pos_wu: [f32; 3], origin_wu: [f32; 3]) -> [f32; 3] {
    [
        (pos_wu[0] - origin_wu[0]) * CM_PER_WU,
        -(pos_wu[1] - origin_wu[1]) * CM_PER_WU,
        (pos_wu[2] - origin_wu[2]) * CM_PER_WU,
    ]
}

/// Convert a UE5 centimetre position into Halo world units relative to `origin_wu`.
#[inline]
pub fn ue_cm_to_halo_wu(pos_cm: [f32; 3], origin_wu: [f32; 3]) -> [f32; 3] {
    [
        pos_cm[0] / CM_PER_WU + origin_wu[0],
        -pos_cm[1] / CM_PER_WU + origin_wu[1],
        pos_cm[2] / CM_PER_WU + origin_wu[2],
    ]
}

/// Convert a Blam yaw angle in radians into UE5 yaw in degrees (negated for Y-flip).
#[inline]
pub fn halo_yaw_rad_to_ue_deg(yaw_rad: f32) -> f32 {
    if yaw_rad.is_finite() {
        -yaw_rad.to_degrees()
    } else {
        0.0
    }
}

/// Convert a UE5 yaw angle in degrees into Blam yaw in radians.
#[inline]
pub fn ue_deg_to_halo_yaw_rad(yaw_deg: f32) -> f32 {
    if yaw_deg.is_finite() {
        (-yaw_deg).to_radians()
    } else {
        0.0
    }
}

fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn clean_vec3(v: [f32; 3]) -> [f32; 3] {
    [clean_f32(v[0]), clean_f32(v[1]), clean_f32(v[2])]
}

fn forward_to_yaw_rad(fwd: [f32; 3]) -> f32 {
    if fwd[0].is_finite() && fwd[1].is_finite() && (fwd[0] != 0.0 || fwd[1] != 0.0) {
        fwd[1].atan2(fwd[0])
    } else {
        0.0
    }
}

fn yaw_to_forward(yaw_rad: f32) -> [f32; 3] {
    if yaw_rad.is_finite() {
        [yaw_rad.cos(), yaw_rad.sin(), 0.0]
    } else {
        [1.0, 0.0, 0.0]
    }
}

fn class_slug(class: ObjectClass) -> &'static str {
    match class {
        ObjectClass::Biped => "biped",
        ObjectClass::Vehicle => "vehicle",
        ObjectClass::Weapon => "weapon",
        ObjectClass::Equipment => "equipment",
        ObjectClass::Terminal => "terminal",
        ObjectClass::Projectile => "projectile",
        ObjectClass::Scenery => "scenery",
        ObjectClass::Machine => "machine",
        ObjectClass::Control => "control",
        ObjectClass::SoundScenery => "sound_scenery",
        ObjectClass::Crate => "crate",
        ObjectClass::Creature => "creature",
        ObjectClass::Giant => "giant",
        ObjectClass::EffectScenery => "effect_scenery",
    }
}

fn vec3_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn angle_diff_deg(a_rad: f32, b_rad: f32) -> f32 {
    let diff = (a_rad - b_rad).to_degrees();
    ((diff + 180.0).rem_euclid(360.0) - 180.0).abs()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveActorSnapshot {
    pub handle: u32,
    pub class: String,
    pub tag_handle: u32,
    pub position_wu: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub velocity_wu: [f32; 3],
    pub yaw_rad: f32,
    pub body_vitality: f32,
    pub shield_vitality: f32,
    pub team: i8,
    pub alive: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveMachineSnapshot {
    pub handle: u32,
    #[serde(default)]
    pub name: String,
    pub tag_handle: u32,
    pub position_wu: [f32; 3],
    pub device_position: f32,
    pub target_position: f32,
    pub power: f32,
    pub phase_secs: f32,
    pub current_angle_deg: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveZoneSetSnapshot {
    pub initialized: bool,
    pub active_zone: Option<u32>,
    #[serde(default)]
    pub active_bsps: Vec<u32>,
    #[serde(default)]
    pub transitions: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveTriggerSnapshot {
    pub index: usize,
    pub name: String,
    pub is_kill: bool,
    pub is_safe: bool,
    pub kill_enabled: bool,
    pub occupant_handles: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveWorldSnapshot {
    pub tick: u32,
    pub engine_profile: String,
    pub origin_wu: [f32; 3],
    pub actors: Vec<LiveActorSnapshot>,
    pub machines: Vec<LiveMachineSnapshot>,
    pub triggers: Vec<LiveTriggerSnapshot>,
    #[serde(default)]
    pub zone_sets: Option<LiveZoneSetSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SyncTolerance {
    pub position_wu: f32,
    pub yaw_deg: f32,
    pub machine_position: f32,
    pub vitality: f32,
}

impl Default for SyncTolerance {
    fn default() -> Self {
        Self {
            position_wu: 0.05,
            yaw_deg: 2.0,
            machine_position: 0.02,
            vitality: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityDrift {
    pub kind: String,
    pub handle: u32,
    pub name: String,
    pub position_delta_wu: f32,
    pub yaw_delta_deg: f32,
    pub machine_delta: f32,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParityReport {
    pub within_tolerance: bool,
    pub checked_actors: usize,
    pub checked_machines: usize,
    pub checked_triggers: usize,
    pub max_position_drift_wu: f32,
    pub max_yaw_drift_deg: f32,
    pub drifts: Vec<EntityDrift>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SyncCommand {
    SetActorPose {
        handle: u32,
        position_wu: [f32; 3],
        forward: [f32; 3],
        up: [f32; 3],
        yaw_rad: f32,
    },
    SetMachinePosition {
        handle: u32,
        position: f32,
        power: f32,
        current_angle_deg: f32,
    },
    TriggerVolumeEvent {
        volume_name: String,
        volume_index: usize,
        actor_handle: u32,
        inside: bool,
        is_kill: bool,
    },
    SwitchZoneSet {
        zone_set: String,
    },
}

/// Export a deterministic [`LiveWorldSnapshot`] from [`SimulationWorld`].
pub fn export_sim_snapshot(world: &SimulationWorld, origin_wu: [f32; 3]) -> LiveWorldSnapshot {
    let mut actors = Vec::new();
    let mut machines = Vec::new();

    let mut objs: Vec<_> = world.objects.iter().collect();
    objs.sort_by_key(|(h, _)| h.0);

    for (handle, obj) in objs {
        if matches!(
            obj.class,
            ObjectClass::Machine | ObjectClass::Control | ObjectClass::Terminal
        ) || obj.machine_motion.is_some()
            || obj.device_state.is_some()
        {
            let (dev_pos, tgt_pos, power) = obj
                .device_state
                .map(|d| (clean_f32(d.position), clean_f32(d.target_position), clean_f32(d.power)))
                .unwrap_or((0.0, 0.0, 1.0));
            let (phase_secs, current_angle_deg) = obj
                .machine_motion
                .as_ref()
                .map(|m| (clean_f32(m.phase_secs), clean_f32(m.current_angle_deg)))
                .unwrap_or((0.0, 0.0));
            machines.push(LiveMachineSnapshot {
                handle: handle.0,
                name: format!("{}_{}", class_slug(obj.class), handle.0),
                tag_handle: obj.tag_handle,
                position_wu: clean_vec3(obj.position),
                device_position: dev_pos,
                target_position: tgt_pos,
                power,
                phase_secs,
                current_angle_deg,
            });
        }

        actors.push(LiveActorSnapshot {
            handle: handle.0,
            class: class_slug(obj.class).to_string(),
            tag_handle: obj.tag_handle,
            position_wu: clean_vec3(obj.position),
            forward: clean_vec3(obj.forward),
            up: clean_vec3(obj.up),
            velocity_wu: clean_vec3(obj.velocity),
            yaw_rad: forward_to_yaw_rad(obj.forward),
            body_vitality: clean_f32(obj.body_vitality),
            shield_vitality: clean_f32(obj.shield_vitality),
            team: obj.team,
            alive: obj.alive,
            hidden: obj.hidden,
        });
    }

    let safe_set: BTreeSet<usize> = world.safe_volume_indices.iter().copied().collect();
    let mut triggers = Vec::with_capacity(world.trigger_volumes.len());
    for (index, tv) in world.trigger_volumes.iter().enumerate() {
        let kill_idx = tv.kill_volume_index.map(usize::from);
        let is_kill = kill_idx.is_some();
        let kill_enabled = kill_idx.is_some_and(|ki| world.kill_volumes.is_enabled(ki));
        let mut occupant_handles = Vec::new();
        for (h, obj) in world.objects.iter() {
            if obj.alive && tv.contains_point(obj.position) {
                occupant_handles.push(h.0);
            }
        }
        occupant_handles.sort_unstable();
        triggers.push(LiveTriggerSnapshot {
            index,
            name: tv.name.clone(),
            is_kill,
            is_safe: safe_set.contains(&index),
            kill_enabled,
            occupant_handles,
        });
    }

    LiveWorldSnapshot {
        tick: world.tick,
        engine_profile: world.engine_profile.slug().to_string(),
        origin_wu: clean_vec3(origin_wu),
        actors,
        machines,
        triggers,
        zone_sets: None,
    }
}

/// Compare a simulated snapshot against a live UE5 snapshot using `tol`.
pub fn compare_world_snapshot(
    sim: &LiveWorldSnapshot,
    live: &LiveWorldSnapshot,
    tol: &SyncTolerance,
) -> ParityReport {
    let sim_actors: BTreeMap<u32, &LiveActorSnapshot> =
        sim.actors.iter().map(|a| (a.handle, a)).collect();
    let sim_machines: BTreeMap<u32, &LiveMachineSnapshot> =
        sim.machines.iter().map(|m| (m.handle, m)).collect();
    let sim_triggers: BTreeMap<&str, &LiveTriggerSnapshot> =
        sim.triggers.iter().map(|t| (t.name.as_str(), t)).collect();

    let mut report = ParityReport {
        within_tolerance: true,
        ..Default::default()
    };

    for live_a in &live.actors {
        report.checked_actors += 1;
        let Some(sim_a) = sim_actors.get(&live_a.handle) else {
            report.within_tolerance = false;
            report.drifts.push(EntityDrift {
                kind: "actor".to_string(),
                handle: live_a.handle,
                name: live_a.class.clone(),
                position_delta_wu: 0.0,
                yaw_delta_deg: 0.0,
                machine_delta: 0.0,
                reason: "actor missing from simulation snapshot".to_string(),
            });
            continue;
        };
        let pos_delta = vec3_dist(sim_a.position_wu, live_a.position_wu);
        let yaw_delta = angle_diff_deg(sim_a.yaw_rad, live_a.yaw_rad);
        let vit_delta = (sim_a.body_vitality - live_a.body_vitality)
            .abs()
            .max((sim_a.shield_vitality - live_a.shield_vitality).abs());

        if pos_delta.is_finite() {
            report.max_position_drift_wu = report.max_position_drift_wu.max(pos_delta);
        }
        if yaw_delta.is_finite() {
            report.max_yaw_drift_deg = report.max_yaw_drift_deg.max(yaw_delta);
        }

        if pos_delta > tol.position_wu || yaw_delta > tol.yaw_deg || vit_delta > tol.vitality {
            report.within_tolerance = false;
            report.drifts.push(EntityDrift {
                kind: "actor".to_string(),
                handle: live_a.handle,
                name: live_a.class.clone(),
                position_delta_wu: pos_delta,
                yaw_delta_deg: yaw_delta,
                machine_delta: 0.0,
                reason: format!(
                    "actor drift pos={pos_delta:.4}wu yaw={yaw_delta:.2}deg vit={vit_delta:.2}"
                ),
            });
        }
    }

    for live_m in &live.machines {
        report.checked_machines += 1;
        let machine_label = if live_m.name.is_empty() {
            "machine".to_string()
        } else {
            live_m.name.clone()
        };
        let Some(sim_m) = sim_machines.get(&live_m.handle) else {
            report.within_tolerance = false;
            report.drifts.push(EntityDrift {
                kind: "machine".to_string(),
                handle: live_m.handle,
                name: machine_label,
                position_delta_wu: 0.0,
                yaw_delta_deg: 0.0,
                machine_delta: 0.0,
                reason: "machine missing from simulation snapshot".to_string(),
            });
            continue;
        };
        let m_delta = (sim_m.device_position - live_m.device_position).abs();
        let angle_delta = ((sim_m.current_angle_deg - live_m.current_angle_deg + 180.0)
            .rem_euclid(360.0)
            - 180.0)
            .abs();
        if m_delta > tol.machine_position || angle_delta > tol.yaw_deg {
            report.within_tolerance = false;
            report.drifts.push(EntityDrift {
                kind: "machine".to_string(),
                handle: live_m.handle,
                name: machine_label,
                position_delta_wu: 0.0,
                yaw_delta_deg: angle_delta,
                machine_delta: m_delta,
                reason: format!("machine drift pos={m_delta:.4} angle={angle_delta:.2}deg"),
            });
        }
    }

    for live_t in &live.triggers {
        report.checked_triggers += 1;
        if let Some(sim_t) = sim_triggers.get(live_t.name.as_str()) {
            if sim_t.occupant_handles != live_t.occupant_handles {
                report.within_tolerance = false;
                report.drifts.push(EntityDrift {
                    kind: "trigger".to_string(),
                    handle: live_t.index as u32,
                    name: live_t.name.clone(),
                    position_delta_wu: 0.0,
                    yaw_delta_deg: 0.0,
                    machine_delta: 0.0,
                    reason: "trigger occupant mismatch".to_string(),
                });
            }
        }
    }

    report
}

/// Apply live UE5 updates back into `world` and emit structured [`SyncCommand`]s
/// reconciling any drifted actors, machines, or trigger-volume occupants.
pub fn apply_live_snapshot(
    world: &mut SimulationWorld,
    live: &LiveWorldSnapshot,
    tol: &SyncTolerance,
) -> Vec<SyncCommand> {
    let mut commands = Vec::new();

    for live_a in &live.actors {
        let h = DatumHandle(live_a.handle);
        let Some(obj) = world.objects.get_mut(h) else {
            continue;
        };
        let sim_yaw = forward_to_yaw_rad(obj.forward);
        let pos_delta = vec3_dist(obj.position, live_a.position_wu);
        let yaw_delta = angle_diff_deg(sim_yaw, live_a.yaw_rad);

        if pos_delta > tol.position_wu || yaw_delta > tol.yaw_deg {
            let pos = clean_vec3(live_a.position_wu);
            let fwd = if live_a.forward.iter().any(|&v| v != 0.0 && v.is_finite()) {
                clean_vec3(live_a.forward)
            } else {
                yaw_to_forward(live_a.yaw_rad)
            };
            let up = if live_a.up.iter().any(|&v| v != 0.0 && v.is_finite()) {
                clean_vec3(live_a.up)
            } else {
                [0.0, 0.0, 1.0]
            };
            obj.position = pos;
            obj.forward = fwd;
            obj.up = up;
            obj.velocity = clean_vec3(live_a.velocity_wu);
            obj.body_vitality = clean_f32(live_a.body_vitality);
            obj.shield_vitality = clean_f32(live_a.shield_vitality);
            obj.alive = live_a.alive;
            obj.hidden = live_a.hidden;
            commands.push(SyncCommand::SetActorPose {
                handle: live_a.handle,
                position_wu: pos,
                forward: fwd,
                up,
                yaw_rad: forward_to_yaw_rad(fwd),
            });
        }
    }

    for live_m in &live.machines {
        let h = DatumHandle(live_m.handle);
        let Some(obj) = world.objects.get_mut(h) else {
            continue;
        };
        let cur_dev_pos = obj.device_state.map(|d| d.position).unwrap_or(0.0);
        let cur_angle = obj
            .machine_motion
            .as_ref()
            .map(|m| m.current_angle_deg)
            .unwrap_or(0.0);
        if (cur_dev_pos - live_m.device_position).abs() > tol.machine_position
            || (cur_angle - live_m.current_angle_deg).abs() > tol.yaw_deg
        {
            if let Some(dev) = &mut obj.device_state {
                dev.position = clean_f32(live_m.device_position).clamp(0.0, 1.0);
                dev.target_position = clean_f32(live_m.target_position).clamp(0.0, 1.0);
                dev.power = clean_f32(live_m.power).clamp(0.0, 1.0);
            }
            if let Some(mot) = &mut obj.machine_motion {
                mot.phase_secs = clean_f32(live_m.phase_secs);
                mot.current_angle_deg = clean_f32(live_m.current_angle_deg);
            }
            commands.push(SyncCommand::SetMachinePosition {
                handle: live_m.handle,
                position: clean_f32(live_m.device_position).clamp(0.0, 1.0),
                power: clean_f32(live_m.power).clamp(0.0, 1.0),
                current_angle_deg: clean_f32(live_m.current_angle_deg),
            });
        }
    }

    for (vol_idx, tv) in world.trigger_volumes.iter().enumerate() {
        let is_kill = tv.kill_volume_index.is_some();
        for (h, obj) in world.objects.iter() {
            if obj.alive && tv.contains_point(obj.position) {
                commands.push(SyncCommand::TriggerVolumeEvent {
                    volume_name: tv.name.clone(),
                    volume_index: vol_idx,
                    actor_handle: h.0,
                    inside: true,
                    is_kill,
                });
            }
        }
    }

    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{DeviceState, MachineMotionState, TriggerVolume};
    use crate::sim_core::{RecordingHost, SimObject};
    use crate::survival::GameOptionsMode;

    #[test]
    fn coordinate_and_yaw_transforms_roundtrip() {
        let origin = [10.0, -4.0, 2.0];
        let p_wu = [15.5, 3.25, -1.5];
        let p_cm = halo_wu_to_ue_cm(p_wu, origin);
        assert!((p_cm[0] - 5.5 * 304.8).abs() < 1e-3);
        assert!((p_cm[1] - (-7.25 * 304.8)).abs() < 1e-3);
        assert!((p_cm[2] - (-3.5 * 304.8)).abs() < 1e-3);
        let back = ue_cm_to_halo_wu(p_cm, origin);
        for k in 0..3 {
            assert!((back[k] - p_wu[k]).abs() < 1e-5);
        }

        let yaw_rad = std::f32::consts::FRAC_PI_3;
        let ue_deg = halo_yaw_rad_to_ue_deg(yaw_rad);
        assert!((ue_deg - (-60.0)).abs() < 1e-4);
        let back_rad = ue_deg_to_halo_yaw_rad(ue_deg);
        assert!((back_rad - yaw_rad).abs() < 1e-5);
    }

    #[test]
    fn snapshot_export_compare_and_apply_roundtrip() {
        let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 42);
        let mut biped = SimObject::new(ObjectClass::Biped, 1, [2.0, 3.0, 1.0]);
        biped.forward = [1.0, 0.0, 0.0];
        let biped_h = world.spawn_object(biped).unwrap();

        let mut mach = SimObject::new(ObjectClass::Machine, 2, [0.0, 0.0, 0.0]);
        mach.device_state = Some(DeviceState {
            position: 0.25,
            target_position: 0.25,
            power: 1.0,
            ..Default::default()
        });
        mach.machine_motion = Some(MachineMotionState::new(
            4.0,
            [0.0, 0.0, 1.0],
            vec![(0.0, 0.0), (4.0, 90.0)],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        ));
        let mach_h = world.spawn_object(mach).unwrap();

        world.trigger_volumes.push(TriggerVolume::axis_aligned_box(
            "hill_zone",
            [0.0, 0.0, 0.0],
            [10.0, 10.0, 5.0],
        ));

        let mut host = RecordingHost::default();
        world.step(&mut host);

        let sim_snap = export_sim_snapshot(&world, [0.0, 0.0, 0.0]);
        let tol = SyncTolerance::default();
        let clean_report = compare_world_snapshot(&sim_snap, &sim_snap, &tol);
        assert!(clean_report.within_tolerance);
        assert!(clean_report.drifts.is_empty());

        // Inject live drift on actor and machine
        let mut live_snap = sim_snap.clone();
        live_snap
            .actors
            .iter_mut()
            .find(|a| a.handle == biped_h.0)
            .unwrap()
            .position_wu[0] += 1.5;
        live_snap
            .machines
            .iter_mut()
            .find(|m| m.handle == mach_h.0)
            .unwrap()
            .device_position = 0.85;

        let drift_report = compare_world_snapshot(&sim_snap, &live_snap, &tol);
        assert!(!drift_report.within_tolerance);
        assert_eq!(drift_report.drifts.len(), 2);

        let cmds = apply_live_snapshot(&mut world, &live_snap, &tol);
        assert!(cmds.iter().any(|c| matches!(c, SyncCommand::SetActorPose { handle, .. } if *handle == biped_h.0)));
        assert!(cmds.iter().any(|c| matches!(c, SyncCommand::SetMachinePosition { handle, .. } if *handle == mach_h.0)));
        assert!(cmds.iter().any(|c| matches!(c, SyncCommand::TriggerVolumeEvent { volume_name, actor_handle, .. } if volume_name == "hill_zone" && *actor_handle == biped_h.0)));

        let post_snap = export_sim_snapshot(&world, [0.0, 0.0, 0.0]);
        let reconciled = compare_world_snapshot(&post_snap, &live_snap, &tol);
        assert!(reconciled.within_tolerance);

        // Machine labels & zone-set snapshot state propagate into drift reports.
        let labeled_snap = LiveWorldSnapshot {
            tick: 0,
            engine_profile: "campaign_evolved".to_string(),
            origin_wu: [0.0, 0.0, 0.0],
            actors: Vec::new(),
            machines: vec![LiveMachineSnapshot {
                handle: 99,
                name: "BP_LST_Machine0_C".to_string(),
                tag_handle: 0,
                position_wu: [1.0, 2.0, 3.0],
                device_position: 0.5,
                target_position: 0.5,
                power: 1.0,
                phase_secs: 0.0,
                current_angle_deg: 90.0,
            }],
            triggers: Vec::new(),
            zone_sets: Some(LiveZoneSetSnapshot {
                initialized: true,
                active_zone: Some(0),
                active_bsps: vec![0, 1],
                transitions: 1,
            }),
        };
        let drift = compare_world_snapshot(&sim_snap, &labeled_snap, &tol);
        assert_eq!(drift.drifts[0].name, "BP_LST_Machine0_C");
        let zs = labeled_snap.zone_sets.as_ref().unwrap();
        assert!(zs.initialized);
        assert_eq!(zs.active_bsps, vec![0, 1]);
    }
}
