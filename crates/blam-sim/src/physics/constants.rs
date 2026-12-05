//! Global `s_physics_constants` (`TLS+0x2a8`, `0x20` B), Havok collision groups
//! (`0x9f6830`, 27 layers), Havok/water TLS arrays, and exact `object_set_velocity`
//! local-to-world velocity projection (`0x663b90`).

/// TLS offset of `s_physics_constants` on the simulation worker thread.
pub const PHYSICS_CONSTANTS_TLS_OFFSET: usize = 0x2a8;

/// Exact byte size of `s_physics_constants` (`0x1b8fe0`).
pub const PHYSICS_CONSTANTS_SIZE: usize = 0x20;

/// Exact CU4 default gravity constant in Blam world units / s² (`0x40857af5`, `0x8f2cc4`).
pub const DEFAULT_GRAVITY_WU_S2: f32 = f32::from_bits(0x4085_7af5);

/// Conversion factor from Blam world units (`1 wu = 10 ft`) to meters.
pub const WORLD_UNITS_TO_METERS: f32 = 3.048;

/// Default water density (`0x3f800000` written by `0x1b8fe0`).
pub const DEFAULT_WATER_DENSITY: f32 = 1.0;

/// Default air density (`0x3a902de0` written by `0x1b8fe0`).
pub const DEFAULT_AIR_DENSITY: f32 = f32::from_bits(0x3a90_2de0);

/// Default walkable slope cosine threshold (`0x3f51b3f3` ≈ `cos(35°)` written by `0x1b8fe0`).
pub const DEFAULT_WALKABLE_SLOPE_COSINE: f32 = f32::from_bits(0x3f51_b3f3);

/// Maximum duration clamp (seconds) in `physics_disable_character_ground_adhesion_forces` (`0x1b91da`).
pub const MAX_GROUND_ADHESION_DISABLE_SECS: f32 = 5.0;

/// Epsilon-squared threshold checked by `havok_set_velocity` (`0x2e158a`, `0x8f24f0`).
pub const HAVOK_VELOCITY_EPSILON_SQ: f32 = f32::from_bits(0x322b_cc76);

/// Backed HS float default: `minimum_havok_object_acceleration` (`0xa57f94`).
pub const MIN_HAVOK_OBJECT_ACCELERATION: f32 = 0.05;
/// Backed HS float default: `minimum_havok_biped_object_acceleration` (`0xa57f90`).
pub const MIN_HAVOK_BIPED_OBJECT_ACCELERATION: f32 = 0.30;
/// Backed HS float default: `water_physics_velocity_minimum` (`0x9e2b64`).
pub const WATER_PHYSICS_VELOCITY_MIN: f32 = 0.50;
/// Backed HS float default: `water_physics_velocity_maximum` (`0x9e2b60`).
pub const WATER_PHYSICS_VELOCITY_MAX: f32 = 3.00;

/// Total Havok collision groups in `dll+0x9f6830`.
pub const HAVOK_COLLISION_GROUP_COUNT: usize = 27;

/// Exact `0x20`-byte layout of `s_physics_constants` at `TLS+0x2a8` (`0x1b8fe0`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct PhysicsConstants {
    /// `+0x00`: World gravity in `wu/s²` (default [`DEFAULT_GRAVITY_WU_S2`]).
    pub gravity: f32,
    /// `+0x04`: Water density (default `1.0`).
    pub water_density: f32,
    /// `+0x08`: Air density (default `0.0011`).
    pub air_density: f32,
    /// `+0x0c`: Global reference velocity frame `(vx, vy, vz)` in `wu/s`.
    pub velocity_frame: [f32; 3],
    /// `+0x18`: Absolute simulation tick until which character ground adhesion is disabled.
    pub ground_adhesion_disabled_until_tick: i32,
    /// `+0x1c`: Walkable slope cosine threshold (default ≈ `cos(35°)`).
    pub walkable_slope_cosine: f32,
}

impl Default for PhysicsConstants {
    /// Matches `physics_constants_reset` (`dll+0x1b8fe0`).
    fn default() -> Self {
        Self {
            gravity: DEFAULT_GRAVITY_WU_S2,
            water_density: DEFAULT_WATER_DENSITY,
            air_density: DEFAULT_AIR_DENSITY,
            velocity_frame: [0.0; 3],
            ground_adhesion_disabled_until_tick: 0,
            walkable_slope_cosine: DEFAULT_WALKABLE_SLOPE_COSINE,
        }
    }
}

