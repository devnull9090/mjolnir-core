//! Exact CU4 `data_array` (`0x70` B) and `object` header (`0x18` B) layouts,
//! all 14 `g_object_type_definitions` (`dll+0x8ca850`), all 20 UE5 `Host[38]`
//! type registrations (`dll+0x3b820`), core TLS array specs, and key
//! `object_datum` / `player_datum` offsets.

/// Magic constant `'d@t@'` stored at `DataArrayHeader + 0x28`.
pub const DATA_ARRAY_MAGIC: u32 = 0x6440_7440;

/// Exact byte size of a Blam `data_array` header.
pub const DATA_ARRAY_HEADER_SIZE: usize = 0x70;

/// Exact byte size of one `object` table header entry (`TLS+0x20`).
pub const OBJECT_HEADER_SIZE: usize = 0x18;

/// Exact byte size of one `players` table datum (`TLS+0x30`, max 16).
pub const PLAYER_DATUM_SIZE: usize = 0x4b0;

/// Total world object classes in `g_object_type_definitions` (`dll+0x8ca850`).
pub const OBJECT_TYPE_COUNT: usize = 14;

/// Total Blam → UE5 type registrations pushed to `Host[38]` by `dll+0x3b820`.
pub const UE5_TYPE_REGISTRATION_COUNT: usize = 20;

/// Exact `0x70`-byte Blam `data_array` header verified against `0x181010`
/// (`players`), `0x59c520` (`object`/`lights`), and live CU4 memory dumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct DataArrayHeader {
    /// `+0x00`: NUL-terminated ASCII name (up to 31 characters).
    pub name: [u8; 32],
    /// `+0x20`: Byte stride of one element.
    pub element_size: u64,
    /// `+0x28`: Magic signature [`DATA_ARRAY_MAGIC`] (`0x6440_7440`, `'d@t@'`).
    pub magic: u32,
    /// `+0x2c`: Maximum slot capacity.
    pub maximum_count: u32,
    /// `+0x30`: Power-of-two element alignment shift.
    pub alignment_bits: u8,
    /// `+0x31`: Non-zero once reset for a live match (0 at frontend).
    pub valid: u8,
    /// `+0x32`: Array flags (constructors OR in `0x0004`).
    pub flags: u16,
    /// `+0x34`: Padding.
    pub _pad34: u32,
    /// `+0x38`: Backing allocator pointer.
    pub allocator: u64,
    /// `+0x40`: Reserved / internal cursor.
    pub _reserved40: u32,
    /// `+0x44`: High-water mark (`first_unallocated`).
    pub first_unallocated: u32,
    /// `+0x48`: Currently live slot count (`actual_count`).
    pub actual_count: u32,
    /// `+0x4c`: Next handle generation counter (`next_identifier`).
    pub next_identifier: u16,
    /// `+0x4e`: Padding.
    pub _pad4e: u16,
    /// `+0x50`: Pointer to contiguous element storage (`header + 0x70` when inline).
    pub data_ptr: u64,
    /// `+0x58`: Pointer to in-use slot bitset.
    pub bitset_ptr: u64,
    /// `+0x60`: Byte offset from header to elements (`0x70`).
    pub data_offset: u64,
    /// `+0x68`: Byte offset from header to in-use bitset (`0x70 + maximum_count * element_size`).
    pub bitset_offset: u64,
}

impl DataArrayHeader {
    /// Returns `true` when `magic == DATA_ARRAY_MAGIC` and count invariants hold.
    pub const fn is_well_formed(&self) -> bool {
        self.magic == DATA_ARRAY_MAGIC
            && self.element_size > 0
            && self.first_unallocated <= self.maximum_count
            && self.actual_count <= self.first_unallocated
    }
}

/// Computes the deterministic initial `u16` handle generation counter that Blam
/// seeds for a `data_array` from the first two bytes of its ASCII name:
/// `((name[1] << 8) | name[0]) | 0x8000`.
///
/// Examples traced on CU4:
/// - `"object"` -> `0xE26F`
/// - `"players"` -> `0xEC70`
/// - `"tag instance"` -> `0xE174`
pub const fn data_array_generation_seed(name: &[u8]) -> Option<u16> {
    if name.len() < 2 {
        return None;
    }
    Some((((name[1] as u16) << 8) | (name[0] as u16)) | 0x8000)
}

