//! Clean-room Rust [`BlamHost`] trait mirroring the UE5 `IBlamEngineHost`
//! callbacks (`Host[20]` audio, `Host[21]` `0x50`-byte observer snapshots,
//! `Host[23]` visual effects & 28-byte incidents, and `Host[29]` per-object sync),
//! plus [`RecordingHost`] for deterministic testing and telemetry capture.

use crate::audio_fx::SoundEventKind;
use crate::chud::ObserverHostSnapshot;
use crate::megalo::BlamIncidentPayload;
use crate::world::ObjectClass;

use super::DatumHandle;

/// Per-object transform & vitality snapshot published via `Host[29]` (`0x11d20`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectSyncRecord {
    pub handle: DatumHandle,
    pub class: ObjectClass,
    pub tag_handle: u32,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub velocity: [f32; 3],
    pub body_vitality: f32,
    pub shield_vitality: f32,
    pub hidden: bool,
}

/// Wwise audio impulse event published via `Host[20]->slot_0()` (and optionally
/// replicated over simulation events `0x16..=0x18`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundImpulseEvent {
    pub sound_tag: u32,
    pub kind: SoundEventKind,
    pub object_handle: DatumHandle,
    pub position: [f32; 3],
    pub scale: f32,
    pub replicated_over_net: bool,
}

/// Visual effect spawn published via `Host[23]` slot `7` (`+0x38`, `0x2fabb0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectSpawnEvent {
    pub effect_tag: u32,
    pub position: [f32; 3],
    pub parent_handle: DatumHandle,
}

/// Clean-room host bridge interface mirroring UE5's `IBlamEngineHost`.
pub trait BlamHost {
    /// Called at the start of each 60 Hz simulation tick (`Host[0]` lock acquired).
    fn on_tick_begin(&mut self, _tick: u32) {}
    /// Called once per live object during snapshot publish (`Host[29]` `0x11d20`).
    fn on_object_sync(&mut self, _record: ObjectSyncRecord) {}
    /// Called once per active local viewport during snapshot publish (`Host[21]` `0x00cebc`).
    fn on_observer_snapshot(&mut self, _local_player: u8, _snapshot: ObserverHostSnapshot) {}
    /// Called unconditionally when an incident fires (`Host[23]` slot 4, `0x406560`).
    fn on_incident(&mut self, _payload: BlamIncidentPayload, _sim_time_ticks: u32) {}
    /// Called when an impulse sound plays (`Host[20]->slot_0()`).
    fn on_sound_impulse(&mut self, _event: SoundImpulseEvent) {}
    /// Called when a visual effect spawns (`Host[23]` slot 7).
    fn on_effect_spawn(&mut self, _event: EffectSpawnEvent) {}
    /// Called when `cinematic_stop` (`0x211a50`) notifies `Host[35]->slot_4` (`+0x20`).
    fn on_cinematic_stop(&mut self, _scene_handle: i32, _tick: u32) {}
    /// Called at end of tick after snapshot commit (`Host[23]` slot 15 `FlushEffects` `0x1af3b7`).
    fn on_effects_flush(&mut self, _tick: u32) {}
}

/// Recording implementation of [`BlamHost`] for deterministic testing, headless
/// simulation playback, and cross-engine bridge harnesses.
#[derive(Debug, Default, Clone)]
pub struct RecordingHost {
    pub ticks_seen: Vec<u32>,
    pub object_syncs: Vec<ObjectSyncRecord>,
    pub observer_snapshots: Vec<(u8, ObserverHostSnapshot)>,
    pub incidents: Vec<(BlamIncidentPayload, u32)>,
    pub sounds: Vec<SoundImpulseEvent>,
    pub effects: Vec<EffectSpawnEvent>,
    pub stopped_cinematic_scenes: Vec<(i32, u32)>,
    pub flush_count: usize,
}

impl RecordingHost {
    pub fn clear_frame(&mut self) {
        self.object_syncs.clear();
        self.observer_snapshots.clear();
    }
}

impl BlamHost for RecordingHost {
    fn on_tick_begin(&mut self, tick: u32) {
        self.ticks_seen.push(tick);
        self.clear_frame();
    }

    fn on_object_sync(&mut self, record: ObjectSyncRecord) {
        self.object_syncs.push(record);
    }

    fn on_observer_snapshot(&mut self, local_player: u8, snapshot: ObserverHostSnapshot) {
        self.observer_snapshots.push((local_player, snapshot));
    }

    fn on_incident(&mut self, payload: BlamIncidentPayload, sim_time_ticks: u32) {
        self.incidents.push((payload, sim_time_ticks));
    }

    fn on_sound_impulse(&mut self, event: SoundImpulseEvent) {
        self.sounds.push(event);
    }

    fn on_effect_spawn(&mut self, event: EffectSpawnEvent) {
        self.effects.push(event);
    }

    fn on_cinematic_stop(&mut self, scene_handle: i32, tick: u32) {
        self.stopped_cinematic_scenes.push((scene_handle, tick));
    }

    fn on_effects_flush(&mut self, _tick: u32) {
        self.flush_count += 1;
    }
}
