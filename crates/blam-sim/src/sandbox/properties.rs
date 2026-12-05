//! Complete `0x1c`-byte Forge object property block (`ForgeObjectProperties`),
//! boundary shapes with 11-bit quantization, all 8 flag bits, all 28
//! multiplayer object types, and 5 teleporter passability flags.
//!
//! Wire codec mirrors `0x32ff40` (encode), `0x330230` (decode), `0x686440` /
//! `0x686520` (boundary shape), `0x686840` (11-bit dimension quantizer), and
//! `0x330cb0` (optional 8-bit label).

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::{Result, SimError};

/// Maximum boundary dimension representable in the 11-bit shape wire format
/// (world units).
pub const SHAPE_DIM_MAX: f32 = 200.0;
/// Raw 11-bit sentinel representing [`SHAPE_DIM_MAX`] (`200.0` wu).
pub const SHAPE_QUANT_MAX: u16 = 0x7ff;
/// Exact dequantization step (`200.0 / 2046.0` as IEEE-754 `f32`, `0x3dc83127`).
pub const SHAPE_DEQUANT_STEP: f32 = f32::from_bits(0x3dc8_3127);

/// Quantizes a boundary shape dimension (`0.0..=200.0` wu) into 11 bits,
/// matching `0x686840`.
pub fn quantize_shape_dim(value: f32) -> u16 {
    let clamped = value.clamp(0.0, SHAPE_DIM_MAX);
    if clamped <= 0.0 {
        0
    } else if clamped >= SHAPE_DIM_MAX {
        SHAPE_QUANT_MAX
    } else {
        (1 - (clamped * -10.23_f32) as i32).clamp(1, 2046) as u16
    }
}

/// Dequantizes an 11-bit boundary shape dimension (`0..=2047`) back into world
/// units (`0.0..=200.0`), matching `0x686520`.
pub fn dequantize_shape_dim(raw: u16) -> f32 {
    match raw & SHAPE_QUANT_MAX {
        0 => 0.0,
        SHAPE_QUANT_MAX => SHAPE_DIM_MAX,
        v => ((v - 1) as f32 + 0.5) * SHAPE_DEQUANT_STEP,
    }
}

/// Boundary volume shape type (`ForgeObjectProperties::shape_type`, `+0x10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum BoundaryShapeType {
    #[default]
    None = 0,
    Sphere = 1,
    Cylinder = 2,
    Box = 3,
}

impl BoundaryShapeType {
    pub fn from_u8(raw: u8) -> Result<Self> {
        match raw {
            0 => Ok(Self::None),
            1 => Ok(Self::Sphere),
            2 => Ok(Self::Cylinder),
            3 => Ok(Self::Box),
            other => Err(SimError::InvalidShapeType(other)),
        }
    }
}

/// Structured view of an object's boundary shape (`+0x00..+0x11`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum BoundaryShape {
    #[default]
    None,
    Sphere {
        radius: f32,
    },
    Cylinder {
        radius: f32,
        top: f32,
        bottom: f32,
    },
    Box {
        width: f32,
        length: f32,
        top: f32,
        bottom: f32,
    },
}

/// Object symmetry filter encoded by bits 2 and 3 of `ForgeObjectProperties::flags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum Symmetry {
    #[default]
    Both = 0,
    Symmetric = 1,
    Asymmetric = 2,
}

/// Forge physics mode encoded by bits 6 and 7 of `ForgeObjectProperties::flags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum PhysicsMode {
    #[default]
    Normal = 0,
    Fixed = 1,
    Phased = 2,
}

/// All 8 bits of `ForgeObjectProperties::flags` (`+0x16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(transparent)]
pub struct ForgeObjectFlags(pub u8);

impl ForgeObjectFlags {
    pub const UNIQUE_SPAWN: u8 = 0x01;
    /// Stored inverted relative to the UI label "Place at Start".
    pub const NOT_INITIALLY_PLACED: u8 = 0x02;
    pub const SYMMETRY_SYMMETRIC: u8 = 0x04;
    pub const SYMMETRY_ASYMMETRIC: u8 = 0x08;
    pub const IS_SHORTCUT_OBJECT: u8 = 0x10;
    /// UI label: "Game-Specific".
    pub const HIDE_UNLESS_MEGALO_REQUIRED: u8 = 0x20;
    pub const PHYSICS_FIXED: u8 = 0x40;
    /// Overrides `PHYSICS_FIXED` when set; releasing an object ORs `0x40`,
    /// producing `0xc0` on saved phased objects.
    pub const PHYSICS_PHASED: u8 = 0x80;

    /// Default flags set by `0x32e7c0` when allocating a fresh map-variant entry:
    /// Symmetry = Both (`0x0c`), Place at Start = true, Normal physics.
    pub const NEW_ENTRY_DEFAULT: Self = Self(Self::SYMMETRY_SYMMETRIC | Self::SYMMETRY_ASYMMETRIC);

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn unique_spawn(self) -> bool {
        (self.0 & Self::UNIQUE_SPAWN) != 0
    }

    pub fn set_unique_spawn(&mut self, enabled: bool) {
        self.set_bit(Self::UNIQUE_SPAWN, enabled);
    }