/// Exact `0x18`-byte element in the `object` data array (`TLS+0x20`, max 2048).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ObjectHeader {
    /// `+0x00`: Handle reuse generation counter (high 16 bits of the object handle).
    pub generation: u16,
    /// `+0x02`: Header flags byte.
    pub flags: u8,
    /// `+0x03`: Cluster/sub-flag byte.
    pub cluster_flags: u8,
    /// `+0x04`: Blam object class index (`0..=13`, [`ObjectClass`]).
    pub object_type: u16,
    /// `+0x06`: Allocated byte size of the datum in the object pool.
    pub datum_size: u16,
    /// `+0x08`: Offset/block metadata inside the object memory pool.
    pub pool_offset: u32,
    /// `+0x0c`: Slot index (on multiplayer clients, holds the host's slot index).
    pub host_index: u32,
    /// `+0x10`: Live pointer to the `object_datum` in the object memory pool.
    pub datum_ptr: u64,
}

impl ObjectHeader {
    /// Constructs a 32-bit Blam object handle from this header's generation and local slot index.
    pub const fn handle(&self, slot_index: u16) -> u32 {
        ((self.generation as u32) << 16) | (slot_index as u32)
    }
}

/// All 14 concrete world object classes (`0..=13`) in `g_object_type_definitions` (`dll+0x8ca850`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ObjectClass {
    Biped = 0,
    Vehicle = 1,
    Weapon = 2,
    Equipment = 3,
    Terminal = 4,
    Projectile = 5,
    Scenery = 6,
    Machine = 7,
    Control = 8,
    SoundScenery = 9,
    Crate = 10,
    Creature = 11,
    Giant = 12,
    EffectScenery = 13,
}

impl ObjectClass {
    /// Converts a raw Blam object type index (`0..=13`) into an [`ObjectClass`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Biped),
            1 => Some(Self::Vehicle),
            2 => Some(Self::Weapon),
            3 => Some(Self::Equipment),
            4 => Some(Self::Terminal),
            5 => Some(Self::Projectile),
            6 => Some(Self::Scenery),
            7 => Some(Self::Machine),
            8 => Some(Self::Control),
            9 => Some(Self::SoundScenery),
            10 => Some(Self::Crate),
            11 => Some(Self::Creature),
            12 => Some(Self::Giant),
            13 => Some(Self::EffectScenery),
            _ => None,
        }
    }

    /// Returns the CU4 [`ObjectTypeSpec`] for this class.
    pub const fn spec(self) -> &'static ObjectTypeSpec {
        &OBJECT_TYPE_SPECS[self as usize]
    }

    /// Returns the single-bit mask `1u32 << (self as u8)` used in `0x11d20` class dispatch.
    pub const fn bit(self) -> u32 {
        1u32 << (self as u8)
    }

    /// Returns `true` for unit subclasses (`biped`, `vehicle`, `giant`; bitmask `0x1003`).
    pub const fn is_unit(self) -> bool {
        (self.bit() & super::sync::UNIT_TYPE_MASK) != 0
    }

    /// Returns `true` for item subclasses (`weapon`, `equipment`).
    pub const fn is_item(self) -> bool {
        matches!(self, Self::Weapon | Self::Equipment)
    }

    /// Returns `true` for device subclasses (`terminal`, `machine`, `control`; bitmask `0x190`).
    pub const fn is_device(self) -> bool {
        (self.bit() & super::sync::DEVICE_TYPE_MASK) != 0
    }
}

/// Metadata for one entry in `g_object_type_definitions` (`dll+0x8ca850`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectTypeSpec {
    pub class: ObjectClass,
    pub fourcc: [u8; 4],
    pub name: &'static str,
    pub definition_rva: u32,
    pub datum_size: u16,
    pub hierarchy: &'static str,
    /// Corresponding UE5 `Host[38]` registration ID pushed by `0x3b820`.
    pub ue5_type_id: u8,
}

