//! Clean-room `.film` simulation runner: feeds decoded [`SavedFilmDocument`]
//! records (`SimulationUpdate`, `GamestateHeader`, `PlayerAction`, and
//! `c_simulation_queue` items) through [`SimulationWorld::step_with_vms`] and
//! captures every triggered incident, sound, effect, Forge edit, and state digest.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::combat::WeaponSlotState;
use crate::haloscript::HsVm;
use crate::megalo::MegaloVm;
use crate::replication::SimulationEventType;
use crate::sandbox::{EditorRequest, RawObjectTagCodec, Vec3, WorldBounds};
use crate::sim_core::{
    FilmQueueDispatchOutcome, RecordingHost, SimObject, SimPlayer, SimulationWorld,
};
use crate::theater::{
    clamp_playback_speed, player_control_flag, FilmStreamRecord, PlayerAction, SavedFilmDocument,
    SavedFilmHeader, SavedFilmMode, SavedFilmPlayerInfo, SimulationQueueElement,
    SimulationQueueKind, SimulationUpdate,
};
use crate::world::ObjectClass;
use crate::Result;

/// Options controlling headless `.film` execution inside [`SimulationWorld`].
#[derive(Debug, Clone)]
pub struct FilmReplayConfig {
    /// Maximum number of `SimulationUpdate` ticks to step (`None` = entire film).
    pub max_ticks: Option<u32>,
    /// Theater playback speed clamped to `[0.0, 3.0]` (`dll+0x2149f0`).
    pub playback_speed: f32,
    /// Spawn armed player bipeds automatically for player slots found in the film
    /// when `world.players` does not already define them.
    pub auto_spawn_players: bool,
    /// World coordinate bounds used when decoding Forge `EditorRequest` queue items.
    pub world_bounds: WorldBounds,
}

impl Default for FilmReplayConfig {
    fn default() -> Self {
        Self {
            max_ticks: None,
            playback_speed: 1.0,
            auto_spawn_players: true,
            world_bounds: WorldBounds::default(),
        }
    }
}

/// Typed classification of one event triggered while replaying a `.film` inside `SimulationWorld`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilmTimelineEventKind {
    KeyframeSnapshot {
        hash_valid: bool,
        payload_bytes: usize,
    },
    PlayerFire {
        player_slot: u8,
    },
    PlayerJump {
        player_slot: u8,
    },
    ForgeEditorRequest {
        request_type: u16,
        applied: bool,
        handle: Option<u32>,
    },
    SimulationEvent {
        event_id: u8,
        event_name: String,
        emitted_incident: bool,
    },
    Incident {
        incident_id: u32,
        cause_player: i32,
        effect_player: i32,
        value: i32,
    },
    SoundImpulse {
        sound_tag: u32,
        replicated: bool,
    },
    EffectSpawn {
        effect_tag: u32,
    },
}

/// Chronological event recorded during deterministic `.film` playback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilmTimelineEvent {
    pub tick: u32,
    pub detail: FilmTimelineEventKind,
}

/// Decoded player metadata + live activity counts observed during `.film` replay.
#[derive(Debug, Clone, Serialize)]
pub struct FilmPlayerSummary {
    pub slot: u8,
    pub gamertag: String,
    pub display_name: Option<String>,
    pub service_tag: Option<String>,
    pub team: i8,
    pub xuid: u64,
    pub is_bot_or_left: bool,
    pub first_seen_tick: u32,
    pub action_ticks: u32,
    pub shots_fired: u32,
    pub jumps: u32,
}

impl FilmPlayerSummary {
    /// Prefers `display_name` when `gamertag` is empty or `/dev/null`.
    pub fn effective_name(&self) -> &str {
        if self.gamertag.is_empty() || self.gamertag == "/dev/null" {
            if let Some(dn) = self.display_name.as_deref().filter(|s| !s.is_empty()) {
                return dn;
            }
        }
        &self.gamertag
    }
}