    /// UI property "Place at Start" (inverse of `NOT_INITIALLY_PLACED`).
    pub const fn place_at_start(self) -> bool {
        (self.0 & Self::NOT_INITIALLY_PLACED) == 0
    }

    pub fn set_place_at_start(&mut self, place: bool) {
        self.set_bit(Self::NOT_INITIALLY_PLACED, !place);
    }

    pub const fn is_shortcut(self) -> bool {
        (self.0 & Self::IS_SHORTCUT_OBJECT) != 0
    }

    pub fn set_is_shortcut(&mut self, enabled: bool) {
        self.set_bit(Self::IS_SHORTCUT_OBJECT, enabled);
    }

    /// UI property "Game-Specific" (`HIDE_UNLESS_MEGALO_REQUIRED`).
    pub const fn game_specific(self) -> bool {
        (self.0 & Self::HIDE_UNLESS_MEGALO_REQUIRED) != 0
    }

    pub fn set_game_specific(&mut self, enabled: bool) {
        self.set_bit(Self::HIDE_UNLESS_MEGALO_REQUIRED, enabled);
    }

    /// Decodes bits 2 and 3 into [`Symmetry`], matching `0x32f780` and `0x32f940`:
    /// both set (`0x0c`) or neither set (`0x00`) -> `Both`, only bit 2 (`0x04`)
    /// -> `Symmetric`, only bit 3 (`0x08`) -> `Asymmetric`.
    pub const fn symmetry(self) -> Symmetry {
        let sym = (self.0 & Self::SYMMETRY_SYMMETRIC) != 0;
        let asym = (self.0 & Self::SYMMETRY_ASYMMETRIC) != 0;
        if sym == asym {
            Symmetry::Both
        } else if sym {
            Symmetry::Symmetric
        } else {
            Symmetry::Asymmetric
        }
    }

    pub fn set_symmetry(&mut self, symmetry: Symmetry) {
        self.0 &= !(Self::SYMMETRY_SYMMETRIC | Self::SYMMETRY_ASYMMETRIC);
        match symmetry {
            Symmetry::Both => self.0 |= Self::SYMMETRY_SYMMETRIC | Self::SYMMETRY_ASYMMETRIC,
            Symmetry::Symmetric => self.0 |= Self::SYMMETRY_SYMMETRIC,
            Symmetry::Asymmetric => self.0 |= Self::SYMMETRY_ASYMMETRIC,
        }
    }

    /// Decodes bits 6 and 7 into [`PhysicsMode`], matching `0x2fe9f0` where
    /// bit 7 (`PHYSICS_PHASED`) takes precedence over bit 6 (`PHYSICS_FIXED`).
    pub const fn physics_mode(self) -> PhysicsMode {
        if (self.0 & Self::PHYSICS_PHASED) != 0 {
            PhysicsMode::Phased
        } else if (self.0 & Self::PHYSICS_FIXED) != 0 {
            PhysicsMode::Fixed
        } else {
            PhysicsMode::Normal
        }
    }

    /// Updates physics bits `0x40`/`0x80`. Setting `Phased` writes `0xc0`
    /// (`PHYSICS_PHASED | PHYSICS_FIXED`), matching saved released phased objects.
    pub fn set_physics_mode(&mut self, mode: PhysicsMode) {
        self.0 &= !(Self::PHYSICS_FIXED | Self::PHYSICS_PHASED);
        match mode {
            PhysicsMode::Normal => {}
            PhysicsMode::Fixed => self.0 |= Self::PHYSICS_FIXED,
            PhysicsMode::Phased => self.0 |= Self::PHYSICS_FIXED | Self::PHYSICS_PHASED,
        }
    }

    /// Maps Forge flag bits `0..=5` to the placement `mp + 0x2b` flags byte
    /// constructed by `0x32f780`:
    /// - bit 0 (`0x01`): `unique_spawn`
    /// - bit 1 (`0x02`): `not_initially_placed`
    /// - bit 2 (`0x04`): `hide_unless_megalo_required`
    /// - bit 3 (`0x08`): `is_shortcut_object`
    pub const fn to_placement_mp_flags(self) -> u8 {
        let mut out = 0u8;
        if self.unique_spawn() {
            out |= 0x01;
        }
        if (self.0 & Self::NOT_INITIALLY_PLACED) != 0 {
            out |= 0x02;
        }
        if self.game_specific() {
            out |= 0x04;
        }
        if self.is_shortcut() {
            out |= 0x08;
        }
        out
    }

    /// Maps Forge flag bits to the live `mp_data + 0x12` bitmask written by
    /// `0x32f940` (`0x0080`, `0x0100`, `0x0200`, `0x0400`).
    pub const fn to_live_mp_data_flags(self) -> u16 {
        let mut out = 0u16;
        if self.unique_spawn() {
            out |= 0x0080;
        }
        if (self.0 & Self::NOT_INITIALLY_PLACED) != 0 {
            out |= 0x0100;
        }
        if self.is_shortcut() {
            out |= 0x0200;
        }
        if self.game_specific() {
            out |= 0x0400;
        }
        out
    }

    fn set_bit(&mut self, mask: u8, enabled: bool) {
        if enabled {
            self.0 |= mask;
        } else {
            self.0 &= !mask;
        }
    }
}