/// Complete CU4 `g_object_type_definitions[14]` table traced from `dll+0x8ca850`.
pub const OBJECT_TYPE_SPECS: [ObjectTypeSpec; OBJECT_TYPE_COUNT] = [
    ObjectTypeSpec { class: ObjectClass::Biped, fourcc: *b"bipd", name: "biped", definition_rva: 0xd6ed60, datum_size: 0x0df8, hierarchy: "object -> motor -> unit -> biped", ue5_type_id: 0x00 },
    ObjectTypeSpec { class: ObjectClass::Vehicle, fourcc: *b"vehi", name: "vehicle", definition_rva: 0xd6ef70, datum_size: 0x0dc0, hierarchy: "object -> motor -> unit -> vehicle", ue5_type_id: 0x0b },
    ObjectTypeSpec { class: ObjectClass::Weapon, fourcc: *b"weap", name: "weapon", definition_rva: 0xd6f180, datum_size: 0x0330, hierarchy: "object -> item -> weapon", ue5_type_id: 0x0c },
    ObjectTypeSpec { class: ObjectClass::Equipment, fourcc: *b"eqip", name: "equipment", definition_rva: 0xd6f390, datum_size: 0x0204, hierarchy: "object -> item -> equipment", ue5_type_id: 0x05 },
    ObjectTypeSpec { class: ObjectClass::Terminal, fourcc: *b"term", name: "terminal", definition_rva: 0xd6fff0, datum_size: 0x01c0, hierarchy: "object -> device -> terminal", ue5_type_id: 0x0a },
    ObjectTypeSpec { class: ObjectClass::Projectile, fourcc: *b"proj", name: "projectile", definition_rva: 0xa51a80, datum_size: 0x024c, hierarchy: "object -> projectile", ue5_type_id: 0x08 },
    ObjectTypeSpec { class: ObjectClass::Scenery, fourcc: *b"scen", name: "scenery", definition_rva: 0xd6f5a0, datum_size: 0x01d0, hierarchy: "object -> scenery", ue5_type_id: 0x09 },
    ObjectTypeSpec { class: ObjectClass::Machine, fourcc: *b"mach", name: "machine", definition_rva: 0xd6fde0, datum_size: 0x01c8, hierarchy: "object -> device -> machine", ue5_type_id: 0x07 },
    ObjectTypeSpec { class: ObjectClass::Control, fourcc: *b"ctrl", name: "control", definition_rva: 0xd70200, datum_size: 0x01c4, hierarchy: "object -> device -> control", ue5_type_id: 0x01 },
    ObjectTypeSpec { class: ObjectClass::SoundScenery, fourcc: *b"ssce", name: "sound_scenery", definition_rva: 0xd6f7b0, datum_size: 0x01a8, hierarchy: "object -> sound_scenery", ue5_type_id: 0x11 },
    ObjectTypeSpec { class: ObjectClass::Crate, fourcc: *b"bloc", name: "crate", definition_rva: 0xd6f9c0, datum_size: 0x01a0, hierarchy: "object -> crate", ue5_type_id: 0x02 },
    ObjectTypeSpec { class: ObjectClass::Creature, fourcc: *b"crea", name: "creature", definition_rva: 0xa51660, datum_size: 0x0294, hierarchy: "object -> motor -> creature", ue5_type_id: 0x03 },
    ObjectTypeSpec { class: ObjectClass::Giant, fourcc: *b"gint", name: "giant", definition_rva: 0xd70410, datum_size: 0x3be0, hierarchy: "object -> motor -> unit -> giant", ue5_type_id: 0x06 },
    ObjectTypeSpec { class: ObjectClass::EffectScenery, fourcc: *b"efsc", name: "effect scenery", definition_rva: 0xd70620, datum_size: 0x019c, hierarchy: "object -> effect scenery", ue5_type_id: 0x04 },
];

/// Asset categories passed to UE5 `Host[38]` by `0x3b820` (`0..=6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Ue5TypeCategory {
    Object = 0,
    Effect = 1,
    Sound = 2,
    SoundLooping = 3,
    SoundCombiner = 4,
    Cinematic = 5,
    DamageResponse = 6,
}

/// One Blam → UE5 type registration pushed to `Host[38]` (`exe+0xc10fa18`) by `dll+0x3b820`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ue5TypeRegistration {
    pub ue5_type_id: u8,
    pub category: Ue5TypeCategory,
    pub fourcc: [u8; 4],
    pub object_class: Option<ObjectClass>,
}

