//! Tag handle encoding, `tag instance` flags, the exact CU4 pre-biased
//! 16-segment 32-bit pointer compressor (`g_tag_segments`), all 15 string-id
//! namespaces (`0x81fca0`), and all 137 CU4 registered tag groups (`0x9aa460`).

/// Maximum number of 1 GiB aligned segments in `g_tag_segments` (`0x2c2ccc0`).
pub const TAG_SEGMENT_COUNT: usize = 16;

/// Number of compiled tag groups in CU4 `HaloSimulation_tag_release.dll` (`0..=136`).
pub const TAG_GROUP_COUNT: usize = 137;

/// Alignment and size of a single tag segment window (1 GiB = `1 << 30`).
pub const TAG_SEGMENT_WINDOW_BYTES: u64 = 1 << 30;

/// Mask of the 1 GiB base address of any 64-bit pointer (`~0x3FFF_FFFF`).
pub const TAG_SEGMENT_BASE_MASK: u64 = !(TAG_SEGMENT_WINDOW_BYTES - 1);

/// 32-bit Blam datum handle (`generation << 16 | index`, `0xFFFF_FFFF` = none).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TagHandle(pub u32);

impl TagHandle {
    pub const NONE: Self = Self(0xFFFF_FFFF);

    pub const fn new(generation: u16, index: u16) -> Self {
        Self(((generation as u32) << 16) | (index as u32))
    }

    pub const fn is_none(self) -> bool {
        self.0 == u32::MAX
    }

    /// Upper 16-bit datum generation counter (stored at `tag_instance + 0x00`).
    pub const fn generation(self) -> u16 {
        (self.0 >> 16) as u16
    }

    pub const fn index(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }

    /// Word and bit index inside the 4 KiB `tag_is_active` bitset (`0xb6cb68`).
    pub const fn active_bitset_pos(self) -> (usize, u32) {
        let word = ((self.0 >> 5) & 0x7ff) as usize;
        let bit = self.0 & 31;
        (word, bit)
    }
}

/// Entry flags byte at `tag_instance + 0x02`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TagInstanceFlags(pub u8);

impl TagInstanceFlags {
    /// Mask `0x98` (`0x80 | 0x10 | 0x08`) rejected by `tag_try_get_definition` (`0x2014f0`).
    pub const INVALID_OR_UNLOADED_MASK: u8 = 0x98;
    /// Bit `0x04`: skipped when walking the same-path collision chain in `tag_reload_force` (`0x1efe80`).
    pub const RELOADING_OR_HIDDEN: u8 = 0x04;

    pub const fn is_valid_for_lookup(self) -> bool {
        (self.0 & Self::INVALID_OR_UNLOADED_MASK) == 0
    }
}

/// Errors produced by [`SegmentTable`] encoding/decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentError {
    /// Pointer is not 4-byte aligned (compressed offsets have a 4-byte granule).
    UnalignedPointer(u64),
    /// All 16 segment slots (`0..=15`) are occupied.
    SegmentTableFull,
    /// Encoded segment index has never been registered.
    UnregisteredSegment(u8),
}

/// Clean-room model of `g_tag_segments[16]` (`dll+0x2c2ccc0`) and its
/// pre-biased 32-bit pointer compression (`dll+0x437c0` / `dll+0x439e0`).
///
/// Each active slot `seg` stores `prebiased[seg] = aligned_1gib_base.wrapping_sub((seg as u64) << 30)`.
/// Decoding any 32-bit encoded address `enc` is then branchless and maskless:
/// `prebiased[(enc >> 28) as usize].wrapping_add((enc as u64) * 4)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentTable {
    prebiased_bases: [u64; TAG_SEGMENT_COUNT],
    occupied: [bool; TAG_SEGMENT_COUNT],
    static_next: u8,
    dynamic_next: u8,
}

impl Default for SegmentTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SegmentTable {
    /// Creates an empty 16-segment table with upward static slots starting at
    /// `0`, segment `15` reserved for the DLL `.data` window, and downward
    /// dynamic heap slots starting at `14`.
    pub const fn new() -> Self {
        Self {
            prebiased_bases: [0; TAG_SEGMENT_COUNT],
            occupied: [false; TAG_SEGMENT_COUNT],
            static_next: 0,
            dynamic_next: 14,
        }
    }

    /// Registers the DLL's own static `.data` 1 GiB window into segment `15`
    /// (`dll+0x437df..0x437f9`).
    pub fn register_dll_data_segment(&mut self, any_dll_data_addr: u64) {
        let aligned = any_dll_data_addr & TAG_SEGMENT_BASE_MASK;
        self.prebiased_bases[15] = aligned.wrapping_sub(15u64 << 30);
        self.occupied[15] = true;
    }

