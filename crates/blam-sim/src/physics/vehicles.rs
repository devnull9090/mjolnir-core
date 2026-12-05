//! All 15 Reach vehicle physics subclasses (`vehi_tag+0x4c0`, `0x624510` /
//! `0x625fc0` / `0x627678`) and all 16 shared motor programs
//! (`g_motor_task_definitions` at `dll+0x8e6780`).

/// Tag-body byte offset where the 15 consecutive 12-byte vehicle physics blocks begin (`0x624574`).
pub const VEHICLE_PHYSICS_BLOCKS_TAG_OFFSET: usize = 0x4c0;

/// Total vehicle physics subclasses checked by `vehicle_get_type` (`0x624510`).
pub const VEHICLE_PHYSICS_TYPE_COUNT: usize = 15;

/// Total motor programs in `g_motor_task_definitions` (`dll+0x8e6780`).
pub const MOTOR_TASK_COUNT: usize = 16;

/// Motor program index activated by `vehicle_new` (`0x624461`: `mov dword ptr [rsi+r14], 0xb`).
pub const VEHICLE_MOTOR_TASK_INDEX: usize = 11;

/// All 15 vehicle physics subclasses (`0..=14`) in exact `vehi_tag+0x4c0` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VehiclePhysicsType {
    HumanTank = 0,
    HumanJeep = 1,
    HumanPlane = 2,
    Wolverine = 3,
    AlienScout = 4,
    AlienFighter = 5,
    Turret = 6,
    Mantis = 7,
    Vtol = 8,
    Chopper = 9,
    Guardian = 10,
    JackalGlider = 11,
    Boat = 12,
    SpaceFighter = 13,
    Revenant = 14,
}

impl VehiclePhysicsType {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::HumanTank),
            1 => Some(Self::HumanJeep),
            2 => Some(Self::HumanPlane),
            3 => Some(Self::Wolverine),
            4 => Some(Self::AlienScout),
            5 => Some(Self::AlienFighter),
            6 => Some(Self::Turret),
            7 => Some(Self::Mantis),
            8 => Some(Self::Vtol),
            9 => Some(Self::Chopper),
            10 => Some(Self::Guardian),
            11 => Some(Self::JackalGlider),
            12 => Some(Self::Boat),
            13 => Some(Self::SpaceFighter),
            14 => Some(Self::Revenant),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static VehiclePhysicsSpec {
        &VEHICLE_PHYSICS_TYPE_SPECS[self as usize]
    }
}

/// Verified CU4 metadata for one `vehi_tag+0x4c0` physics block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehiclePhysicsSpec {
    pub kind: VehiclePhysicsType,
    pub tag_block_offset: usize,
    pub schema_name: &'static str,
    pub block_name: &'static str,
    pub update_jump_rva: u32,
}

/// All 15 vehicle physics types traced from `0xa52860` and jump table `0x627678`.
pub const VEHICLE_PHYSICS_TYPE_SPECS: [VehiclePhysicsSpec; VEHICLE_PHYSICS_TYPE_COUNT] = [
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanTank, tag_block_offset: 0x4c0, schema_name: "type-human_tank", block_name: "human_tank_block", update_jump_rva: 0x0062_607c },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanJeep, tag_block_offset: 0x4cc, schema_name: "type-human_jeep", block_name: "human_jeep_block", update_jump_rva: 0x0062_61bb },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanPlane, tag_block_offset: 0x4d8, schema_name: "type-human_plane", block_name: "human_plane_block", update_jump_rva: 0x0062_66a9 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Wolverine, tag_block_offset: 0x4e4, schema_name: "type-wolverine", block_name: "wolverine_block", update_jump_rva: 0x0062_63c7 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::AlienScout, tag_block_offset: 0x4f0, schema_name: "type-alien_scout", block_name: "alien_scout_block", update_jump_rva: 0x0062_6762 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::AlienFighter, tag_block_offset: 0x4fc, schema_name: "type-alien_fighter", block_name: "alien_fighter_block", update_jump_rva: 0x0062_6998 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Turret, tag_block_offset: 0x508, schema_name: "type-turret", block_name: "turret_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Mantis, tag_block_offset: 0x514, schema_name: "type-mantis", block_name: "mantis_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Vtol, tag_block_offset: 0x520, schema_name: "type-vtol", block_name: "vtol_block", update_jump_rva: 0x0062_6a00 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Chopper, tag_block_offset: 0x52c, schema_name: "type-chopper", block_name: "chopper_block", update_jump_rva: 0x0062_6d17 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Guardian, tag_block_offset: 0x538, schema_name: "type-guardian", block_name: "guardian_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::JackalGlider, tag_block_offset: 0x544, schema_name: "type-jackal-glider", block_name: "jackal_glider_block", update_jump_rva: 0x0062_6814 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Boat, tag_block_offset: 0x550, schema_name: "type-boat", block_name: "boat_block", update_jump_rva: 0x0062_6fb5 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::SpaceFighter, tag_block_offset: 0x55c, schema_name: "type-space-fighter", block_name: "space_fighter_block", update_jump_rva: 0x0062_718d },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Revenant, tag_block_offset: 0x568, schema_name: "type-revenant", block_name: "revenant_block", update_jump_rva: 0x0062_71ed },
];