/// All 20 Blam → UE5 type IDs (`0x00..=0x13`) registered at startup by `dll+0x3b820`.
pub const UE5_TYPE_REGISTRATIONS: [Ue5TypeRegistration; UE5_TYPE_REGISTRATION_COUNT] = [
    Ue5TypeRegistration { ue5_type_id: 0x00, category: Ue5TypeCategory::Object, fourcc: *b"bipd", object_class: Some(ObjectClass::Biped) },
    Ue5TypeRegistration { ue5_type_id: 0x01, category: Ue5TypeCategory::Object, fourcc: *b"ctrl", object_class: Some(ObjectClass::Control) },
    Ue5TypeRegistration { ue5_type_id: 0x02, category: Ue5TypeCategory::Object, fourcc: *b"bloc", object_class: Some(ObjectClass::Crate) },
    Ue5TypeRegistration { ue5_type_id: 0x03, category: Ue5TypeCategory::Object, fourcc: *b"crea", object_class: Some(ObjectClass::Creature) },
    Ue5TypeRegistration { ue5_type_id: 0x04, category: Ue5TypeCategory::Object, fourcc: *b"efsc", object_class: Some(ObjectClass::EffectScenery) },
    Ue5TypeRegistration { ue5_type_id: 0x05, category: Ue5TypeCategory::Object, fourcc: *b"eqip", object_class: Some(ObjectClass::Equipment) },
    Ue5TypeRegistration { ue5_type_id: 0x06, category: Ue5TypeCategory::Object, fourcc: *b"gint", object_class: Some(ObjectClass::Giant) },
    Ue5TypeRegistration { ue5_type_id: 0x07, category: Ue5TypeCategory::Object, fourcc: *b"mach", object_class: Some(ObjectClass::Machine) },
    Ue5TypeRegistration { ue5_type_id: 0x08, category: Ue5TypeCategory::Object, fourcc: *b"proj", object_class: Some(ObjectClass::Projectile) },
    Ue5TypeRegistration { ue5_type_id: 0x09, category: Ue5TypeCategory::Object, fourcc: *b"scen", object_class: Some(ObjectClass::Scenery) },
    Ue5TypeRegistration { ue5_type_id: 0x0a, category: Ue5TypeCategory::Object, fourcc: *b"term", object_class: Some(ObjectClass::Terminal) },
    Ue5TypeRegistration { ue5_type_id: 0x0b, category: Ue5TypeCategory::Object, fourcc: *b"vehi", object_class: Some(ObjectClass::Vehicle) },
    Ue5TypeRegistration { ue5_type_id: 0x0c, category: Ue5TypeCategory::Object, fourcc: *b"weap", object_class: Some(ObjectClass::Weapon) },
    Ue5TypeRegistration { ue5_type_id: 0x0d, category: Ue5TypeCategory::Effect, fourcc: *b"effe", object_class: None },
    Ue5TypeRegistration { ue5_type_id: 0x0e, category: Ue5TypeCategory::Sound, fourcc: *b"snd!", object_class: None },
    Ue5TypeRegistration { ue5_type_id: 0x0f, category: Ue5TypeCategory::SoundLooping, fourcc: *b"lsnd", object_class: None },
    Ue5TypeRegistration { ue5_type_id: 0x10, category: Ue5TypeCategory::SoundCombiner, fourcc: *b"scmb", object_class: None },
    Ue5TypeRegistration { ue5_type_id: 0x11, category: Ue5TypeCategory::Object, fourcc: *b"ssce", object_class: Some(ObjectClass::SoundScenery) },
    Ue5TypeRegistration { ue5_type_id: 0x12, category: Ue5TypeCategory::Cinematic, fourcc: *b"cine", object_class: None },
    Ue5TypeRegistration { ue5_type_id: 0x13, category: Ue5TypeCategory::DamageResponse, fourcc: *b"drdf", object_class: None },
];

/// Descriptor for one core runtime Blam `data_array` traced across CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlsDataArraySpec {
    pub name: &'static str,
    pub element_size: u32,
    pub max_count: u32,
    /// Offset inside the `0x650`-byte TLS block, or `None` for non-TLS gamestate/network arrays.
    pub tls_offset: Option<usize>,
    pub ctor_rva: Option<u32>,
}

