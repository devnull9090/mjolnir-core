//! Classic and MCC Halo cache files (`.map`).
//!
//! The conversion pipeline (tools/level/convert_ce_map.sh) turns another
//! Halo game's multiplayer map into a Campaign Evolved one through a staging
//! directory: collision, render geometry, materials, textures and placements
//! in one game-neutral layout (docs/ce_map_conversion.md, "What the command
//! does"). Which program writes the staging depends on the game:
//!
//! - Halo 1 (PC and Custom Edition builds): HalcyonRing's halo2ue exporter.
//! - Halo 1 (MCC): this crate's [`h1::stage`].
//! - Halo 2 (MCC): this crate's [`h2::stage`].
//! - Halo 3 (MCC): this crate's [`h3::stage`].
//! - Halo: Reach (MCC): native container, `play`/`zone` DEFLATE resource engine,
//!   bitmap/shader/scenario reader in [`reach`].
//! - Halo 4 (MCC) and Halo 2: Anniversary MP (`groundhog`): shared Gen 4 native
//!   container, 3-tier `play`/`zone` DEFLATE resource engine, DXGI bitmap,
//!   unified `mat `/`mats`/`rmla` material, Wwise `sbnk`, split `hsdt`/`hscn`
//!   script, and scenario reader in [`h4`].
//!
//! [`detect`] tells the games apart from the header, so `mjolnir cache info`
//! can route a map before anything else reads it. [`ir`] provides the
//! cross-game typed dual-path intermediate representation (`stage_ir.json`),
//! verified MCC header/capability profiles (Halo 1 through Halo 4 and H2A MP),
//! and staging contract validation (docs/mcc_engine_deltas.md).

pub mod anim;
pub mod census;
pub mod detect;
pub mod h1;
pub mod h2;
pub mod h3;
pub mod h4;
pub mod ir;
pub mod locations;
pub mod mp_props;
pub mod reach;

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0}")]
    Format(String),
    #[error("{0}")]
    Unsupported(String),
}