/// Full telemetry and triggered-event report produced by [`replay_film_with_vms`].
#[derive(Debug, Clone, Serialize)]
pub struct FilmReplayReport {
    pub scenario_path: String,
    pub film_ticks_header: i32,
    pub tick_rate: u16,
    pub has_eof: bool,
    pub updates_replayed: u32,
    pub keyframes_seen: u32,
    pub valid_keyframes: u32,
    pub final_sim_tick: u32,
    pub live_objects_end: usize,
    pub live_players_end: usize,
    pub shots_fired: u32,
    pub incidents_triggered: usize,
    pub sounds_triggered: usize,
    pub effects_triggered: usize,
    pub forge_requests_applied: u32,
    pub queue_events_dispatched: u32,
    pub entity_creations: u32,
    pub entity_updates: u32,
    pub players: Vec<FilmPlayerSummary>,
    pub state_digest_sha256: String,
    pub events: Vec<FilmTimelineEvent>,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

fn sha256_hex(msg: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (msg.len() as u64) * 8;
    let mut padded = msg.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(hex, "{word:08x}");
    }
    hex
}

fn spawn_default_film_players(
    world: &mut SimulationWorld,
    doc: &SavedFilmDocument,
    extracted_players: &[SavedFilmPlayerInfo],
) {
    let mut slots = BTreeSet::new();
    for p in extracted_players {
        slots.insert(p.slot);
    }
    for rec in &doc.records {
        if let FilmStreamRecord::SimulationUpdate(upd) = rec {
            for (slot, _) in &upd.player_actions {
                slots.insert(*slot);
            }
        }
    }
    let team_by_slot: BTreeMap<u8, i8> = extracted_players
        .iter()
        .map(|p| (p.slot, p.team))
        .collect();
    for (idx, slot) in slots.into_iter().enumerate() {
        if world.find_player_by_slot(slot).is_some() {
            continue;
        }
        let team = team_by_slot
            .get(&slot)
            .copied()
            .filter(|&t| t >= 0)
            .unwrap_or((idx % 2) as i8);
        let x = if idx % 2 == 0 { 0.0 } else { 6.0 };
        let y = (idx / 2) as f32 * 3.0;
        let mut biped = SimObject::new(ObjectClass::Biped, 0x0001_0000 + u32::from(slot), [x, y, 0.5]);
        biped.team = team;
        biped.forward = if idx % 2 == 0 {
            [1.0, 0.0, 0.0]
        } else {
            [-1.0, 0.0, 0.0]
        };
        biped.weapon = Some(WeaponSlotState::assault_rifle(0x7765_6170, 0x7072_6f6a));
        let Some(unit_h) = world.spawn_object(biped) else {
            break;
        };
        let Some(player_h) = world.players.allocate(SimPlayer::new(Some(slot), team, unit_h)) else {
            break;
        };
        if let Some(u) = world.objects.get_mut(unit_h) {
            u.owner_player = Some(player_h);
        }
    }
}

fn compute_world_digest(world: &SimulationWorld, event_count: usize) -> String {
    let mut buf = Vec::with_capacity(256);
    buf.extend_from_slice(&world.tick.to_le_bytes());
    buf.extend_from_slice(&(event_count as u64).to_le_bytes());
    for (h, o) in world.objects.iter() {
        buf.extend_from_slice(&h.0.to_le_bytes());
        for v in o.position {
            buf.extend_from_slice(&v.to_bits().to_le_bytes());
        }
        for v in o.velocity {
            buf.extend_from_slice(&v.to_bits().to_le_bytes());
        }
        buf.extend_from_slice(&o.body_vitality.to_bits().to_le_bytes());
        buf.extend_from_slice(&o.shield_vitality.to_bits().to_le_bytes());
        buf.push(u8::from(o.alive));
    }
    for (h, p) in world.players.iter() {
        buf.extend_from_slice(&h.0.to_le_bytes());
        buf.extend_from_slice(&p.kills_in_life.to_le_bytes());
        buf.extend_from_slice(&p.multikill_count.to_le_bytes());
    }
    sha256_hex(&buf)
}

