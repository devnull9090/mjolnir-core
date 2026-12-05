//! Executable clean-room MSB-first bit-packed network replication engine
//! (`ReplicationPacket`, `ReplicationViewSession`) connecting CU4's
//! `SimulationViewStateMachine`, `evaluate_world_inactivity`, `BitWriter`/`BitReader`,
//! and two live [`SimulationWorld`] instances (`docs/engine_replication.md`).

use std::collections::{HashMap, HashSet};

use crate::audio_fx::SoundEventKind;
use crate::bitstream::{BitReader, BitWriter};
use crate::replication::{
    evaluate_world_inactivity, InactivityAction, SimulationEventType, SimulationViewMode,
    SimulationViewStateMachine, SimulationViewType,
};
use crate::sim_core::{DatumHandle, SimObject, SimulationWorld};
use crate::world::ObjectClass;
use crate::{Result, SimError};

/// Bit-packed entity state delta inside a [`ReplicationPacket`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReplicatedEntityDelta {
    pub host_handle: u32,
    pub class: ObjectClass,
    pub tag_handle: u32,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub body_vitality: f32,
    pub shield_vitality: f32,
    pub hidden: bool,
    pub alive: bool,
}

/// Bit-packed reliable simulation event matching CU4 event opcodes (`0x00`, `0x16..=0x18`, `0x3e`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReplicatedSimEvent {
    /// CU4 events `0x16` (ObjectAttached), `0x17` (NonPositional), `0x18` (Unattached).
    SoundImpulse {
        kind: SoundEventKind,
        sound_tag: u32,
        host_handle: u32,
        position: [f32; 3],
        scale: f32,
    },
    /// CU4 event `0x00` (`DamageAftermath`).
    DamageAftermath {
        target_host_handle: u32,
        damage_dealt: f32,
    },
    /// CU4 event `0x3e` (`PlayerEditorRequest` summary).
    SandboxEditorEdit {
        request_type: u8,
        host_handle: u32,
        position: [f32; 3],
    },
}

impl ReplicatedSimEvent {
    /// Returns the verified CU4 [`SimulationEventType`] for this replicated event.
    pub const fn cu4_event_type(&self) -> SimulationEventType {
        match self {
            Self::SoundImpulse { kind, .. } => match kind {
                SoundEventKind::ObjectAttached => SimulationEventType::ScriptedSoundStart,
                SoundEventKind::NonSpatialized2D => {
                    SimulationEventType::ScriptedSoundStartNonPositional
                }
                SoundEventKind::Positional => SimulationEventType::ScriptedSoundStartUnattached,
            },
            Self::DamageAftermath { .. } => SimulationEventType::DamageAftermath,
            Self::SandboxEditorEdit { .. } => SimulationEventType::PlayerEditorRequest,
        }
    }
}

/// Wire packet transmitted between a Host and Client [`ReplicationViewSession`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReplicationPacket {
    pub sequence: u32,
    pub host_tick: u32,
    pub created_or_updated: Vec<ReplicatedEntityDelta>,
    pub deleted_handles: Vec<u32>,
    pub events: Vec<ReplicatedSimEvent>,
}

const MAX_PACKET_ITEMS: usize = 256;

fn write_f32(w: &mut BitWriter, v: f32) -> Result<()> {
    w.write_u32(v.to_bits(), 32)
}

fn read_f32(r: &mut BitReader<'_>) -> Result<f32> {
    let bits = r.read_u32(32)?;
    let val = f32::from_bits(bits);
    if !val.is_finite() {
        return Err(SimError::InvalidPacketField {
            field: "float",
            value: u64::from(bits),
        });
    }
    Ok(val)
}

fn object_class_from_u8(raw: u8) -> Result<ObjectClass> {
    match raw {
        0 => Ok(ObjectClass::Biped),
        1 => Ok(ObjectClass::Vehicle),
        2 => Ok(ObjectClass::Weapon),
        3 => Ok(ObjectClass::Equipment),
        4 => Ok(ObjectClass::Terminal),
        5 => Ok(ObjectClass::Projectile),
        6 => Ok(ObjectClass::Scenery),
        7 => Ok(ObjectClass::Machine),
        8 => Ok(ObjectClass::Control),
        9 => Ok(ObjectClass::SoundScenery),
        10 => Ok(ObjectClass::Crate),
        11 => Ok(ObjectClass::Creature),
        12 => Ok(ObjectClass::Giant),
        13 => Ok(ObjectClass::EffectScenery),
        _ => Err(SimError::InvalidPacketField {
            field: "object_class",
            value: u64::from(raw),
        }),
    }
}