/// Exact model of `vehicle_get_type` (`dll+0x624510`): scans the 15 block element
/// counts starting at `vehi_tag+0x4c0` and returns the first non-zero type.
pub fn select_vehicle_type(block_counts: &[u32; VEHICLE_PHYSICS_TYPE_COUNT]) -> Option<VehiclePhysicsType> {
    for (idx, &count) in block_counts.iter().enumerate() {
        if count != 0 {
            return VehiclePhysicsType::from_u8(idx as u8);
        }
    }
    None
}

/// Descriptor for one motor/locomotion program in `g_motor_task_definitions` (`dll+0x8e6780`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotorTaskSpec {
    pub index: u8,
    pub struct_rva: u32,
    pub init_rva: u32,
    pub update_rva: u32,
    pub physics_rva: u32,
    pub anchor_hint: &'static str,
}

/// All 16 motor program definitions traced from `dll+0x8e6780`.
pub const MOTOR_TASK_SPECS: [MotorTaskSpec; MOTOR_TASK_COUNT] = [
    MotorTaskSpec { index: 0, struct_rva: 0x00d7_1800, init_rva: 0x006a_f3c0, update_rva: 0x006b_0ef0, physics_rva: 0x006b_39d0, anchor_hint: "motor_0" },
    MotorTaskSpec { index: 1, struct_rva: 0x00d7_1890, init_rva: 0x006b_3cb0, update_rva: 0x006b_40d0, physics_rva: 0x006b_5850, anchor_hint: "motor_1" },
    MotorTaskSpec { index: 2, struct_rva: 0x00d7_1680, init_rva: 0x0069_eaf0, update_rva: 0x006a_0800, physics_rva: 0x006a_16c0, anchor_hint: "biped_relaxation_pose_rebuild" },
    MotorTaskSpec { index: 3, struct_rva: 0x00d7_1920, init_rva: 0x006b_6670, update_rva: 0x006b_66e0, physics_rva: 0x006b_6970, anchor_hint: "motor_3" },
    MotorTaskSpec { index: 4, struct_rva: 0x00d7_19b0, init_rva: 0x006b_6d40, update_rva: 0x006b_6de0, physics_rva: 0x006b_73c0, anchor_hint: "motor_4" },
    MotorTaskSpec { index: 5, struct_rva: 0x00d7_1a40, init_rva: 0x006b_85e0, update_rva: 0x006b_86d0, physics_rva: 0x006b_8d30, anchor_hint: "motor_5" },
    MotorTaskSpec { index: 6, struct_rva: 0x00d7_1ad0, init_rva: 0x006b_93c0, update_rva: 0x006b_9580, physics_rva: 0x006b_97c0, anchor_hint: "motor_6" },
    MotorTaskSpec { index: 7, struct_rva: 0x00d7_1b60, init_rva: 0x006b_9920, update_rva: 0x006b_99c0, physics_rva: 0x006b_a2f0, anchor_hint: "motor_7" },
    MotorTaskSpec { index: 8, struct_rva: 0x00d7_1770, init_rva: 0x006a_a9b0, update_rva: 0x006a_ac20, physics_rva: 0x006a_bd00, anchor_hint: "biped_ground_hoist" },
    MotorTaskSpec { index: 9, struct_rva: 0x00d7_1bf0, init_rva: 0x006b_abf0, update_rva: 0x006b_ad40, physics_rva: 0x006b_afc0, anchor_hint: "motor_9" },
    MotorTaskSpec { index: 10, struct_rva: 0x00d7_1c80, init_rva: 0x006b_b100, update_rva: 0x006b_b240, physics_rva: 0x006b_b5c0, anchor_hint: "motor_10" },
    MotorTaskSpec { index: 11, struct_rva: 0x00d7_1d10, init_rva: 0x006b_bdd0, update_rva: 0x006b_cab0, physics_rva: 0x006c_05f0, anchor_hint: "vehicle_motor" },
    MotorTaskSpec { index: 12, struct_rva: 0x00d7_1da0, init_rva: 0x006c_1550, update_rva: 0x006c_2ea0, physics_rva: 0x006c_2fd0, anchor_hint: "motor_12" },
    MotorTaskSpec { index: 13, struct_rva: 0x00d7_1e30, init_rva: 0x006c_3080, update_rva: 0x006c_3160, physics_rva: 0x006c_3450, anchor_hint: "motor_13" },
    MotorTaskSpec { index: 14, struct_rva: 0x00d7_1ec0, init_rva: 0x006c_3a10, update_rva: 0x006c_3b60, physics_rva: 0x006c_4490, anchor_hint: "creature_ground_infect" },
    MotorTaskSpec { index: 15, struct_rva: 0x00d7_1f50, init_rva: 0x006c_46c0, update_rva: 0x006c_4800, physics_rva: 0x006c_4b90, anchor_hint: "giant_fake_ping" },
];