/// All 28 multiplayer object types from CU4 `multiplayer_object_block::type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum MultiplayerObjectType {
    #[default]
    Ordinary = 0,
    Weapon = 1,
    Grenade = 2,
    Projectile = 3,
    Powerup = 4,
    Equipment = 5,
    AmmoPack = 6,
    LightLandVehicle = 7,
    HeavyLandVehicle = 8,
    FlyingVehicle = 9,
    Turret = 10,
    Device = 11,
    TeleporterTwoWay = 12,
    TeleporterSender = 13,
    TeleporterReceiver = 14,
    PlayerSpawnLocation = 15,
    PlayerRespawnZone = 16,
    SecondaryObjective = 17,
    PrimaryObjective = 18,
    NamedLocationArea = 19,
    DangerZone = 20,
    Fireteam1RespawnZone = 21,
    Fireteam2RespawnZone = 22,
    Fireteam3RespawnZone = 23,
    Fireteam4RespawnZone = 24,
    SafeVolume = 25,
    KillVolume = 26,
    CinematicCameraPosition = 27,
}

impl MultiplayerObjectType {
    pub fn from_u8(raw: u8) -> Result<Self> {
        match raw {
            0 => Ok(Self::Ordinary),
            1 => Ok(Self::Weapon),
            2 => Ok(Self::Grenade),
            3 => Ok(Self::Projectile),
            4 => Ok(Self::Powerup),
            5 => Ok(Self::Equipment),
            6 => Ok(Self::AmmoPack),
            7 => Ok(Self::LightLandVehicle),
            8 => Ok(Self::HeavyLandVehicle),
            9 => Ok(Self::FlyingVehicle),
            10 => Ok(Self::Turret),
            11 => Ok(Self::Device),
            12 => Ok(Self::TeleporterTwoWay),
            13 => Ok(Self::TeleporterSender),
            14 => Ok(Self::TeleporterReceiver),
            15 => Ok(Self::PlayerSpawnLocation),
            16 => Ok(Self::PlayerRespawnZone),
            17 => Ok(Self::SecondaryObjective),
            18 => Ok(Self::PrimaryObjective),
            19 => Ok(Self::NamedLocationArea),
            20 => Ok(Self::DangerZone),
            21 => Ok(Self::Fireteam1RespawnZone),
            22 => Ok(Self::Fireteam2RespawnZone),
            23 => Ok(Self::Fireteam3RespawnZone),
            24 => Ok(Self::Fireteam4RespawnZone),
            25 => Ok(Self::SafeVolume),
            26 => Ok(Self::KillVolume),
            27 => Ok(Self::CinematicCameraPosition),
            other => Err(SimError::InvalidObjectType(other)),
        }
    }

    pub const fn is_teleporter(self) -> bool {
        matches!(
            self,
            Self::TeleporterTwoWay | Self::TeleporterSender | Self::TeleporterReceiver
        )
    }
}

/// 5-bit teleporter passability mask stored in `ForgeObjectProperties::extra_1`
/// for types `12..=14`.
///
/// Note: bit 0 is **inverted** (`DISALLOW_PLAYERS`), so `0x00` allows players
/// only and `0x01` disallows players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(transparent)]
pub struct TeleporterPassability(pub u8);

impl TeleporterPassability {
    pub const DISALLOW_PLAYERS: u8 = 0x01;
    pub const ALLOW_LIGHT_LAND_VEHICLES: u8 = 0x02;
    pub const ALLOW_HEAVY_LAND_VEHICLES: u8 = 0x04;
    pub const ALLOW_FLYING_VEHICLES: u8 = 0x08;
    pub const ALLOW_PROJECTILES: u8 = 0x10;
    pub const MASK: u8 = 0x1f;

    pub const fn new(raw: u8) -> Self {
        Self(raw & Self::MASK)
    }

    pub const fn allow_players(self) -> bool {
        (self.0 & Self::DISALLOW_PLAYERS) == 0
    }

    pub fn set_allow_players(&mut self, allow: bool) {
        if allow {
            self.0 &= !Self::DISALLOW_PLAYERS;
        } else {
            self.0 |= Self::DISALLOW_PLAYERS;
        }
    }

    pub const fn allow_light_land_vehicles(self) -> bool {
        (self.0 & Self::ALLOW_LIGHT_LAND_VEHICLES) != 0
    }

    pub fn set_allow_light_land_vehicles(&mut self, allow: bool) {
        self.set_bit(Self::ALLOW_LIGHT_LAND_VEHICLES, allow);
    }

    pub const fn allow_heavy_land_vehicles(self) -> bool {
        (self.0 & Self::ALLOW_HEAVY_LAND_VEHICLES) != 0
    }

    pub fn set_allow_heavy_land_vehicles(&mut self, allow: bool) {
        self.set_bit(Self::ALLOW_HEAVY_LAND_VEHICLES, allow);
    }

    pub const fn allow_flying_vehicles(self) -> bool {
        (self.0 & Self::ALLOW_FLYING_VEHICLES) != 0
    }

    pub fn set_allow_flying_vehicles(&mut self, allow: bool) {
        self.set_bit(Self::ALLOW_FLYING_VEHICLES, allow);
    }

