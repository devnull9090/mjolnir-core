//! Clean-room CU4 bit-schema codecs for multiplayer game-engine globals and
//! player entities:
//! - `custom-engine-globals` (`entity 1`, `flags 38..=43`, `552` B, `dll+0x56f520` / `0x56fbc0`)
//! - `sandbox-engine-globals` (`entity 0`, `flags 44..=47`, `692` B, `dll+0x56ec10` / `0x56f300`)
//! - `game-engine-player` (`entity 4`, `flags 0..=31`, `352` B, `dll+0x570de0` / `0x573100`)

use crate::bitstream::{BitReader, BitWriter};
use crate::replication::biped_codec::{
    decode_log_f32, decode_unit_fraction, encode_log_f32, encode_unit_fraction, read_entity_ref,
    read_pos_16bit, read_unit_vec_19bit, write_entity_ref, write_pos_16bit, write_unit_vec_19bit,
    SectionCursor,
};
use crate::{Result, SimError};

/// Verified CU4 `custom-engine-globals` replicated state size (`552` B, 44 dirty flags).
pub const CUSTOM_ENGINE_GLOBALS_SIZE_BYTES: usize = 552;
/// Verified CU4 `sandbox-engine-globals` replicated state size (`692` B, 48 dirty flags).
pub const SANDBOX_ENGINE_GLOBALS_SIZE_BYTES: usize = 692;
/// Verified CU4 `game-engine-player` replicated state size (`352` B, 32 dirty flags).
pub const GAME_ENGINE_PLAYER_SIZE_BYTES: usize = 352;
/// Exact CU4 `game-engine-player` section-skip boundaries (`dll+0x570de0` / `dll+0x573100`).
pub const GAME_ENGINE_PLAYER_SECTION_STARTS: [u32; 6] = [0, 2, 8, 17, 24, 29];

const CUSTOM_GLOBALS_WIDGET_SECTION_STARTS: [u32; 1] = [40];
const PLAYER_SCALE_LOG_SCALE: f32 = 53.380_146;
const PLAYER_RATIO_STEP: f32 = 0.008;

/// Replicated Megalo HUD widget (`0..4` widgets at flags `40..=43`, `dll+0x56f520` / `0x56fbc0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MegaloHudWidgetDelta {
    /// 4-bit widget mode (`+0x188`).
    pub widget_mode: u8,
    /// 16-bit visibility / team-or-player bitmask (`+0x18c`).
    pub visibility_mask: u16,
    /// Two 7-bit string IDs (`-1..=126`, `+0x190`, `+0x19a`) modeled via primary string token.
    pub text_token: (i8, i8),
    /// 2-bit meter/timer display mode (`+0x1a4`).
    pub meter_mode: u8,
    /// Optional 6-bit widget icon index (`+0x1ac`).
    pub icon_index: Option<u8>,
}

/// CU4 `custom-engine-globals` extension delta (`flags 38..=43`, `552` B, `dll+0x56f520`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CustomEngineGlobalsDelta {
    pub dirty_flags: u64,
    /// Flag `38` (`0x26`): first Megalo global variable group (`0x4051a0` / `0x4053e0`).
    pub megalo_global_group_1: Option<Vec<u32>>,
    /// Flag `39` (`0x27`): second Megalo global variable group.
    pub megalo_global_group_2: Option<Vec<u32>>,
    /// Flags `40..=43` (`0x28..=0x2b`): up to 4 active Megalo HUD widgets.
    pub widgets: [Option<MegaloHudWidgetDelta>; 4],
}

