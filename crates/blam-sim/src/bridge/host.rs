//! Complete CU4 catalog of the 47-slot UE5 `IBlamEngineHost` interface
//! (`exe+0x0c1657b0`), its 23 `FBlamEngineLauncher` sub-interfaces, and the
//! 13-slot IoStore `ITagIoHandler` interface (`exe+0x0c163720`).

/// Total virtual slots in `IBlamEngineHost` (`exe+0x0c1657b0`, `0..=46`).
pub const HOST_SLOT_COUNT: usize = 47;

/// Total virtual slots in IoStore `ITagIoHandler` (`exe+0x0c163720`, `0..=12`).
pub const TAG_IO_SLOT_COUNT: usize = 13;

/// Total virtual slots in loose-file `ITagIoHandler` (`exe+0x0c162248`, `0..=13`).
pub const LOOSE_TAG_IO_SLOT_COUNT: usize = 14;

/// Classification of an `IBlamEngineHost` vtable slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostSlotKind {
    /// Cross-engine sync lock, exit signal, or locale/state query.
    SyncControl,
    /// Game-thread delegate notification via `GetBlamSubsys` (`exe+0x7b30430`).
    DelegateNotification,
    /// Compiled-out no-op (`exe+0x3532830`).
    Noop,
    /// Service locator returning a sub-interface pointer from `FBlamEngineLauncher`.
    SubInterfaceLocator,
}

/// Complete traced descriptor for one `IBlamEngineHost` vtable slot (`0..=46`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostSlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub exe_rva: u32,
    pub kind: HostSlotKind,
    /// Field offset inside `FBlamEngineLauncher` (or `None` if not a direct field locator).
    pub launcher_offset: Option<usize>,
    /// Optional sub-interface vtable RVA in `HaloCampaignEvolved.exe`.
    pub sub_vtable_exe_rva: Option<u32>,
    pub name: &'static str,
}