impl ReplicationPacket {
    /// Serializes this packet using CU4's MSB-first [`BitWriter`].
    pub fn encode_bits(&self) -> Result<Vec<u8>> {
        if self.created_or_updated.len() > MAX_PACKET_ITEMS
            || self.deleted_handles.len() > MAX_PACKET_ITEMS
            || self.events.len() > MAX_PACKET_ITEMS
        {
            return Err(SimError::InvalidPacketField {
                field: "packet_item_count",
                value: self
                    .created_or_updated
                    .len()
                    .max(self.deleted_handles.len())
                    .max(self.events.len()) as u64,
            });
        }
        let mut w = BitWriter::new();
        w.write_u32(self.sequence, 32)?;
        w.write_u32(self.host_tick, 32)?;
        w.write_u32(self.created_or_updated.len() as u32, 9)?;
        for ent in &self.created_or_updated {
            w.write_u32(ent.host_handle, 32)?;
            w.write_u32(ent.class as u32, 4)?;
            w.write_u32(ent.tag_handle, 32)?;
            for c in ent.position {
                write_f32(&mut w, c)?;
            }
            for v in ent.velocity {
                write_f32(&mut w, v)?;
            }
            write_f32(&mut w, ent.body_vitality)?;
            write_f32(&mut w, ent.shield_vitality)?;
            w.write_bool(ent.hidden);
            w.write_bool(ent.alive);
        }
        w.write_u32(self.deleted_handles.len() as u32, 9)?;
        for &h in &self.deleted_handles {
            w.write_u32(h, 32)?;
        }
        w.write_u32(self.events.len() as u32, 9)?;
        for ev in &self.events {
            match *ev {
                ReplicatedSimEvent::SoundImpulse {
                    kind,
                    sound_tag,
                    host_handle,
                    position,
                    scale,
                } => {
                    w.write_u32(0, 2)?;
                    w.write_u32(kind as u32, 8)?;
                    w.write_u32(sound_tag, 32)?;
                    w.write_u32(host_handle, 32)?;
                    for c in position {
                        write_f32(&mut w, c)?;
                    }
                    write_f32(&mut w, scale)?;
                }
                ReplicatedSimEvent::DamageAftermath {
                    target_host_handle,
                    damage_dealt,
                } => {
                    w.write_u32(1, 2)?;
                    w.write_u32(target_host_handle, 32)?;
                    write_f32(&mut w, damage_dealt)?;
                }
                ReplicatedSimEvent::SandboxEditorEdit {
                    request_type,
                    host_handle,
                    position,
                } => {
                    w.write_u32(2, 2)?;
                    w.write_u32(u32::from(request_type), 5)?;
                    w.write_u32(host_handle, 32)?;
                    for c in position {
                        write_f32(&mut w, c)?;
                    }
                }
            }
        }
        Ok(w.as_bytes().to_vec())
    }

    /// Deserializes a packet produced by [`Self::encode_bits`].
    pub fn decode_bits(bytes: &[u8]) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let sequence = r.read_u32(32)?;
        let host_tick = r.read_u32(32)?;

        let ent_count = r.read_u32(9)? as usize;
        if ent_count > MAX_PACKET_ITEMS {
            return Err(SimError::InvalidPacketField {
                field: "entity_count",
                value: ent_count as u64,
            });
        }
        let mut created_or_updated = Vec::with_capacity(ent_count);
        for _ in 0..ent_count {
            let host_handle = r.read_u32(32)?;
            let class = object_class_from_u8(r.read_u32(4)? as u8)?;
            let tag_handle = r.read_u32(32)?;
            let position = [read_f32(&mut r)?, read_f32(&mut r)?, read_f32(&mut r)?];
            let velocity = [read_f32(&mut r)?, read_f32(&mut r)?, read_f32(&mut r)?];
            let body_vitality = read_f32(&mut r)?;
            let shield_vitality = read_f32(&mut r)?;
            let hidden = r.read_bool()?;
            let alive = r.read_bool()?;
            created_or_updated.push(ReplicatedEntityDelta {
                host_handle,
                class,
                tag_handle,
                position,
                velocity,
                body_vitality,
                shield_vitality,
                hidden,
                alive,
            });
        }