/// Replays a decoded `.film` inside [`SimulationWorld`] without external VMs.
pub fn replay_film_in_world(
    doc: &SavedFilmDocument,
    world: &mut SimulationWorld,
    cfg: &FilmReplayConfig,
) -> FilmReplayReport {
    replay_film_with_vms(doc, world, cfg, None, None)
}

/// Replays a decoded `.film` tick-by-tick inside [`SimulationWorld`], optionally stepping
/// a live HaloScript VM (`HsVm`) and Megalo VM (`MegaloVm`), and capturing every triggered event.
pub fn replay_film_with_vms(
    doc: &SavedFilmDocument,
    world: &mut SimulationWorld,
    cfg: &FilmReplayConfig,
    mut hs_vm: Option<&mut HsVm>,
    mut megalo_vm: Option<&mut MegaloVm>,
) -> FilmReplayReport {
    world.film.game_options_valid = true;
    world.film.game_options_flag0 = 0;
    world.film.game_options_flag1 = 1;
    world.film.mode = SavedFilmMode::LocalPlayback;
    world.film.film_subsystem_active = true;
    world.film.film_open_state = 0;
    world.film.paused_or_blocked = false;
    world.film.seeking = false;
    world.film.playback_gate_tick = -1;
    world.film_speed = clamp_playback_speed(cfg.playback_speed);
    if world.film_speed <= 0.0 {
        world.film_speed = 1.0;
    }
    world.film_speed_accumulator = 0.0;

    let extracted_players = doc.extract_players();
    if cfg.auto_spawn_players {
        spawn_default_film_players(world, doc, &extracted_players);
    }

    let codec = RawObjectTagCodec;
    let mut host = RecordingHost::default();
    let mut events = Vec::new();
    let mut updates_replayed = 0u32;
    let mut keyframes_seen = 0u32;
    let mut valid_keyframes = 0u32;
    let mut shots_fired = 0u32;
    let mut forge_requests_applied = 0u32;
    let mut queue_events_dispatched = 0u32;
    let mut entity_creations = 0u32;
    let mut entity_updates = 0u32;
    let mut action_stats: BTreeMap<u8, (u32, u32, u32)> = BTreeMap::new();
    let mut prev_incidents = 0usize;
    let mut prev_sounds = 0usize;
    let mut prev_effects = 0usize;

    for rec in &doc.records {
        match rec {
            FilmStreamRecord::GamestateHeader {
                tick,
                hash_valid,
                payload,
                ..
            } => {
                keyframes_seen += 1;
                if *hash_valid {
                    valid_keyframes += 1;
                }
                events.push(FilmTimelineEvent {
                    tick: *tick,
                    detail: FilmTimelineEventKind::KeyframeSnapshot {
                        hash_valid: *hash_valid,
                        payload_bytes: payload.len(),
                    },
                });
            }
            FilmStreamRecord::SimulationUpdate(upd) => {
                if cfg.max_ticks.is_some_and(|limit| updates_replayed >= limit) {
                    break;
                }
                updates_replayed += 1;
                let event_tick = world.tick.saturating_add(1);

                for (slot, act) in &upd.player_actions {
                    let fx = world.apply_player_action(*slot, act, &mut host);
                    let entry = action_stats.entry(*slot).or_insert((0, 0, 0));
                    entry.0 += 1;
                    if fx.fired_weapon {
                        shots_fired += 1;
                        entry.1 += 1;
                        events.push(FilmTimelineEvent {
                            tick: event_tick,
                            detail: FilmTimelineEventKind::PlayerFire { player_slot: *slot },
                        });
                    }
                    if fx.jumped {
                        entry.2 += 1;
                        events.push(FilmTimelineEvent {
                            tick: event_tick,
                            detail: FilmTimelineEventKind::PlayerJump { player_slot: *slot },
                        });
                    }
                }

                for elem in upd
                    .bookkeeping_queue
                    .iter()
                    .chain(upd.game_queue.iter())
                {
                    if elem.kind == SimulationQueueKind::EntityCreation as u8 {
                        entity_creations += 1;
                    } else if elem.kind == SimulationQueueKind::EntityUpdate as u8 {
                        entity_updates += 1;
                    }
                    match world.dispatch_film_queue_element(
                        elem,
                        &cfg.world_bounds,
                        &codec,
                        &mut host,
                    ) {
                        FilmQueueDispatchOutcome::ForgeEditorRequest {
                            request_type,
                            applied,
                            handle,
                        } => {
                            if applied {
                                forge_requests_applied += 1;
                            }
                            events.push(FilmTimelineEvent {
                                tick: event_tick,
                                detail: FilmTimelineEventKind::ForgeEditorRequest {
                                    request_type,
                                    applied,
                                    handle,
                                },
                            });
                        }
                        FilmQueueDispatchOutcome::SimulationEvent {
                            event_id,
                            event_name,
                            emitted_incident,
                        } => {
                            queue_events_dispatched += 1;
                            events.push(FilmTimelineEvent {
                                tick: event_tick,
                                detail: FilmTimelineEventKind::SimulationEvent {
                                    event_id,
                                    event_name: event_name.to_string(),
                                    emitted_incident,
                                },
                            });
                        }
                        FilmQueueDispatchOutcome::RecordedQueueElement { .. } => {}
                    }
                }

                world.step_with_vms(
                    &mut host,
                    hs_vm.as_deref_mut(),
                    megalo_vm.as_deref_mut(),
                );

                for (payload, sim_tick) in &host.incidents[prev_incidents..] {
                    events.push(FilmTimelineEvent {
                        tick: *sim_tick,
                        detail: FilmTimelineEventKind::Incident {
                            incident_id: payload.incident_string_id,
                            cause_player: payload.cause_player_index,
                            effect_player: payload.effect_player_index,
                            value: payload.value,
                        },
                    });
                }
                prev_incidents = host.incidents.len();

                for snd in &host.sounds[prev_sounds..] {
                    events.push(FilmTimelineEvent {
                        tick: world.tick,
                        detail: FilmTimelineEventKind::SoundImpulse {
                            sound_tag: snd.sound_tag,
                            replicated: snd.replicated_over_net,
                        },
                    });
                }
                prev_sounds = host.sounds.len();

                for fx in &host.effects[prev_effects..] {
                    events.push(FilmTimelineEvent {
                        tick: world.tick,
                        detail: FilmTimelineEventKind::EffectSpawn {
                            effect_tag: fx.effect_tag,
                        },
                    });
                }
                prev_effects = host.effects.len();
            }
            FilmStreamRecord::GamestateFooter { .. }
            | FilmStreamRecord::GamestateAuxBuffer { .. } => {}
        }
    }

    let mut players_by_slot: BTreeMap<u8, FilmPlayerSummary> = BTreeMap::new();
    for p in extracted_players {
        let (action_ticks, p_shots, p_jumps) = action_stats.get(&p.slot).copied().unwrap_or((0, 0, 0));
        players_by_slot.insert(
            p.slot,
            FilmPlayerSummary {
                slot: p.slot,
                gamertag: p.gamertag,
                display_name: p.display_name,
                service_tag: p.service_tag,
                team: p.team,
                xuid: p.xuid,
                is_bot_or_left: p.is_bot_or_left,
                first_seen_tick: p.first_seen_tick,
                action_ticks,
                shots_fired: p_shots,
                jumps: p_jumps,
            },
        );
    }
    for (slot, (action_ticks, p_shots, p_jumps)) in action_stats {
        players_by_slot.entry(slot).or_insert_with(|| FilmPlayerSummary {
            slot,
            gamertag: format!("slot_{slot}"),
            display_name: None,
            service_tag: None,
            team: -1,
            xuid: 0,
            is_bot_or_left: false,
            first_seen_tick: 1,
            action_ticks,
            shots_fired: p_shots,
            jumps: p_jumps,
        });
    }
    let players: Vec<FilmPlayerSummary> = players_by_slot.into_values().collect();

    let state_digest_sha256 = compute_world_digest(world, events.len());
    FilmReplayReport {
        scenario_path: doc.header.scenario_path.clone(),
        film_ticks_header: doc.header.length_in_ticks,
        tick_rate: doc.header.tick_rate,
        has_eof: doc.has_eof,
        updates_replayed,
        keyframes_seen,
        valid_keyframes,
        final_sim_tick: world.tick,
        live_objects_end: world.objects.len(),
        live_players_end: world.players.len(),
        shots_fired,
        incidents_triggered: host.incidents.len(),
        sounds_triggered: host.sounds.len(),
        effects_triggered: host.effects.len(),
        forge_requests_applied,
        queue_events_dispatched,
        entity_creations,
        entity_updates,
        players,
        state_digest_sha256,
        events,
    }
}