    pub const fn allow_projectiles(self) -> bool {
        (self.0 & Self::ALLOW_PROJECTILES) != 0
    }

    pub fn set_allow_projectiles(&mut self, allow: bool) {
        self.set_bit(Self::ALLOW_PROJECTILES, allow);
    }

    fn set_bit(&mut self, mask: u8, enabled: bool) {
        if enabled {
            self.0 |= mask;
        } else {
            self.0 &= !mask;
        }
        self.0 &= Self::MASK;
    }
}

/// Team affiliation stored in `ForgeObjectProperties::team` (`+0x17`, `-1..=8`).
/// Wire encoding stores `(team + 1)` in 4 bits (`0..=9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(i8)]
pub enum Team {
    None = -1,
    Red = 0,
    Blue = 1,
    Green = 2,
    Orange = 3,
    Purple = 4,
    Gold = 5,
    Brown = 6,
    Pink = 7,
    #[default]
    Neutral = 8,
}

impl Team {
    pub fn from_i8(raw: i8) -> Result<Self> {
        match raw {
            -1 => Ok(Self::None),
            0 => Ok(Self::Red),
            1 => Ok(Self::Blue),
            2 => Ok(Self::Green),
            3 => Ok(Self::Orange),
            4 => Ok(Self::Purple),
            5 => Ok(Self::Gold),
            6 => Ok(Self::Brown),
            7 => Ok(Self::Pink),
            8 => Ok(Self::Neutral),
            other => Err(SimError::InvalidTeam(other)),
        }
    }

    pub const fn to_wire_4bit(self) -> u32 {
        (self as i8 + 1) as u32
    }

    pub fn from_wire_4bit(raw: u32) -> Result<Self> {
        Self::from_i8((raw as i8) - 1)
    }
}

/// Optional primary change-color index (`0..=7`) looked up in `matg + 0xe8/+0xec`
/// by `0x32b980`. `-1` means default / team-inherited color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObjectColor(pub Option<u8>);

impl ObjectColor {
    pub fn from_raw(raw: i8) -> Result<Self> {
        match raw {
            -1 => Ok(Self(None)),
            0..=7 => Ok(Self(Some(raw as u8))),
            other => Err(SimError::InvalidColor(other)),
        }
    }

    pub fn to_raw(self) -> Result<i8> {
        match self.0 {
            None => Ok(-1),
            Some(c @ 0..=7) => Ok(c as i8),
            Some(other) => Err(SimError::InvalidColor(other as i8)),
        }
    }
}

/// Type-dependent extra properties packed in `+0x18..+0x1a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TypeExtras {
    #[default]
    None,
    /// Type `1` (`Weapon`): spare magazines (`ammo = (spare_clips + 1) * mag_size`).
    WeaponSpareClips(u8),
    /// Types `12..=14` (`Teleporter*`): 5-bit channel (`0..=31`) + 5-bit passability.
    Teleporter {
        channel: u8,
        passability: TeleporterPassability,
    },
    /// Type `19` (`NamedLocationArea`): optional location string index (`0..=254`, `-1` = None).
    LocationName(Option<u8>),
}

/// Exact `0x1c`-byte (28-byte) Forge object property block stored at
/// `MapVariantEntry + 0x30` and at `EditorRequestRaw + 0x08` for Request 5.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct ForgeObjectProperties {
    pub shape_width_or_radius: f32,
    pub shape_length: f32,
    pub shape_top: f32,
    pub shape_bottom: f32,
    pub shape_type: u8,
    pub spawn_order: i8,
    pub respawn_time: u8,
    pub object_type: u8,
    pub label: i16,
    pub flags: u8,
    pub team: i8,
    pub extra_0: u8,
    pub extra_1: u8,
    pub color: i8,
    pub _pad: u8,
}

impl Default for ForgeObjectProperties {
    fn default() -> Self {
        Self::new_entry_default()
    }
}

impl ForgeObjectProperties {
    pub const SIZE: usize = 0x1c;

    /// Matches the fresh map-variant entry initialization in `0x32e7c0`:
    /// Symmetry Both (`0x0c`), Neutral team (`8`), no label (`-1`), default color (`-1`).
    pub const fn new_entry_default() -> Self {
        Self {
            shape_width_or_radius: 0.0,
            shape_length: 0.0,
            shape_top: 0.0,
            shape_bottom: 0.0,
            shape_type: BoundaryShapeType::None as u8,
            spawn_order: 0,
            respawn_time: 0,
            object_type: MultiplayerObjectType::Ordinary as u8,
            label: -1,
            flags: ForgeObjectFlags::NEW_ENTRY_DEFAULT.0,
            team: Team::Neutral as i8,
            extra_0: 0,
            extra_1: 0,
            color: -1,
            _pad: 0,
        }
    }

    pub const fn flags_typed(&self) -> ForgeObjectFlags {
        ForgeObjectFlags(self.flags)
    }

    pub fn set_flags(&mut self, flags: ForgeObjectFlags) {
        self.flags = flags.0;
    }

    pub fn object_type_enum(&self) -> Result<MultiplayerObjectType> {
        MultiplayerObjectType::from_u8(self.object_type)
    }

    pub fn set_object_type(&mut self, ty: MultiplayerObjectType) {
        self.object_type = ty as u8;
    }

