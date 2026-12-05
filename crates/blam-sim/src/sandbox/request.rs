//! All 15 Forge editor requests (`0..=14`), their exact `0x40`-byte raw ABI
//! layout (`EditorRequestRaw`), Request 5's `+0x08` properties offset, wire
//! bitstream codec (`0x4078c0` / `0x407c50`), and local queue kind `0xb`
//! framing (`0x4074c0` / `0x4cd900`).

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::sandbox::orientation::{
    decode_orientation, decode_world_point, encode_orientation, encode_world_point, Basis3,
    RotationAxesMode, RotationSnap, Vec3, WorldBounds,
};
use crate::sandbox::properties::ForgeObjectProperties;
use crate::{Result, SimError};

/// Byte offset of `ForgeObjectProperties` inside `EditorRequestRaw` for Request 5.
///
/// All four CU4 sites (`0x4078c0`, `0x407c50`, `0x305a90`, and net event `0x3e`
/// `0x574620`) compute `((uintptr_t)req + 9) & ~1`, which equals **`req + 0x08`**
/// for any even-aligned `req`, leaving a 4-byte gap (`+0x04..+0x07`) after the
/// lifted `u32 object_datum` at `+0x00`.
pub const REQ5_PROPS_OFFSET: usize = 0x08;

/// Computes the exact offset `((addr + 9) & !1) - addr` used by the simulation
/// for Request 5's `0x1c`-byte property payload.
pub const fn req5_props_offset_for_addr(addr: usize) -> usize {
    ((addr + 9) & !1) - addr
}

/// How `0x4074c0` routes each editor request when invoked on a remote client
/// (`game_options + 0x11 == 4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientRouting {
    /// Queued locally (kind `0xb`) AND sent to host as net event `0x3e` (`0, 3, 10, 14`).
    LocalAndNet3e,
    /// Sent to host as net event `0x3e` only (`1, 2, 4, 5, 6, 7, 8, 9, 13`).
    Net3eOnly,
    /// Queued locally (kind `0xb`) only; never transmitted over net event `0x3e` (`11, 12`).
    LocalOnly,
}

/// Exact `0x40`-byte (64-byte) editor request structure accepted by `0x4074c0`,
/// `0x4078c0`, `0x407c50`, `0x305a90`, and `0x574620`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, align(16))]
pub struct EditorRequestRaw {
    pub payload: [u8; 0x38],
    pub player_index: i32,
    pub request_type: u16,
    pub _pad: u16,
}

impl Default for EditorRequestRaw {
    fn default() -> Self {
        Self {
            payload: [0u8; 0x38],
            player_index: -1,
            request_type: 0,
            _pad: 0,
        }
    }
}

impl EditorRequestRaw {
    pub const SIZE: usize = 0x40;

    /// Returns the object datum at `+0x00` for request types that carry a
    /// lifted object handle (`1, 3, 4, 5, 10, 11`), mirroring `0x407860`.
    pub fn extract_lifted_object(&self) -> Option<u32> {
        match self.request_type {
            1 | 3 | 4 | 5 | 10 | 11 => Some(self.read_u32(0x00)),
            _ => None,
        }
    }

