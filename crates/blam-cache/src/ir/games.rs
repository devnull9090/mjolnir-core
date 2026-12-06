//! Per-game engine profiles, verified MCC v13 header layout specifications,
//! and subsystem capability matrices (Halo 1 through Halo 4 and H2A MP).
//!
//! Every offset recorded here was verified against shipped MCC and classic
//! `.map` headers (see `docs/mcc_engine_deltas.md`).

use serde::{Deserialize, Serialize};

use crate::detect::{self, Build, Game, Identity, NotCache};

/// Concrete Blam engine + build profile supported for identification,
/// capability inspection, staging, or validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineProfile {
    Halo1Classic,
    Halo1Mcc,
    Halo2Classic,
    Halo2Mcc,
    Halo3Mcc,
    Halo3OdstMcc,
    HaloReachMcc,
    Halo4Mcc,
    Halo2AnniversaryMcc,
}

impl EngineProfile {
    /// Classify a detected `.map` header [`Identity`] into its engine profile.
    pub fn from_identity(id: &Identity) -> Self {
        match (id.game, id.build) {
            (Game::Halo1, Build::Mcc) => Self::Halo1Mcc,
            (Game::Halo1, _) => Self::Halo1Classic,
            (Game::Halo2, Build::Mcc) => Self::Halo2Mcc,
            (Game::Halo2, _) => Self::Halo2Classic,
            (Game::Halo3, _) => Self::Halo3Mcc,
            (Game::Halo3Odst, _) => Self::Halo3OdstMcc,
            (Game::HaloReach, _) => Self::HaloReachMcc,
            (Game::Halo4, _) => Self::Halo4Mcc,
            (Game::Halo2Anniversary, _) => Self::Halo2AnniversaryMcc,
        }
    }

    /// Resolve a legacy `manifest.json` `"source"` / `"game"` string into a profile.
    pub fn from_source_slug(source: Option<&str>, game: Option<&str>) -> Self {
        match source.unwrap_or("") {
            "halo1_mcc" => Self::Halo1Mcc,
            "halo2_classic" => Self::Halo2Classic,
            "halo2_mcc" => Self::Halo2Mcc,
            "halo3_mcc" => Self::Halo3Mcc,
            "halo3odst_mcc" => Self::Halo3OdstMcc,
            "haloreach_mcc" | "halo_reach_mcc" => Self::HaloReachMcc,
            "halo4_mcc" => Self::Halo4Mcc,
            "halo2a_mcc" => Self::Halo2AnniversaryMcc,
            "halo1_classic" | "halo_ce" | "halo2ue" => Self::Halo1Classic,
            _ => match game.unwrap_or("") {
                "halo2" => Self::Halo2Mcc,
                "halo3" => Self::Halo3Mcc,
                "halo3odst" => Self::Halo3OdstMcc,
                "haloreach" => Self::HaloReachMcc,
                "halo4" => Self::Halo4Mcc,
                "halo2a" => Self::Halo2AnniversaryMcc,
                _ => Self::Halo1Classic,
            },
        }
    }