        let del_count = r.read_u32(9)? as usize;
        if del_count > MAX_PACKET_ITEMS {
            return Err(SimError::InvalidPacketField {
                field: "deleted_count",
                value: del_count as u64,
            });
        }
        let mut deleted_handles = Vec::with_capacity(del_count);
        for _ in 0..del_count {
            deleted_handles.push(r.read_u32(32)?);
        }

        let ev_count = r.read_u32(9)? as usize;
        if ev_count > MAX_PACKET_ITEMS {
            return Err(SimError::InvalidPacketField {
                field: "event_count",
                value: ev_count as u64,
            });
        }
        let mut events = Vec::with_capacity(ev_count);
        for _ in 0..ev_count {
            let tag = r.read_u32(2)?;
            match tag {
                0 => {
                    let raw_kind = r.read_u32(8)? as u8;
                    let kind = SoundEventKind::from_event_id(raw_kind).ok_or(
                        SimError::InvalidPacketField {
                            field: "sound_event_kind",
                            value: u64::from(raw_kind),
                        },
                    )?;
                    let sound_tag = r.read_u32(32)?;
                    let host_handle = r.read_u32(32)?;
                    let position = [read_f32(&mut r)?, read_f32(&mut r)?, read_f32(&mut r)?];
                    let scale = read_f32(&mut r)?;
                    events.push(ReplicatedSimEvent::SoundImpulse {
                        kind,
                        sound_tag,
                        host_handle,
                        position,
                        scale,
                    });
                }
                1 => {
                    let target_host_handle = r.read_u32(32)?;
                    let damage_dealt = read_f32(&mut r)?;
                    events.push(ReplicatedSimEvent::DamageAftermath {
                        target_host_handle,
                        damage_dealt,
                    });
                }
                2 => {
                    let request_type = r.read_u32(5)? as u8;
                    if request_type > 14 {
                        return Err(SimError::InvalidPacketField {
                            field: "sandbox_editor_request_type",
                            value: u64::from(request_type),
                        });
                    }
                    let host_handle = r.read_u32(32)?;
                    let position = [read_f32(&mut r)?, read_f32(&mut r)?, read_f32(&mut r)?];
                    events.push(ReplicatedSimEvent::SandboxEditorEdit {
                        request_type,
                        host_handle,
                        position,
                    });
                }
                v => {
                    return Err(SimError::InvalidPacketField {
                        field: "event_variant",
                        value: u64::from(v),
                    })
                }
            }
        }

        Ok(Self {
            sequence,
            host_tick,
            created_or_updated,
            deleted_handles,
            events,
        })
    }
}

/// Clean-room Host/Client distributed replication view session enforcing CU4's
/// [`SimulationViewStateMachine`] ladder (`0x50c770`) and inactivity drop checks.
#[derive(Debug, Clone)]
pub struct ReplicationViewSession {
    pub view: SimulationViewStateMachine,
    pub next_sequence: u32,
    pub last_received_sequence: u32,
    pub has_received_packet: bool,
    pub last_activity_ms: u32,
    /// Host-side baseline of replicated entities for delta suppression.
    sent_baseline: HashMap<u32, ReplicatedEntityDelta>,
    /// Client-side mapping from host `DatumHandle` -> local client `DatumHandle`.
    pub host_to_client: HashMap<u32, DatumHandle>,
    pub received_events: Vec<ReplicatedSimEvent>,
}

impl ReplicationViewSession {
    pub fn new(view_type: SimulationViewType) -> Self {
        Self {
            view: SimulationViewStateMachine::new(view_type),
            next_sequence: 1,
            last_received_sequence: 0,
            has_received_packet: false,
            last_activity_ms: 0,
            sent_baseline: HashMap::new(),
            host_to_client: HashMap::new(),
            received_events: Vec::new(),
        }
    }