/// Core runtime `data_array` specifications traced from CU4 `'d@t@'` constructors.
pub const TLS_DATA_ARRAYS: [TlsDataArraySpec; 21] = [
    TlsDataArraySpec { name: "object", element_size: 0x0018, max_count: 2048, tls_offset: Some(0x020), ctor_rva: Some(0x59d041) },
    TlsDataArraySpec { name: "actor", element_size: 0x0d10, max_count: 96, tls_offset: Some(0x028), ctor_rva: Some(0x07e931) },
    TlsDataArraySpec { name: "players", element_size: 0x04b0, max_count: 16, tls_offset: Some(0x030), ctor_rva: Some(0x1810d5) },
    TlsDataArraySpec { name: "squad", element_size: 0x00ec, max_count: 512, tls_offset: Some(0x058), ctor_rva: None },
    TlsDataArraySpec { name: "effect", element_size: 0x00b0, max_count: 920, tls_offset: Some(0x090), ctor_rva: Some(0x25905e) },
    TlsDataArraySpec { name: "sim. object glue", element_size: 0x000c, max_count: 4096, tls_offset: Some(0x0c0), ctor_rva: Some(0x4d68db) },
    TlsDataArraySpec { name: "fire team", element_size: 0x00d4, max_count: 16, tls_offset: Some(0x138), ctor_rva: Some(0x2a231b) },
    TlsDataArraySpec { name: "collision hierarchy node headers", element_size: 0x001c, max_count: 6144, tls_offset: Some(0x140), ctor_rva: Some(0x36f3d4) },
    TlsDataArraySpec { name: "lights", element_size: 0x00bc, max_count: 600, tls_offset: Some(0x178), ctor_rva: Some(0x59cd02) },
    TlsDataArraySpec { name: "cached object render states", element_size: 0x01e8, max_count: 1024, tls_offset: Some(0x218), ctor_rva: Some(0x455ee1) },
    TlsDataArraySpec { name: "havok proxies", element_size: 0x0050, max_count: 16, tls_offset: Some(0x268), ctor_rva: Some(0x37555b) },
    TlsDataArraySpec { name: "hs globals", element_size: 0x0008, max_count: 4096, tls_offset: Some(0x2f0), ctor_rva: Some(0x1f4ff7) },
    TlsDataArraySpec { name: "ragdolls", element_size: 0x01d4, max_count: 7, tls_offset: Some(0x338), ctor_rva: Some(0x2dd618) },
    TlsDataArraySpec { name: "det hs thread", element_size: 0x052c, max_count: 320, tls_offset: Some(0x360), ctor_rva: Some(0x1f4e0b) },
    TlsDataArraySpec { name: "megalo_objects", element_size: 0x0094, max_count: 512, tls_offset: Some(0x3a0), ctor_rva: Some(0x2ac8cb) },
    TlsDataArraySpec { name: "predicted data", element_size: 0x0008, max_count: 200, tls_offset: Some(0x3b0), ctor_rva: Some(0x334c37) },
    TlsDataArraySpec { name: "chud widgets[0]", element_size: 0x0020, max_count: 128, tls_offset: Some(0x528), ctor_rva: Some(0x468382) },
    TlsDataArraySpec { name: "havok components", element_size: 0x00c0, max_count: 1500, tls_offset: None, ctor_rva: Some(0x2dd1dd) },
    TlsDataArraySpec { name: "havok contact points", element_size: 0x0050, max_count: 1024, tls_offset: None, ctor_rva: Some(0x2dd2c5) },
    TlsDataArraySpec { name: "script node", element_size: 0x0018, max_count: 64512, tls_offset: None, ctor_rva: Some(0x1f4b41) },
    TlsDataArraySpec { name: "simulation distributed view", element_size: 0x14f38, max_count: 16, tls_offset: None, ctor_rva: Some(0x4f66a4) },
];

/// Frequently dereferenced singleton slots inside the `0x650`-byte CU4 TLS block.
pub mod tls_offsets {
    pub const GAMESTATE_VALID_FLAG: usize = 0x014;
    pub const OBJECT_ARRAY: usize = 0x020;
    pub const ACTOR_ARRAY: usize = 0x028;
    pub const PLAYERS_ARRAY: usize = 0x030;
    pub const GAME_ENGINE_GLOBALS: usize = 0x038;
    pub const SQUAD_ARRAY: usize = 0x058;
    pub const GAME_OPTIONS: usize = 0x060;
    pub const AI_PERCEPTION_STATE: usize = 0x070;
    pub const EFFECT_ARRAY: usize = 0x090;
    pub const ANIMATION_CLOCK: usize = 0x098;
    pub const SIM_OBJECT_GLUE_ARRAY: usize = 0x0c0;
    pub const LOCAL_PLAYER_MAPPING: usize = 0x118;
    pub const AI_ALLEGIANCE_GLOBALS: usize = 0x130;
    pub const FIRE_TEAM_ARRAY: usize = 0x138;
    pub const LIGHTS_ARRAY: usize = 0x178;
    pub const GAME_TIME_GLOBALS: usize = 0x228;
    pub const MAP_VARIANT_GLOBALS: usize = 0x250;
    pub const HAVOK_PROXIES_ARRAY: usize = 0x268;
}