    pub fn team_enum(&self) -> Result<Team> {
        Team::from_i8(self.team)
    }

    pub fn set_team(&mut self, team: Team) {
        self.team = team as i8;
    }

    pub fn color_typed(&self) -> Result<ObjectColor> {
        ObjectColor::from_raw(self.color)
    }

    pub fn set_color(&mut self, color: ObjectColor) -> Result<()> {
        self.color = color.to_raw()?;
        Ok(())
    }

    pub fn label_index(&self) -> Option<u8> {
        if self.label < 0 {
            None
        } else {
            Some(self.label as u8)
        }
    }

    pub fn set_label_index(&mut self, label: Option<u8>) {
        self.label = match label {
            None => -1,
            Some(idx) => i16::from(idx),
        };
    }

    pub fn shape(&self) -> Result<BoundaryShape> {
        match BoundaryShapeType::from_u8(self.shape_type)? {
            BoundaryShapeType::None => Ok(BoundaryShape::None),
            BoundaryShapeType::Sphere => Ok(BoundaryShape::Sphere {
                radius: self.shape_width_or_radius,
            }),
            BoundaryShapeType::Cylinder => Ok(BoundaryShape::Cylinder {
                radius: self.shape_width_or_radius,
                top: self.shape_top,
                bottom: self.shape_bottom,
            }),
            BoundaryShapeType::Box => Ok(BoundaryShape::Box {
                width: self.shape_width_or_radius,
                length: self.shape_length,
                top: self.shape_top,
                bottom: self.shape_bottom,
            }),
        }
    }

    pub fn set_shape(&mut self, shape: BoundaryShape) {
        match shape {
            BoundaryShape::None => {
                self.shape_type = BoundaryShapeType::None as u8;
                self.shape_width_or_radius = 0.0;
                self.shape_length = 0.0;
                self.shape_top = 0.0;
                self.shape_bottom = 0.0;
            }
            BoundaryShape::Sphere { radius } => {
                self.shape_type = BoundaryShapeType::Sphere as u8;
                self.shape_width_or_radius = radius;
                self.shape_length = 0.0;
                self.shape_top = 0.0;
                self.shape_bottom = 0.0;
            }
            BoundaryShape::Cylinder {
                radius,
                top,
                bottom,
            } => {
                self.shape_type = BoundaryShapeType::Cylinder as u8;
                self.shape_width_or_radius = radius;
                self.shape_length = 0.0;
                self.shape_top = top;
                self.shape_bottom = bottom;
            }
            BoundaryShape::Box {
                width,
                length,
                top,
                bottom,
            } => {
                self.shape_type = BoundaryShapeType::Box as u8;
                self.shape_width_or_radius = width;
                self.shape_length = length;
                self.shape_top = top;
                self.shape_bottom = bottom;
            }
        }
    }

    pub fn type_extras(&self) -> Result<TypeExtras> {
        match self.object_type_enum()? {
            MultiplayerObjectType::Weapon => Ok(TypeExtras::WeaponSpareClips(self.extra_0)),
            MultiplayerObjectType::TeleporterTwoWay
            | MultiplayerObjectType::TeleporterSender
            | MultiplayerObjectType::TeleporterReceiver => Ok(TypeExtras::Teleporter {
                channel: self.extra_0 & 0x1f,
                passability: TeleporterPassability::new(self.extra_1),
            }),
            MultiplayerObjectType::NamedLocationArea => Ok(TypeExtras::LocationName(
                if self.extra_0 == 0xff {
                    None
                } else {
                    Some(self.extra_0)
                },
            )),
            _ => Ok(TypeExtras::None),
        }
    }

    pub fn set_type_extras(&mut self, extras: TypeExtras) {
        match extras {
            TypeExtras::None => {
                self.extra_0 = 0;
                self.extra_1 = 0;
            }
            TypeExtras::WeaponSpareClips(clips) => {
                self.extra_0 = clips;
                self.extra_1 = 0;
            }
            TypeExtras::Teleporter {
                channel,
                passability,
            } => {
                self.extra_0 = channel & 0x1f;
                self.extra_1 = passability.0 & TeleporterPassability::MASK;
            }
            TypeExtras::LocationName(name) => {
                self.extra_0 = match name {
                    None => 0xff,
                    Some(idx) => idx.min(254),
                };
                self.extra_1 = 0;
            }
        }
    }