    /// Walks the view cleanly through `Connected -> Joining -> Joined -> Established`.
    pub fn establish(&mut self, establishment_id: i32) -> bool {
        self.view.set_mode(SimulationViewMode::Connected, establishment_id)
            && self.view.set_mode(SimulationViewMode::Joining, establishment_id)
            && self.view.set_mode(SimulationViewMode::Joined, establishment_id)
            && self.view.set_mode(SimulationViewMode::Established, establishment_id)
    }

    /// Evaluates CU4's world inactivity drop/boot check (`0x4fae7b`).
    pub fn check_inactivity(
        &self,
        now_ms: u32,
        inactive_machines: u32,
        total_machines: u32,
    ) -> InactivityAction {
        let elapsed = now_ms.saturating_sub(self.last_activity_ms);
        evaluate_world_inactivity(inactive_machines, total_machines, elapsed)
    }

    /// Host-side delta builder: diffs live objects in `host_world` against `sent_baseline`,
    /// capping each packet slice at `MAX_PACKET_ITEMS` (256) and updating `sent_baseline`
    /// only for entries included in the returned packet so large diffs stream safely.
    pub fn build_delta_packet(
        &mut self,
        host_world: &SimulationWorld,
        mut pending_events: Vec<ReplicatedSimEvent>,
    ) -> Option<ReplicationPacket> {
        if self.view.mode != SimulationViewMode::Established {
            return None;
        }
        let mut created_or_updated = Vec::new();
        let mut live_ids = HashSet::new();
        for (handle, obj) in host_world.objects.iter() {
            live_ids.insert(handle.0);
            if created_or_updated.len() >= MAX_PACKET_ITEMS {
                continue;
            }
            let snap = ReplicatedEntityDelta {
                host_handle: handle.0,
                class: obj.class,
                tag_handle: obj.tag_handle,
                position: obj.position,
                velocity: obj.velocity,
                body_vitality: obj.body_vitality,
                shield_vitality: obj.shield_vitality,
                hidden: obj.hidden,
                alive: obj.alive,
            };
            let unchanged = self.sent_baseline.get(&handle.0) == Some(&snap);
            if !unchanged {
                created_or_updated.push(snap);
                self.sent_baseline.insert(handle.0, snap);
            }
        }
        let mut deleted_handles: Vec<u32> = self
            .sent_baseline
            .keys()
            .copied()
            .filter(|id| !live_ids.contains(id))
            .collect();
        deleted_handles.sort_unstable();
        deleted_handles.truncate(MAX_PACKET_ITEMS);
        for &id in &deleted_handles {
            self.sent_baseline.remove(&id);
        }
        pending_events.truncate(MAX_PACKET_ITEMS);

        let seq = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        Some(ReplicationPacket {
            sequence: seq,
            host_tick: host_world.tick,
            created_or_updated,
            deleted_handles,
            events: pending_events,
        })
    }