/// All 47 slots of `IBlamEngineHost` (`exe+0x0c1657b0`, `0..=46`).
pub const HOST_SLOTS: [HostSlotSpec; HOST_SLOT_COUNT] = [
    HostSlotSpec { slot: 0, vtable_offset: 0x000, exe_rva: 0x7ba0b70, kind: HostSlotKind::SyncControl, launcher_offset: None, sub_vtable_exe_rva: None, name: "AcquireSimulationLock" },
    HostSlotSpec { slot: 1, vtable_offset: 0x008, exe_rva: 0x7ba0bf0, kind: HostSlotKind::SyncControl, launcher_offset: None, sub_vtable_exe_rva: None, name: "WaitOrNotifyFrameSync" },
    HostSlotSpec { slot: 2, vtable_offset: 0x010, exe_rva: 0x7ba0c60, kind: HostSlotKind::SyncControl, launcher_offset: None, sub_vtable_exe_rva: None, name: "ReleaseSimulationLock" },
    HostSlotSpec { slot: 3, vtable_offset: 0x018, exe_rva: 0x7ba0e20, kind: HostSlotKind::SyncControl, launcher_offset: Some(0x1a8), sub_vtable_exe_rva: None, name: "SignalWorkerExited" },
    HostSlotSpec { slot: 4, vtable_offset: 0x020, exe_rva: 0x3532830, kind: HostSlotKind::Noop, launcher_offset: None, sub_vtable_exe_rva: None, name: "NoopSlot4" },
    HostSlotSpec { slot: 5, vtable_offset: 0x028, exe_rva: 0x3532830, kind: HostSlotKind::Noop, launcher_offset: None, sub_vtable_exe_rva: None, name: "NoopSlot5" },
    HostSlotSpec { slot: 6, vtable_offset: 0x030, exe_rva: 0x3532830, kind: HostSlotKind::Noop, launcher_offset: None, sub_vtable_exe_rva: None, name: "NoopSlot6" },
    HostSlotSpec { slot: 7, vtable_offset: 0x038, exe_rva: 0x7ba0e30, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyMapLoadBegin" },
    HostSlotSpec { slot: 8, vtable_offset: 0x040, exe_rva: 0x7ba0f30, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyMapEventSlot8" },
    HostSlotSpec { slot: 9, vtable_offset: 0x048, exe_rva: 0x7ba1030, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyLoadOrError" },
    HostSlotSpec { slot: 10, vtable_offset: 0x050, exe_rva: 0x7ba12d0, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyMainGameStart" },
    HostSlotSpec { slot: 11, vtable_offset: 0x058, exe_rva: 0x7ba11e0, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyCommandDrainEvent" },
    HostSlotSpec { slot: 12, vtable_offset: 0x060, exe_rva: 0x7ba1130, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyMapUnload" },
    HostSlotSpec { slot: 13, vtable_offset: 0x068, exe_rva: 0x7ba1160, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyScenarioLoad" },
    HostSlotSpec { slot: 14, vtable_offset: 0x070, exe_rva: 0x7ba11a0, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifyLoadProgress" },
    HostSlotSpec { slot: 15, vtable_offset: 0x078, exe_rva: 0x7ba13a0, kind: HostSlotKind::DelegateNotification, launcher_offset: None, sub_vtable_exe_rva: None, name: "NotifySessionLifecycleState" },
    HostSlotSpec { slot: 16, vtable_offset: 0x080, exe_rva: 0x7ba14b0, kind: HostSlotKind::SyncControl, launcher_offset: Some(0x1ac), sub_vtable_exe_rva: None, name: "IsSyncActive" },
    HostSlotSpec { slot: 17, vtable_offset: 0x088, exe_rva: 0x7ba14d0, kind: HostSlotKind::SyncControl, launcher_offset: None, sub_vtable_exe_rva: None, name: "GetSystemLocaleLcid" },
    HostSlotSpec { slot: 18, vtable_offset: 0x090, exe_rva: 0x7ba1980, kind: HostSlotKind::SyncControl, launcher_offset: None, sub_vtable_exe_rva: None, name: "IsCurrentThreadHoldingLock" },
    HostSlotSpec { slot: 19, vtable_offset: 0x098, exe_rva: 0x3532830, kind: HostSlotKind::Noop, launcher_offset: None, sub_vtable_exe_rva: None, name: "NoopSlot19" },
    HostSlotSpec { slot: 20, vtable_offset: 0x0a0, exe_rva: 0x7ba1720, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x70), sub_vtable_exe_rva: None, name: "GetAudioInterface" },
    HostSlotSpec { slot: 21, vtable_offset: 0x0a8, exe_rva: 0x7ba1740, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x50), sub_vtable_exe_rva: None, name: "GetPlayerStateSnapshotBuffer" },
    HostSlotSpec { slot: 22, vtable_offset: 0x0b0, exe_rva: 0x7ba1820, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xe0), sub_vtable_exe_rva: Some(0xc14bc30), name: "GetInputFocusInterface" },
    HostSlotSpec { slot: 23, vtable_offset: 0x0b8, exe_rva: 0x7ba1750, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x60), sub_vtable_exe_rva: None, name: "GetEffectsAndIncidentsInterface" },
    HostSlotSpec { slot: 24, vtable_offset: 0x0c0, exe_rva: 0x7ba1760, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x78), sub_vtable_exe_rva: Some(0xc11b558), name: "GetContentFilesystem" },
    HostSlotSpec { slot: 25, vtable_offset: 0x0c8, exe_rva: 0x7ba1770, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x88), sub_vtable_exe_rva: Some(0xc11b558), name: "GetUserStorageFilesystem" },
    HostSlotSpec { slot: 26, vtable_offset: 0x0d0, exe_rva: 0x7ba1780, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x98), sub_vtable_exe_rva: None, name: "GetWorldLightingSnapshotBuffer" },
    HostSlotSpec { slot: 27, vtable_offset: 0x0d8, exe_rva: 0x7ba1790, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xf0), sub_vtable_exe_rva: Some(0xc150650), name: "GetSaveGameStorage" },
    HostSlotSpec { slot: 28, vtable_offset: 0x0e0, exe_rva: 0x7ba17a0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x40), sub_vtable_exe_rva: None, name: "GetCheckpointSyncNotifier" },
    HostSlotSpec { slot: 29, vtable_offset: 0x0e8, exe_rva: 0x7ba17b0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x50), sub_vtable_exe_rva: None, name: "GetFrameSnapshotRoot" },
    HostSlotSpec { slot: 30, vtable_offset: 0x0f0, exe_rva: 0x7ba17c0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xa8), sub_vtable_exe_rva: Some(0xc14e600), name: "GetPlayerProfileInterface" },
    HostSlotSpec { slot: 31, vtable_offset: 0x0f8, exe_rva: 0x7ba17f0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x50), sub_vtable_exe_rva: None, name: "GetCameraHudSnapshotBuffer" },
    HostSlotSpec { slot: 32, vtable_offset: 0x100, exe_rva: 0x7ba1800, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xc8), sub_vtable_exe_rva: Some(0xc14b958), name: "GetRawInputInterface" },
    HostSlotSpec { slot: 33, vtable_offset: 0x108, exe_rva: 0x7ba1810, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xd8), sub_vtable_exe_rva: None, name: "GetInputControlSettingsInterface" },
    HostSlotSpec { slot: 34, vtable_offset: 0x110, exe_rva: 0x7ba17d0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0xb8), sub_vtable_exe_rva: None, name: "GetReservedSubInterface34" },
    HostSlotSpec { slot: 35, vtable_offset: 0x118, exe_rva: 0x7ba17e0, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x100), sub_vtable_exe_rva: None, name: "GetScenarioLocationNotifier" },
    HostSlotSpec { slot: 36, vtable_offset: 0x120, exe_rva: 0x7ba1830, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x110), sub_vtable_exe_rva: Some(0xc10e7d8), name: "GetTagMetadataRegistry" },
    HostSlotSpec { slot: 37, vtable_offset: 0x128, exe_rva: 0x7ba1840, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x120), sub_vtable_exe_rva: Some(0xc163720), name: "GetTagIoHandler" },
    HostSlotSpec { slot: 38, vtable_offset: 0x130, exe_rva: 0x7ba1850, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x30), sub_vtable_exe_rva: Some(0xc10fa18), name: "GetObjectTypeRegistry" },
    HostSlotSpec { slot: 39, vtable_offset: 0x138, exe_rva: 0x7ba1860, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x140), sub_vtable_exe_rva: Some(0xc15bc58), name: "GetFrameTimingInterface" },
    HostSlotSpec { slot: 40, vtable_offset: 0x140, exe_rva: 0x7ba1870, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: None, sub_vtable_exe_rva: None, name: "GetMapGuidRegistry" },
    HostSlotSpec { slot: 41, vtable_offset: 0x148, exe_rva: 0x7ba1890, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x180), sub_vtable_exe_rva: Some(0xc11b4b0), name: "GetOnlineSessionTransport" },
    HostSlotSpec { slot: 42, vtable_offset: 0x150, exe_rva: 0x7ba1930, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x190), sub_vtable_exe_rva: Some(0xc14fbf8), name: "GetNetworkPeerResolver" },
    HostSlotSpec { slot: 43, vtable_offset: 0x158, exe_rva: 0x7ba1940, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x130), sub_vtable_exe_rva: Some(0xc14c340), name: "GetSavedFilmStorage" },
    HostSlotSpec { slot: 44, vtable_offset: 0x160, exe_rva: 0x7ba1950, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x150), sub_vtable_exe_rva: Some(0xc14da00), name: "GetPostTickTelemetry" },
    HostSlotSpec { slot: 45, vtable_offset: 0x168, exe_rva: 0x7ba1960, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x160), sub_vtable_exe_rva: Some(0xc14f6d8), name: "GetMatchStateSnapshot" },
    HostSlotSpec { slot: 46, vtable_offset: 0x170, exe_rva: 0x7ba1970, kind: HostSlotKind::SubInterfaceLocator, launcher_offset: Some(0x170), sub_vtable_exe_rva: Some(0xb138df8), name: "GetThreadProfilerNamer" },
];