impl PhysicsConstants {
    /// Models `physics_set_gravity(scale)` (`dll+0x1b9060`).
    /// Returns `true` when gravity changed (meaning Havok must update gravity & wake bodies).
    pub fn set_gravity_scale(&mut self, scale: f32) -> bool {
        let next = scale * DEFAULT_GRAVITY_WU_S2;
        if next.to_bits() == self.gravity.to_bits() {
            return false;
        }
        self.gravity = next;
        true
    }

    /// Models `physics_disable_character_ground_adhesion_forces(seconds)` (`dll+0x1b9190`).
    /// Clamps `seconds` to `[0.0, 5.0]`, converts at `tick_rate_hz` (60 Hz in CU4), and
    /// adds `current_tick`.
    pub fn disable_ground_adhesion(&mut self, seconds: f32, current_tick: i32, tick_rate_hz: u32) {
        let clamped = seconds.clamp(0.0, MAX_GROUND_ADHESION_DISABLE_SECS);
        let delta_ticks = (clamped * tick_rate_hz as f32).round() as i32;
        self.ground_adhesion_disabled_until_tick = current_tick.saturating_add(delta_ticks);
    }

    /// Returns whether character ground adhesion forces are currently suppressed at `current_tick`.
    pub const fn is_ground_adhesion_disabled(&self, current_tick: i32) -> bool {
        self.ground_adhesion_disabled_until_tick > current_tick
    }

    /// Gravity expressed in SI meters per second squared (`gravity * 3.048`).
    pub fn gravity_m_s2(&self) -> f32 {
        self.gravity * WORLD_UNITS_TO_METERS
    }
}

/// Projects object-local `(forward, left, up)` velocity into world space using
/// the object's forward and up basis vectors (`object_set_velocity`, `dll+0x663b90`).
///
/// Right-handed Blam basis: `left = up × forward`.
pub fn local_to_world_velocity(
    basis_forward: [f32; 3],
    basis_up: [f32; 3],
    local_fwd: f32,
    local_left: f32,
    local_up: f32,
) -> [f32; 3] {
    let basis_left = [
        basis_up[1] * basis_forward[2] - basis_up[2] * basis_forward[1],
        basis_up[2] * basis_forward[0] - basis_up[0] * basis_forward[2],
        basis_up[0] * basis_forward[1] - basis_up[1] * basis_forward[0],
    ];
    [
        basis_forward[0] * local_fwd + basis_left[0] * local_left + basis_up[0] * local_up,
        basis_forward[1] * local_fwd + basis_left[1] * local_left + basis_up[1] * local_up,
        basis_forward[2] * local_fwd + basis_left[2] * local_left + basis_up[2] * local_up,
    ]
}

/// All 27 Havok collision groups traced from `dll+0x9f6830`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HavokCollisionGroup {
    Everything = 0,
    Environment = 1,
    EnvironmentOnly = 2,
    SmallCrate = 3,
    Crate = 4,
    HugeCrate = 5,
    Item = 6,
    Projectile = 7,
    Machine = 8,
    EarlyMoverMachine = 9,
    Creature = 10,
    Biped = 11,
    DeadBiped = 12,
    SuperCollidableRagdoll = 13,
    Ragdoll = 14,
    Vehicle = 15,
    VehicleFrictionPoints = 16,
    ForgeDynamicScenery = 17,
    SmallExpensivePlant = 18,
    ExpensivePlant = 19,
    Proxy = 20,
    HugeVehicle = 21,
    Behemoth = 22,
    CharacterPosture = 23,
    ItemBlocker = 24,
    User00 = 25,
    User01 = 26,
}

impl HavokCollisionGroup {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Everything),
            1 => Some(Self::Environment),
            2 => Some(Self::EnvironmentOnly),
            3 => Some(Self::SmallCrate),
            4 => Some(Self::Crate),
            5 => Some(Self::HugeCrate),
            6 => Some(Self::Item),
            7 => Some(Self::Projectile),
            8 => Some(Self::Machine),
            9 => Some(Self::EarlyMoverMachine),
            10 => Some(Self::Creature),
            11 => Some(Self::Biped),
            12 => Some(Self::DeadBiped),
            13 => Some(Self::SuperCollidableRagdoll),
            14 => Some(Self::Ragdoll),
            15 => Some(Self::Vehicle),
            16 => Some(Self::VehicleFrictionPoints),
            17 => Some(Self::ForgeDynamicScenery),
            18 => Some(Self::SmallExpensivePlant),
            19 => Some(Self::ExpensivePlant),
            20 => Some(Self::Proxy),
            21 => Some(Self::HugeVehicle),
            22 => Some(Self::Behemoth),
            23 => Some(Self::CharacterPosture),
            24 => Some(Self::ItemBlocker),
            25 => Some(Self::User00),
            26 => Some(Self::User01),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        HAVOK_COLLISION_GROUPS[self as usize]
    }
}