/// Clean-room 4-point raycast suspension & ground-drive parameters for a live vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleSuspensionSpec {
    pub vehicle_type: VehiclePhysicsType,
    /// 4 local `[forward, left, up]` wheel or hover-cushion mount offsets in world units.
    pub wheel_offsets: [[f32; 3]; 4],
    /// Maximum downward raycast suspension length (world units, `> 0`).
    pub rest_length: f32,
    /// Spring acceleration per unit compression (`wu / s^2 / wu`, `>= 0`).
    pub spring_stiffness: f32,
    /// Vertical damping rate (`1 / s`, `>= 0`).
    pub damper_strength: f32,
    /// Maximum horizontal speed (`wu / s`, `> 0`).
    pub max_speed: f32,
    /// Forward drive acceleration (`wu / s^2`, `>= 0`).
    pub engine_accel: f32,
    /// Lateral tire-grip damping rate (`1 / s`, `>= 0`).
    pub lateral_grip: f32,
    /// Yaw steering rate (`rad / s`, `>= 0`).
    pub turn_rate_rad_per_sec: f32,
    /// Hull bounding radius for static terrain contact fallback (`>= 0`).
    pub hull_radius: f32,
}

impl VehicleSuspensionSpec {
    /// Clean-room Warthog (`HumanJeep`) 4-wheel suspension preset.
    pub const fn warthog() -> Self {
        Self {
            vehicle_type: VehiclePhysicsType::HumanJeep,
            wheel_offsets: [
                [0.9, 0.55, 0.0],
                [0.9, -0.55, 0.0],
                [-0.9, 0.55, 0.0],
                [-0.9, -0.55, 0.0],
            ],
            rest_length: 0.9,
            spring_stiffness: 42.0,
            damper_strength: 6.5,
            max_speed: 12.0,
            engine_accel: 10.0,
            lateral_grip: 6.0,
            turn_rate_rad_per_sec: 1.8,
            hull_radius: 0.45,
        }
    }

    /// Clean-room Ghost (`AlienScout`) 4-point hover cushion preset.
    pub const fn ghost() -> Self {
        Self {
            vehicle_type: VehiclePhysicsType::AlienScout,
            wheel_offsets: [
                [0.7, 0.45, 0.0],
                [0.7, -0.45, 0.0],
                [-0.7, 0.45, 0.0],
                [-0.7, -0.45, 0.0],
            ],
            rest_length: 1.1,
            spring_stiffness: 36.0,
            damper_strength: 7.0,
            max_speed: 15.0,
            engine_accel: 14.0,
            lateral_grip: 4.5,
            turn_rate_rad_per_sec: 2.4,
            hull_radius: 0.4,
        }
    }
}

