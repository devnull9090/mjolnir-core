//! Verified CU4 RVAs for transport, message dispatch, channels, simulation
//! views, congestion control, and distributed replication subobjects inside
//! `HaloSimulation_tag_release.dll`.

/// Message protocol registration and dispatch.
pub mod messages {
    /// Global pointer to the 48-slot message definition table (`0xc00` B, stride `0x40`).
    pub const G_MESSAGE_TYPES_PTR: u32 = 0x2c3cec0;
    /// Out-of-band message gateway receiver (jump tables `0x531838` / `0x5317f0`).
    pub const GATEWAY_RECEIVE_OOB: u32 = 0x52fa90;
    /// Sends one network message `(gateway, address, msg_type, size, data)`.
    pub const GATEWAY_SEND_MESSAGE: u32 = 0x5318f0;
    /// In-channel reliable message dispatcher (jump table `0x4cbf80` for IDs `2..=47`).
    pub const CHANNEL_DISPATCH_MESSAGE: u32 = 0x4c7d00;
    /// In-channel message dispatch jump table (`msg_id - 2`, 46 entries).
    pub const CHANNEL_DISPATCH_JUMP_TABLE: u32 = 0x4cbf80;
}

/// Network channels, observer, and adaptive congestion control.
pub mod transport {
    /// Size of one `c_network_channel` slot inside the observer array (`34` slots).
    pub const CHANNEL_STRIDE: usize = 0x1808;
    /// Base of the 34-channel array (`0x174fa40 + 0x60`).
    pub const G_CHANNELS_BASE: u32 = 0x174faa0;
    /// `c_network_channel::initialize`.
    pub const CHANNEL_INITIALIZE: u32 = 0x5215d0;
    /// `c_network_channel::close(channel, reason)`.
    pub const CHANNEL_CLOSE: u32 = 0x4cfe10;
    /// `c_network_channel::idle`.
    pub const CHANNEL_IDLE: u32 = 0x4cfa80;
    /// Client closes old host channel with reason `17` on host loss/migration.
    pub const SESSION_CLOSE_OLD_HOST_CHANNEL: u32 = 0x4c0970;
    /// Adaptive bandwidth / congestion controller update.
    pub const CONGESTION_UPDATE: u32 = 0x527cb0;
    /// 5-entry congestion state name table (`stable`, `initial`, `fast`, `slow`, `balance`).
    pub const CONGESTION_STATE_NAMES: u32 = 0x8c2ec0;
}

/// Simulation world, views, and distributed replication scheduler clients.
pub mod views {
    /// Maximum replicated entity slots per `c_replication_entity_manager_view` (`0x600`).
    pub const MAX_REPLICATED_ENTITIES: usize = 1536;
    /// Offset of `c_replication_entity_manager_view` inside `c_simulation_distributed_view`.
    pub const DV_ENTITY_VIEW_OFFSET: usize = 0x2c8;
    /// Offset of entity-view fatal flag (`ViewKillReason::EntityReplicationFatal`).
    pub const DV_ENTITY_FATAL_OFFSET: usize = 0x2da;
    /// Offset of `c_replication_event_manager_view` inside `c_simulation_distributed_view`.
    pub const DV_EVENT_VIEW_OFFSET: usize = 0x93e0;
    /// Offset of event-view fatal flag (`ViewKillReason::EventReplicationFatal`).
    pub const DV_EVENT_FATAL_OFFSET: usize = 0x93f1;
    /// Offset of `c_replication_control_view` inside `c_simulation_distributed_view`.
    pub const DV_CONTROL_VIEW_OFFSET: usize = 0x9420;
    /// Offset of `c_game_results_replicator` inside `c_simulation_distributed_view`.
    pub const DV_GAME_RESULTS_OFFSET: usize = 0xa3d8;
    /// Offset of game-results fatal flag (`ViewKillReason::GameResultsReplicationFatal`).
    pub const DV_GAME_RESULTS_FATAL_OFFSET: usize = 0xa3e0;

    /// `c_simulation_distributed_view` constructor.
    pub const DISTRIBUTED_VIEW_CTOR: u32 = 0x4f6820;
    /// `c_simulation_distributed_view::initialize`.
    pub const DISTRIBUTED_VIEW_INIT: u32 = 0x50bd70;
    /// `c_simulation_view::update` (checks fatal flags `9`, `10`, `11` and sync catch-up `15`).
    pub const VIEW_UPDATE: u32 = 0x50c560;
    /// `c_simulation_view::set_mode(view, mode, id)`.
    pub const VIEW_SET_MODE: u32 = 0x50c770;
    /// `c_simulation_view::kill(view, reason)`.
    pub const VIEW_KILL: u32 = 0x50d050;
    /// Drops all host→client views (`type 2` or `4`) from mode `5` back to `4`.
    pub const WORLD_DROP_TO_JOINING: u32 = 0x4fcc20;
    /// World inactivity check calling `0x4fcc20` (`< 150 s`) or `0x546ef0` (`>= 150 s`).
    pub const WORLD_INACTIVITY_CHECK: u32 = 0x4fae7b;
    /// Boots inactive machines once inactivity exceeds `150,000 ms`.
    pub const WORLD_BOOT_INACTIVE_MACHINES: u32 = 0x546ef0;
    /// Client host-change handler killing views of type `1`/`3` with reason `12`.
    pub const WATCHER_NOTIFY_HOST_CHANGED: u32 = 0x547be0;
    /// Registers all 30 entity definitions and 71 event definitions.
    pub const TYPE_COLLECTION_INITIALIZE: u32 = 0x4d6a20;

    /// `c_replication_entity_manager_view` vtable (`14` slots).
    pub const VTABLE_ENTITY_MANAGER_VIEW: u32 = 0x8c0738;
    /// `c_replication_event_manager_view` vtable (`14` slots).
    pub const VTABLE_EVENT_MANAGER_VIEW: u32 = 0x8c0628;
    /// `c_replication_control_view` vtable (`14` slots).
    pub const VTABLE_CONTROL_VIEW: u32 = 0x8c0670;
    /// `c_replication_control_view` `0x4c`-byte player motion bitstream writer.
    pub const CONTROL_VIEW_WRITE: u32 = 0x549330;
    /// `c_replication_control_view` player motion & prediction feedback bitstream reader.
    pub const CONTROL_VIEW_READ: u32 = 0x549bc0;
    /// Decodes one `0x4c`-byte `s_player_motion` record and validates all invariants.
    pub const PLAYER_MOTION_DECODE: u32 = 0x564ee0;
    /// Quantizes one throttle axis (`[-1.0, 1.0]` -> 5 bits, `15` = exact `0.0`).
    pub const THROTTLE_ENCODE_AXIS: u32 = 0x4de6d0;
    /// Encodes 2D throttle + primary trigger (`0x512170`) and decodes (`0x5122c0`).
    pub const THROTTLE_ENCODE_2D: u32 = 0x512170;
    pub const THROTTLE_DECODE_2D: u32 = 0x5122c0;
    /// Aim-assist targeting sub-block (`0x24` B at `+0x28..+0x4c`) encode/decode.
    pub const AIM_ASSIST_ENCODE: u32 = 0x5651f0;
    pub const AIM_ASSIST_DECODE: u32 = 0x5654f0;
    /// `0x9c`-byte prediction feedback writer.
    pub const PREDICTION_FEEDBACK_ENCODE: u32 = 0x565800;
    /// Sandbox-only 21-bit world position + 20b/14b held-object transform encoder.
    pub const CONTROL_VIEW_WRITE_SANDBOX_TRANSFORM: u32 = 0x565d90;
}