    /// Registers a static arena upward from slot `0` (`dll+0x437c0`).
    pub fn register_static_segment(&mut self, any_addr: u64) -> Result<u8, SegmentError> {
        let aligned = any_addr & TAG_SEGMENT_BASE_MASK;
        if let Some(existing) = self.find_segment_for_base(aligned) {
            return Ok(existing);
        }
        if self.static_next > self.dynamic_next {
            return Err(SegmentError::SegmentTableFull);
        }
        let seg = self.static_next;
        self.static_next += 1;
        self.prebiased_bases[seg as usize] = aligned.wrapping_sub((seg as u64) << 30);
        self.occupied[seg as usize] = true;
        Ok(seg)
    }

    /// Encodes a 4-byte-aligned 64-bit pointer into a 32-bit compressed tag
    /// offset, allocating a downward dynamic segment from `14` if its 1 GiB
    /// window has not been seen before (`dll+0x439e0`).
    pub fn encode(&mut self, ptr: u64) -> Result<u32, SegmentError> {
        if (ptr & 3) != 0 {
            return Err(SegmentError::UnalignedPointer(ptr));
        }
        let aligned = ptr & TAG_SEGMENT_BASE_MASK;
        let seg = if let Some(existing) = self.find_segment_for_base(aligned) {
            existing
        } else {
            if self.dynamic_next < self.static_next {
                return Err(SegmentError::SegmentTableFull);
            }
            let slot = self.dynamic_next;
            self.dynamic_next = self.dynamic_next.wrapping_sub(1);
            self.prebiased_bases[slot as usize] = aligned.wrapping_sub((slot as u64) << 30);
            self.occupied[slot as usize] = true;
            slot
        };
        let word_offset = ((ptr - aligned) >> 2) as u32;
        Ok(((seg as u32) << 28) | word_offset)
    }

    /// Decodes a 32-bit compressed tag offset using the exact 3-instruction
    /// pre-biased arithmetic used at all 7,552 sites in the DLL.
    pub fn decode(&self, enc: u32) -> Result<u64, SegmentError> {
        let seg = (enc >> 28) as usize;
        if !self.occupied[seg] {
            return Err(SegmentError::UnregisteredSegment(seg as u8));
        }
        Ok(self.prebiased_bases[seg].wrapping_add((enc as u64) * 4))
    }

    /// Returns the raw pre-biased base stored at `g_tag_segments[seg]`.
    pub const fn raw_prebiased_base(&self, seg: usize) -> Option<u64> {
        if seg < TAG_SEGMENT_COUNT && self.occupied[seg] {
            Some(self.prebiased_bases[seg])
        } else {
            None
        }
    }

    /// Number of currently occupied 1 GiB segments (`0x2c2cc8c`).
    pub fn active_count(&self) -> usize {
        self.occupied.iter().filter(|&&b| b).count()
    }

    fn find_segment_for_base(&self, aligned: u64) -> Option<u8> {
        for seg in 0..TAG_SEGMENT_COUNT {
            if self.occupied[seg] {
                let unbias = self.prebiased_bases[seg].wrapping_add((seg as u64) << 30);
                if unbias == aligned {
                    return Some(seg as u8);
                }
            }
        }
        None
    }
}

/// One string-id namespace registered at startup (`dll+0x81fca0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StringIdNamespace {
    pub id: u32,
    pub name: &'static str,
}

/// All 15 CU4 string-id namespaces (`dll+0x81fca0`, registered by `0x3bac0`).
pub const STRING_ID_NAMESPACES: [StringIdNamespace; 15] = [
    StringIdNamespace { id: 0, name: "global" },
    StringIdNamespace { id: 1, name: "gui" },
    StringIdNamespace { id: 2, name: "gui_alert" },
    StringIdNamespace { id: 3, name: "gui_dialog" },
    StringIdNamespace { id: 4, name: "cui" },
    StringIdNamespace { id: 5, name: "cui_animation" },
    StringIdNamespace { id: 6, name: "cui_shader" },
    StringIdNamespace { id: 7, name: "properties" },
    StringIdNamespace { id: 8, name: "components" },
    StringIdNamespace { id: 9, name: "game_engine" },
    StringIdNamespace { id: 10, name: "game_start" },
    StringIdNamespace { id: 11, name: "saved_game" },
    StringIdNamespace { id: 12, name: "ai_stimulus" },
    StringIdNamespace { id: 13, name: "incident" },
    StringIdNamespace { id: 14, name: "input" },
];

/// Descriptor for one compiled tag group in CU4 `dll+0x9aa460`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagGroupSpec {
    pub index: u16,
    pub fourcc: [u8; 4],
    pub parent: Option<[u8; 4]>,
    pub name: &'static str,
    pub def_rva: u32,
    pub flags: u32,
}

