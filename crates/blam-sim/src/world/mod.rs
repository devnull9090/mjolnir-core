//! Clean-room Rust model of Halo: Campaign Evolved's live world state,
//! thread-local Blam data arrays (`d@t@`), all 14 `g_object_type_definitions`,
//! all 20 UE5 `Host[38]` type registrations, and the 20-slot `Host[29]`
//! per-frame object synchronization protocol (`0x11d20`).
//!
//! Every constant and layout matches `docs/engine_world_sync.md` (CU4).

pub mod datums;
pub mod rvas;
pub mod sync;

pub use datums::{
    data_array_generation_seed, object_datum_offsets, player_datum_offsets, tls_offsets,
    DataArrayHeader, ObjectClass, ObjectHeader, ObjectTypeSpec, TlsDataArraySpec,
    Ue5TypeCategory, Ue5TypeRegistration, DATA_ARRAY_HEADER_SIZE, DATA_ARRAY_MAGIC,
    OBJECT_HEADER_SIZE, OBJECT_TYPE_COUNT, OBJECT_TYPE_SPECS, PLAYER_DATUM_SIZE,
    TLS_DATA_ARRAYS, UE5_TYPE_REGISTRATIONS, UE5_TYPE_REGISTRATION_COUNT,
};
pub use sync::{
    DeviceSyncFlags, Host29SyncSlotSpec, ObjectSyncFilter, DEVICE_TYPE_MASK,
    HOST29_OBJECT_SYNC_SLOTS, UNIT_TYPE_MASK,
};
