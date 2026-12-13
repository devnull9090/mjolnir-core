//! Clean-room Rust model of Halo: Campaign Evolved's physics, biped/vehicle
//! locomotion, Havok rigid-body configuration, and water physics.
//!
//! Every constant, RVA, and algorithm matches `docs/engine_physics_vehicles.md` (CU4).

pub mod constants;
pub mod contacts;
pub mod rvas;
pub mod vehicles;

pub use constants::{
    local_to_world_velocity, HavokArraySpec, HavokCollisionGroup, PhysicsConstants,
    DEFAULT_AIR_DENSITY, DEFAULT_GRAVITY_WU_S2, DEFAULT_WALKABLE_SLOPE_COSINE,
    DEFAULT_WATER_DENSITY, HAVOK_ARRAY_SPECS, HAVOK_COLLISION_GROUPS, HAVOK_COLLISION_GROUP_COUNT,
    HAVOK_VELOCITY_EPSILON_SQ, MAX_GROUND_ADHESION_DISABLE_SECS,
    MIN_HAVOK_BIPED_OBJECT_ACCELERATION, MIN_HAVOK_OBJECT_ACCELERATION,
    PHYSICS_CONSTANTS_SIZE, PHYSICS_CONSTANTS_TLS_OFFSET, WATER_PHYSICS_VELOCITY_MAX,
    WATER_PHYSICS_VELOCITY_MIN, WORLD_UNITS_TO_METERS,
};
pub use contacts::{
    detect_sphere_sphere_contacts, detect_world_sphere_contacts, solve_contacts, ContactManifold,
    ContactSolverConfig, RigidBodyMaterial, RigidBodyState,
};
pub use vehicles::{
    select_vehicle_type, step_vehicle_suspension, MotorTaskSpec, VehiclePhysicsSpec,
    VehiclePhysicsType, VehicleStepResult, VehicleSuspensionSpec, MOTOR_TASK_COUNT,
    MOTOR_TASK_SPECS, VEHICLE_MOTOR_TASK_INDEX, VEHICLE_PHYSICS_BLOCKS_TAG_OFFSET,
    VEHICLE_PHYSICS_TYPE_COUNT, VEHICLE_PHYSICS_TYPE_SPECS,
};