    pub fn read_u32(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.payload[offset..offset + 4].try_into().unwrap())
    }

    pub fn write_u32(&mut self, offset: usize, value: u32) {
        self.payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_i32(&self, offset: usize) -> i32 {
        i32::from_le_bytes(self.payload[offset..offset + 4].try_into().unwrap())
    }

    pub fn write_i32(&mut self, offset: usize, value: i32) {
        self.payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_f32(&self, offset: usize) -> f32 {
        f32::from_le_bytes(self.payload[offset..offset + 4].try_into().unwrap())
    }

    pub fn write_f32(&mut self, offset: usize, value: f32) {
        self.payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_vec3(&self, offset: usize) -> Vec3 {
        Vec3::new(
            self.read_f32(offset),
            self.read_f32(offset + 4),
            self.read_f32(offset + 8),
        )
    }

    pub fn write_vec3(&mut self, offset: usize, v: Vec3) {
        self.write_f32(offset, v.x);
        self.write_f32(offset + 4, v.y);
        self.write_f32(offset + 8, v.z);
    }

    /// Reads Request 5's `0x1c`-byte `ForgeObjectProperties` from `+0x08`.
    pub fn read_req5_properties(&self) -> ForgeObjectProperties {
        let slice: &[u8; ForgeObjectProperties::SIZE] = self.payload
            [REQ5_PROPS_OFFSET..REQ5_PROPS_OFFSET + ForgeObjectProperties::SIZE]
            .try_into()
            .unwrap();
        ForgeObjectProperties::from_bytes(slice)
    }

    /// Writes Request 5's `0x1c`-byte `ForgeObjectProperties` to `+0x08`
    /// (leaving `+0x04..+0x07` zeroed).
    pub fn write_req5_properties(&mut self, props: &ForgeObjectProperties) {
        self.payload[0x04..0x08].fill(0);
        self.payload[REQ5_PROPS_OFFSET..REQ5_PROPS_OFFSET + ForgeObjectProperties::SIZE]
            .copy_from_slice(&props.to_bytes());
    }
}

/// Optional networked object-tag table codec for Request 6 (`0x515e40` / `0x407c50`).
///
/// When the simulation has no networked tag manifest (RVA `0x2c3d570` == NULL),
/// it falls back to writing/reading the raw 32-bit tag datum. Implement this
/// trait to mirror a live map's compressed `obje` group index table.
pub trait ObjectTagCodec {
    fn encode_object_tag(&self, w: &mut BitWriter, tag_datum: u32) -> Result<()>;
    fn decode_object_tag(&self, r: &mut BitReader<'_>) -> Result<u32>;
}

/// Fallback codec used when no networked tag table is active (raw 32-bit datum).
#[derive(Debug, Default, Clone, Copy)]
pub struct RawObjectTagCodec;

impl ObjectTagCodec for RawObjectTagCodec {
    fn encode_object_tag(&self, w: &mut BitWriter, tag_datum: u32) -> Result<()> {
        w.write_u32(tag_datum, 32)
    }

    fn decode_object_tag(&self, r: &mut BitReader<'_>) -> Result<u32> {
        r.read_u32(32)
    }
}

/// Typed representation of all 15 Forge editor requests (`0..=14`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EditorRequest {
    /// Type `0`: Place an object from scenario palette `(palette, entry, variant)` at `pos`.
    PlaceObject {
        player: Option<u8>,
        palette: u8,
        entry: u8,
        variant: u8,
        position: Vec3,
    },
    /// Type `1`: Delete a single map-variant object (and its child entries).
    DeleteObject {
        player: Option<u8>,
        object: u32,
    },
    /// Type `2`: Toggle between Spartan biped (`false`) and `monitor_editor` (`true`).
    ToggleEditor {
        player: Option<u8>,
        want_monitor: bool,
    },
    /// Type `3`: Grab an object with the editor beam.
    GrabObject {
        player: Option<u8>,
        object: u32,
    },
    /// Type `4`: Release a held object; `freeze_fixed` freezes it into Fixed physics.
    ReleaseObject {
        player: Option<u8>,
        object: u32,
        freeze_fixed: bool,
    },
    /// Type `5`: Apply `ForgeObjectProperties` (`0x1c` B at `req + 0x08`) to `object`.
    SetProperties {
        player: Option<u8>,
        object: u32,
        properties: ForgeObjectProperties,
    },
    /// Type `6`: Edit run-time minimum/maximum quota for `object_tag`.
    EditQuota {
        player: Option<u8>,
        object_tag: u32,
        min_count: u8,
        max_count: u8,
    },
    /// Type `7`: Start a new round (`0x2afa70(-1, 0, 0x16)`).
    StartNewRound {
        player: Option<u8>,
    },
    /// Type `8`: Delete all map-variant entries matching `(flat_index, variant, label)`.
    DeleteAllOfType {
        player: Option<u8>,
        flat_index: Option<u8>,
        variant: Option<u8>,
        label: Option<u8>,
    },
    /// Type `9`: Delete all entries belonging to a visible palette category string ID.
    DeleteAllInPalette {
        player: Option<u8>,
        palette_name_sid: u32,
    },
    /// Type `10`: Duplicate `source_object` (including orientation and all `0x1c` properties) at `position`.
    DuplicateObject {
        player: Option<u8>,
        source_object: u32,
        position: Vec3,
    },
    /// Type `11`: Set exact transform (`position` + `basis`) of a held object (Edit Coordinates / Reset Rotation).
    SetHeldTransform {
        player: Option<u8>,
        object: u32,
        basis: Basis3,
        position: Vec3,
    },
    /// Type `12`: Set rotation snap angle (`0..=5` -> `[0, 90, 45, 30, 15, 5]°`).
    SetRotationSnap {
        player: Option<u8>,
        snap: RotationSnap,
    },
    /// Type `13`: Toggle live Megalo triggers and round timer (`G + 0x2c69`, globals `bit 47`).
    ToggleMegaloTriggers {
        player: Option<u8>,
        enabled: bool,
    },
    /// Type `14`: Set rotation axes mode (`Global` = 0, `Local` = 1).
    SetRotationAxesMode {
        player: Option<u8>,
        axes_mode: RotationAxesMode,
    },
}

impl EditorRequest {
    pub const fn request_type(&self) -> u16 {
        match self {
            Self::PlaceObject { .. } => 0,
            Self::DeleteObject { .. } => 1,
            Self::ToggleEditor { .. } => 2,
            Self::GrabObject { .. } => 3,
            Self::ReleaseObject { .. } => 4,
            Self::SetProperties { .. } => 5,
            Self::EditQuota { .. } => 6,
            Self::StartNewRound { .. } => 7,
            Self::DeleteAllOfType { .. } => 8,
            Self::DeleteAllInPalette { .. } => 9,
            Self::DuplicateObject { .. } => 10,
            Self::SetHeldTransform { .. } => 11,
            Self::SetRotationSnap { .. } => 12,
            Self::ToggleMegaloTriggers { .. } => 13,
            Self::SetRotationAxesMode { .. } => 14,
        }
    }

    pub const fn player(&self) -> Option<u8> {
        match *self {
            Self::PlaceObject { player, .. }
            | Self::DeleteObject { player, .. }
            | Self::ToggleEditor { player, .. }
            | Self::GrabObject { player, .. }
            | Self::ReleaseObject { player, .. }
            | Self::SetProperties { player, .. }
            | Self::EditQuota { player, .. }
            | Self::StartNewRound { player }
            | Self::DeleteAllOfType { player, .. }
            | Self::DeleteAllInPalette { player, .. }
            | Self::DuplicateObject { player, .. }
            | Self::SetHeldTransform { player, .. }
            | Self::SetRotationSnap { player, .. }
            | Self::ToggleMegaloTriggers { player, .. }
            | Self::SetRotationAxesMode { player, .. } => player,
        }
    }

    /// Returns the lifted object handle (`0x407860`) if this request operates on
    /// an existing live object (`types 1, 3, 4, 5, 10, 11`).
    pub const fn lifted_object(&self) -> Option<u32> {
        match *self {
            Self::DeleteObject { object, .. }
            | Self::GrabObject { object, .. }
            | Self::ReleaseObject { object, .. }
            | Self::SetProperties { object, .. }
            | Self::SetHeldTransform { object, .. } => Some(object),
            Self::DuplicateObject { source_object, .. } => Some(source_object),
            _ => None,
        }
    }

    /// Client-side routing table implemented in `0x4074c0`.
    pub const fn client_routing(&self) -> ClientRouting {
        match self {
            Self::PlaceObject { .. }
            | Self::GrabObject { .. }
            | Self::DuplicateObject { .. }
            | Self::SetRotationAxesMode { .. } => ClientRouting::LocalAndNet3e,
            Self::SetHeldTransform { .. } | Self::SetRotationSnap { .. } => {
                ClientRouting::LocalOnly
            }
            Self::DeleteObject { .. }
            | Self::ToggleEditor { .. }
            | Self::ReleaseObject { .. }
            | Self::SetProperties { .. }
            | Self::EditQuota { .. }
            | Self::StartNewRound { .. }
            | Self::DeleteAllOfType { .. }
            | Self::DeleteAllInPalette { .. }
            | Self::ToggleMegaloTriggers { .. } => ClientRouting::Net3eOnly,
        }
    }

    fn validate_player(player: Option<u8>) -> Result<i32> {
        match player {
            None => Ok(-1),
            Some(p) if p < 16 => Ok(i32::from(p)),
            Some(p) => Err(SimError::InvalidPlayerIndex(i32::from(p))),
        }
    }

    /// Packs this typed request into the exact `0x40`-byte `EditorRequestRaw`
    /// expected by `0x4074c0` / `0x305a90`.
    pub fn to_raw(&self) -> Result<EditorRequestRaw> {
        let mut raw = EditorRequestRaw {
            player_index: Self::validate_player(self.player())?,
            request_type: self.request_type(),
            ..Default::default()
        };

        match *self {
            Self::PlaceObject {
                palette,
                entry,
                variant,
                position,
                ..
            } => {
                if palette >= 16 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(palette),
                        bits: 4,
                    });
                }
                if variant >= 32 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(variant),
                        bits: 5,
                    });
                }
                raw.write_u32(0x00, u32::from(palette));
                raw.write_u32(0x04, u32::from(entry));
                raw.write_u32(0x08, u32::from(variant));
                raw.write_vec3(0x0c, position);
            }
            Self::DeleteObject { object, .. } | Self::GrabObject { object, .. } => {
                raw.write_u32(0x00, object);
            }
            Self::ToggleEditor { want_monitor, .. } => {
                raw.payload[0x00] = u8::from(want_monitor);
            }
            Self::ReleaseObject {
                object,
                freeze_fixed,
                ..
            } => {
                raw.write_u32(0x00, object);
                raw.payload[0x04] = u8::from(freeze_fixed);
            }
            Self::SetProperties {
                object,
                ref properties,
                ..
            } => {
                raw.write_u32(0x00, object);
                raw.write_req5_properties(properties);
            }
            Self::EditQuota {
                object_tag,
                min_count,
                max_count,
                ..
            } => {
                raw.write_u32(0x00, object_tag);
                raw.write_u32(0x04, u32::from(min_count));
                raw.write_u32(0x08, u32::from(max_count));
            }
            Self::StartNewRound { .. } => {}
            Self::DeleteAllOfType {
                flat_index,
                variant,
                label,
                ..
            } => {
                if let Some(v) = variant {
                    if v >= 32 {
                        return Err(SimError::ValueTooWide {
                            value: i64::from(v),
                            bits: 5,
                        });
                    }
                }
                raw.write_i32(0x00, flat_index.map_or(-1, i32::from));
                raw.write_i32(0x04, variant.map_or(-1, i32::from));
                raw.write_i32(0x08, label.map_or(-1, i32::from));
            }
            Self::DeleteAllInPalette {
                palette_name_sid, ..
            } => {
                raw.write_u32(0x00, palette_name_sid);
            }
            Self::DuplicateObject {
                source_object,
                position,
                ..
            } => {
                raw.write_u32(0x00, source_object);
                raw.write_vec3(0x04, position);
            }
            Self::SetHeldTransform {
                object,
                basis,
                position,
                ..
            } => {
                raw.write_u32(0x00, object);
                raw.write_f32(0x04, 1.0);
                raw.write_vec3(0x08, basis.forward);
                raw.write_vec3(0x14, basis.left);
                raw.write_vec3(0x20, basis.up);
                raw.write_vec3(0x2c, position);
            }
            Self::SetRotationSnap { snap, .. } => {
                raw.payload[0x00] = snap as u8;
            }
            Self::ToggleMegaloTriggers { enabled, .. } => {
                raw.payload[0x00] = u8::from(enabled);
            }
            Self::SetRotationAxesMode { axes_mode, .. } => {
                raw.payload[0x00] = axes_mode as u8;
            }
        }

        Ok(raw)
    }

    /// Parses a `0x40`-byte `EditorRequestRaw` into a validated `EditorRequest`.
    pub fn from_raw(raw: &EditorRequestRaw) -> Result<Self> {
        let player = match raw.player_index {
            -1 => None,
            p @ 0..=15 => Some(p as u8),
            other => return Err(SimError::InvalidPlayerIndex(other)),
        };

        match raw.request_type {
            0 => {
                let palette = raw.read_u32(0x00);
                let entry = raw.read_u32(0x04);
                let variant = raw.read_u32(0x08);
                if palette >= 16 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(palette),
                        bits: 4,
                    });
                }
                if entry >= 256 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(entry),
                        bits: 8,
                    });
                }
                if variant >= 32 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(variant),
                        bits: 5,
                    });
                }
                Ok(Self::PlaceObject {
                    player,
                    palette: palette as u8,
                    entry: entry as u8,
                    variant: variant as u8,
                    position: raw.read_vec3(0x0c),
                })
            }
            1 => Ok(Self::DeleteObject {
                player,
                object: raw.read_u32(0x00),
            }),
            2 => Ok(Self::ToggleEditor {
                player,
                want_monitor: (raw.payload[0x00] & 1) != 0,
            }),
            3 => Ok(Self::GrabObject {
                player,
                object: raw.read_u32(0x00),
            }),
            4 => Ok(Self::ReleaseObject {
                player,
                object: raw.read_u32(0x00),
                freeze_fixed: (raw.payload[0x04] & 1) != 0,
            }),
            5 => Ok(Self::SetProperties {
                player,
                object: raw.read_u32(0x00),
                properties: raw.read_req5_properties(),
            }),
            6 => {
                let min_count = raw.read_u32(0x04);
                let max_count = raw.read_u32(0x08);
                if min_count > 255 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(min_count),
                        bits: 8,
                    });
                }
                if max_count > 255 {
                    return Err(SimError::ValueTooWide {
                        value: i64::from(max_count),
                        bits: 8,
                    });
                }
                Ok(Self::EditQuota {
                    player,
                    object_tag: raw.read_u32(0x00),
                    min_count: min_count as u8,
                    max_count: max_count as u8,
                })
            }
            7 => Ok(Self::StartNewRound { player }),
            8 => {
                let flat_index = match raw.read_i32(0x00) {
                    -1 => None,
                    v @ 0..=255 => Some(v as u8),
                    other => {
                        return Err(SimError::ValueTooWide {
                            value: i64::from(other),
                            bits: 8,
                        })
                    }
                };
                let variant = match raw.read_i32(0x04) {
                    -1 => None,
                    v @ 0..=31 => Some(v as u8),
                    other => {
                        return Err(SimError::ValueTooWide {
                            value: i64::from(other),
                            bits: 5,
                        })
                    }
                };
                let label = match raw.read_i32(0x08) {
                    -1 => None,
                    v @ 0..=255 => Some(v as u8),
                    other => {
                        return Err(SimError::ValueTooWide {
                            value: i64::from(other),
                            bits: 8,
                        })
                    }
                };
                Ok(Self::DeleteAllOfType {
                    player,
                    flat_index,
                    variant,
                    label,
                })
            }
            9 => Ok(Self::DeleteAllInPalette {
                player,
                palette_name_sid: raw.read_u32(0x00),
            }),
            10 => Ok(Self::DuplicateObject {
                player,
                source_object: raw.read_u32(0x00),
                position: raw.read_vec3(0x04),
            }),
            11 => Ok(Self::SetHeldTransform {
                player,
                object: raw.read_u32(0x00),
                basis: Basis3 {
                    forward: raw.read_vec3(0x08),
                    left: raw.read_vec3(0x14),
                    up: raw.read_vec3(0x20),
                },
                position: raw.read_vec3(0x2c),
            }),
            12 => Ok(Self::SetRotationSnap {
                player,
                snap: RotationSnap::from_index(raw.payload[0x00])?,
            }),
            13 => Ok(Self::ToggleMegaloTriggers {
                player,
                enabled: (raw.payload[0x00] & 1) != 0,
            }),
            14 => Ok(Self::SetRotationAxesMode {
                player,
                axes_mode: RotationAxesMode::from_bool((raw.payload[0x00] & 1) != 0),
            }),
            other => Err(SimError::UnknownRequestType(other)),
        }
    }

    /// Encodes the request bitstream body (excluding the lifted object datum),
    /// mirroring `0x4078c0`.
    pub fn encode_wire<C: ObjectTagCodec>(
        &self,
        w: &mut BitWriter,
        bounds: &WorldBounds,
        tag_codec: &C,
    ) -> Result<()> {
        let player = self.player();
        if let Some(p) = player {
            if p >= 16 {
                return Err(SimError::InvalidPlayerIndex(i32::from(p)));
            }
        }

        // 4-bit type + optional 4-bit player index (`0x2f6cc0`)
        w.write_u32(u32::from(self.request_type()), 4)?;
        w.write_opt_u32(player.map(u32::from), 4)?;

        match *self {
            Self::PlaceObject {
                palette,
                entry,
                variant,
                position,
                ..
            } => {
                w.write_u32(u32::from(palette), 4)?;
                w.write_u32(u32::from(entry), 8)?;
                w.write_u32(u32::from(variant), 5)?;
                encode_world_point(w, position, 16, bounds)?;
            }
            Self::DeleteObject { .. } | Self::GrabObject { .. } | Self::StartNewRound { .. } => {}
            Self::ToggleEditor { want_monitor, .. } => {
                w.write_bool(want_monitor);
            }
            Self::ReleaseObject { freeze_fixed, .. } => {
                w.write_bool(freeze_fixed);
            }
            Self::SetProperties { ref properties, .. } => {
                properties.encode_wire(w)?;
            }
            Self::EditQuota {
                object_tag,
                min_count,
                max_count,
                ..
            } => {
                tag_codec.encode_object_tag(w, object_tag)?;
                w.write_u32(u32::from(min_count), 8)?;
                w.write_u32(u32::from(max_count), 8)?;
            }
            Self::DeleteAllOfType {
                flat_index,
                variant,
                label,
                ..
            } => {
                w.write_opt_u32(flat_index.map(u32::from), 8)?;
                w.write_opt_u32(variant.map(u32::from), 5)?;
                w.write_opt_u32(label.map(u32::from), 8)?;
            }
            Self::DeleteAllInPalette {
                palette_name_sid, ..
            } => {
                w.write_u32(palette_name_sid, 32)?;
            }
            Self::DuplicateObject { position, .. } => {
                encode_world_point(w, position, 16, bounds)?;
            }
            Self::SetHeldTransform {
                basis, position, ..
            } => {
                encode_world_point(w, position, 21, bounds)?;
                encode_orientation(w, basis.forward, basis.up)?;
            }
            Self::SetRotationSnap { snap, .. } => {
                w.write_u32(snap as u32, 3)?;
            }
            Self::ToggleMegaloTriggers { enabled, .. } => {
                w.write_bool(enabled);
            }
            Self::SetRotationAxesMode { axes_mode, .. } => {
                w.write_bool(axes_mode.is_local());
            }
        }
        Ok(())
    }

    /// Decodes the request bitstream body (attaching `lifted_object` when
    /// applicable), mirroring `0x407c50`.
    pub fn decode_wire<C: ObjectTagCodec>(
        r: &mut BitReader<'_>,
        lifted_object: u32,
        bounds: &WorldBounds,
        tag_codec: &C,
    ) -> Result<Self> {
        let req_type = r.read_u32(4)? as u16;
        let player = r.read_opt_u32(4)?.map(|p| p as u8);

        match req_type {
            0 => {
                let palette = r.read_u32(4)? as u8;
                let entry = r.read_u32(8)? as u8;
                let variant = r.read_u32(5)? as u8;
                let position = decode_world_point(r, 16, bounds)?;
                Ok(Self::PlaceObject {
                    player,
                    palette,
                    entry,
                    variant,
                    position,
                })
            }
            1 => Ok(Self::DeleteObject {
                player,
                object: lifted_object,
            }),
            2 => Ok(Self::ToggleEditor {
                player,
                want_monitor: r.read_bool()?,
            }),
            3 => Ok(Self::GrabObject {
                player,
                object: lifted_object,
            }),
            4 => Ok(Self::ReleaseObject {
                player,
                object: lifted_object,
                freeze_fixed: r.read_bool()?,
            }),
            5 => Ok(Self::SetProperties {
                player,
                object: lifted_object,
                properties: ForgeObjectProperties::decode_wire(r)?,
            }),
            6 => {
                let object_tag = tag_codec.decode_object_tag(r)?;
                let min_count = r.read_u32(8)? as u8;
                let max_count = r.read_u32(8)? as u8;
                Ok(Self::EditQuota {
                    player,
                    object_tag,
                    min_count,
                    max_count,
                })
            }
            7 => Ok(Self::StartNewRound { player }),
            8 => {
                let flat_index = r.read_opt_u32(8)?.map(|v| v as u8);
                let variant = r.read_opt_u32(5)?.map(|v| v as u8);
                let label = r.read_opt_u32(8)?.map(|v| v as u8);
                Ok(Self::DeleteAllOfType {
                    player,
                    flat_index,
                    variant,
                    label,
                })
            }
            9 => Ok(Self::DeleteAllInPalette {
                player,
                palette_name_sid: r.read_u32(32)?,
            }),
            10 => Ok(Self::DuplicateObject {
                player,
                source_object: lifted_object,
                position: decode_world_point(r, 16, bounds)?,
            }),
            11 => {
                let position = decode_world_point(r, 21, bounds)?;
                let (forward, up) = decode_orientation(r)?;
                let basis = Basis3::from_forward_up(forward, up);
                Ok(Self::SetHeldTransform {
                    player,
                    object: lifted_object,
                    basis,
                    position,
                })
            }
            12 => {
                let idx = r.read_u32(3)? as u8;
                Ok(Self::SetRotationSnap {
                    player,
                    snap: RotationSnap::from_index(idx)?,
                })
            }
            13 => Ok(Self::ToggleMegaloTriggers {
                player,
                enabled: r.read_bool()?,
            }),
            14 => Ok(Self::SetRotationAxesMode {
                player,
                axes_mode: RotationAxesMode::from_bool(r.read_bool()?),
            }),
            other => Err(SimError::UnknownRequestType(other)),
        }
    }

    /// Encodes a complete local simulation event-queue kind `0xb` packet
    /// (`0x4074c0`): 4 little-endian bytes of the lifted object datum
    /// (`0xffffffff` if none) followed by [`Self::encode_wire`].
    pub fn encode_local_queue_0b<C: ObjectTagCodec>(
        &self,
        bounds: &WorldBounds,
        tag_codec: &C,
    ) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        let lifted = self.lifted_object().unwrap_or(u32::MAX);
        w.write_bytes(&lifted.to_le_bytes())?;
        self.encode_wire(&mut w, bounds, tag_codec)?;
        Ok(w.finish())
    }

    /// Decodes a local simulation event-queue kind `0xb` packet (`0x4cd900`).
    pub fn decode_local_queue_0b<C: ObjectTagCodec>(
        bytes: &[u8],
        bounds: &WorldBounds,
        tag_codec: &C,
    ) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let obj_bytes = r.read_bytes(4)?;
        let lifted = u32::from_le_bytes(obj_bytes.try_into().unwrap());
        Self::decode_wire(&mut r, lifted, bounds, tag_codec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::orientation::basis_from_euler;
    use crate::sandbox::properties::{
        BoundaryShape, ForgeObjectFlags, MultiplayerObjectType, ObjectColor, PhysicsMode, Team,
        TeleporterPassability, TypeExtras,
    };
    use core::mem::{align_of, offset_of, size_of};

    #[test]
    fn raw_request_abi_layout_and_req5_offset() {
        assert_eq!(size_of::<EditorRequestRaw>(), 0x40);
        assert_eq!(align_of::<EditorRequestRaw>(), 16);
        assert_eq!(offset_of!(EditorRequestRaw, payload), 0x00);
        assert_eq!(offset_of!(EditorRequestRaw, player_index), 0x38);
        assert_eq!(offset_of!(EditorRequestRaw, request_type), 0x3c);

        // Verify ((addr + 9) & !1) - addr == 8 for all even-aligned addresses
        for addr in (0x1000usize..0x1040).step_by(2) {
            assert_eq!(req5_props_offset_for_addr(addr), REQ5_PROPS_OFFSET);
        }
    }

    #[test]
    fn req5_misalignment_at_0x0c_reproduces_historical_shift_bug() {
        // Demonstrates why packing ForgeObjectProperties at +0x0c instead of +0x08
        // caused respawn_time (+0x12) to land in flags (+0x16) with preceding zeros.
        let mut props = ForgeObjectProperties::new_entry_default();
        props.respawn_time = 45;
        props.flags = ForgeObjectFlags::PHYSICS_FIXED;

        let mut wrong_raw = EditorRequestRaw {
            request_type: 5,
            ..Default::default()
        };
        wrong_raw.write_u32(0x00, 0xe123_0001);
        wrong_raw.payload[0x0c..0x0c + ForgeObjectProperties::SIZE]
            .copy_from_slice(&props.to_bytes());

        // Engine reads from +0x08, shifting +0x12 by +4 bytes into +0x16 (flags)!
        let engine_read = wrong_raw.read_req5_properties();
        assert_eq!(engine_read.flags, 45);
        assert_eq!(engine_read.respawn_time, 0);

        // Packing at +0x08 via EditorRequest::SetProperties preserves every field cleanly
        let ok_raw = EditorRequest::SetProperties {
            player: Some(0),
            object: 0xe123_0001,
            properties: props,
        }
        .to_raw()
        .unwrap();
        let ok_read = ok_raw.read_req5_properties();
        assert_eq!(ok_read.respawn_time, 45);
        assert_eq!(ok_read.flags, ForgeObjectFlags::PHYSICS_FIXED);
    }

    #[test]
    fn all_15_editor_requests_round_trip_raw_and_local_queue() {
        let bounds = WorldBounds::default();
        let codec = RawObjectTagCodec;

        let mut props = ForgeObjectProperties::new_entry_default();
        props.set_shape(BoundaryShape::Cylinder {
            radius: 6.0,
            top: 3.0,
            bottom: 1.5,
        });
        props.spawn_order = 2;
        props.respawn_time = 30;
        props.set_object_type(MultiplayerObjectType::TeleporterSender);
        props.set_label_index(Some(4));
        let mut flags = ForgeObjectFlags::NEW_ENTRY_DEFAULT;
        flags.set_physics_mode(PhysicsMode::Fixed);
        flags.set_game_specific(true);
        props.set_flags(flags);
        props.set_team(Team::Red);
        props.set_color(ObjectColor(Some(3))).unwrap();
        let mut pass = TeleporterPassability::default();
        pass.set_allow_flying_vehicles(true);
        props.set_type_extras(TypeExtras::Teleporter {
            channel: 5,
            passability: pass,
        });

        let cases = vec![
            EditorRequest::PlaceObject {
                player: Some(0),
                palette: 3,
                entry: 17,
                variant: 2,
                position: Vec3::new(12.5, -24.0, 4.25),
            },
            EditorRequest::DeleteObject {
                player: Some(1),
                object: 0xe201_0042,
            },
            EditorRequest::ToggleEditor {
                player: Some(0),
                want_monitor: true,
            },
            EditorRequest::GrabObject {
                player: Some(2),
                object: 0xe305_0010,
            },
            EditorRequest::ReleaseObject {
                player: Some(2),
                object: 0xe305_0010,
                freeze_fixed: true,
            },
            EditorRequest::SetProperties {
                player: Some(0),
                object: 0xe401_0007,
                properties: props,
            },
            EditorRequest::EditQuota {
                player: Some(0),
                object_tag: 0xe555_0123,
                min_count: 1,
                max_count: 12,
            },
            EditorRequest::StartNewRound { player: Some(0) },
            EditorRequest::DeleteAllOfType {
                player: Some(0),
                flat_index: Some(42),
                variant: Some(3),
                label: None,
            },
            EditorRequest::DeleteAllInPalette {
                player: Some(0),
                palette_name_sid: 0x0001_0203,
            },
            EditorRequest::DuplicateObject {
                player: Some(3),
                source_object: 0xe700_0009,
                position: Vec3::new(-45.0, 88.5, 11.0),
            },
            EditorRequest::SetHeldTransform {
                player: Some(0),
                object: 0xe800_0003,
                basis: basis_from_euler(0.75, -0.25, 0.4),
                position: Vec3::new(5.5, 10.25, -2.0),
            },
            EditorRequest::SetRotationSnap {
                player: Some(0),
                snap: RotationSnap::Deg15,
            },
            EditorRequest::ToggleMegaloTriggers {
                player: Some(0),
                enabled: true,
            },
            EditorRequest::SetRotationAxesMode {
                player: None,
                axes_mode: RotationAxesMode::Local,
            },
        ];

        assert_eq!(cases.len(), 15);
        for (expected_type, req) in cases.iter().enumerate() {
            assert_eq!(req.request_type(), expected_type as u16);

            // 1. Raw struct round-trip
            let raw = req.to_raw().unwrap();
            assert_eq!(raw.extract_lifted_object(), req.lifted_object());
            let from_raw = EditorRequest::from_raw(&raw).unwrap();
            assert_eq!(&from_raw, req);

            // 2. Local queue kind 0xb bitstream round-trip
            let packet = req.encode_local_queue_0b(&bounds, &codec).unwrap();
            let decoded = EditorRequest::decode_local_queue_0b(&packet, &bounds, &codec).unwrap();
            assert_eq!(decoded.request_type(), req.request_type());
            assert_eq!(decoded.player(), req.player());
            assert_eq!(decoded.lifted_object(), req.lifted_object());

            match (req, &decoded) {
                (
                    EditorRequest::PlaceObject {
                        palette: p1,
                        entry: e1,
                        variant: v1,
                        position: pos1,
                        ..
                    },
                    EditorRequest::PlaceObject {
                        palette: p2,
                        entry: e2,
                        variant: v2,
                        position: pos2,
                        ..
                    },
                ) => {
                    assert_eq!((p1, e1, v1), (p2, e2, v2));
                    assert!((*pos1 - *pos2).length() < 0.05);
                }
                (
                    EditorRequest::DuplicateObject { position: pos1, .. },
                    EditorRequest::DuplicateObject { position: pos2, .. },
                ) => {
                    assert!((*pos1 - *pos2).length() < 0.05);
                }
                (
                    EditorRequest::SetHeldTransform {
                        basis: b1,
                        position: pos1,
                        ..
                    },
                    EditorRequest::SetHeldTransform {
                        basis: b2,
                        position: pos2,
                        ..
                    },
                ) => {
                    assert!((*pos1 - *pos2).length() < 0.002);
                    assert!((b1.forward - b2.forward).length() < 0.01);
                    assert!((b1.up - b2.up).length() < 0.01);
                }
                (
                    EditorRequest::SetProperties { properties: p1, .. },
                    EditorRequest::SetProperties { properties: p2, .. },
                ) => {
                    assert_eq!(p1.shape_type, p2.shape_type);
                    assert!((p1.shape_width_or_radius - p2.shape_width_or_radius).abs() < 0.06);
                    assert!((p1.shape_top - p2.shape_top).abs() < 0.06);
                    assert!((p1.shape_bottom - p2.shape_bottom).abs() < 0.06);
                    assert_eq!(p1.spawn_order, p2.spawn_order);
                    assert_eq!(p1.respawn_time, p2.respawn_time);
                    assert_eq!(p1.object_type, p2.object_type);
                    assert_eq!(p1.label, p2.label);
                    assert_eq!(p1.flags, p2.flags);
                    assert_eq!(p1.team, p2.team);
                    assert_eq!(p1.extra_0, p2.extra_0);
                    assert_eq!(p1.extra_1, p2.extra_1);
                    assert_eq!(p1.color, p2.color);
                }
                _ => assert_eq!(&decoded, req),
            }
        }
    }

    #[test]
    fn client_routing_matches_0x4074c0() {
        assert_eq!(
            EditorRequest::PlaceObject {
                player: Some(0),
                palette: 0,
                entry: 0,
                variant: 0,
                position: Vec3::ZERO,
            }
            .client_routing(),
            ClientRouting::LocalAndNet3e
        );
        assert_eq!(
            EditorRequest::SetProperties {
                player: Some(0),
                object: 1,
                properties: ForgeObjectProperties::default(),
            }
            .client_routing(),
            ClientRouting::Net3eOnly
        );
        assert_eq!(
            EditorRequest::SetHeldTransform {
                player: Some(0),
                object: 1,
                basis: Basis3::IDENTITY,
                position: Vec3::ZERO,
            }
            .client_routing(),
            ClientRouting::LocalOnly
        );
        assert_eq!(
            EditorRequest::SetRotationSnap {
                player: Some(0),
                snap: RotationSnap::Deg45,
            }
            .client_routing(),
            ClientRouting::LocalOnly
        );
    }
}