impl CustomEngineGlobalsDelta {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        self.encode_into(&mut w)?;
        Ok(w.finish())
    }

    pub(crate) fn encode_into(&self, w: &mut BitWriter) -> Result<()> {
        for (flag, grp) in [
            (38u32, &self.megalo_global_group_1),
            (39u32, &self.megalo_global_group_2),
        ] {
            let present = ((self.dirty_flags >> flag) & 1) != 0 && grp.is_some();
            w.write_bool(present);
            if present {
                let words = grp.as_ref().expect("checked");
                if words.len() > 64 {
                    return Err(SimError::InvalidPacketField {
                        field: "megalo_var_group_len",
                        value: words.len() as u64,
                    });
                }
                w.write_u32(words.len() as u32, 7)?;
                for &val in words {
                    w.write_u32(val, 32)?;
                }
            }
        }

        let mut cursor = SectionCursor::new(&CUSTOM_GLOBALS_WIDGET_SECTION_STARTS);
        for (idx, widget) in self.widgets.iter().enumerate() {
            let flag = 40 + idx as u32;
            if cursor.write_flag(w, flag, 44, self.dirty_flags) {
                let wd = widget.unwrap_or_default();
                w.write_u32(u32::from(wd.widget_mode), 4)?;
                w.write_u32(u32::from(wd.visibility_mask), 16)?;
                w.write_u32((wd.text_token.0 + 1) as u32 & 0x7f, 7)?;
                w.write_u32((wd.text_token.1 + 1) as u32 & 0x7f, 7)?;
                w.write_u32(u32::from(wd.meter_mode), 2)?;
                match wd.icon_index {
                    None => w.write_bool(true),
                    Some(i) => {
                        w.write_bool(false);
                        w.write_u32(u32::from(i), 6)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        Self::decode_from(&mut r)
    }

    pub(crate) fn decode_from(r: &mut BitReader<'_>) -> Result<Self> {
        let mut mask = 0u64;
        let read_grp = |r: &mut BitReader<'_>| -> Result<Option<Vec<u32>>> {
            if !r.read_bool()? {
                return Ok(None);
            }
            let n = r.read_u32(7)? as usize;
            if n > 64 {
                return Err(SimError::InvalidPacketField {
                    field: "megalo_var_group_len",
                    value: n as u64,
                });
            }
            let mut out = Vec::with_capacity(n);
            for _ in 0..n {
                out.push(r.read_u32(32)?);
            }
            Ok(Some(out))
        };

        let megalo_global_group_1 = read_grp(r)?;
        if megalo_global_group_1.is_some() {
            mask |= 1u64 << 38;
        }
        let megalo_global_group_2 = read_grp(r)?;
        if megalo_global_group_2.is_some() {
            mask |= 1u64 << 39;
        }

        let mut cursor = SectionCursor::new(&CUSTOM_GLOBALS_WIDGET_SECTION_STARTS);
        let mut widgets = [None; 4];
        for (idx, slot) in widgets.iter_mut().enumerate() {
            let flag = 40 + idx as u32;
            if cursor.read_flag(r, flag)? {
                mask |= 1u64 << flag;
                let widget_mode = r.read_u32(4)? as u8;
                let visibility_mask = r.read_u32(16)? as u16;
                let t0 = (r.read_u32(7)? as i8) - 1;
                let t1 = (r.read_u32(7)? as i8) - 1;
                let meter_mode = r.read_u32(2)? as u8;
                let icon_index = if r.read_bool()? {
                    None
                } else {
                    Some(r.read_u32(6)? as u8)
                };
                *slot = Some(MegaloHudWidgetDelta {
                    widget_mode,
                    visibility_mask,
                    text_token: (t0, t1),
                    meter_mode,
                    icon_index,
                });
            }
        }

        Ok(Self {
            dirty_flags: mask,
            megalo_global_group_1,
            megalo_global_group_2,
            widgets,
        })
    }
}

/// CU4 `sandbox-engine-globals` delta (`entity 0`, `flags 44..=47`, `692` B, `dll+0x56ec10` / `0x56f300`).
///
/// Proves Forge replicates **16** per-player held-object entity slots in flag `45`
/// (`+0x230..+0x2b0`) alongside two 16-bit player masks in flags `44` and `46`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SandboxEngineGlobalsDelta {
    pub custom: CustomEngineGlobalsDelta,
    /// Flag `44` (`0x2c`, `+0x22c`): 16-bit Forge editor-enabled player bitmask.
    pub flag_44_mask: Option<u16>,
    /// Flag `45` (`0x2d`, `+0x230..+0x2b0`): 16 per-player edited/held object entity refs.
    pub player_held_objects: Option<[Option<u32>; 16]>,
    /// Flag `46` (`0x2e`, `+0x228`): 16-bit budget/permissions player bitmask.
    pub flag_46_mask: Option<u16>,
    /// Flag `47` (`0x2f`, `+0x2b0`): 1-bit boolean.
    pub flag_47_enabled: Option<bool>,
}

impl SandboxEngineGlobalsDelta {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        self.custom.encode_into(&mut w)?;
        let mask = self.custom.dirty_flags;

        let f44 = ((mask >> 44) & 1) != 0 && self.flag_44_mask.is_some();
        w.write_bool(f44);
        if f44 {
            w.write_u32(u32::from(self.flag_44_mask.expect("checked")), 16)?;
        }

        let f45 = ((mask >> 45) & 1) != 0 && self.player_held_objects.is_some();
        w.write_bool(f45);
        if f45 {
            for ent in self.player_held_objects.expect("checked") {
                write_entity_ref(&mut w, ent, 28)?;
            }
        }

        let f46 = ((mask >> 46) & 1) != 0 && self.flag_46_mask.is_some();
        w.write_bool(f46);
        if f46 {
            w.write_u32(u32::from(self.flag_46_mask.expect("checked")), 16)?;
        }

        let f47 = ((mask >> 47) & 1) != 0 && self.flag_47_enabled.is_some();
        w.write_bool(f47);
        if f47 {
            w.write_bool(self.flag_47_enabled.expect("checked"));
        }

        Ok(w.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let mut custom = CustomEngineGlobalsDelta::decode_from(&mut r)?;

        let flag_44_mask = if r.read_bool()? {
            custom.dirty_flags |= 1u64 << 44;
            Some(r.read_u32(16)? as u16)
        } else {
            None
        };

        let player_held_objects = if r.read_bool()? {
            custom.dirty_flags |= 1u64 << 45;
            let mut objs = [None; 16];
            for slot in &mut objs {
                *slot = read_entity_ref(&mut r, 28)?;
            }
            Some(objs)
        } else {
            None
        };

        let flag_46_mask = if r.read_bool()? {
            custom.dirty_flags |= 1u64 << 46;
            Some(r.read_u32(16)? as u16)
        } else {
            None
        };

        let flag_47_enabled = if r.read_bool()? {
            custom.dirty_flags |= 1u64 << 47;
            Some(r.read_bool()?)
        } else {
            None
        };

        Ok(Self {
            custom,
            flag_44_mask,
            player_held_objects,
            flag_46_mask,
            flag_47_enabled,
        })
    }
}

/// CU4 `game-engine-player` delta (`entity 4`, `flags 0..=31`, `352` B, `dll+0x570de0` / `0x573100`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameEnginePlayerDelta {
    pub dirty_flags: u32,
    /// Flag `0` (`+0x00`): 3-bit team/role index.
    pub flag_0_role: Option<u8>,
    /// Flag `1` (`+0x01..+0x06`): 3 bools + 10-bit flags/counter.
    pub flag_1_status: Option<(bool, bool, bool, u16)>,
    /// Flags `2..=6`: 5 Megalo player trait/loadout override sub-blocks (64-bit compact tokens).
    pub trait_blocks: [Option<u64>; 5],
    /// Flag `7` (`+0x54..+0x58`): two 5-bit indices + 1-bit bool.
    pub flag_7_loadout: Option<(u8, u8, bool)>,
    /// Flag `8` (`+0x124`): 16-bit telemetry/trait mask.
    pub flag_8_u16: Option<u16>,
    /// Flag `9` (`+0x18`): 10-bit spawn/respawn value.
    pub flag_9_u16: Option<u16>,
    /// Flag `10` (`+0x1b`): 4-bit player nibble.
    pub flag_10_u8: Option<u8>,
    /// Flag `11` (`+0x58`): optional 4-bit killer/target player index.
    pub flag_11_player: Option<Option<u8>>,
    /// Flag `12` (`+0x128`): 16-bit value.
    pub flag_12_u16: Option<u16>,
    /// Flag `13` (`+0x1a`): bool.
    pub flag_13_bool: Option<bool>,
    /// Flag `14` (`+0x50`): bool.
    pub flag_14_bool: Option<bool>,
    /// Flag `15` (`+0x130`): two 3-bit signed-bias values (`-1..=6`).
    pub flag_15_pair: Option<(i8, i8)>,
    /// Flag `16` (`+0x134`): biped entity ref.
    pub flag_16_entity: Option<Option<u32>>,
    /// Flag `17` (`+0x48`): bool.
    pub flag_17_bool: Option<bool>,
    /// Flag `18` (`+0x4a`): 7-bit biased timer (`-1..=126`).
    pub flag_18_timer: Option<i8>,
    /// Flag `19` (`+0x4c`): optional 4-bit player ref.
    pub flag_19_player: Option<Option<u8>>,
    /// Flag `20` (`+0x51`): bool.
    pub flag_20_bool: Option<bool>,
    /// Flag `21` (`+0x5c`): 19-bit quantized facing/spawn normal.
    pub flag_21_normal: Option<[f32; 3]>,
    /// Flag `22` (`+0x52`): bool.
    pub flag_22_bool: Option<bool>,
    /// Flag `23` (`+0x53`): bool.
    pub flag_23_bool: Option<bool>,
    /// Flags `24..=25` (`+0x68`): Megalo per-player variable groups `1` and `2`.
    pub megalo_player_vars: [Option<Vec<u32>>; 2],
    /// Flags `26..=28`: Megalo player HUD/string/option tokens (`+0xc8`, `+0x100`, `+0x120`).
    pub flag_26_u64: Option<u64>,
    pub flag_27_u64: Option<u64>,
    /// Flag `28` (`+0x120..+0x124`): 4b-1 (-1..=14), 5b, 4b, 1b (`dll+0x5155f0`).
    pub flag_28_hud: Option<(i8, u8, u8, bool)>,
    /// Flag `29` (`+0x13c`): quantized world position.
    pub flag_29_pos: Option<[f32; 3]>,
    /// Flag `30` (`+0x148`): optional 19-bit normal + 8-bit roll angle (`[-pi, +pi]`).
    pub flag_30_orientation: Option<(Option<[f32; 3]>, u8)>,
    /// Flag `31` (`+0x154..+0x15e`): two bools + optional 7-bit progress (`[0, 1]`) + 7-bit log scale.
    pub flag_31_waypoint: Option<(bool, bool, f32, f32)>,
}