impl TagGroupSpec {
    /// Looks up a tag group by fourCC.
    pub fn by_fourcc(fourcc: [u8; 4]) -> Option<&'static Self> {
        TAG_GROUPS.iter().find(|g| g.fourcc == fourcc)
    }

    /// Returns the 3-level inheritance chain `[self, parent, grandparent]`
    /// matching `tag_instance` offsets `+0x04/+0x08/+0x0c`.
    pub fn inheritance_chain(&self) -> [Option<[u8; 4]>; 3] {
        let p1 = self.parent;
        let p2 = p1.and_then(Self::by_fourcc).and_then(|g| g.parent);
        [Some(self.fourcc), p1, p2]
    }
}

/// All 137 CU4 registered tag groups (`0..=136`) traced verbatim from `dll+0x9aa460`.
pub const TAG_GROUPS: [TagGroupSpec; TAG_GROUP_COUNT] = [
    TagGroupSpec { index: 0, fourcc: *b"hlmt", parent: None, name: "model", def_rva: 0x9b1620, flags: 0x1 },
    TagGroupSpec { index: 1, fourcc: *b"coll", parent: None, name: "collision_model", def_rva: 0x9edfc0, flags: 0xa },
    TagGroupSpec { index: 2, fourcc: *b"phmo", parent: None, name: "physics_model", def_rva: 0x9f5c50, flags: 0x2 },
    TagGroupSpec { index: 3, fourcc: *b"hcfd", parent: None, name: "havok_collision_filter", def_rva: 0x9f6910, flags: 0x1 },
    TagGroupSpec { index: 4, fourcc: *b"stse", parent: None, name: "structure_seams", def_rva: 0x9d17d0, flags: 0x1 },
    TagGroupSpec { index: 5, fourcc: *b"gptd", parent: None, name: "game_performance_throttle", def_rva: 0x9f6f60, flags: 0x1 },
    TagGroupSpec { index: 6, fourcc: *b"sadt", parent: None, name: "spring_acceleration", def_rva: 0x9f74d0, flags: 0x1 },
    TagGroupSpec { index: 7, fourcc: *b"sddt", parent: None, name: "structure_design", def_rva: 0x9f7730, flags: 0x1 },
    TagGroupSpec { index: 8, fourcc: *b"cddf", parent: None, name: "collision_damage", def_rva: 0xa5b120, flags: 0x1 },
    TagGroupSpec { index: 9, fourcc: *b"colo", parent: None, name: "color_table", def_rva: 0x9f7ae0, flags: 0x1 },
    TagGroupSpec { index: 10, fourcc: *b"unic", parent: None, name: "multilingual_unicode_string_list", def_rva: 0x9f83c0, flags: 0x2 },
    TagGroupSpec { index: 11, fourcc: *b"unit", parent: Some(*b"obje"), name: "unit", def_rva: 0xa5e370, flags: 0x3 },
    TagGroupSpec { index: 12, fourcc: *b"bipd", parent: Some(*b"unit"), name: "biped", def_rva: 0xa58260, flags: 0x3 },
    TagGroupSpec { index: 13, fourcc: *b"vehi", parent: Some(*b"unit"), name: "vehicle", def_rva: 0xa57cb0, flags: 0x1 },
    TagGroupSpec { index: 14, fourcc: *b"scen", parent: Some(*b"obje"), name: "scenery", def_rva: 0xa5e640, flags: 0x1 },
    TagGroupSpec { index: 15, fourcc: *b"bloc", parent: Some(*b"obje"), name: "crate", def_rva: 0xa5e920, flags: 0x1 },
    TagGroupSpec { index: 16, fourcc: *b"crea", parent: Some(*b"obje"), name: "creature", def_rva: 0xa5f3b0, flags: 0x1 },
    TagGroupSpec { index: 17, fourcc: *b"bbcr", parent: None, name: "big_battle_creature", def_rva: 0xa5f470, flags: 0x1 },
    TagGroupSpec { index: 18, fourcc: *b"gint", parent: Some(*b"unit"), name: "giant", def_rva: 0xa5fdb0, flags: 0x1 },
    TagGroupSpec { index: 19, fourcc: *b"efsc", parent: Some(*b"obje"), name: "effect_scenery", def_rva: 0x9f85c0, flags: 0x1 },
    TagGroupSpec { index: 20, fourcc: *b"obje", parent: None, name: "object", def_rva: 0xa62170, flags: 0x1 },
    TagGroupSpec { index: 21, fourcc: *b"weap", parent: Some(*b"item"), name: "weapon", def_rva: 0xa66820, flags: 0x2 },
    TagGroupSpec { index: 22, fourcc: *b"effe", parent: None, name: "effect", def_rva: 0x9f9e90, flags: 0x4 },
    TagGroupSpec { index: 23, fourcc: *b"effg", parent: None, name: "effect_globals", def_rva: 0x9fa6e0, flags: 0x1 },
    TagGroupSpec { index: 24, fourcc: *b"matg", parent: None, name: "globals", def_rva: 0x9ae540, flags: 0x3 },
    TagGroupSpec { index: 25, fourcc: *b"aigl", parent: None, name: "ai_globals", def_rva: 0x988690, flags: 0x1 },
    TagGroupSpec { index: 26, fourcc: *b"snd!", parent: None, name: "sound", def_rva: 0x9d31f0, flags: 0x4 },
    TagGroupSpec { index: 27, fourcc: *b"lsnd", parent: None, name: "sound_looping", def_rva: 0x9d3130, flags: 0x3 },
    TagGroupSpec { index: 28, fourcc: *b"scmb", parent: None, name: "sound_combiner", def_rva: 0x9faae0, flags: 0x0 },
    TagGroupSpec { index: 29, fourcc: *b"item", parent: Some(*b"obje"), name: "item", def_rva: 0xa66e50, flags: 0x2 },
    TagGroupSpec { index: 30, fourcc: *b"eqip", parent: Some(*b"item"), name: "equipment", def_rva: 0xa51190, flags: 0x2 },
    TagGroupSpec { index: 31, fourcc: *b"trak", parent: None, name: "camera_track", def_rva: 0x9fae90, flags: 0x2 },
    TagGroupSpec { index: 32, fourcc: *b"proj", parent: Some(*b"obje"), name: "projectile", def_rva: 0xa68c00, flags: 0x5 },
    TagGroupSpec { index: 33, fourcc: *b"devi", parent: Some(*b"obje"), name: "device", def_rva: 0xa69bc0, flags: 0x1 },
    TagGroupSpec { index: 34, fourcc: *b"mach", parent: Some(*b"devi"), name: "device_machine", def_rva: 0xa69c80, flags: 0x1 },
    TagGroupSpec { index: 35, fourcc: *b"ctrl", parent: Some(*b"devi"), name: "device_control", def_rva: 0xa69b00, flags: 0x1 },
    TagGroupSpec { index: 36, fourcc: *b"pphy", parent: None, name: "point_physics", def_rva: 0x9fb310, flags: 0x1 },
    TagGroupSpec { index: 37, fourcc: *b"sbsp", parent: None, name: "scenario_structure_bsp", def_rva: 0x9c7870, flags: 0x5 },
    TagGroupSpec { index: 38, fourcc: *b"stli", parent: None, name: "scenario_structure_lighting_info", def_rva: 0x9fbf80, flags: 0x1 },
    TagGroupSpec { index: 39, fourcc: *b"scnr", parent: None, name: "scenario", def_rva: 0x9c05d0, flags: 0x2 },
    TagGroupSpec { index: 40, fourcc: *b"cfxs", parent: None, name: "camera_fx_settings", def_rva: 0xa2d010, flags: 0x1 },
    TagGroupSpec { index: 41, fourcc: *b"rm  ", parent: None, name: "render_method", def_rva: 0xa2b2c0, flags: 0x1 },
    TagGroupSpec { index: 42, fourcc: *b"rmsh", parent: Some(*b"rm  "), name: "shader", def_rva: 0xa2d710, flags: 0x1 },
    TagGroupSpec { index: 43, fourcc: *b"rmtr", parent: Some(*b"rm  "), name: "shader_terrain", def_rva: 0xa2d650, flags: 0x1 },
    TagGroupSpec { index: 44, fourcc: *b"wxcg", parent: None, name: "weather_globals", def_rva: 0xa2d940, flags: 0x1 },
    TagGroupSpec { index: 45, fourcc: *b"rain", parent: None, name: "rain_definition", def_rva: 0xa2dc60, flags: 0x1 },
    TagGroupSpec { index: 46, fourcc: *b"shit", parent: None, name: "shield_impact", def_rva: 0x9fcb30, flags: 0x1 },
    TagGroupSpec { index: 47, fourcc: *b"cmoe", parent: None, name: "camo", def_rva: 0x9fcfc0, flags: 0x1 },
    TagGroupSpec { index: 48, fourcc: *b"snde", parent: None, name: "sound_environment", def_rva: 0x9fd820, flags: 0x1 },
    TagGroupSpec { index: 49, fourcc: *b"srad", parent: None, name: "sound_radio_settings", def_rva: 0x9fe810, flags: 0x1 },
    TagGroupSpec { index: 50, fourcc: *b"jpt!", parent: None, name: "damage_effect", def_rva: 0xa6ab10, flags: 0x6 },
    TagGroupSpec { index: 51, fourcc: *b"drdf", parent: None, name: "damage_response_definition", def_rva: 0xa6bc00, flags: 0x1 },
    TagGroupSpec { index: 52, fourcc: *b"udlg", parent: None, name: "dialogue", def_rva: 0xa59c20, flags: 0x1 },
    TagGroupSpec { index: 53, fourcc: *b"chdt", parent: None, name: "chud_definition", def_rva: 0xa346e0, flags: 0x1 },
    TagGroupSpec { index: 54, fourcc: *b"chad", parent: None, name: "chud_animation_definition", def_rva: 0xa347a0, flags: 0x1 },
    TagGroupSpec { index: 55, fourcc: *b"chgd", parent: None, name: "chud_globals_definition", def_rva: 0xa3de50, flags: 0x1 },
    TagGroupSpec { index: 56, fourcc: *b"ssce", parent: Some(*b"obje"), name: "sound_scenery", def_rva: 0x9feab0, flags: 0x1 },
    TagGroupSpec { index: 57, fourcc: *b"grfr", parent: None, name: "grounded_friction", def_rva: 0x9feda0, flags: 0x0 },
    TagGroupSpec { index: 58, fourcc: *b"siin", parent: None, name: "simulation_interpolation", def_rva: 0xa4c700, flags: 0x0 },
    TagGroupSpec { index: 59, fourcc: *b"sirp", parent: None, name: "scenario_interpolator", def_rva: 0x9ed270, flags: 0x1 },
    TagGroupSpec { index: 60, fourcc: *b"airs", parent: None, name: "airstrike", def_rva: 0xa5ac10, flags: 0x1 },
    TagGroupSpec { index: 61, fourcc: *b"simg", parent: None, name: "simulation_globals", def_rva: 0xa4d020, flags: 0x0 },
    TagGroupSpec { index: 62, fourcc: *b"skug", parent: None, name: "skull_globals", def_rva: 0x9acfa0, flags: 0x0 },
    TagGroupSpec { index: 63, fourcc: *b"wgtz", parent: None, name: "user_interface_globals_definition", def_rva: 0xa41130, flags: 0x3 },
    TagGroupSpec { index: 64, fourcc: *b"wigl", parent: None, name: "user_interface_shared_globals_definition", def_rva: 0xa411f0, flags: 0x1 },
    TagGroupSpec { index: 65, fourcc: *b"sily", parent: None, name: "text_value_pair_definition", def_rva: 0xa428e0, flags: 0x1 },
    TagGroupSpec { index: 66, fourcc: *b"goof", parent: None, name: "multiplayer_variant_settings_interface_definition", def_rva: 0xa429a0, flags: 0x1 },
    TagGroupSpec { index: 67, fourcc: *b"foot", parent: None, name: "material_effects", def_rva: 0x9e5cf0, flags: 0x1 },
    TagGroupSpec { index: 68, fourcc: *b"term", parent: Some(*b"devi"), name: "device_terminal", def_rva: 0xa69a40, flags: 0x1 },
    TagGroupSpec { index: 69, fourcc: *b"styl", parent: None, name: "style", def_rva: 0x99e420, flags: 0x1 },
    TagGroupSpec { index: 70, fourcc: *b"char", parent: None, name: "character", def_rva: 0x97d520, flags: 0x1 },
    TagGroupSpec { index: 71, fourcc: *b"adlg", parent: None, name: "ai_dialogue_globals", def_rva: 0x99f860, flags: 0x1 },
    TagGroupSpec { index: 72, fourcc: *b"mdlg", parent: None, name: "ai_mission_dialogue", def_rva: 0x99da00, flags: 0x1 },
    TagGroupSpec { index: 73, fourcc: *b"flck", parent: None, name: "flock", def_rva: 0x99c360, flags: 0x1 },
    TagGroupSpec { index: 74, fourcc: *b"form", parent: None, name: "formation", def_rva: 0x98f450, flags: 0x1 },
    TagGroupSpec { index: 75, fourcc: *b"sqtm", parent: None, name: "squad_template", def_rva: 0x98add0, flags: 0x1 },
    TagGroupSpec { index: 76, fourcc: *b"pfmc", parent: None, name: "performance_template", def_rva: 0x9c0510, flags: 0x1 },
    TagGroupSpec { index: 77, fourcc: *b"wave", parent: None, name: "wave_template", def_rva: 0xa71210, flags: 0x1 },
    TagGroupSpec { index: 78, fourcc: *b"*cen", parent: None, name: "scenario_scenery_resource", def_rva: 0x9ce320, flags: 0x1 },
    TagGroupSpec { index: 79, fourcc: *b"*ipd", parent: None, name: "scenario_bipeds_resource", def_rva: 0x9ce3e0, flags: 0x1 },
    TagGroupSpec { index: 80, fourcc: *b"*ehi", parent: None, name: "scenario_vehicles_resource", def_rva: 0x9ce1a0, flags: 0x1 },
    TagGroupSpec { index: 81, fourcc: *b"*qip", parent: None, name: "scenario_equipment_resource", def_rva: 0x9ce260, flags: 0x1 },
    TagGroupSpec { index: 82, fourcc: *b"*eap", parent: None, name: "scenario_weapons_resource", def_rva: 0x9cdd20, flags: 0x1 },
    TagGroupSpec { index: 83, fourcc: *b"*sce", parent: None, name: "scenario_sound_scenery_resource", def_rva: 0x9cdde0, flags: 0x1 },
    TagGroupSpec { index: 84, fourcc: *b"*fsc", parent: None, name: "scenario_effect_scenery_resource", def_rva: 0x9cdba0, flags: 0x1 },
    TagGroupSpec { index: 85, fourcc: *b"dgr*", parent: None, name: "scenario_devices_resource", def_rva: 0x9cdc60, flags: 0x1 },
    TagGroupSpec { index: 86, fourcc: *b"cin*", parent: None, name: "scenario_cinematics_resource", def_rva: 0x9ce020, flags: 0x1 },
    TagGroupSpec { index: 87, fourcc: *b"trg*", parent: None, name: "scenario_trigger_volumes_resource", def_rva: 0x9ce0e0, flags: 0x1 },
    TagGroupSpec { index: 88, fourcc: *b"clu*", parent: None, name: "scenario_cluster_data_resource", def_rva: 0x9cdea0, flags: 0x1 },
    TagGroupSpec { index: 89, fourcc: *b"*rea", parent: None, name: "scenario_creature_resource", def_rva: 0x9cdf60, flags: 0x1 },
    TagGroupSpec { index: 90, fourcc: *b"prf*", parent: None, name: "scenario_performances_resource", def_rva: 0x9cda20, flags: 0x1 },
    TagGroupSpec { index: 91, fourcc: *b"hsc*", parent: None, name: "scenario_hs_source_file", def_rva: 0x9cdae0, flags: 0x1 },
    TagGroupSpec { index: 92, fourcc: *b"ai**", parent: None, name: "scenario_ai_resource", def_rva: 0x9cd8a0, flags: 0x1 },
    TagGroupSpec { index: 93, fourcc: *b"/**/", parent: None, name: "scenario_comments_resource", def_rva: 0x9cd960, flags: 0x1 },
    TagGroupSpec { index: 94, fourcc: *b"bsdt", parent: None, name: "breakable_surface", def_rva: 0x9ae8d0, flags: 0x0 },
    TagGroupSpec { index: 95, fourcc: *b"sncl", parent: None, name: "sound_classes", def_rva: 0x9d10b0, flags: 0x1 },
    TagGroupSpec { index: 96, fourcc: *b"mulg", parent: None, name: "multiplayer_globals", def_rva: 0xa00e70, flags: 0x1 },
    TagGroupSpec { index: 97, fourcc: *b"motl", parent: None, name: "multiplayer_object_type_list", def_rva: 0x9e09c0, flags: 0x1 },
    TagGroupSpec { index: 98, fourcc: *b"wezr", parent: None, name: "game_engine_settings_definition", def_rva: 0x9b5180, flags: 0x1 },
    TagGroupSpec { index: 99, fourcc: *b"mgls", parent: None, name: "megalogamengine_sounds", def_rva: 0xa01c60, flags: 0x1 },
    TagGroupSpec { index: 100, fourcc: *b"sfx+", parent: None, name: "sound_effect_collection", def_rva: 0xa02540, flags: 0x1 },
    TagGroupSpec { index: 101, fourcc: *b"sgp!", parent: None, name: "sound_global_propagation", def_rva: 0x9d2fb0, flags: 0x1 },
    TagGroupSpec { index: 102, fourcc: *b"jmad", parent: None, name: "model_animation_graph", def_rva: 0xa0ed80, flags: 0x1 },
    TagGroupSpec { index: 103, fourcc: *b"frms", parent: None, name: "frame_event_list", def_rva: 0xa0ee40, flags: 0x0 },
    TagGroupSpec { index: 104, fourcc: *b"wpdp", parent: None, name: "water_physics_drag_properties", def_rva: 0x9e2b70, flags: 0x1 },
    TagGroupSpec { index: 105, fourcc: *b"snmx", parent: None, name: "sound_mix", def_rva: 0x9d3070, flags: 0x1 },
    TagGroupSpec { index: 106, fourcc: *b"spk!", parent: None, name: "sound_dialogue_constants", def_rva: 0x9d2ef0, flags: 0x1 },
    TagGroupSpec { index: 107, fourcc: *b"cine", parent: None, name: "cinematic", def_rva: 0x9ecca0, flags: 0x1 },
    TagGroupSpec { index: 108, fourcc: *b"cisc", parent: None, name: "cinematic_scene", def_rva: 0x9ecb20, flags: 0x1 },
    TagGroupSpec { index: 109, fourcc: *b"citr", parent: None, name: "cinematic_transition", def_rva: 0x9ecbe0, flags: 0x1 },
    TagGroupSpec { index: 110, fourcc: *b"bdpd", parent: None, name: "death_program_selector", def_rva: 0xa6c330, flags: 0x0 },
    TagGroupSpec { index: 111, fourcc: *b"wsdt", parent: None, name: "chud_widget_state_data_template", def_rva: 0xa34620, flags: 0x1 },
    TagGroupSpec { index: 112, fourcc: *b"wpdt", parent: None, name: "chud_widget_placement_data_template", def_rva: 0xa344a0, flags: 0x1 },
    TagGroupSpec { index: 113, fourcc: *b"wadt", parent: None, name: "chud_widget_animation_data_template", def_rva: 0xa34560, flags: 0x1 },
    TagGroupSpec { index: 114, fourcc: *b"wrdt", parent: None, name: "chud_widget_render_data_template", def_rva: 0xa34320, flags: 0x1 },
    TagGroupSpec { index: 115, fourcc: *b"wdst", parent: None, name: "chud_widget_datasource_template", def_rva: 0xa343e0, flags: 0x1 },
    TagGroupSpec { index: 116, fourcc: *b"smdt", parent: None, name: "survival_mode_globals", def_rva: 0xa0f4d0, flags: 0x1 },
    TagGroupSpec { index: 117, fourcc: *b"ingd", parent: None, name: "incident_globals_definition", def_rva: 0xa111b0, flags: 0x1 },
    TagGroupSpec { index: 118, fourcc: *b"igpd", parent: None, name: "incident_global_properties_definition", def_rva: 0xa11270, flags: 0x1 },
    TagGroupSpec { index: 119, fourcc: *b"rmbl", parent: None, name: "rumble", def_rva: 0x9e4df0, flags: 0x1 },
    TagGroupSpec { index: 120, fourcc: *b"csdt", parent: None, name: "camera_shake", def_rva: 0xa11c20, flags: 0x1 },
    TagGroupSpec { index: 121, fourcc: *b"gegl", parent: None, name: "game_engine_globals", def_rva: 0x9b50c0, flags: 0x1 },
    TagGroupSpec { index: 122, fourcc: *b"coop", parent: None, name: "coop_spawning_globals_definition", def_rva: 0xa12160, flags: 0x1 },
    TagGroupSpec { index: 123, fourcc: *b"pmcg", parent: None, name: "player_model_customization_globals", def_rva: 0x9d8990, flags: 0x1 },
    TagGroupSpec { index: 124, fourcc: *b"lgtd", parent: None, name: "loadout_globals_definition", def_rva: 0x9df3a0, flags: 0x1 },
    TagGroupSpec { index: 125, fourcc: *b"sidt", parent: None, name: "simulated_input", def_rva: 0x9e48b0, flags: 0x1 },
    TagGroupSpec { index: 126, fourcc: *b"gmeg", parent: None, name: "game_medal_globals", def_rva: 0xa12610, flags: 0x1 },
    TagGroupSpec { index: 127, fourcc: *b"locs", parent: None, name: "location_name_globals_definition", def_rva: 0xa129c0, flags: 0x1 },
    TagGroupSpec { index: 128, fourcc: *b"achi", parent: None, name: "achievements", def_rva: 0x9dfc80, flags: 0x1 },
    TagGroupSpec { index: 129, fourcc: *b"msit", parent: None, name: "megalo_string_id_table", def_rva: 0xa12d40, flags: 0x1 },
    TagGroupSpec { index: 130, fourcc: *b"sdzg", parent: None, name: "scenario_required_resource", def_rva: 0x9c0450, flags: 0x1 },
    TagGroupSpec { index: 131, fourcc: *b"scpf", parent: None, name: "scenario_pathfinding", def_rva: 0xa716e0, flags: 0x1 },
    TagGroupSpec { index: 132, fourcc: *b"sczc", parent: None, name: "scenario_ai_zones_cache", def_rva: 0x98fbb0, flags: 0x1 },
    TagGroupSpec { index: 133, fourcc: *b"remx", parent: None, name: "encounter_remix", def_rva: 0x99b6f0, flags: 0x1 },
    TagGroupSpec { index: 134, fourcc: *b"spvs", parent: None, name: "scenario_zone_sets_pvs", def_rva: 0x9c02d0, flags: 0x1 },
    TagGroupSpec { index: 135, fourcc: *b"saud", parent: None, name: "scenario_zone_sets_audibility", def_rva: 0x9c0390, flags: 0x1 },
    TagGroupSpec { index: 136, fourcc: *b"skel", parent: None, name: "skeleton_model", def_rva: 0xa13b20, flags: 0x1 },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_table_prebiased_math_roundtrip() {
        let mut table = SegmentTable::new();
        // Segment 15: DLL `.data` 1 GiB window (0x1_80aa_0958 -> aligned 0x1_8000_0000)
        table.register_dll_data_segment(0x1_80aa_0958);
        assert_eq!(
            table.raw_prebiased_base(15),
            Some(0x1_8000_0000u64.wrapping_sub(0x3_c000_0000))
        );

        // Static arena at slot 0
        let s0 = table.register_static_segment(0x0000_0238_f7e5_e640).unwrap();
        assert_eq!(s0, 0);

        // Encode pointers across DLL data, static arena, and dynamic heap arenas
        let p_dll = 0x1_809c_05d0u64;
        let enc_dll = table.encode(p_dll).unwrap();
        assert_eq!(enc_dll >> 28, 15);
        assert_eq!(table.decode(enc_dll), Ok(p_dll));

        let p_static = 0x0000_0238_f7e5_e640u64;
        let enc_static = table.encode(p_static).unwrap();
        assert_eq!(enc_static >> 28, 0);
        assert_eq!(table.decode(enc_static), Ok(p_static));

        let p_heap1 = 0x0000_0239_108d_f900u64;
        let enc_heap1 = table.encode(p_heap1).unwrap();
        assert_eq!(enc_heap1 >> 28, 14); // Dynamic segments grow downward from 14
        assert_eq!(table.decode(enc_heap1), Ok(p_heap1));

        let p_heap2 = 0x0000_0239_108d_f914u64; // Same 1 GiB window reuses slot 14
        let enc_heap2 = table.encode(p_heap2).unwrap();
        assert_eq!(enc_heap2 >> 28, 14);
        assert_eq!(table.decode(enc_heap2), Ok(p_heap2));
        assert_eq!(table.active_count(), 3);

        // Unaligned pointer rejected
        assert_eq!(
            table.encode(p_heap1 + 2),
            Err(SegmentError::UnalignedPointer(p_heap1 + 2))
        );
        // Unregistered segment rejected
        assert_eq!(
            table.decode(5u32 << 28),
            Err(SegmentError::UnregisteredSegment(5))
        );
    }

    #[test]
    fn tag_groups_and_namespaces_complete() {
        assert_eq!(TAG_GROUPS.len(), 137);
        for (i, g) in TAG_GROUPS.iter().enumerate() {
            assert_eq!(g.index as usize, i);
            assert_ne!(g.def_rva, 0);
        }
        assert_eq!(TAG_GROUPS[136].fourcc, *b"skel");
        assert_eq!(TAG_GROUPS[136].name, "skeleton_model");

        // 3-level inheritance check: bipd -> unit -> obje, weap -> item -> obje
        let bipd = TagGroupSpec::by_fourcc(*b"bipd").unwrap();
        assert_eq!(
            bipd.inheritance_chain(),
            [Some(*b"bipd"), Some(*b"unit"), Some(*b"obje")]
        );
        let weap = TagGroupSpec::by_fourcc(*b"weap").unwrap();
        assert_eq!(
            weap.inheritance_chain(),
            [Some(*b"weap"), Some(*b"item"), Some(*b"obje")]
        );

        assert_eq!(STRING_ID_NAMESPACES.len(), 15);
        for (i, ns) in STRING_ID_NAMESPACES.iter().enumerate() {
            assert_eq!(ns.id as usize, i);
        }
        assert_eq!(STRING_ID_NAMESPACES[13].name, "incident");
    }

    #[test]
    fn tag_handle_and_flags() {
        let h = TagHandle::new(0xE24A, 0x00D6);
        assert_eq!(h.0, 0xE24A_00D6);
        assert_eq!(h.generation(), 0xE24A);
        assert_eq!(h.index(), 0x00D6);
        assert!(!h.is_none());
        assert!(TagHandle::NONE.is_none());
        assert_eq!(h.active_bitset_pos(), (((0xE24A_00D6u32 >> 5) & 0x7ff) as usize, 0xD6 & 31));

        assert!(TagInstanceFlags(0x00).is_valid_for_lookup());
        assert!(!TagInstanceFlags(0x80).is_valid_for_lookup());
        assert!(!TagInstanceFlags(0x10).is_valid_for_lookup());
        assert!(!TagInstanceFlags(0x08).is_valid_for_lookup());
    }
}