/// Output of one 60 Hz clean-room vehicle suspension integration step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleStepResult {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub velocity: [f32; 3],
    /// Number of wheels/hover mounts (`0..=4`) contacting terrain on this tick.
    pub grounded_wheels: u8,
}

/// Integrates one fixed tick of 4-point raycast vehicle suspension, steering, throttle,
/// lateral grip, and world `velocity_frame` against a [`crate::geometry::CollisionWorld`].
#[allow(clippy::too_many_arguments)]
pub fn step_vehicle_suspension(
    position: [f32; 3],
    forward: [f32; 3],
    velocity: [f32; 3],
    velocity_frame: [f32; 3],
    throttle: f32,
    steer: f32,
    spec: &VehicleSuspensionSpec,
    collision: &crate::geometry::CollisionWorld,
    gravity: f32,
    dt: f32,
) -> VehicleStepResult {
    let inputs_ok = position.iter().all(|v| v.is_finite())
        && forward.iter().all(|v| v.is_finite())
        && velocity.iter().all(|v| v.is_finite())
        && velocity_frame.iter().all(|v| v.is_finite())
        && gravity.is_finite()
        && dt.is_finite()
        && dt > 0.0
        && spec.rest_length.is_finite()
        && spec.rest_length > 0.0
        && spec.spring_stiffness.is_finite()
        && spec.damper_strength.is_finite()
        && spec.max_speed.is_finite()
        && spec.max_speed > 0.0
        && spec.engine_accel.is_finite()
        && spec.lateral_grip.is_finite()
        && spec.turn_rate_rad_per_sec.is_finite()
        && spec.hull_radius.is_finite();
    if !inputs_ok {
        return VehicleStepResult {
            position,
            forward,
            velocity,
            grounded_wheels: 0,
        };
    }

    let thr = if throttle.is_finite() {
        throttle.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let st = if steer.is_finite() {
        steer.clamp(-1.0, 1.0)
    } else {
        0.0
    };

    // Orthonormalize horizontal heading in f64 (Z-up right-handed: left = up × forward)
    let h_len = (f64::from(forward[0]).powi(2) + f64::from(forward[1]).powi(2)).sqrt();
    let init_fwd = if h_len.is_finite() && h_len > 1e-6 {
        [
            (f64::from(forward[0]) / h_len) as f32,
            (f64::from(forward[1]) / h_len) as f32,
            0.0,
        ]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut fwd = init_fwd;
    let mut left = [-fwd[1], fwd[0], 0.0];

    // Cast 4 downward suspension rays from wheel/hover mounts
    let mut grounded_wheels = 0u8;
    let mut total_lift_accel = 0.0f32;
    let k = spec.spring_stiffness.max(0.0);
    let c = spec.damper_strength.max(0.0);
    if !collision.is_empty() {
        for off in &spec.wheel_offsets {
            if !off.iter().all(|v| v.is_finite()) {
                continue;
            }
            let mount = [
                position[0] + fwd[0] * off[0] + left[0] * off[1],
                position[1] + fwd[1] * off[0] + left[1] * off[1],
                position[2] + off[2],
            ];
            if let Some(hit) = collision.raycast(mount, [0.0, 0.0, -1.0], spec.rest_length) {
                grounded_wheels += 1;
                let compression = (spec.rest_length - hit.distance).clamp(0.0, spec.rest_length);
                let wheel_accel = (compression * k - velocity[2] * c).max(0.0);
                total_lift_accel += wheel_accel * 0.25;
            }
        }
    }

    let mut vel = velocity;
    vel[2] += (total_lift_accel - gravity) * dt;

    // Apply steering, forward drive acceleration, and lateral tire grip when grounded
    if grounded_wheels > 0 {
        let yaw_delta =
            f64::from(st) * f64::from(spec.turn_rate_rad_per_sec.max(0.0)) * f64::from(dt);
        if yaw_delta.is_finite() && yaw_delta.abs() > 1e-7 {
            let (s, cs) = yaw_delta.sin_cos();
            let nx = f64::from(fwd[0]) * cs - f64::from(fwd[1]) * s;
            let ny = f64::from(fwd[0]) * s + f64::from(fwd[1]) * cs;
            let nlen = (nx * nx + ny * ny).sqrt();
            if nlen.is_finite() && nlen > 1e-6 {
                fwd = [(nx / nlen) as f32, (ny / nlen) as f32, 0.0];
                left = [-fwd[1], fwd[0], 0.0];
            }
        }

        let drive = thr * spec.engine_accel.max(0.0) * dt;
        vel[0] += fwd[0] * drive;
        vel[1] += fwd[1] * drive;

        // Decompose horizontal velocity into forward + lateral and damp lateral slip
        let v_fwd = vel[0] * fwd[0] + vel[1] * fwd[1];
        let v_lat = vel[0] * left[0] + vel[1] * left[1];
        let grip_decay = (1.0 - spec.lateral_grip.max(0.0) * dt).clamp(0.0, 1.0);
        let new_lat = v_lat * grip_decay;
        vel[0] = fwd[0] * v_fwd + left[0] * new_lat;
        vel[1] = fwd[1] * v_fwd + left[1] * new_lat;

        let horiz_sq = f64::from(vel[0]).powi(2) + f64::from(vel[1]).powi(2);
        let max_sq = f64::from(spec.max_speed).powi(2);
        if horiz_sq.is_finite() && horiz_sq > max_sq && horiz_sq > 1e-12 {
            let scale = (f64::from(spec.max_speed) / horiz_sq.sqrt()) as f32;
            vel[0] *= scale;
            vel[1] *= scale;
        }
    }

    let mut pos = [
        position[0] + (vel[0] + velocity_frame[0]) * dt,
        position[1] + (vel[1] + velocity_frame[1]) * dt,
        position[2] + (vel[2] + velocity_frame[2]) * dt,
    ];
    if !pos.iter().all(|v| v.is_finite())
        || !vel.iter().all(|v| v.is_finite())
        || !fwd.iter().all(|v| v.is_finite())
    {
        return VehicleStepResult {
            position,
            forward: init_fwd,
            velocity,
            grounded_wheels: 0,
        };
    }
    if !collision.is_empty() && spec.hull_radius > 0.0 {
        let (resolved, hull_grounded) = collision.resolve_sphere_contacts(pos, spec.hull_radius);
        if !resolved.iter().all(|v| v.is_finite()) {
            return VehicleStepResult {
                position,
                forward: init_fwd,
                velocity,
                grounded_wheels: 0,
            };
        }
        pos = resolved;
        if hull_grounded && vel[2] < 0.0 {
            vel[2] = 0.0;
        }
    }

    VehicleStepResult {
        position: pos,
        forward: fwd,
        velocity: vel,
        grounded_wheels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicle_physics_blocks_contiguous_12_byte_stride() {
        assert_eq!(VEHICLE_PHYSICS_TYPE_SPECS.len(), 15);
        for (i, spec) in VEHICLE_PHYSICS_TYPE_SPECS.iter().enumerate() {
            assert_eq!(spec.kind as usize, i);
            assert_eq!(spec.tag_block_offset, VEHICLE_PHYSICS_BLOCKS_TAG_OFFSET + i * 12);
            assert_eq!(VehiclePhysicsType::from_u8(i as u8), Some(spec.kind));
        }
        assert_eq!(VehiclePhysicsType::from_u8(15), None);

        let mut counts = [0u32; VEHICLE_PHYSICS_TYPE_COUNT];
        assert_eq!(select_vehicle_type(&counts), None);
        counts[4] = 1; // alien_scout (Ghost/Wraith)
        counts[8] = 1; // vtol (lower index must win)
        assert_eq!(select_vehicle_type(&counts), Some(VehiclePhysicsType::AlienScout));
    }

    #[test]
    fn motor_task_table_has_16_entries_with_vehicle_at_11() {
        assert_eq!(MOTOR_TASK_SPECS.len(), 16);
        assert_eq!(MOTOR_TASK_SPECS[VEHICLE_MOTOR_TASK_INDEX].struct_rva, 0x00d7_1d10);
        for (i, spec) in MOTOR_TASK_SPECS.iter().enumerate() {
            assert_eq!(spec.index as usize, i);
        }
    }
}