/// Descriptor for one virtual slot in UE5's IoStore `ITagIoHandler`
/// (`exe+0x0c163720`, returned by `Host[37] +0x128`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagIoSlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub exe_rva: u32,
    pub name: &'static str,
}

/// All 13 slots of the shipping IoStore `ITagIoHandler` vtable (`exe+0x0c163720`).
pub const TAG_IO_SLOTS: [TagIoSlotSpec; TAG_IO_SLOT_COUNT] = [
    TagIoSlotSpec { slot: 0, vtable_offset: 0x00, exe_rva: 0x35380b0, name: "OpenWriteDisabled" },
    TagIoSlotSpec { slot: 1, vtable_offset: 0x08, exe_rva: 0x7b9f370, name: "OpenTag" },
    TagIoSlotSpec { slot: 2, vtable_offset: 0x10, exe_rva: 0x7b9fa70, name: "CloseTag" },
    TagIoSlotSpec { slot: 3, vtable_offset: 0x18, exe_rva: 0x7b9fb40, name: "ReadTag" },
    TagIoSlotSpec { slot: 4, vtable_offset: 0x20, exe_rva: 0x35380b0, name: "WriteTagDisabled" },
    TagIoSlotSpec { slot: 5, vtable_offset: 0x28, exe_rva: 0x7b9fc70, name: "SeekTag" },
    TagIoSlotSpec { slot: 6, vtable_offset: 0x30, exe_rva: 0x7b9fc90, name: "GetTagSize" },
    TagIoSlotSpec { slot: 7, vtable_offset: 0x38, exe_rva: 0x35380b0, name: "ReservedFalseSlot7" },
    TagIoSlotSpec { slot: 8, vtable_offset: 0x40, exe_rva: 0x3534530, name: "IsReadOnlyTrue" },
    TagIoSlotSpec { slot: 9, vtable_offset: 0x48, exe_rva: 0x7b9fca0, name: "ReadAllTag" },
    TagIoSlotSpec { slot: 10, vtable_offset: 0x50, exe_rva: 0x35380b0, name: "ReservedFalseSlot10" },
    TagIoSlotSpec { slot: 11, vtable_offset: 0x58, exe_rva: 0x7b9e720, name: "ConvertBlamPathToUePath" },
    TagIoSlotSpec { slot: 12, vtable_offset: 0x60, exe_rva: 0x35380b0, name: "ReservedFalseSlot12" },
];