/// Verified CU4 field offsets inside `object_datum` and its subclasses (`unit`, `biped`, `vehicle`, `item`, `device`, `projectile`).
pub mod object_datum_offsets {
    pub const DEFINITION_TAG_HANDLE: usize = 0x000;
    /// Bit 0 = hidden/in-limbo (`0x5a5fe0`, Megalo Action `106`).
    pub const OBJECT_FLAGS: usize = 0x004;
    pub const NEXT_SIBLING_HANDLE: usize = 0x00c;
    pub const FIRST_CHILD_HANDLE: usize = 0x010;
    pub const PARENT_HANDLE: usize = 0x014;
    pub const BOUNDING_SPHERE: usize = 0x020;
    pub const POSITION: usize = 0x044;
    pub const FORWARD: usize = 0x050;
    pub const UP: usize = 0x05c;
    pub const LINEAR_VELOCITY: usize = 0x068;
    pub const ANGULAR_VELOCITY: usize = 0x074;
    pub const SCALE: usize = 0x080;
    pub const HAVOK_COMPONENT_INDEX: usize = 0x0cc;
    pub const PHYSICS_FLAGS: usize = 0x0dc;
    pub const MAX_BODY_VITALITY: usize = 0x108;
    pub const MAX_SHIELD_VITALITY: usize = 0x10c;
    pub const DAMAGE_CAMO_FLAGS: usize = 0x128;
    pub const DAMAGE_SECTIONS_SIZE: usize = 0x174;
    pub const DAMAGE_SECTIONS_OFFSET: usize = 0x176;
    pub const SHADER_PERMUTATION_OFFSET: usize = 0x17e;

    // Unit subclass
    pub const UNIT_AI_ACTOR_HANDLE: usize = 0x1ac;
    /// Two-byte pair `{ i8 campaign_team, i8 multiplayer_team }`.
    pub const UNIT_TEAM_PAIR: usize = 0x1ba;
    pub const UNIT_SEAT_INDEX: usize = 0x328;
    pub const UNIT_AIM_STATE: usize = 0x383;

    // Biped subclass
    pub const BIPED_GROUND_SURFACE: usize = 0x9e4;
    pub const BIPED_GROUND_SECTOR: usize = 0x9e8;
    pub const BIPED_INSTANCED_GEOMETRY_INDEX: usize = 0x9ec;

    // Vehicle subclass
    pub const VEHICLE_SUSPENSION_STATE: usize = 0x9e8;
    pub const VEHICLE_BOOST_SCALAR: usize = 0xaa0;

    // Item / Device / Projectile
    pub const ITEM_STOW_FLAGS: usize = 0x198;
    pub const ITEM_DESPAWN_TIMERS: usize = 0x1a4;
    pub const PROJECTILE_FLAGS: usize = 0x1aa;
    pub const TERMINAL_FLAGS: usize = 0x1bc;
    pub const MACHINE_PHASE: usize = 0x1c0;
}

/// Verified CU4 field offsets inside `player_datum` (`0x4b0` bytes, `TLS+0x30`).
pub mod player_datum_offsets {
    pub const GENERATION: usize = 0x000;
    /// Bit `0x8000` = dead/awaiting respawn; bit `0x800000` = survival/game-over lockout (`0x2a0760`).
    pub const PLAYER_FLAGS: usize = 0x004;
    pub const CONTROLLED_UNIT_HANDLE: usize = 0x028;
    pub const PREVIOUS_UNIT_HANDLE: usize = 0x034;
    pub const LAST_KNOWN_POSITION: usize = 0x038;
    pub const CAMPAIGN_TEAM: usize = 0x0ac;
    pub const MULTIPLAYER_TEAM: usize = 0x0ad;
    /// Written by Megalo Actions `104`/`105` (`0x197560`).
    pub const SPAWN_VEHICLE_TAG_HANDLE: usize = 0x3f4;
    pub const RESPAWN_OR_REQ_STATE: usize = 0x4a4;

