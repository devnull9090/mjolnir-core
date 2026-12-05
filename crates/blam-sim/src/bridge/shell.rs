//! Shell factory types (`BlamEngineStartupOptions`), vtable slot catalogs
//! (`Primary`, `Embedded`, `RuntimeInstance`), and thread profiler registry.

use super::rvas::dll;

/// Simulation execution mode mapped by `Primary[2]` (`dll+0x7360`) into
/// `g_run_mode` (`dll+0x97c144`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum RunMode {
    /// `0` passed in `BlamEngineStartupOptions::run_mode` leaves `g_run_mode` untouched.
    Unset = 0,
    /// `1` maps to `g_run_mode = 0` (standalone / tool mode).
    StandaloneTool = 1,
    /// `2` maps to `g_run_mode = 2` (UE5 host mode — the shipped value at `exe+0x7b23859`).
    Ue5Host = 2,
}

impl RunMode {
    /// Resolves the `g_run_mode` global value written by `Primary[2]` (`dll+0x739c..0x73d3`)
    /// for a raw `u32` `run_mode` field in [`BlamEngineStartupOptions`].
    pub const fn to_global_run_mode(raw: u32) -> Option<u32> {
        match raw {
            0 => None,
            1 => Some(0),
            2 => Some(2),
            _ => Some(1),
        }
    }
}

/// 16-byte startup options struct passed by `exe+0x7b23853` to `Primary[2]`
/// (`dll+0x7360`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct BlamEngineStartupOptions {
    /// `+0x00`: `2` in shipped UE5 host (`exe+0x7b23859`).
    pub run_mode: u32,
    /// `+0x04`: bit 0 is always set (`1`); bit 1 mirrors `byte [exe+0xd4b530c] & 1`.
    pub flags: u8,
    /// `+0x05..+0x07`: structure padding.
    pub pad: [u8; 3],
    /// `+0x08`: reserved (`0` in shipped UE5 host).
    pub reserved: u64,
}

impl BlamEngineStartupOptions {
    /// Exact shipped startup options constructed by `exe+0x7b23853..0x7b2386c`.
    pub const fn shipped_ue5(extra_flag: bool) -> Self {
        Self {
            run_mode: RunMode::Ue5Host as u32,
            flags: 1 | ((extra_flag as u8) << 1),
            pad: [0; 3],
            reserved: 0,
        }
    }

    /// Global `g_run_mode` value that `Primary[2]` writes for these options.
    pub const fn resolved_global_run_mode(&self) -> Option<u32> {
        RunMode::to_global_run_mode(self.run_mode)
    }
}

/// Descriptor for one slot in a simulation-side bridge vtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellSlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub rva: u32,
    pub name: &'static str,
}

/// All 9 slots of the Primary Shell vtable (`dll+0x7b0560`).
pub const PRIMARY_SHELL_SLOTS: [ShellSlotSpec; 9] = [
    ShellSlotSpec { slot: 0, vtable_offset: 0x00, rva: dll::SHELL_SHUTDOWN, name: "Shutdown" },
    ShellSlotSpec { slot: 1, vtable_offset: 0x08, rva: dll::SHELL_INITIALIZE_ROOT, name: "InitializeRootPath" },
    ShellSlotSpec { slot: 2, vtable_offset: 0x10, rva: dll::SHELL_STARTUP, name: "Startup" },
    ShellSlotSpec { slot: 3, vtable_offset: 0x18, rva: dll::SHELL_STOP_WORKER, name: "StopWorker" },
    ShellSlotSpec { slot: 4, vtable_offset: 0x20, rva: dll::SHELL_GET_COMMAND_QUEUE, name: "GetCommandQueue" },
    ShellSlotSpec { slot: 5, vtable_offset: 0x28, rva: dll::SHELL_GET_CONSOLE_COMMAND_LIST, name: "GetConsoleCommandList" },
    ShellSlotSpec { slot: 6, vtable_offset: 0x30, rva: dll::SHELL_CREATE_AUX_LIST, name: "CreateAuxList" },
    ShellSlotSpec { slot: 7, vtable_offset: 0x38, rva: dll::SHELL_REGISTER_DEBUG_CALLBACKS, name: "RegisterDebugCallbacks" },
    ShellSlotSpec { slot: 8, vtable_offset: 0x40, rva: dll::SHELL_NOOP, name: "CfgPlaceholderNoop" },
];

/// All 9 slots of the Embedded Command Queue vtable (`dll+0x7b0610`, `shell + 0x140`).
pub const EMBEDDED_QUEUE_SLOTS: [ShellSlotSpec; 9] = [
    ShellSlotSpec { slot: 0, vtable_offset: 0x00, rva: dll::QUEUE_DRAIN, name: "DrainCommands" },
    ShellSlotSpec { slot: 1, vtable_offset: 0x08, rva: dll::QUEUE_PUSH_CAT0_LIFECYCLE, name: "PushCategory0Lifecycle" },
    ShellSlotSpec { slot: 2, vtable_offset: 0x10, rva: dll::QUEUE_PUSH_CAT1_USER, name: "PushCategory1User" },
    ShellSlotSpec { slot: 3, vtable_offset: 0x18, rva: dll::SHELL_NOOP, name: "Category2Noop" },
    ShellSlotSpec { slot: 4, vtable_offset: 0x20, rva: dll::QUEUE_PUSH_CAT3_CONSOLE, name: "PushCategory3Console" },
    ShellSlotSpec { slot: 5, vtable_offset: 0x28, rva: dll::QUEUE_PUSH_CAT4_THEATER, name: "PushCategory4Theater" },
    ShellSlotSpec { slot: 6, vtable_offset: 0x30, rva: 0x00e100, name: "ReleasePayloadSlot6" },
    ShellSlotSpec { slot: 7, vtable_offset: 0x38, rva: 0x00e110, name: "ReleasePayloadSlot7" },
    ShellSlotSpec { slot: 8, vtable_offset: 0x40, rva: 0x00e120, name: "ReleasePayloadSlot8" },
];