/// Builds a CU4-spec synthetic demo `.film` (`0x1f9b8` BLF header, Jenkins-hashed keyframe,
/// two-player movement & primary-trigger duel, Forge `PlaceObject` request in `game_queue`,
/// and `InsertSavedFilmMarker` simulation event) so callers can exercise `.film` playback
/// without an external captured film file.
pub fn build_synthetic_demo_film(ticks: u32, scenario_path: &str) -> Result<SavedFilmDocument> {
    let total_ticks = ticks.max(1);
    let mut records = Vec::with_capacity((total_ticks as usize) + 1);

    records.push(FilmStreamRecord::GamestateHeader {
        tick: 0,
        expected_hash: 0,
        hash_valid: true,
        payload: b"CU4_CLEANROOM_KEYFRAME_TICK_0".to_vec(),
    });

    let forge_bytes = EditorRequest::PlaceObject {
        player: Some(0),
        palette: 1,
        entry: 4,
        variant: 0,
        position: Vec3::new(3.0, 2.0, 0.5),
    }
    .encode_local_queue_0b(&WorldBounds::default(), &RawObjectTagCodec)?;

    for idx in 0..total_ticks {
        let tick = idx + 1;
        let p0 = PlayerAction {
            yaw: 0.0,
            pitch: 0.0,
            throttle: [if idx < 10 { 0.5 } else { 0.0 }, 0.0],
            primary_trigger: if idx >= 12 { 1.0 } else { 0.0 },
            control_flags: if idx == 2 { player_control_flag::JUMP } else { 0 },
            ..PlayerAction::default()
        };
        let p1 = PlayerAction {
            yaw: std::f32::consts::PI,
            pitch: 0.0,
            throttle: [0.0, if idx % 20 < 10 { 0.25 } else { -0.25 }],
            ..PlayerAction::default()
        };

        let mut game_queue = Vec::new();
        if tick == 30 {
            game_queue.push(SimulationQueueElement {
                kind: SimulationQueueKind::EditorRequest as u8,
                subtype_a: 0,
                subtype_b: 0,
                sequence: 1,
                payload: forge_bytes.clone(),
            });
        }
        if tick == 60 {
            game_queue.push(SimulationQueueElement {
                kind: SimulationQueueKind::SimulationEvent as u8,
                subtype_a: SimulationEventType::InsertSavedFilmMarker as u8,
                subtype_b: 0,
                sequence: 2,
                payload: tick.to_le_bytes().to_vec(),
            });
        }

        records.push(FilmStreamRecord::SimulationUpdate(SimulationUpdate {
            update_number: tick,
            flags: 0,
            player_actions: vec![(0, p0), (1, p1)],
            game_queue,
            ..SimulationUpdate::default()
        }));
    }

    Ok(SavedFilmDocument {
        header: SavedFilmHeader {
            duration_seconds: (total_ticks / 60).max(1),
            has_gamestate: true,
            length_in_ticks: total_ticks as i32,
            tick_rate: 60,
            scenario_path: scenario_path.to_string(),
            saved_film_mode: 1,
            saved_film_active: true,
            ..SavedFilmHeader::default()
        },
        records,
        has_eof: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::megalo::{
        MegaloAction, MegaloCompareOp, MegaloCondition, MegaloNumRef, MegaloTrigger,
        MegaloTriggerRole, TriggerExecutionMode,
    };
    use crate::sim_core::INCIDENT_KILL;
    use crate::survival::GameOptionsMode;

    #[test]
    fn replay_synthetic_demo_film_triggers_combat_forge_and_events_deterministically() {
        let doc = build_synthetic_demo_film(180, "levels\\multi\\bloodgulch\\bloodgulch").unwrap();
        let bytes = doc.encode().unwrap();
        let parsed = SavedFilmDocument::parse(&bytes).unwrap();

        let mut w1 = SimulationWorld::new(GameOptionsMode::Multiplayer, 0xC0DE_1170);
        let r1 = replay_film_in_world(&parsed, &mut w1, &FilmReplayConfig::default());

        let mut w2 = SimulationWorld::new(GameOptionsMode::Multiplayer, 0xC0DE_1170);
        let r2 = replay_film_in_world(&parsed, &mut w2, &FilmReplayConfig::default());

        assert_eq!(r1.state_digest_sha256, r2.state_digest_sha256);
        assert_eq!(r1.events, r2.events);
        assert_eq!(r1.updates_replayed, 180);
        assert_eq!(r1.keyframes_seen, 1);
        assert_eq!(r1.valid_keyframes, 1);
        assert!(r1.shots_fired >= 5, "expected shots_fired >= 5, got {}", r1.shots_fired);
        assert_eq!(r1.forge_requests_applied, 1);
        assert_eq!(r1.queue_events_dispatched, 1);
        assert!(
            r1.events.iter().any(|e| matches!(
                e.detail,
                FilmTimelineEventKind::Incident {
                    incident_id,
                    ..
                } if incident_id == INCIDENT_KILL
            )),
            "expected INCIDENT_KILL in timeline events: {:?}",
            r1.events
        );
        assert!(r1.events.iter().any(|e| matches!(
            &e.detail,
            FilmTimelineEventKind::SimulationEvent { event_name, .. }
                if event_name == "insert_saved_film_marker"
        )));
    }

    #[test]
    fn replay_film_steps_megalo_vm_triggers() {
        let doc = build_synthetic_demo_film(30, "levels\\multi\\zanzibar\\zanzibar").unwrap();
        let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 12345);
        let mut megalo = MegaloVm::default();
        megalo.triggers.push(MegaloTrigger {
            role: MegaloTriggerRole::MainTick,
            mode: TriggerExecutionMode::Normal,
            label_filter: None,
            conditions: vec![MegaloCondition::CompareNumeric {
                lhs: MegaloNumRef::Global(0),
                op: MegaloCompareOp::Equal,
                rhs: MegaloNumRef::Constant(0),
            }],
            actions: vec![MegaloAction::SetNumeric {
                dst: MegaloNumRef::Global(0),
                value: MegaloNumRef::Constant(42),
            }],
        });

        let report = replay_film_with_vms(
            &doc,
            &mut world,
            &FilmReplayConfig::default(),
            None,
            Some(&mut megalo),
        );
        assert_eq!(report.updates_replayed, 30);
        assert_eq!(megalo.global_nums[0], 42);
    }
}
