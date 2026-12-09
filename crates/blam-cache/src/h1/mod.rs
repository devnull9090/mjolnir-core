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
pub mod scenario_ai;
pub mod script;
pub mod shader;
pub mod sound;
pub mod stage;

use std::path::Path;

pub use cache::{BitmapsFile, Block, CacheFile, Group, Header, Struct, TagEntry, TagRef};

use crate::Error;

/// A Halo 1 `.map` paired with its optional companion `bitmaps.map`.
pub struct Cache {
    pub map: CacheFile,
    pub bitmaps: Option<BitmapsFile>,
}

impl Cache {
    /// Open `map` and look for `bitmaps.map` in `resources` (or beside `map`).
    pub fn open(map_path: &Path, resources: Option<&Path>) -> Result<Self, Error> {
        let map = CacheFile::open(map_path)?;
        let res_dir = resources.or_else(|| map_path.parent());
        let bitmaps = res_dir
            .map(|d| d.join("bitmaps.map"))
            .filter(|p| p.is_file())
            .map(|p| BitmapsFile::open(&p))
            .transpose()?;
        Ok(Self { map, bitmaps })
    }
}