    pub const FLAG_DEAD_AWAITING_RESPAWN: u32 = 0x0000_8000;
    pub const FLAG_SURVIVAL_RESPAWN_LOCKOUT: u32 = 0x0080_0000;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn data_array_and_object_header_layouts_match_cu4() {
        assert_eq!(size_of::<DataArrayHeader>(), DATA_ARRAY_HEADER_SIZE);
        assert_eq!(offset_of!(DataArrayHeader, name), 0x00);
        assert_eq!(offset_of!(DataArrayHeader, element_size), 0x20);
        assert_eq!(offset_of!(DataArrayHeader, magic), 0x28);
        assert_eq!(offset_of!(DataArrayHeader, maximum_count), 0x2c);
        assert_eq!(offset_of!(DataArrayHeader, valid), 0x31);
        assert_eq!(offset_of!(DataArrayHeader, flags), 0x32);
        assert_eq!(offset_of!(DataArrayHeader, allocator), 0x38);
        assert_eq!(offset_of!(DataArrayHeader, first_unallocated), 0x44);
        assert_eq!(offset_of!(DataArrayHeader, actual_count), 0x48);
        assert_eq!(offset_of!(DataArrayHeader, next_identifier), 0x4c);
        assert_eq!(offset_of!(DataArrayHeader, data_ptr), 0x50);
        assert_eq!(offset_of!(DataArrayHeader, bitset_ptr), 0x58);
        assert_eq!(offset_of!(DataArrayHeader, data_offset), 0x60);
        assert_eq!(offset_of!(DataArrayHeader, bitset_offset), 0x68);

        assert_eq!(size_of::<ObjectHeader>(), OBJECT_HEADER_SIZE);
        assert_eq!(offset_of!(ObjectHeader, generation), 0x00);
        assert_eq!(offset_of!(ObjectHeader, flags), 0x02);
        assert_eq!(offset_of!(ObjectHeader, object_type), 0x04);
        assert_eq!(offset_of!(ObjectHeader, datum_size), 0x06);
        assert_eq!(offset_of!(ObjectHeader, pool_offset), 0x08);
        assert_eq!(offset_of!(ObjectHeader, host_index), 0x0c);
        assert_eq!(offset_of!(ObjectHeader, datum_ptr), 0x10);
    }

    #[test]
    fn deterministic_generation_seeds_match_live_cu4_handles() {
        assert_eq!(data_array_generation_seed(b"object"), Some(0xE26F));
        assert_eq!(data_array_generation_seed(b"players"), Some(0xEC70));
        assert_eq!(data_array_generation_seed(b"tag instance"), Some(0xE174));
        assert_eq!(data_array_generation_seed(b"x"), None);
    }

    #[test]
    fn object_types_and_ue5_registrations_cross_match() {
        assert_eq!(OBJECT_TYPE_SPECS.len(), 14);
        assert_eq!(UE5_TYPE_REGISTRATIONS.len(), 20);
        for (i, spec) in OBJECT_TYPE_SPECS.iter().enumerate() {
            assert_eq!(spec.class as usize, i);
            assert_eq!(ObjectClass::from_u8(i as u8), Some(spec.class));
            let reg = &UE5_TYPE_REGISTRATIONS[spec.ue5_type_id as usize];
            assert_eq!(reg.ue5_type_id, spec.ue5_type_id);
            assert_eq!(reg.category, Ue5TypeCategory::Object);
            assert_eq!(reg.fourcc, spec.fourcc);
            assert_eq!(reg.object_class, Some(spec.class));
        }
        for (i, reg) in UE5_TYPE_REGISTRATIONS.iter().enumerate() {
            assert_eq!(reg.ue5_type_id as usize, i);
        }
        assert_eq!(ObjectClass::Giant.spec().datum_size, 0x3be0);
        assert_eq!(ObjectClass::Biped.spec().datum_size, 0x0df8);
        assert_eq!(ObjectClass::Vehicle.spec().datum_size, 0x0dc0);
    }
}
