//! All core AI runtime TLS data arrays and global blocks allocated by
//! `ai_initialize` (`dll+0x07e5f0`).

/// Hard capacity of active AI actors in `actor` (`TLS+0x028`, `0x07e91a`).
pub const AI_ACTOR_MAX_COUNT: usize = 96;

/// Exact byte stride of one `actor` datum (`0x07e921`).
pub const AI_ACTOR_DATUM_SIZE: usize = 0x0d10;

/// Hard capacity of active AI squads in `squad` (`TLS+0x058`, `0x07f41b`).
pub const AI_SQUAD_MAX_COUNT: usize = 512;

/// Exact byte stride of one `squad` datum (`0x07f422`).
pub const AI_SQUAD_DATUM_SIZE: usize = 0x00ec;

/// Whether an AI TLS allocation is a `'d@t@'` datum array or a singleton/block buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiTableKind {
    DataArray,
    GlobalBlock,
}

/// Descriptor for one AI TLS structure allocated by `ai_initialize` (`0x07e5f0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiTlsTableSpec {
    pub name: &'static str,
    pub kind: AiTableKind,
    /// Verified element stride (for `DataArray`) or block size in bytes (for `GlobalBlock`).
    pub size_bytes: Option<usize>,
    pub max_count: Option<usize>,
    pub tls_offset: usize,
}

/// All 35 named AI TLS data arrays and gamestate global blocks traced from `0x07e5f0`.
pub const AI_TLS_TABLE_SPECS: [AiTlsTableSpec; 35] = [
    AiTlsTableSpec { name: "ai globals", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x09a0), max_count: Some(1), tls_offset: 0x040 },
    AiTlsTableSpec { name: "character properties cache", kind: AiTableKind::DataArray, size_bytes: Some(0x0688), max_count: Some(40), tls_offset: 0x390 },
    AiTlsTableSpec { name: "ai player state globals", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x01e0), max_count: Some(1), tls_offset: 0x188 },
    AiTlsTableSpec { name: "actor", kind: AiTableKind::DataArray, size_bytes: Some(AI_ACTOR_DATUM_SIZE), max_count: Some(AI_ACTOR_MAX_COUNT), tls_offset: 0x028 },
    AiTlsTableSpec { name: "ai_reference_frame", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x04b0), max_count: Some(1), tls_offset: 0x368 },
    AiTlsTableSpec { name: "swarm", kind: AiTableKind::DataArray, size_bytes: Some(0x0034), max_count: Some(32), tls_offset: 0x1d0 },
    AiTlsTableSpec { name: "swarm_spawner", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0258), max_count: Some(1), tls_offset: 0x2d8 },
    AiTlsTableSpec { name: "spawner_globals", kind: AiTableKind::GlobalBlock, size_bytes: None, max_count: Some(1), tls_offset: 0x450 },
    AiTlsTableSpec { name: "prop", kind: AiTableKind::DataArray, size_bytes: Some(0x00b0), max_count: Some(256), tls_offset: 0x070 },
    AiTlsTableSpec { name: "prop_ref", kind: AiTableKind::DataArray, size_bytes: Some(0x0040), max_count: Some(1024), tls_offset: 0x050 },
    AiTlsTableSpec { name: "tracking", kind: AiTableKind::DataArray, size_bytes: Some(0x00ec), max_count: Some(100), tls_offset: 0x298 },
    AiTlsTableSpec { name: "prop_search", kind: AiTableKind::DataArray, size_bytes: Some(0x0424), max_count: Some(32), tls_offset: 0x2c8 },
    AiTlsTableSpec { name: "stimulus-data", kind: AiTableKind::DataArray, size_bytes: Some(0x0058), max_count: Some(256), tls_offset: 0x0d0 },
    AiTlsTableSpec { name: "stimulus-ref", kind: AiTableKind::DataArray, size_bytes: Some(0x0020), max_count: Some(1024), tls_offset: 0x290 },
    AiTlsTableSpec { name: "path_influence", kind: AiTableKind::DataArray, size_bytes: Some(0x2738), max_count: Some(2), tls_offset: 0x2b0 },
    AiTlsTableSpec { name: "squad", kind: AiTableKind::DataArray, size_bytes: Some(AI_SQUAD_DATUM_SIZE), max_count: Some(AI_SQUAD_MAX_COUNT), tls_offset: 0x058 },
    AiTlsTableSpec { name: "squad group", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0024), max_count: None, tls_offset: 0x230 },
    AiTlsTableSpec { name: "ai_cue", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x000c), max_count: None, tls_offset: 0x308 },
    AiTlsTableSpec { name: "objectives", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0018), max_count: None, tls_offset: 0x1e8 },
    AiTlsTableSpec { name: "task records", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x2ee00), max_count: None, tls_offset: 0x4c0 },
    AiTlsTableSpec { name: "clump", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x010c), max_count: None, tls_offset: 0x0a0 },
    AiTlsTableSpec { name: "joint state", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x00ac), max_count: None, tls_offset: 0x110 },
    AiTlsTableSpec { name: "dynamic firing points", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0544), max_count: None, tls_offset: 0x288 },
    AiTlsTableSpec { name: "ai directives", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x00ac), max_count: None, tls_offset: 0x100 },
    AiTlsTableSpec { name: "squad_patrol", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x06c4), max_count: None, tls_offset: 0x270 },
    AiTlsTableSpec { name: "formations", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0294), max_count: None, tls_offset: 0x310 },
    AiTlsTableSpec { name: "performance", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0188), max_count: None, tls_offset: 0x0c8 },
    AiTlsTableSpec { name: "performance_runtime_definition", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x03c0), max_count: None, tls_offset: 0x400 },
    AiTlsTableSpec { name: "ai_sync_action_arranger", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x01d4), max_count: None, tls_offset: 0x210 },
    AiTlsTableSpec { name: "command scripts", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x01ec), max_count: None, tls_offset: 0x088 },
    AiTlsTableSpec { name: "vocalization timers", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0fb8), max_count: None, tls_offset: 0x3f8 },
    AiTlsTableSpec { name: "vocalization records", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0060), max_count: None, tls_offset: 0x180 },
    AiTlsTableSpec { name: "flocks", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x00fc), max_count: None, tls_offset: 0x0b0 },
    AiTlsTableSpec { name: "boids", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0040), max_count: None, tls_offset: 0x0e0 },
    AiTlsTableSpec { name: "encounter remix globals", kind: AiTableKind::GlobalBlock, size_bytes: Some(0x0814), max_count: None, tls_offset: 0x4b8 },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ai_tls_table_offsets_unique_and_within_tls_block() {
        let mut offsets = HashSet::new();
        for spec in &AI_TLS_TABLE_SPECS {
            assert!(spec.tls_offset < 0x650, "{} exceeds 0x650 TLS block", spec.name);
            assert!(
                offsets.insert(spec.tls_offset),
                "duplicate TLS offset 0x{:x} for {}",
                spec.tls_offset,
                spec.name
            );
        }
        assert_eq!(AI_ACTOR_MAX_COUNT, 96);
        assert_eq!(AI_SQUAD_MAX_COUNT, 512);
    }
}
