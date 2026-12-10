//! Halo 1 (MCC v13 and Classic PC/CE) cache reader and stager.
//!
//! Resolves the virtual base dynamically from the tag index header
//! (`virtual_base = tag_array_va - 0x28`), supporting retail MCC Halo 1 maps
//! (`0x50000000`) alongside PC/CE builds (`0x40440000`), and reads external
//! pixel data from companion `bitmaps.map`.

pub use crate::anim::h1_antr as animation;
pub mod bitmap;
pub mod cache;
pub mod cinematic;
pub mod collision;
pub mod effect;
pub mod geometry;
pub mod objects;
pub mod protect;
pub mod scenario_ai;
pub mod script;
pub mod shader;
pub mod sound;
pub mod stage;

use std::path::{Path, PathBuf};

pub use cache::{BitmapsFile, Block, CacheFile, Group, Header, Struct, TagEntry, TagRef};

use crate::Error;

/// A Halo 1 `.map` paired with its optional companion `bitmaps.map`,
/// optional companion `sounds.map`, and protected-map repair report.
pub struct Cache {
    pub map: CacheFile,
    pub bitmaps: Option<BitmapsFile>,
    pub sounds_map_path: Option<PathBuf>,
    pub repair_report: protect::RepairReport,
}

impl Cache {
    /// Open `map` and look for `bitmaps.map` / `sounds.map` in `resources` (or beside `map`).
    pub fn open(map_path: &Path, resources: Option<&Path>) -> Result<Self, Error> {
        Self::open_with_options(map_path, resources, None)
    }

    /// Open `map`, load companion archives from `resources`, and repair protected/obfuscated tags.
    pub fn open_with_options(
        map_path: &Path,
        resources: Option<&Path>,
        reference_maps: Option<&Path>,
    ) -> Result<Self, Error> {
        let mut map = CacheFile::open(map_path)?;
        let res_dir = resources.or_else(|| map_path.parent());
        let bitmaps = res_dir
            .map(|d| d.join("bitmaps.map"))
            .filter(|p| p.is_file())
            .map(|p| BitmapsFile::open(&p))
            .transpose()?;
        let sounds_map_path = res_dir
            .map(|d| d.join("sounds.map"))
            .filter(|p| p.is_file());
        let ref_dir = reference_maps.or(res_dir);
        let repair_report = protect::repair(&mut map, bitmaps.as_ref(), None, ref_dir);
        Ok(Self {
            map,
            bitmaps,
            sounds_map_path,
            repair_report,
        })
    }
}