    /// Client-side packet applier: uses RFC-1982 serial wraparound comparison, rejects
    /// non-finite floats across both entity deltas and events, and synchronizes
    /// `client_world.objects` bit-for-bit with the host delta packet.
    pub fn apply_packet(
        &mut self,
        packet: &ReplicationPacket,
        now_ms: u32,
        client_world: &mut SimulationWorld,
    ) -> bool {
        if self.view.mode != SimulationViewMode::Established {
            return false;
        }
        if self.has_received_packet {
            let delta = packet.sequence.wrapping_sub(self.last_received_sequence);
            if delta == 0 || delta >= 0x8000_0000 {
                return false;
            }
        }
        // Reject corrupted packets containing non-finite floats or invalid request types
        for ent in &packet.created_or_updated {
            let finite = ent.position.iter().all(|v| v.is_finite())
                && ent.velocity.iter().all(|v| v.is_finite())
                && ent.body_vitality.is_finite()
                && ent.shield_vitality.is_finite();
            if !finite {
                return false;
            }
        }
        for ev in &packet.events {
            let valid = match *ev {
                ReplicatedSimEvent::SoundImpulse {
                    position, scale, ..
                } => position.iter().all(|v| v.is_finite()) && scale.is_finite(),
                ReplicatedSimEvent::DamageAftermath { damage_dealt, .. } => damage_dealt.is_finite(),
                ReplicatedSimEvent::SandboxEditorEdit {
                    request_type,
                    position,
                    ..
                } => request_type <= 14 && position.iter().all(|v| v.is_finite()),
            };
            if !valid {
                return false;
            }
        }
        self.last_received_sequence = packet.sequence;
        self.has_received_packet = true;
        self.last_activity_ms = now_ms;
        client_world.tick = packet.host_tick;

        for &del_host_id in &packet.deleted_handles {
            if let Some(local_h) = self.host_to_client.remove(&del_host_id) {
                let _ = client_world.delete_object(local_h);
            }
        }
        for ent in &packet.created_or_updated {
            if let Some(&local_h) = self.host_to_client.get(&ent.host_handle) {
                if let Some(obj) = client_world.objects.get_mut(local_h) {
                    obj.position = ent.position;
                    obj.velocity = ent.velocity;
                    obj.body_vitality = ent.body_vitality;
                    obj.shield_vitality = ent.shield_vitality;
                    obj.hidden = ent.hidden;
                    obj.alive = ent.alive;
                    continue;
                }
            }
            let mut obj = SimObject::new(ent.class, ent.tag_handle, ent.position);
            obj.velocity = ent.velocity;
            obj.body_vitality = ent.body_vitality;
            obj.shield_vitality = ent.shield_vitality;
            obj.hidden = ent.hidden;
            obj.alive = ent.alive;
            if let Some(local_h) = client_world.spawn_object(obj) {
                self.host_to_client.insert(ent.host_handle, local_h);
            }
        }
        self.received_events.extend_from_slice(&packet.events);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survival::GameOptionsMode;

    #[test]
    fn host_to_client_bit_packed_replication_syncs_spawn_move_delete_and_events() {
        let mut host_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 1);
        let mut client_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 1);
        client_world.network_protocol = 4; // pure client

        let mut host_view = ReplicationViewSession::new(SimulationViewType::DistributedToRemoteClient);
        let mut client_view =
            ReplicationViewSession::new(SimulationViewType::DistributedToRemoteAuthority);
        assert!(host_view.establish(7));
        assert!(client_view.establish(7));

        let obj_h = host_world
            .spawn_object(SimObject::new(ObjectClass::Crate, 0x1234, [1.0, 2.0, 3.0]))
            .unwrap();
        let ev = ReplicatedSimEvent::SoundImpulse {
            kind: SoundEventKind::Positional,
            sound_tag: 0x55,
            host_handle: obj_h.0,
            position: [1.0, 2.0, 3.0],
            scale: 1.0,
        };
        assert_eq!(ev.cu4_event_type(), SimulationEventType::ScriptedSoundStartUnattached);

        // Packet 1: spawn + sound event
        let pkt1 = host_view.build_delta_packet(&host_world, vec![ev]).unwrap();
        let wire1 = pkt1.encode_bits().unwrap();
        let dec1 = ReplicationPacket::decode_bits(&wire1).unwrap();
        assert_eq!(pkt1, dec1);
        assert!(client_view.apply_packet(&dec1, 100, &mut client_world));
        let client_h = client_view.host_to_client[&obj_h.0];
        assert_eq!(client_world.objects.get(client_h).unwrap().position, [1.0, 2.0, 3.0]);
        assert_eq!(client_view.received_events.len(), 1);

        // Packet 2 with zero changes emits empty delta; stale packet 1 is rejected
        let pkt2 = host_view.build_delta_packet(&host_world, vec![]).unwrap();
        assert!(pkt2.created_or_updated.is_empty());
        assert!(!client_view.apply_packet(&dec1, 120, &mut client_world));

        // Packet 3: delete object on host -> deleted on client
        host_world.delete_object(obj_h);
        let pkt3 = host_view.build_delta_packet(&host_world, vec![]).unwrap();
        let wire3 = pkt3.encode_bits().unwrap();
        let dec3 = ReplicationPacket::decode_bits(&wire3).unwrap();
        assert!(client_view.apply_packet(&dec3, 150, &mut client_world));
        assert!(client_world.objects.get(client_h).is_none());
    }
}