/// All 14 slots of the loose-file `ITagIoHandler` vtable (`exe+0x0c162248`,
/// ctor `exe+0x7ba5580`), active when `-PakFile` is absent and ideal for
/// runtime tag hot-reload overrides alongside `tag_reload_force` (`dll+0x1efe80`).
pub const LOOSE_TAG_IO_SLOTS: [TagIoSlotSpec; LOOSE_TAG_IO_SLOT_COUNT] = [
    TagIoSlotSpec { slot: 0, vtable_offset: 0x00, exe_rva: 0x35380b0, name: "OpenWriteDisabled" },
    TagIoSlotSpec { slot: 1, vtable_offset: 0x08, exe_rva: 0x7b9e150, name: "OpenTag" },
    TagIoSlotSpec { slot: 2, vtable_offset: 0x10, exe_rva: 0x7b9e4c0, name: "CloseTag" },
    TagIoSlotSpec { slot: 3, vtable_offset: 0x18, exe_rva: 0x7b9e550, name: "ReadTag" },
    TagIoSlotSpec { slot: 4, vtable_offset: 0x20, exe_rva: 0x35380b0, name: "WriteTagDisabled" },
    TagIoSlotSpec { slot: 5, vtable_offset: 0x28, exe_rva: 0x7b9e670, name: "SeekTag" },
    TagIoSlotSpec { slot: 6, vtable_offset: 0x30, exe_rva: 0x7b9e690, name: "GetTagSize" },
    TagIoSlotSpec { slot: 7, vtable_offset: 0x38, exe_rva: 0x3534530, name: "SupportsSeekTrue" },
    TagIoSlotSpec { slot: 8, vtable_offset: 0x40, exe_rva: 0x3534530, name: "IsReadOnlyTrue" },
    TagIoSlotSpec { slot: 9, vtable_offset: 0x48, exe_rva: 0x7b9e6b0, name: "ReadAllTag" },
    TagIoSlotSpec { slot: 10, vtable_offset: 0x50, exe_rva: 0x35380b0, name: "ReservedFalseSlot10" },
    TagIoSlotSpec { slot: 11, vtable_offset: 0x58, exe_rva: 0x7b9e720, name: "ConvertBlamPathToUePath" },
    TagIoSlotSpec { slot: 12, vtable_offset: 0x60, exe_rva: 0x35380b0, name: "ReservedFalseSlot12" },
    TagIoSlotSpec { slot: 13, vtable_offset: 0x68, exe_rva: 0x7b90cf0, name: "DestroyLooseTagIoHandler" },
];