/// Exact engine names of all 27 Havok collision groups (`dll+0x9f6830`).
/// Note: index 17 preserves the engine's exact `"forge dynamic scenary"` spelling.
pub const HAVOK_COLLISION_GROUPS: [&str; HAVOK_COLLISION_GROUP_COUNT] = [
    "everything",
    "environment",
    "environment only",
    "small crate",
    "crate",
    "huge crate",
    "item",
    "projectile",
    "machine",
    "early mover machine",
    "creature",
    "biped",
    "dead biped",
    "super collidable ragdoll",
    "ragdoll",
    "vehicle",
    "vehicle friction points",
    "forge dynamic scenary",
    "small expensive plant",
    "expensive plant",
    "proxy",
    "huge vehicle",
    "behemoth",
    "character posture",
    "item blocker",
    "user00",
    "user01",
];

/// Descriptor for a Havok or water physics runtime data array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HavokArraySpec {
    pub name: &'static str,
    pub element_size: usize,
    pub max_count: usize,
    pub tls_offset: Option<usize>,
    pub ctor_rva: u32,
}

/// All Havok & water physics runtime data arrays traced in CU4.
pub const HAVOK_ARRAY_SPECS: [HavokArraySpec; 5] = [
    HavokArraySpec {
        name: "havok components",
        element_size: 0xc0,
        max_count: 1500,
        tls_offset: None,
        ctor_rva: 0x002d_d148,
    },
    HavokArraySpec {
        name: "havok contact points",
        element_size: 0x50,
        max_count: 1024,
        tls_offset: None,
        ctor_rva: 0x002d_d24c,
    },
    HavokArraySpec {
        name: "havok proxies",
        element_size: 0x50,
        max_count: 16,
        tls_offset: Some(0x268),
        ctor_rva: 0x0037_54a0,
    },
    HavokArraySpec {
        name: "ragdolls",
        element_size: 0x1d4,
        max_count: 7,
        tls_offset: Some(0x338),
        ctor_rva: 0x002d_d587,
    },
    HavokArraySpec {
        name: "water physics cache",
        element_size: 0x9c,
        max_count: 96,
        tls_offset: None,
        ctor_rva: 0x0031_7390,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn physics_constants_layout_and_defaults() {
        assert_eq!(size_of::<PhysicsConstants>(), PHYSICS_CONSTANTS_SIZE);
        assert_eq!(offset_of!(PhysicsConstants, gravity), 0x00);
        assert_eq!(offset_of!(PhysicsConstants, water_density), 0x04);
        assert_eq!(offset_of!(PhysicsConstants, air_density), 0x08);
        assert_eq!(offset_of!(PhysicsConstants, velocity_frame), 0x0c);
        assert_eq!(offset_of!(PhysicsConstants, ground_adhesion_disabled_until_tick), 0x18);
        assert_eq!(offset_of!(PhysicsConstants, walkable_slope_cosine), 0x1c);

        let mut pc = PhysicsConstants::default();
        assert!((pc.gravity - 4.171_259_4).abs() < 1e-5);
        assert!((pc.gravity_m_s2() - 12.714).abs() < 0.01);
        assert!((pc.walkable_slope_cosine - (35.0_f32.to_radians().cos())).abs() < 1e-5);

        // Unchanged gravity returns false; changed returns true
        assert!(!pc.set_gravity_scale(1.0));
        assert!(pc.set_gravity_scale(0.5));
        assert!((pc.gravity - DEFAULT_GRAVITY_WU_S2 * 0.5).abs() < 1e-5);

        // Ground adhesion clamp [0.0, 5.0] s
        pc.disable_ground_adhesion(99.0, 100, 60);
        assert_eq!(pc.ground_adhesion_disabled_until_tick, 400);
        assert!(pc.is_ground_adhesion_disabled(399));
        assert!(!pc.is_ground_adhesion_disabled(400));
    }

    #[test]
    fn velocity_projection_and_collision_groups() {
        let v = local_to_world_velocity([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 2.0, 3.0, 4.0);
        assert_eq!(v, [2.0, 3.0, 4.0]);

        assert_eq!(HAVOK_COLLISION_GROUPS.len(), 27);
        for i in 0..27u8 {
            let g = HavokCollisionGroup::from_u8(i).unwrap();
            assert_eq!(g as u8, i);
            assert!(!g.name().is_empty());
        }
        assert_eq!(HavokCollisionGroup::ForgeDynamicScenery.name(), "forge dynamic scenary");
        assert_eq!(HavokCollisionGroup::from_u8(27), None);
    }
}