    /// Serializes this property block to raw little-endian bytes (`0x1c` B),
    /// matching the in-memory ABI layout.
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[0x00..0x04].copy_from_slice(&self.shape_width_or_radius.to_le_bytes());
        out[0x04..0x08].copy_from_slice(&self.shape_length.to_le_bytes());
        out[0x08..0x0c].copy_from_slice(&self.shape_top.to_le_bytes());
        out[0x0c..0x10].copy_from_slice(&self.shape_bottom.to_le_bytes());
        out[0x10] = self.shape_type;
        out[0x11] = self.spawn_order as u8;
        out[0x12] = self.respawn_time;
        out[0x13] = self.object_type;
        out[0x14..0x16].copy_from_slice(&self.label.to_le_bytes());
        out[0x16] = self.flags;
        out[0x17] = self.team as u8;
        out[0x18] = self.extra_0;
        out[0x19] = self.extra_1;
        out[0x1a] = self.color as u8;
        out[0x1b] = self._pad;
        out
    }

    /// Parses raw little-endian ABI bytes (`0x1c` B) into `ForgeObjectProperties`.
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        Self {
            shape_width_or_radius: f32::from_le_bytes(bytes[0x00..0x04].try_into().unwrap()),
            shape_length: f32::from_le_bytes(bytes[0x04..0x08].try_into().unwrap()),
            shape_top: f32::from_le_bytes(bytes[0x08..0x0c].try_into().unwrap()),
            shape_bottom: f32::from_le_bytes(bytes[0x0c..0x10].try_into().unwrap()),
            shape_type: bytes[0x10],
            spawn_order: bytes[0x11] as i8,
            respawn_time: bytes[0x12],
            object_type: bytes[0x13],
            label: i16::from_le_bytes(bytes[0x14..0x16].try_into().unwrap()),
            flags: bytes[0x16],
            team: bytes[0x17] as i8,
            extra_0: bytes[0x18],
            extra_1: bytes[0x19],
            color: bytes[0x1a] as i8,
            _pad: bytes[0x1b],
        }
    }

    /// Encodes the property block into the simulation's bitstream format,
    /// mirroring `0x32ff40` (and `0x686440` + `0x330cb0`).
    pub fn encode_wire(&self, w: &mut BitWriter) -> Result<()> {
        let shape_ty = BoundaryShapeType::from_u8(self.shape_type)?;
        let obj_ty = MultiplayerObjectType::from_u8(self.object_type)?;
        let team = Team::from_i8(self.team)?;
        let color = ObjectColor::from_raw(self.color)?;

        // 1. Boundary shape (`0x686440`)
        w.write_u32(shape_ty as u32, 2)?;
        match shape_ty {
            BoundaryShapeType::None => {}
            BoundaryShapeType::Sphere => {
                w.write_u32(u32::from(quantize_shape_dim(self.shape_width_or_radius)), 11)?;
            }
            BoundaryShapeType::Cylinder => {
                w.write_u32(u32::from(quantize_shape_dim(self.shape_width_or_radius)), 11)?;
                w.write_u32(u32::from(quantize_shape_dim(self.shape_top)), 11)?;
                w.write_u32(
                    u32::from(quantize_shape_dim(self.shape_bottom.abs())),
                    11,
                )?;
            }
            BoundaryShapeType::Box => {
                w.write_u32(u32::from(quantize_shape_dim(self.shape_width_or_radius)), 11)?;
                w.write_u32(u32::from(quantize_shape_dim(self.shape_length)), 11)?;
                w.write_u32(u32::from(quantize_shape_dim(self.shape_top)), 11)?;
                w.write_u32(
                    u32::from(quantize_shape_dim(self.shape_bottom.abs())),
                    11,
                )?;
            }
        }

        // 2. Spawn order (8b), respawn time (8b), object type (5b)
        w.write_u32(u32::from(self.spawn_order as u8), 8)?;
        w.write_u32(u32::from(self.respawn_time), 8)?;
        w.write_u32(obj_ty as u32, 5)?;

        // 3. Optional label (`0x330cb0`: 1-bit is_none + 8-bit index)
        w.write_opt_u32(self.label_index().map(u32::from), 8)?;

        // 4. Flags (8b), team + 1 (4b), optional 3-bit color
        w.write_u32(u32::from(self.flags), 8)?;
        w.write_u32(team.to_wire_4bit(), 4)?;
        w.write_opt_u32(color.0.map(u32::from), 3)?;

        // 5. Type-dependent extras
        match obj_ty {
            MultiplayerObjectType::Weapon => {
                w.write_u32(u32::from(self.extra_0), 8)?;
            }
            MultiplayerObjectType::TeleporterTwoWay
            | MultiplayerObjectType::TeleporterSender
            | MultiplayerObjectType::TeleporterReceiver => {
                w.write_u32(u32::from(self.extra_0 & 0x1f), 5)?;
                w.write_u32(u32::from(self.extra_1 & 0x1f), 5)?;
            }
            MultiplayerObjectType::NamedLocationArea => {
                let encoded = self.extra_0.wrapping_add(1);
                w.write_u32(u32::from(encoded), 8)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Decodes a property block from the simulation's bitstream format,
    /// mirroring `0x330230` (and `0x686520`).
    pub fn decode_wire(r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self {
            shape_width_or_radius: 0.0,
            shape_length: 0.0,
            shape_top: 0.0,
            shape_bottom: 0.0,
            shape_type: 0,
            spawn_order: 0,
            respawn_time: 0,
            object_type: 0,
            label: -1,
            flags: 0,
            team: Team::None as i8,
            extra_0: 0,
            extra_1: 0,
            color: -1,
            _pad: 0,
        };

        // 1. Boundary shape (`0x686520`)
        let shape_raw = r.read_u32(2)? as u8;
        let shape_ty = BoundaryShapeType::from_u8(shape_raw)?;
        out.shape_type = shape_raw;
        match shape_ty {
            BoundaryShapeType::None => {}
            BoundaryShapeType::Sphere => {
                out.shape_width_or_radius = dequantize_shape_dim(r.read_u32(11)? as u16);
            }
            BoundaryShapeType::Cylinder => {
                out.shape_width_or_radius = dequantize_shape_dim(r.read_u32(11)? as u16);
                out.shape_top = dequantize_shape_dim(r.read_u32(11)? as u16);
                out.shape_bottom = dequantize_shape_dim(r.read_u32(11)? as u16);
            }
            BoundaryShapeType::Box => {
                out.shape_width_or_radius = dequantize_shape_dim(r.read_u32(11)? as u16);
                out.shape_length = dequantize_shape_dim(r.read_u32(11)? as u16);
                out.shape_top = dequantize_shape_dim(r.read_u32(11)? as u16);
                out.shape_bottom = dequantize_shape_dim(r.read_u32(11)? as u16);
            }
        }

        // 2. Spawn order, respawn time, object type
        out.spawn_order = (r.read_u32(8)? as u8) as i8;
        out.respawn_time = r.read_u32(8)? as u8;
        let obj_ty_raw = r.read_u32(5)? as u8;
        let obj_ty = MultiplayerObjectType::from_u8(obj_ty_raw)?;
        out.object_type = obj_ty_raw;

        // 3. Optional label
        out.label = match r.read_opt_u32(8)? {
            None => -1,
            Some(idx) => idx as i16,
        };

        // 4. Flags, team, color
        out.flags = r.read_u32(8)? as u8;
        let team = Team::from_wire_4bit(r.read_u32(4)?)?;
        out.team = team as i8;
        out.color = match r.read_opt_u32(3)? {
            None => -1,
            Some(c) => c as i8,
        };

        // 5. Type-dependent extras
        match obj_ty {
            MultiplayerObjectType::Weapon => {
                out.extra_0 = r.read_u32(8)? as u8;
            }
            MultiplayerObjectType::TeleporterTwoWay
            | MultiplayerObjectType::TeleporterSender
            | MultiplayerObjectType::TeleporterReceiver => {
                out.extra_0 = r.read_u32(5)? as u8;
                out.extra_1 = r.read_u32(5)? as u8;
            }
            MultiplayerObjectType::NamedLocationArea => {
                let raw = r.read_u32(8)? as u8;
                out.extra_0 = raw.wrapping_sub(1);
            }
            _ => {}
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn properties_abi_layout_matches_cu4() {
        assert_eq!(size_of::<ForgeObjectProperties>(), 0x1c);
        assert_eq!(offset_of!(ForgeObjectProperties, shape_width_or_radius), 0x00);
        assert_eq!(offset_of!(ForgeObjectProperties, shape_length), 0x04);
        assert_eq!(offset_of!(ForgeObjectProperties, shape_top), 0x08);
        assert_eq!(offset_of!(ForgeObjectProperties, shape_bottom), 0x0c);
        assert_eq!(offset_of!(ForgeObjectProperties, shape_type), 0x10);
        assert_eq!(offset_of!(ForgeObjectProperties, spawn_order), 0x11);
        assert_eq!(offset_of!(ForgeObjectProperties, respawn_time), 0x12);
        assert_eq!(offset_of!(ForgeObjectProperties, object_type), 0x13);
        assert_eq!(offset_of!(ForgeObjectProperties, label), 0x14);
        assert_eq!(offset_of!(ForgeObjectProperties, flags), 0x16);
        assert_eq!(offset_of!(ForgeObjectProperties, team), 0x17);
        assert_eq!(offset_of!(ForgeObjectProperties, extra_0), 0x18);
        assert_eq!(offset_of!(ForgeObjectProperties, extra_1), 0x19);
        assert_eq!(offset_of!(ForgeObjectProperties, color), 0x1a);
        assert_eq!(offset_of!(ForgeObjectProperties, _pad), 0x1b);
    }

    #[test]
    fn shape_quantization_endpoints_and_precision() {
        assert_eq!(quantize_shape_dim(0.0), 0);
        assert_eq!(quantize_shape_dim(-5.0), 0);
        assert_eq!(dequantize_shape_dim(0), 0.0);

        assert_eq!(quantize_shape_dim(200.0), 2047);
        assert_eq!(quantize_shape_dim(250.0), 2047);
        assert_eq!(dequantize_shape_dim(2047), 200.0);

        for raw in 1u16..=2046 {
            let v = dequantize_shape_dim(raw);
            assert_eq!(quantize_shape_dim(v), raw, "midpoint {v} must round-trip raw={raw}");
        }
    }

    #[test]
    fn flags_symmetry_and_physics_precedence() {
        let mut f = ForgeObjectFlags::NEW_ENTRY_DEFAULT;
        assert_eq!(f.symmetry(), Symmetry::Both);
        assert_eq!(f.physics_mode(), PhysicsMode::Normal);
        assert!(f.place_at_start());
        assert!(!f.game_specific());

        f.set_symmetry(Symmetry::Symmetric);
        assert_eq!(f.bits() & 0x0c, 0x04);
        assert_eq!(f.symmetry(), Symmetry::Symmetric);

        f.set_symmetry(Symmetry::Asymmetric);
        assert_eq!(f.bits() & 0x0c, 0x08);
        assert_eq!(f.symmetry(), Symmetry::Asymmetric);

        // Both bits cleared also resolves to Both in 0x32f780
        assert_eq!(ForgeObjectFlags(0x00).symmetry(), Symmetry::Both);

        // Bit 7 (Phased) overrides bit 6 (Fixed)
        assert_eq!(ForgeObjectFlags(0x80).physics_mode(), PhysicsMode::Phased);
        assert_eq!(ForgeObjectFlags(0xc0).physics_mode(), PhysicsMode::Phased);
        assert_eq!(ForgeObjectFlags(0x40).physics_mode(), PhysicsMode::Fixed);

        f.set_place_at_start(false);
        f.set_game_specific(true);
        f.set_unique_spawn(true);
        f.set_is_shortcut(true);
        assert_eq!(f.to_placement_mp_flags(), 0x0f);
        assert_eq!(f.to_live_mp_data_flags(), 0x0780);
    }

    #[test]
    fn properties_wire_round_trip_all_type_extras_and_shapes() {
        // 1. Box Teleporter with passability, color, label, symmetry, negative bottom
        let mut tp = ForgeObjectProperties::new_entry_default();
        tp.set_shape(BoundaryShape::Box {
            width: 12.5,
            length: 8.25,
            top: 4.0,
            bottom: -2.5, // abs() applied on wire encode
        });
        tp.spawn_order = -3;
        tp.respawn_time = 45;
        tp.set_object_type(MultiplayerObjectType::TeleporterTwoWay);
        tp.set_label_index(Some(7));
        let mut flags = ForgeObjectFlags::NEW_ENTRY_DEFAULT;
        flags.set_physics_mode(PhysicsMode::Phased);
        flags.set_place_at_start(false);
        flags.set_game_specific(true);
        flags.set_symmetry(Symmetry::Symmetric);
        tp.set_flags(flags);
        tp.set_team(Team::Blue);
        tp.set_color(ObjectColor(Some(5))).unwrap();
        let mut pass = TeleporterPassability::default();
        pass.set_allow_players(false);
        pass.set_allow_light_land_vehicles(true);
        pass.set_allow_projectiles(true);
        tp.set_type_extras(TypeExtras::Teleporter {
            channel: 19,
            passability: pass,
        });

        let mut w = BitWriter::new();
        tp.encode_wire(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let dec = ForgeObjectProperties::decode_wire(&mut r).unwrap();

        assert_eq!(dec.shape_type, BoundaryShapeType::Box as u8);
        assert!((dec.shape_width_or_radius - 12.5).abs() < 0.06);
        assert!((dec.shape_length - 8.25).abs() < 0.06);
        assert!((dec.shape_top - 4.0).abs() < 0.06);
        assert!((dec.shape_bottom - 2.5).abs() < 0.06);
        assert_eq!(dec.spawn_order, -3);
        assert_eq!(dec.respawn_time, 45);
        assert_eq!(dec.object_type_enum().unwrap(), MultiplayerObjectType::TeleporterTwoWay);
        assert_eq!(dec.label_index(), Some(7));
        assert_eq!(dec.flags, tp.flags);
        assert_eq!(dec.team_enum().unwrap(), Team::Blue);
        assert_eq!(dec.color_typed().unwrap(), ObjectColor(Some(5)));
        assert_eq!(
            dec.type_extras().unwrap(),
            TypeExtras::Teleporter {
                channel: 19,
                passability: pass
            }
        );

        // 2. Weapon with spare clips + Sphere shape
        let mut weap = ForgeObjectProperties::new_entry_default();
        weap.set_shape(BoundaryShape::Sphere { radius: 3.5 });
        weap.set_object_type(MultiplayerObjectType::Weapon);
        weap.set_type_extras(TypeExtras::WeaponSpareClips(6));
        let mut w = BitWriter::new();
        weap.encode_wire(&mut w).unwrap();
        let dec = ForgeObjectProperties::decode_wire(&mut BitReader::new(&w.finish())).unwrap();
        assert_eq!(dec.type_extras().unwrap(), TypeExtras::WeaponSpareClips(6));

        // 3. NamedLocationArea with None, low, and high (128..=254) indices + Cylinder shape
        for loc in [None, Some(0), Some(12), Some(128), Some(254)] {
            let mut area = ForgeObjectProperties::new_entry_default();
            area.set_shape(BoundaryShape::Cylinder {
                radius: 10.0,
                top: 5.0,
                bottom: 1.0,
            });
            area.set_object_type(MultiplayerObjectType::NamedLocationArea);
            area.set_type_extras(TypeExtras::LocationName(loc));
            let mut w = BitWriter::new();
            area.encode_wire(&mut w).unwrap();
            let dec = ForgeObjectProperties::decode_wire(&mut BitReader::new(&w.finish())).unwrap();
            assert_eq!(dec.type_extras().unwrap(), TypeExtras::LocationName(loc));
        }
        // Index 255 is clamped to 254 and must not alias the 0xff None sentinel.
        let mut area = ForgeObjectProperties::new_entry_default();
        area.set_object_type(MultiplayerObjectType::NamedLocationArea);
        area.set_type_extras(TypeExtras::LocationName(Some(255)));
        assert_eq!(area.type_extras().unwrap(), TypeExtras::LocationName(Some(254)));
    }
}