/// Traced `Host[30]->slot_0` (`exe+0x7a112e0` / `dll+0x00f5b0`) `0x94`-byte
/// per-local-player settings block (`4` slots in `exe+0x7b31c60`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UePlayerSettingsBlock {
    /// `+0x00`: base sensitivity scalar (CU4 default `2.2f` = `0x400ccccd`).
    pub base_scale: f32,
    /// `+0x04`: horizontal look sensitivity multiplier (CU4 default `1.0f`, scaled by `0.01f` in `0x45edf0`).
    pub look_sensitivity_x: f32,
    /// `+0x08`: vertical look sensitivity multiplier (CU4 default `1.0f`).
    pub look_sensitivity_y: f32,
    /// `+0x18`: float at `+0x18` (CU4 default `100.0f` = `0x42c80000`).
    pub aim_assist_or_deadzone_scale: f32,
    /// `+0x28`: control scheme / preset pair (`0x0404` default).
    pub preset_pair: u16,
    /// `+0x2c`: raw horizontal look sensitivity (`12.0f` default).
    pub raw_sensitivity_x: f32,
    /// `+0x30`: raw vertical look sensitivity (`12.0f` default).
    pub raw_sensitivity_y: f32,
    /// `+0x34`: integer option at `+0x34` (CU4 default `5`).
    pub input_mode_index: u32,
    /// `+0x6c`: default FOV degrees slot 0 (`78.0f` = `0x429c0000`).
    pub fov_degrees_primary: f32,
    /// `+0x70`: default FOV degrees slot 1 (`78.0f` = `0x429c0000`).
    pub fov_degrees_secondary: f32,
    /// `+0x90`: valid/initialized flag (`1` default).
    pub valid: u8,
}

impl Default for UePlayerSettingsBlock {
    fn default() -> Self {
        Self {
            base_scale: 2.2,
            look_sensitivity_x: 1.0,
            look_sensitivity_y: 1.0,
            aim_assist_or_deadzone_scale: 100.0,
            preset_pair: 0x0404,
            raw_sensitivity_x: 12.0,
            raw_sensitivity_y: 12.0,
            input_mode_index: 5,
            fov_degrees_primary: 78.0,
            fov_degrees_secondary: 78.0,
            valid: 1,
        }
    }
}

/// Byte size of one `Host[30]` per-player settings record (`exe+0x7a112e0` / `dll+0x00f5b0`).
pub const UE_PLAYER_SETTINGS_SIZE: usize = 0x94;