impl GameEnginePlayerDelta {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        let mut cursor = SectionCursor::new(&GAME_ENGINE_PLAYER_SECTION_STARTS);
        let mask = u64::from(self.dirty_flags);

        if cursor.write_flag(&mut w, 0, 32, mask) {
            w.write_u32(u32::from(self.flag_0_role.unwrap_or(0)), 3)?;
        }
        if cursor.write_flag(&mut w, 1, 32, mask) {
            let (b0, b1, b2, bits10) = self.flag_1_status.unwrap_or((false, false, false, 0));
            w.write_bool(b0);
            w.write_bool(b1);
            w.write_bool(b2);
            w.write_u32(u32::from(bits10), 10)?;
        }
        for i in 0..5 {
            if cursor.write_flag(&mut w, 2 + i as u32, 32, mask) {
                w.write_u64(self.trait_blocks[i].unwrap_or(0), 64)?;
            }
        }
        if cursor.write_flag(&mut w, 7, 32, mask) {
            let (a, b, flag) = self.flag_7_loadout.unwrap_or((0, 0, false));
            w.write_u32(u32::from(a), 5)?;
            w.write_u32(u32::from(b), 5)?;
            w.write_bool(flag);
        }
        if cursor.write_flag(&mut w, 8, 32, mask) {
            w.write_u32(u32::from(self.flag_8_u16.unwrap_or(0)), 16)?;
        }
        if cursor.write_flag(&mut w, 9, 32, mask) {
            w.write_u32(u32::from(self.flag_9_u16.unwrap_or(0)), 10)?;
        }
        if cursor.write_flag(&mut w, 10, 32, mask) {
            w.write_u32(u32::from(self.flag_10_u8.unwrap_or(0)), 4)?;
        }
        if cursor.write_flag(&mut w, 11, 32, mask) {
            match self.flag_11_player.flatten() {
                None => w.write_bool(true),
                Some(p) => {
                    w.write_bool(false);
                    w.write_u32(u32::from(p), 4)?;
                }
            }
        }
        if cursor.write_flag(&mut w, 12, 32, mask) {
            w.write_u32(u32::from(self.flag_12_u16.unwrap_or(0)), 16)?;
        }
        if cursor.write_flag(&mut w, 13, 32, mask) {
            w.write_bool(self.flag_13_bool.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 14, 32, mask) {
            w.write_bool(self.flag_14_bool.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 15, 32, mask) {
            let (a, b) = self.flag_15_pair.unwrap_or((-1, -1));
            w.write_u32((a + 1) as u32 & 0x7, 3)?;
            w.write_u32((b + 1) as u32 & 0x7, 3)?;
        }
        if cursor.write_flag(&mut w, 16, 32, mask) {
            write_entity_ref(&mut w, self.flag_16_entity.flatten(), 28)?;
        }
        if cursor.write_flag(&mut w, 17, 32, mask) {
            w.write_bool(self.flag_17_bool.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 18, 32, mask) {
            let t = self.flag_18_timer.unwrap_or(-1);
            w.write_u32((t + 1) as u32 & 0x7f, 7)?;
        }
        if cursor.write_flag(&mut w, 19, 32, mask) {
            match self.flag_19_player.flatten() {
                None => w.write_bool(true),
                Some(p) => {
                    w.write_bool(false);
                    w.write_u32(u32::from(p), 4)?;
                }
            }
        }
        if cursor.write_flag(&mut w, 20, 32, mask) {
            w.write_bool(self.flag_20_bool.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 21, 32, mask) {
            write_unit_vec_19bit(&mut w, self.flag_21_normal.unwrap_or([0.0, 0.0, 1.0]))?;
        }
        if cursor.write_flag(&mut w, 22, 32, mask) {
            w.write_bool(self.flag_22_bool.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 23, 32, mask) {
            w.write_bool(self.flag_23_bool.unwrap_or(false));
        }
        for i in 0..2 {
            if cursor.write_flag(&mut w, 24 + i as u32, 32, mask) {
                let vars = self.megalo_player_vars[i].as_deref().unwrap_or(&[]);
                w.write_u32(vars.len() as u32, 6)?;
                for &v in vars {
                    w.write_u32(v, 32)?;
                }
            }
        }
        if cursor.write_flag(&mut w, 26, 32, mask) {
            w.write_u64(self.flag_26_u64.unwrap_or(0), 64)?;
        }
        if cursor.write_flag(&mut w, 27, 32, mask) {
            w.write_u64(self.flag_27_u64.unwrap_or(0), 64)?;
        }
        if cursor.write_flag(&mut w, 28, 32, mask) {
            let (a, b, c, d) = self.flag_28_hud.unwrap_or((-1, 0, 0, false));
            w.write_u32((a + 1) as u32 & 0xf, 4)?;
            w.write_u32(u32::from(b), 5)?;
            w.write_u32(u32::from(c), 4)?;
            w.write_bool(d);
        }
        if cursor.write_flag(&mut w, 29, 32, mask) {
            write_pos_16bit(&mut w, self.flag_29_pos.unwrap_or([0.0; 3]))?;
        }
        if cursor.write_flag(&mut w, 30, 32, mask) {
            let (norm, roll) = self.flag_30_orientation.unwrap_or((None, 0));
            match norm {
                None => w.write_bool(true),
                Some(n) => {
                    w.write_bool(false);
                    write_unit_vec_19bit(&mut w, n)?;
                }
            }
            w.write_u32(u32::from(roll), 8)?;
        }
        if cursor.write_flag(&mut w, 31, 32, mask) {
            let (b0, b1, ratio, scale) = self.flag_31_waypoint.unwrap_or((false, false, 0.0, 0.0));
            w.write_bool(b0);
            w.write_bool(b1);
            if b0 {
                w.write_u32(encode_unit_fraction(ratio, 7), 7)?;
            }
            w.write_u32(encode_log_f32(scale, 1.0, PLAYER_SCALE_LOG_SCALE, 0x7f), 7)?;
        }

        Ok(w.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let mut cursor = SectionCursor::new(&GAME_ENGINE_PLAYER_SECTION_STARTS);
        let mut out = Self::default();

        if cursor.read_flag(&mut r, 0)? {
            out.dirty_flags |= 1 << 0;
            out.flag_0_role = Some(r.read_u32(3)? as u8);
        }
        if cursor.read_flag(&mut r, 1)? {
            out.dirty_flags |= 1 << 1;
            out.flag_1_status = Some((
                r.read_bool()?,
                r.read_bool()?,
                r.read_bool()?,
                r.read_u32(10)? as u16,
            ));
        }
        for i in 0..5 {
            if cursor.read_flag(&mut r, 2 + i as u32)? {
                out.dirty_flags |= 1 << (2 + i);
                out.trait_blocks[i] = Some(r.read_u64(64)?);
            }
        }
        if cursor.read_flag(&mut r, 7)? {
            out.dirty_flags |= 1 << 7;
            out.flag_7_loadout = Some((r.read_u32(5)? as u8, r.read_u32(5)? as u8, r.read_bool()?));
        }
        if cursor.read_flag(&mut r, 8)? {
            out.dirty_flags |= 1 << 8;
            out.flag_8_u16 = Some(r.read_u32(16)? as u16);
        }
        if cursor.read_flag(&mut r, 9)? {
            out.dirty_flags |= 1 << 9;
            out.flag_9_u16 = Some(r.read_u32(10)? as u16);
        }
        if cursor.read_flag(&mut r, 10)? {
            out.dirty_flags |= 1 << 10;
            out.flag_10_u8 = Some(r.read_u32(4)? as u8);
        }
        if cursor.read_flag(&mut r, 11)? {
            out.dirty_flags |= 1 << 11;
            out.flag_11_player = Some(if r.read_bool()? {
                None
            } else {
                Some(r.read_u32(4)? as u8)
            });
        }
        if cursor.read_flag(&mut r, 12)? {
            out.dirty_flags |= 1 << 12;
            out.flag_12_u16 = Some(r.read_u32(16)? as u16);
        }
        if cursor.read_flag(&mut r, 13)? {
            out.dirty_flags |= 1 << 13;
            out.flag_13_bool = Some(r.read_bool()?);
        }
        if cursor.read_flag(&mut r, 14)? {
            out.dirty_flags |= 1 << 14;
            out.flag_14_bool = Some(r.read_bool()?);
        }
        if cursor.read_flag(&mut r, 15)? {
            out.dirty_flags |= 1 << 15;
            out.flag_15_pair = Some(((r.read_u32(3)? as i8) - 1, (r.read_u32(3)? as i8) - 1));
        }
        if cursor.read_flag(&mut r, 16)? {
            out.dirty_flags |= 1 << 16;
            out.flag_16_entity = Some(read_entity_ref(&mut r, 28)?);
        }
        if cursor.read_flag(&mut r, 17)? {
            out.dirty_flags |= 1 << 17;
            out.flag_17_bool = Some(r.read_bool()?);
        }
        if cursor.read_flag(&mut r, 18)? {
            out.dirty_flags |= 1 << 18;
            out.flag_18_timer = Some((r.read_u32(7)? as i8) - 1);
        }
        if cursor.read_flag(&mut r, 19)? {
            out.dirty_flags |= 1 << 19;
            out.flag_19_player = Some(if r.read_bool()? {
                None
            } else {
                Some(r.read_u32(4)? as u8)
            });
        }
        if cursor.read_flag(&mut r, 20)? {
            out.dirty_flags |= 1 << 20;
            out.flag_20_bool = Some(r.read_bool()?);
        }
        if cursor.read_flag(&mut r, 21)? {
            out.dirty_flags |= 1 << 21;
            out.flag_21_normal = Some(read_unit_vec_19bit(&mut r)?);
        }
        if cursor.read_flag(&mut r, 22)? {
            out.dirty_flags |= 1 << 22;
            out.flag_22_bool = Some(r.read_bool()?);
        }
        if cursor.read_flag(&mut r, 23)? {
            out.dirty_flags |= 1 << 23;
            out.flag_23_bool = Some(r.read_bool()?);
        }
        for i in 0..2 {
            if cursor.read_flag(&mut r, 24 + i as u32)? {
                out.dirty_flags |= 1 << (24 + i);
                let n = r.read_u32(6)? as usize;
                let mut vars = Vec::with_capacity(n);
                for _ in 0..n {
                    vars.push(r.read_u32(32)?);
                }
                out.megalo_player_vars[i] = Some(vars);
            }
        }
        if cursor.read_flag(&mut r, 26)? {
            out.dirty_flags |= 1 << 26;
            out.flag_26_u64 = Some(r.read_u64(64)?);
        }
        if cursor.read_flag(&mut r, 27)? {
            out.dirty_flags |= 1 << 27;
            out.flag_27_u64 = Some(r.read_u64(64)?);
        }
        if cursor.read_flag(&mut r, 28)? {
            out.dirty_flags |= 1 << 28;
            out.flag_28_hud = Some((
                (r.read_u32(4)? as i8) - 1,
                r.read_u32(5)? as u8,
                r.read_u32(4)? as u8,
                r.read_bool()?,
            ));
        }
        if cursor.read_flag(&mut r, 29)? {
            out.dirty_flags |= 1 << 29;
            out.flag_29_pos = Some(read_pos_16bit(&mut r)?);
        }
        if cursor.read_flag(&mut r, 30)? {
            out.dirty_flags |= 1 << 30;
            let norm = if r.read_bool()? {
                None
            } else {
                Some(read_unit_vec_19bit(&mut r)?)
            };
            let roll = r.read_u32(8)? as u8;
            out.flag_30_orientation = Some((norm, roll));
        }
        if cursor.read_flag(&mut r, 31)? {
            out.dirty_flags |= 1 << 31;
            let b0 = r.read_bool()?;
            let b1 = r.read_bool()?;
            let ratio = if b0 {
                decode_unit_fraction(r.read_u32(7)?, 7, PLAYER_RATIO_STEP)
            } else {
                0.0
            };
            let scale = decode_log_f32(r.read_u32(7)?, 1.0, PLAYER_SCALE_LOG_SCALE);
            out.flag_31_waypoint = Some((b0, b1, ratio, scale));
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_globals_16_player_held_objects_round_trip() {
        let mut held = [None; 16];
        held[0] = Some(100);
        held[15] = Some(999);
        let sb = SandboxEngineGlobalsDelta {
            custom: CustomEngineGlobalsDelta {
                dirty_flags: (1 << 38) | (1 << 40) | (1 << 44) | (1 << 45) | (1 << 46) | (1 << 47),
                megalo_global_group_1: Some(vec![7, 42]),
                megalo_global_group_2: None,
                widgets: [
                    Some(MegaloHudWidgetDelta {
                        widget_mode: 2,
                        visibility_mask: 0xffff,
                        text_token: (5, -1),
                        meter_mode: 1,
                        icon_index: Some(12),
                    }),
                    None,
                    None,
                    None,
                ],
            },
            flag_44_mask: Some(0xffff),
            player_held_objects: Some(held),
            flag_46_mask: Some(0x00ff),
            flag_47_enabled: Some(true),
        };
        let bytes = sb.encode().unwrap();
        let dec = SandboxEngineGlobalsDelta::decode(&bytes).unwrap();
        assert_eq!(dec, sb);
        assert_eq!(dec.player_held_objects.unwrap()[15], Some(999));
    }

    #[test]
    fn game_engine_player_round_trip_and_zero_skip() {
        let empty = GameEnginePlayerDelta::default();
        let empty_bytes = empty.encode().unwrap();
        // 6 section skip bits (`false`) = 1 byte.
        assert_eq!(empty_bytes.len(), 1);
        assert_eq!(GameEnginePlayerDelta::decode(&empty_bytes).unwrap(), empty);

        let pl = GameEnginePlayerDelta {
            dirty_flags: (1 << 0) | (1 << 11) | (1 << 16) | (1 << 24) | (1 << 28) | (1 << 31),
            flag_0_role: Some(2),
            flag_11_player: Some(Some(14)),
            flag_16_entity: Some(Some(0x1234)),
            megalo_player_vars: [Some(vec![10, 20, 30]), None],
            flag_28_hud: Some((3, 18, 9, true)),
            flag_31_waypoint: Some((true, false, 0.5, 4.0)),
            ..GameEnginePlayerDelta::default()
        };
        let bytes = pl.encode().unwrap();
        let dec = GameEnginePlayerDelta::decode(&bytes).unwrap();
        assert_eq!(dec.dirty_flags, pl.dirty_flags);
        assert_eq!(dec.flag_0_role, Some(2));
        assert_eq!(dec.flag_11_player, Some(Some(14)));
        assert_eq!(dec.flag_16_entity, Some(Some(0x1234)));
        assert_eq!(dec.megalo_player_vars[0].as_deref(), Some(&[10, 20, 30][..]));
        assert_eq!(dec.flag_28_hud, Some((3, 18, 9, true)));
        let (b0, b1, ratio, scale) = dec.flag_31_waypoint.unwrap();
        assert!(b0 && !b1);
        assert!((ratio - 0.5).abs() < 0.02);
        assert!((scale - 4.0).abs() < 0.1);
    }
}