    /// Canonical staging `"source"` identifier for this profile.
    pub fn source_slug(self) -> &'static str {
        match self {
            Self::Halo1Classic => "halo1_classic",
            Self::Halo1Mcc => "halo1_mcc",
            Self::Halo2Classic => "halo2_classic",
            Self::Halo2Mcc => "halo2_mcc",
            Self::Halo3Mcc => "halo3_mcc",
            Self::Halo3OdstMcc => "halo3odst_mcc",
            Self::HaloReachMcc => "haloreach_mcc",
            Self::Halo4Mcc => "halo4_mcc",
            Self::Halo2AnniversaryMcc => "halo2a_mcc",
        }
    }

    /// Underlying [`Game`] enum.
    pub fn game(self) -> Game {
        match self {
            Self::Halo1Classic | Self::Halo1Mcc => Game::Halo1,
            Self::Halo2Classic | Self::Halo2Mcc => Game::Halo2,
            Self::Halo3Mcc => Game::Halo3,
            Self::Halo3OdstMcc => Game::Halo3Odst,
            Self::HaloReachMcc => Game::HaloReach,
            Self::Halo4Mcc => Game::Halo4,
            Self::Halo2AnniversaryMcc => Game::Halo2Anniversary,
        }
    }

    /// Expected [`Build`] family.
    pub fn build(self) -> Build {
        match self {
            Self::Halo1Classic => Build::CustomEdition,
            Self::Halo2Classic => Build::Classic,
            _ => Build::Mcc,
        }
    }

    /// Human-readable label for CLI output and reports.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Halo1Classic => "Halo: Combat Evolved (Classic PC/CE)",
            Self::Halo1Mcc => "Halo: Combat Evolved (MCC)",
            Self::Halo2Classic => "Halo 2 (Classic Xbox/Vista)",
            Self::Halo2Mcc => "Halo 2 (MCC)",
            Self::Halo3Mcc => "Halo 3 (MCC)",
            Self::Halo3OdstMcc => "Halo 3: ODST (MCC)",
            Self::HaloReachMcc => "Halo: Reach (MCC)",
            Self::Halo4Mcc => "Halo 4 (MCC)",
            Self::Halo2AnniversaryMcc => "Halo 2: Anniversary MP (MCC / groundhog)",
        }
    }

    /// All 9 defined profiles in generation order.
    pub const ALL: &'static [EngineProfile] = &[
        Self::Halo1Classic,
        Self::Halo1Mcc,
        Self::Halo2Classic,
        Self::Halo2Mcc,
        Self::Halo3Mcc,
        Self::Halo3OdstMcc,
        Self::HaloReachMcc,
        Self::Halo4Mcc,
        Self::Halo2AnniversaryMcc,
    ];

    /// Verified `.map` header and tag-table layout specification.
    pub fn header_layout(self) -> HeaderLayoutSpec {
        match self {
            Self::Halo1Classic => HeaderLayoutSpec {
                header_size: 0x800,
                mcc_game_index: None,
                body_compressed: false,
                build_string_offset: Some(0x40),
                map_name_offset: 0x20,
                scenario_path_offset: None,
                addressing: AddressingModel::FixedBase32 { default_virtual_base: 0x4044_0000 },
                partitions_offset: None,
                section_masks_offset: None,
                section_table_offset: None,
                index_header_size: 0x28,
                index_magic_offset: 0x24,
            },
            Self::Halo1Mcc => HeaderLayoutSpec {
                header_size: 0x800,
                mcc_game_index: Some(0),
                body_compressed: false,
                build_string_offset: Some(0x40),
                map_name_offset: 0x20,
                scenario_path_offset: None,
                addressing: AddressingModel::FixedBase32 { default_virtual_base: 0x5000_0000 },
                partitions_offset: None,
                section_masks_offset: None,
                section_table_offset: None,
                index_header_size: 0x28,
                index_magic_offset: 0x24,
            },
            Self::Halo2Classic => HeaderLayoutSpec {
                header_size: 0x800,
                mcc_game_index: None,
                body_compressed: false,
                build_string_offset: Some(0x120),
                map_name_offset: 0x20,
                scenario_path_offset: None,
                addressing: AddressingModel::MetaMask32 { mask_offset: 0x10 },
                partitions_offset: None,
                section_masks_offset: None,
                section_table_offset: None,
                index_header_size: 0x20,
                index_magic_offset: 0x1C,
            },
            Self::Halo2Mcc => HeaderLayoutSpec {
                header_size: 0x380,
                mcc_game_index: Some(1),
                body_compressed: true,
                build_string_offset: Some(0x90),
                map_name_offset: 0xB0,
                scenario_path_offset: Some(0xD0),
                addressing: AddressingModel::MetaMask32 { mask_offset: 0x2D0 },
                partitions_offset: None,
                section_masks_offset: None,
                section_table_offset: None,
                index_header_size: 0x20,
                index_magic_offset: 0x1C,
            },
            Self::Halo3Mcc => HeaderLayoutSpec {
                header_size: 0x4000,
                mcc_game_index: Some(2),
                body_compressed: false,
                build_string_offset: Some(0xA0),
                map_name_offset: 0xC0,
                scenario_path_offset: Some(0xE0),
                addressing: AddressingModel::ShiftedPointer64 {
                    virtual_base_offset: 0x2E0,
                    index_header_va_offset: 0x2E8,
                    pointer_shift: 2,
                },
                partitions_offset: Some(0x300),
                section_masks_offset: Some(0x4CC),
                section_table_offset: Some(0x4DC),
                index_header_size: 0x48,
                index_magic_offset: 0x44,
            },
            Self::Halo3OdstMcc => HeaderLayoutSpec {
                header_size: 0x4000,
                mcc_game_index: Some(5),
                body_compressed: false,
                build_string_offset: Some(0xA0),
                map_name_offset: 0xC0,
                scenario_path_offset: Some(0xE0),
                addressing: AddressingModel::ShiftedPointer64 {
                    virtual_base_offset: 0x2E0,
                    index_header_va_offset: 0x2E8,
                    pointer_shift: 2,
                },
                partitions_offset: Some(0x300),
                section_masks_offset: Some(0x4CC),
                section_table_offset: Some(0x4DC),
                index_header_size: 0x48,
                index_magic_offset: 0x44,
            },
            Self::HaloReachMcc => HeaderLayoutSpec {
                header_size: 0xA000,
                mcc_game_index: Some(6),
                body_compressed: false,
                build_string_offset: Some(0xA0),
                map_name_offset: 0xC0,
                scenario_path_offset: Some(0xE0),
                addressing: AddressingModel::ShiftedPointer64 {
                    virtual_base_offset: 0x2E0,
                    index_header_va_offset: 0x2E8,
                    pointer_shift: 2,
                },
                partitions_offset: Some(0x300),
                section_masks_offset: Some(0x4CC),
                section_table_offset: Some(0x4DC),
                index_header_size: 0x4C,
                index_magic_offset: 0x48,
            },
            Self::Halo4Mcc => HeaderLayoutSpec {
                header_size: 0x1E000,
                mcc_game_index: Some(3),
                body_compressed: false,
                build_string_offset: Some(0x98),
                map_name_offset: 0xB8,
                scenario_path_offset: Some(0xD8),
                addressing: AddressingModel::ShiftedPointer64 {
                    virtual_base_offset: 0x2D8,
                    index_header_va_offset: 0x2E0,
                    pointer_shift: 2,
                },
                partitions_offset: Some(0x2F8),
                section_masks_offset: Some(0x4C4),
                section_table_offset: Some(0x4D4),
                index_header_size: 0x4C,
                index_magic_offset: 0x48,
            },
            Self::Halo2AnniversaryMcc => HeaderLayoutSpec {
                header_size: 0x1E000,
                mcc_game_index: Some(4),
                body_compressed: false,
                build_string_offset: Some(0x98),
                map_name_offset: 0xB8,
                scenario_path_offset: Some(0xD8),
                addressing: AddressingModel::ShiftedPointer64 {
                    virtual_base_offset: 0x2D8,
                    index_header_va_offset: 0x2E0,
                    pointer_shift: 2,
                },
                partitions_offset: Some(0x2F8),
                section_masks_offset: Some(0x4C4),
                section_table_offset: Some(0x4D4),
                index_header_size: 0x4C,
                index_magic_offset: 0x48,
            },
        }
    }

    /// Subsystem capability matrix for this profile.
    pub fn capabilities(self) -> GameCapabilities {
        match self {
            Self::Halo1Classic => GameCapabilities {
                shader_family: ShaderFamily::LegacyClassed,
                lightmap_family: LightmapFamily::RawPages,
                atmosphere_family: AtmosphereFamily::PlanarAndSkyFog,
                audio_family: AudioFamily::AdpcmOgg,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: false,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 2,
                supports_decorators: false,
                supports_projected_decals: false,
                supports_world_scale_sky: false,
                supports_jmad_codecs: false,
                supports_play_zone_resources: false,
                staging_status: StagingStatus::ExternalHalo2Ue,
            },
            Self::Halo1Mcc => GameCapabilities {
                shader_family: ShaderFamily::LegacyClassed,
                lightmap_family: LightmapFamily::RawPages,
                atmosphere_family: AtmosphereFamily::PlanarAndSkyFog,
                audio_family: AudioFamily::FmodFsb5,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: false,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 2,
                supports_decorators: false,
                supports_projected_decals: false,
                supports_world_scale_sky: false,
                supports_jmad_codecs: false,
                supports_play_zone_resources: false,
                staging_status: StagingStatus::NativeBlamCache,
            },
            Self::Halo2Classic => GameCapabilities {
                shader_family: ShaderFamily::TemplateIndexed,
                lightmap_family: LightmapFamily::DoubledPages,
                atmosphere_family: AtmosphereFamily::ClusteredPlanarFog,
                audio_family: AudioFamily::AdpcmOgg,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 3,
                supports_decorators: true,
                supports_projected_decals: false,
                supports_world_scale_sky: false,
                supports_jmad_codecs: true,
                supports_play_zone_resources: false,
                staging_status: StagingStatus::HeaderOnlyPlanned,
            },
            Self::Halo2Mcc => GameCapabilities {
                shader_family: ShaderFamily::TemplateIndexed,
                lightmap_family: LightmapFamily::DoubledPages,
                atmosphere_family: AtmosphereFamily::ClusteredPlanarFog,
                audio_family: AudioFamily::OpusAdpcm,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 3,
                supports_decorators: true,
                supports_projected_decals: false,
                supports_world_scale_sky: false,
                supports_jmad_codecs: true,
                supports_play_zone_resources: false,
                staging_status: StagingStatus::NativeBlamCache,
            },
            Self::Halo3Mcc => GameCapabilities {
                shader_family: ShaderFamily::RenderMethod,
                lightmap_family: LightmapFamily::SphericalHarmonic,
                atmosphere_family: AtmosphereFamily::SkyAtmosphereH3,
                audio_family: AudioFamily::FmodFsb5,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 4,
                supports_decorators: true,
                supports_projected_decals: true,
                supports_world_scale_sky: true,
                supports_jmad_codecs: true,
                supports_play_zone_resources: true,
                staging_status: StagingStatus::NativeBlamCache,
            },
            Self::Halo3OdstMcc => GameCapabilities {
                shader_family: ShaderFamily::RenderMethod,
                lightmap_family: LightmapFamily::SphericalHarmonic,
                atmosphere_family: AtmosphereFamily::SkyAtmosphereH3,
                audio_family: AudioFamily::FmodFsb5,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 4,
                supports_decorators: true,
                supports_projected_decals: true,
                supports_world_scale_sky: true,
                supports_jmad_codecs: true,
                supports_play_zone_resources: true,
                staging_status: StagingStatus::HeaderOnlyPlanned,
            },
            Self::HaloReachMcc => GameCapabilities {
                shader_family: ShaderFamily::RenderMethod,
                lightmap_family: LightmapFamily::SphericalHarmonic,
                atmosphere_family: AtmosphereFamily::AtmosphereGlobals,
                audio_family: AudioFamily::FmodFsb5,
                script_family: ScriptFamily::InlineScenario,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 4,
                supports_decorators: true,
                supports_projected_decals: true,
                supports_world_scale_sky: true,
                supports_jmad_codecs: true,
                supports_play_zone_resources: true,
                staging_status: StagingStatus::NativeReaderOnly,
            },
            Self::Halo4Mcc | Self::Halo2AnniversaryMcc => GameCapabilities {
                shader_family: ShaderFamily::UnifiedMaterial,
                lightmap_family: LightmapFamily::DirectionalLightmap,
                atmosphere_family: AtmosphereFamily::AtmosphereGlobals,
                audio_family: AudioFamily::WwisePck,
                script_family: ScriptFamily::SplitScriptTags,
                supports_instanced_geometry: true,
                supports_multi_layer_terrain: true,
                max_terrain_layers: 4,
                supports_decorators: true,
                supports_projected_decals: true,
                supports_world_scale_sky: true,
                supports_jmad_codecs: true,
                supports_play_zone_resources: true,
                staging_status: StagingStatus::HeaderOnlyPlanned,
            },
        }
    }
}