/// Outer 9-slot vtable of `RuntimeInstance` (`dll+0x7b0518`, `0x488` B).
pub const RUNTIME_INSTANCE_SLOTS: [ShellSlotSpec; 9] = [
    ShellSlotSpec { slot: 0, vtable_offset: 0x00, rva: 0x006950, name: "GetTagDatabase" },
    ShellSlotSpec { slot: 1, vtable_offset: 0x08, rva: 0x006130, name: "ReservedSlot1" },
    ShellSlotSpec { slot: 2, vtable_offset: 0x10, rva: 0x009bb0, name: "GetTagMemoryStats" },
    ShellSlotSpec { slot: 3, vtable_offset: 0x18, rva: 0x009bc0, name: "TagTryGetDefinition" },
    ShellSlotSpec { slot: 4, vtable_offset: 0x20, rva: 0x009be0, name: "TagGetName" },
    ShellSlotSpec { slot: 5, vtable_offset: 0x28, rva: 0x009c10, name: "TagLoad" },
    ShellSlotSpec { slot: 6, vtable_offset: 0x30, rva: 0x009c20, name: "StringIdGetString" },
    ShellSlotSpec { slot: 7, vtable_offset: 0x38, rva: 0x009c30, name: "StringIdRetrieve" },
    ShellSlotSpec { slot: 8, vtable_offset: 0x40, rva: 0x006130, name: "CfgPlaceholderNoop" },
];

/// One entry in Blam's 12-thread profiler table (`dll+0x7b17a0`), passed to
/// `Host[46]` (`+0x170`) by `dll+0x0110a0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadProfilerSlot {
    pub index: u8,
    pub name: &'static str,
}

/// All 12 Blam worker thread names registered with Unreal Insights (`dll+0x7b17a0`).
pub const THREAD_PROFILER_SLOTS: [ThreadProfilerSlot; 12] = [
    ThreadProfilerSlot { index: 0, name: "MAIN" },
    ThreadProfilerSlot { index: 1, name: "ASYNC_0" },
    ThreadProfilerSlot { index: 2, name: "ASYNC_1" },
    ThreadProfilerSlot { index: 3, name: "ASYNC_2" },
    ThreadProfilerSlot { index: 4, name: "NETWORK_RECEIVE" },
    ThreadProfilerSlot { index: 5, name: "PROFILER" },
    ThreadProfilerSlot { index: 6, name: "EVENT_LOGS" },
    ThreadProfilerSlot { index: 7, name: "BLOCK_DETECT" },
    ThreadProfilerSlot { index: 8, name: "job0" },
    ThreadProfilerSlot { index: 9, name: "job1" },
    ThreadProfilerSlot { index: 10, name: "job2" },
    ThreadProfilerSlot { index: 11, name: "job3" },
];

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;

    #[test]
    fn startup_options_layout() {
        assert_eq!(size_of::<BlamEngineStartupOptions>(), 16);
        assert_eq!(offset_of!(BlamEngineStartupOptions, run_mode), 0x00);
        assert_eq!(offset_of!(BlamEngineStartupOptions, flags), 0x04);
        assert_eq!(offset_of!(BlamEngineStartupOptions, reserved), 0x08);

        let shipped = BlamEngineStartupOptions::shipped_ue5(false);
        assert_eq!(shipped.run_mode, 2);
        assert_eq!(shipped.flags, 1);
        assert_eq!(shipped.resolved_global_run_mode(), Some(2));

        let with_extra = BlamEngineStartupOptions::shipped_ue5(true);
        assert_eq!(with_extra.flags, 3);
        assert_eq!(RunMode::to_global_run_mode(0), None);
        assert_eq!(RunMode::to_global_run_mode(1), Some(0));
        assert_eq!(RunMode::to_global_run_mode(99), Some(1));
    }

    #[test]
    fn shell_vtable_offsets_are_monotonic() {
        for table in [&PRIMARY_SHELL_SLOTS, &EMBEDDED_QUEUE_SLOTS, &RUNTIME_INSTANCE_SLOTS] {
            for (i, spec) in table.iter().enumerate() {
                assert_eq!(spec.slot, i);
                assert_eq!(spec.vtable_offset, i * 8);
                assert_ne!(spec.rva, 0);
            }
        }
    }

    #[test]
    fn thread_profiler_slots_match_cu4() {
        assert_eq!(THREAD_PROFILER_SLOTS.len(), 12);
        for (i, slot) in THREAD_PROFILER_SLOTS.iter().enumerate() {
            assert_eq!(slot.index as usize, i);
        }
        assert_eq!(THREAD_PROFILER_SLOTS[0].name, "MAIN");
        assert_eq!(THREAD_PROFILER_SLOTS[4].name, "NETWORK_RECEIVE");
        assert_eq!(THREAD_PROFILER_SLOTS[11].name, "job3");
    }
}