/// All 6 slots observed across `Host[35]` (`[launcher + 0x100]`, Scenario /
/// Sound-Environment / Cinematic notifier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host35SlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub dll_caller_rva: u32,
    pub role: &'static str,
}

pub const HOST35_SLOTS: [Host35SlotSpec; 6] = [
    Host35SlotSpec { slot: 0, vtable_offset: 0x00, dll_caller_rva: 0x1fd7a0, role: "NotifyScenarioZoneOrBspLoaded(zone_or_bsp_handle)" },
    Host35SlotSpec { slot: 1, vtable_offset: 0x08, dll_caller_rva: 0x000000, role: "Reserved / uncalled slot 1 in CU4 DLL" },
    Host35SlotSpec { slot: 2, vtable_offset: 0x10, dll_caller_rva: 0x1e35ef, role: "NotifySoundEnvironmentChanged(env_id)" },
    Host35SlotSpec { slot: 3, vtable_offset: 0x18, dll_caller_rva: 0x211830, role: "NotifyCinematicStart(cinematic_tag_handle)" },
    Host35SlotSpec { slot: 4, vtable_offset: 0x20, dll_caller_rva: 0x211a50, role: "NotifyCinematicStop(cinematic_tag_handle)" },
    Host35SlotSpec { slot: 5, vtable_offset: 0x28, dll_caller_rva: 0x019b10, role: "NotifyLocationOrAcousticProbe(probe_struct_0x18)" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_slots_match_cu4_alignment() {
        assert_eq!(HOST_SLOTS.len(), 47);
        for (i, spec) in HOST_SLOTS.iter().enumerate() {
            assert_eq!(spec.slot, i);
            assert_eq!(spec.vtable_offset, i * 8);
            assert_ne!(spec.exe_rva, 0);
        }
        assert_eq!(HOST_SLOTS[0].name, "AcquireSimulationLock");
        assert_eq!(HOST_SLOTS[16].name, "IsSyncActive");
        assert_eq!(HOST_SLOTS[23].vtable_offset, 0x0b8);
        assert_eq!(HOST_SLOTS[37].vtable_offset, 0x128);
        assert_eq!(HOST_SLOTS[41].vtable_offset, 0x148);
        assert_eq!(HOST_SLOTS[46].vtable_offset, 0x170);

        let locators = HOST_SLOTS
            .iter()
            .filter(|s| s.kind == HostSlotKind::SubInterfaceLocator)
            .count();
        assert_eq!(locators, 27);
    }

    #[test]
    fn tag_io_slots_match_cu4_alignment() {
        assert_eq!(TAG_IO_SLOTS.len(), 13);
        for (i, spec) in TAG_IO_SLOTS.iter().enumerate() {
            assert_eq!(spec.slot, i);
            assert_eq!(spec.vtable_offset, i * 8);
        }
        assert_eq!(TAG_IO_SLOTS[1].name, "OpenTag");
        assert_eq!(TAG_IO_SLOTS[11].vtable_offset, 0x58);
        assert_eq!(TAG_IO_SLOTS[11].name, "ConvertBlamPathToUePath");
    }

    #[test]
    fn loose_tag_io_host35_and_settings_match_cu4() {
        assert_eq!(LOOSE_TAG_IO_SLOTS.len(), LOOSE_TAG_IO_SLOT_COUNT);
        for (i, spec) in LOOSE_TAG_IO_SLOTS.iter().enumerate() {
            assert_eq!(spec.slot, i);
            assert_eq!(spec.vtable_offset, i * 8);
        }
        assert_eq!(HOST35_SLOTS.len(), 6);
        for (i, spec) in HOST35_SLOTS.iter().enumerate() {
            assert_eq!(spec.slot, i);
            assert_eq!(spec.vtable_offset, i * 8);
        }
        assert_eq!(UE_PLAYER_SETTINGS_SIZE, 0x94);
        let d = UePlayerSettingsBlock::default();
        assert_eq!(d.preset_pair, 0x0404);
        assert_eq!(d.valid, 1);
    }
}