/// How tag pointers inside a `.map` translate to file offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AddressingModel {
    /// 32-bit virtual addresses relative to a fixed memory base (Halo 1).
    FixedBase32 { default_virtual_base: u32 },
    /// 32-bit virtual addresses masked by a header offset mask (Halo 2).
    MetaMask32 { mask_offset: usize },
    /// 64-bit virtual base + shifted 32-bit tag pointers (`ptr << pointer_shift`, Gen 3/4).
    ShiftedPointer64 {
        virtual_base_offset: usize,
        index_header_va_offset: usize,
        pointer_shift: u8,
    },
}

/// Verified byte-offset specification for a game profile's `.map` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderLayoutSpec {
    pub header_size: usize,
    pub mcc_game_index: Option<u8>,
    pub body_compressed: bool,
    pub build_string_offset: Option<usize>,
    pub map_name_offset: usize,
    pub scenario_path_offset: Option<usize>,
    pub addressing: AddressingModel,
    pub partitions_offset: Option<usize>,
    pub section_masks_offset: Option<usize>,
    pub section_table_offset: Option<usize>,
    pub index_header_size: usize,
    pub index_magic_offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderFamily {
    /// Halo 1 dedicated shader groups (`senv`, `soso`, `schi`, `sgla`, `swat`, ...).
    LegacyClassed,
    /// Halo 2 unified `shad` tags bound to positional `stem` templates.
    TemplateIndexed,
    /// Halo 3 / ODST / Reach named render methods (`rmsh`, `rmtr`, `rmhg`, `rmw`, `rmgl`, ...).
    RenderMethod,
    /// Halo 4 / H2A MP unified `mat` + `mats` + `rmla` material pipeline.
    UnifiedMaterial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightmapFamily {
    RawPages,
    DoubledPages,
    SphericalHarmonic,
    DirectionalLightmap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtmosphereFamily {
    PlanarAndSkyFog,
    ClusteredPlanarFog,
    SkyAtmosphereH3,
    AtmosphereGlobals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioFamily {
    AdpcmOgg,
    OpusAdpcm,
    FmodFsb5,
    WwisePck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptFamily {
    InlineScenario,
    SplitScriptTags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagingStatus {
    ExternalHalo2Ue,
    NativeBlamCache,
    NativeReaderOnly,
    HeaderOnlyPlanned,
}

/// Per-profile capability matrix guiding staging, validation, and UE5 mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCapabilities {
    pub shader_family: ShaderFamily,
    pub lightmap_family: LightmapFamily,
    pub atmosphere_family: AtmosphereFamily,
    pub audio_family: AudioFamily,
    pub script_family: ScriptFamily,
    pub supports_instanced_geometry: bool,
    pub supports_multi_layer_terrain: bool,
    pub max_terrain_layers: u8,
    pub supports_decorators: bool,
    pub supports_projected_decals: bool,
    pub supports_world_scale_sky: bool,
    pub supports_jmad_codecs: bool,
    pub supports_play_zone_resources: bool,
    pub staging_status: StagingStatus,
}

/// Decoded Gen 3/4 section entry (file offset and byte size).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionSpan {
    pub name: String,
    pub file_offset: u64,
    pub size: u32,
}

/// Result of inspecting a `.map` header across any classic or MCC title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderProbeSummary {
    pub profile: EngineProfile,
    pub game: String,
    pub build: String,
    pub version: u32,
    pub header_size: usize,
    pub file_size: u64,
    pub compressed: bool,
    pub map_name: String,
    pub scenario: Option<String>,
    pub build_string: Option<String>,
    pub stager: Option<String>,
    pub layout: HeaderLayoutSpec,
    pub capabilities: GameCapabilities,
    pub virtual_base: Option<u64>,
    pub index_header_va: Option<u64>,
    pub index_header_file_offset: Option<u64>,
    pub sections: Vec<SectionSpan>,
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64(b: &[u8], off: usize) -> Option<u64> {
    let bytes: [u8; 8] = b.get(off..off + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

fn read_cstr(b: &[u8], off: usize, max: usize) -> Option<String> {
    if off >= b.len() {
        return None;
    }
    let end = (off + max).min(b.len());
    let slice = &b[off..end];
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf8_lossy(&slice[..len]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Inspect any classic or MCC `.map` file header (up to `detect::HEADER_PROBE`
/// bytes) and decode its profile, layout, capabilities, and section table.
pub fn inspect_header(header: &[u8], file_len: u64) -> Result<HeaderProbeSummary, NotCache> {
    let id = detect::identify(header, file_len)?;
    let profile = EngineProfile::from_identity(&id);
    let layout = profile.header_layout();
    let capabilities = profile.capabilities();
    let build_string = layout.build_string_offset.and_then(|o| read_cstr(header, o, 32));

    let virtual_base;
    let mut index_header_va = None;
    let mut index_header_file_offset = None;
    let mut sections = Vec::new();

    match layout.addressing {
        AddressingModel::FixedBase32 { default_virtual_base } => {
            virtual_base = Some(u64::from(default_virtual_base));
            index_header_file_offset = read_u32(header, 0x10).map(u64::from);
        }
        AddressingModel::MetaMask32 { mask_offset } => {
            virtual_base = read_u32(header, mask_offset).map(u64::from);
            index_header_file_offset = read_u32(header, 0x10).map(u64::from);
        }
        AddressingModel::ShiftedPointer64 {
            virtual_base_offset,
            index_header_va_offset,
            ..
        } => {
            virtual_base = read_u64(header, virtual_base_offset);
            index_header_va = read_u64(header, index_header_va_offset);
            if let (Some(masks_off), Some(table_off)) = (layout.section_masks_offset, layout.section_table_offset) {
                const NAMES: [&str; 4] = ["debug", "resource", "tag", "localization"];
                for (i, &name) in NAMES.iter().enumerate() {
                    if let (Some(mask), Some(voff), Some(size)) = (
                        read_u32(header, masks_off + i * 4),
                        read_u32(header, table_off + i * 8),
                        read_u32(header, table_off + i * 8 + 4),
                    ) {
                        let file_offset = u64::from(voff.wrapping_add(mask));
                        sections.push(SectionSpan { name: name.to_string(), file_offset, size });
                    }
                }
            }
            if let (Some(vb), Some(ih_va), Some(tag_sec)) = (
                virtual_base,
                index_header_va,
                sections.iter().find(|s| s.name == "tag"),
            ) {
                if vb != 0 && tag_sec.size > 0 {
                    index_header_file_offset = ih_va
                        .checked_sub(vb)
                        .filter(|&rel| rel < u64::from(tag_sec.size))
                        .and_then(|rel| rel.checked_add(tag_sec.file_offset));
                }
            }
        }
    }

    Ok(HeaderProbeSummary {
        profile,
        game: id.game.slug().to_string(),
        build: id.build.slug().to_string(),
        version: id.version,
        header_size: id.header_size,
        file_size: file_len,
        compressed: id.compressed,
        map_name: id.name.clone(),
        scenario: id.scenario.clone(),
        build_string,
        stager: id.stager().map(str::to_string),
        layout,
        capabilities,
        virtual_base,
        index_header_va,
        index_header_file_offset,
        sections,
    })
}
