//! Tick-driven clean-room Blam simulation core (`SimulationWorld`) combining
//! CU4 datum tables, 60 Hz physics/gravity, deterministic LCG combat & medals,
//! AI actor placement & behavior masks, Forge editor requests & replication,
//! Saved Film playback gates, director/camera modes, and HaloScript threads.

use crate::ai::{AiBehaviorMask, AI_ACTOR_MAX_COUNT, AI_SQUAD_MAX_COUNT};
use crate::audio_fx::{should_replicate_sound_impulse, RumbleState, SoundEventKind};
use crate::camera::{CameraMode, DirectorMode};
use crate::chud::{
    map_perspective_mode, orthonormalize_basis, resolve_default_fov_radians,
    IncidentGlobalProperties, IncidentModeFlags, MedalBannerQueue, ObserverHostSnapshot,
    PlayerProfileConfig,
};
use crate::combat::{
    compute_damage_roll, evaluate_area_damage_candidates, ActiveProjectile, AreaDamageCandidate,
    BlamLcg, DamageEffectFlag, DamageRollInput, EquipmentLoadout, WeaponSlotState,
};
use crate::geometry::{
    CinematicState, CollisionWorld, DeviceGroupTable, DeviceState, KillVolumeBitset,
    MachineMotionState, PhantomLiftZone, SoftCeilingBarrier, SoftCeilingBitset, SoftCeilingKind,
    TriggerVolume,
};
use crate::haloscript::{
    parse_shell_determinism_prefix, HsExternHost, HsScriptType, HsStepOutcome, HsValue, HsVm,
    ShellDeterminismPrefix, DET_HS_THREAD_MAX,
};
use crate::megalo::{
    BlamIncidentPayload, MegaloObjectSnapshot, MegaloPlayerSnapshot, MegaloTriggerRole, MegaloVm,
    MegaloWorldBridge,
};
use crate::physics::{
    detect_sphere_sphere_contacts, local_to_world_velocity, solve_contacts,
    step_vehicle_suspension, ContactSolverConfig, PhysicsConstants, RigidBodyMaterial,
    RigidBodyState, VehiclePhysicsType, VehicleSuspensionSpec,
};
use crate::sandbox::{
    physics::{release_transition, resolve_physics_state, ReleaseOutcome},
    properties::BoundaryShapeType, EditorRequest, EntryDirtyMask, ForgeObjectProperties,
    LivePhysicsState, MapVariantReplicationTracker, ObjectTagCodec, PhysicsMode,
    SettlingList, Vec3, WorldBounds,
};
use crate::survival::{allows_ai_place_in_stock_cu4, GameOptionsMode, HAVOK_PROXIES_MAX_COUNT};
use crate::theater::{
    clamp_playback_speed, player_control_flag, PlayerAction, SavedFilmControlState,
    SavedFilmMode, SimulationQueueElement, SimulationQueueKind,
};
use crate::replication::SimulationEventType;
use crate::world::ObjectClass;

use super::{
    BlamHost, DataArray, DatumHandle, EffectSpawnEvent, ObjectSyncRecord, SoundImpulseEvent,
};

/// CU4 simulation tick rate (`TLS+0x98 + 6 = 60` Hz).
pub const SIM_TICK_RATE_HZ: u32 = 60;

/// Fixed timestep per simulation tick (`1 / 60` s).
pub const SIM_TICK_DT: f32 = 1.0 / (SIM_TICK_RATE_HZ as f32);

/// Incident string-id constants emitted by [`SimulationWorld::apply_damage`].
pub const INCIDENT_KILL: u32 = 0x0001_0001;
pub const INCIDENT_MULTIKILL: u32 = 0x0001_0002;
pub const INCIDENT_KILLING_SPREE: u32 = 0x0001_0003;

/// Medal indices pushed into [`MedalBannerQueue`] on multikill / spree.
pub const MEDAL_DOUBLE_KILL: i32 = 10;
pub const MEDAL_KILLING_SPREE: i32 = 20;

/// Live object datum inside `SimulationWorld::objects` (`"object"`, max 2,048).
#[derive(Debug, Clone)]
pub struct SimObject {
    pub class: ObjectClass,
    pub tag_handle: u32,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub velocity: [f32; 3],
    pub body_vitality: f32,
    pub body_max: f32,
    pub shield_vitality: f32,
    pub shield_max: f32,
    pub shield_recharge_delay_ticks: u32,
    pub shield_recharge_rate_per_sec: f32,
    pub ticks_since_damage: u32,
    pub team: i8,
    pub owner_player: Option<DatumHandle>,
    pub physics_mode: PhysicsMode,
    pub live_physics: LivePhysicsState,
    pub forge_held: bool,
    pub vehicle_physics: Option<VehiclePhysicsType>,
    pub vehicle_suspension: Option<VehicleSuspensionSpec>,
    pub vehicle_throttle: f32,
    pub vehicle_steer: f32,
    pub device_state: Option<DeviceState>,
    pub machine_motion: Option<MachineMotionState>,
    pub weapon: Option<WeaponSlotState>,
    pub equipment: Option<EquipmentLoadout>,
    pub mass: f32,
    pub bounding_radius: f32,
    pub material: RigidBodyMaterial,
    pub damageable: bool,
    pub forge_properties: ForgeObjectProperties,
    pub map_variant_entry: Option<usize>,
    pub hidden: bool,
    pub alive: bool,
}

impl SimObject {
    pub fn new(class: ObjectClass, tag_handle: u32, position: [f32; 3]) -> Self {
        let has_shields = matches!(class, ObjectClass::Biped | ObjectClass::Vehicle);
        Self {
            class,
            tag_handle,
            position,
            forward: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            velocity: [0.0; 3],
            body_vitality: 45.0,
            body_max: 45.0,
            shield_vitality: if has_shields { 70.0 } else { 0.0 },
            shield_max: if has_shields { 70.0 } else { 0.0 },
            shield_recharge_delay_ticks: 240, // 4.0 s at 60 Hz
            shield_recharge_rate_per_sec: 35.0,
            ticks_since_damage: 240,
            team: -1,
            owner_player: None,
            physics_mode: PhysicsMode::Normal,
            live_physics: LivePhysicsState::Normal,
            forge_held: false,
            vehicle_physics: None,
            vehicle_suspension: None,
            vehicle_throttle: 0.0,
            vehicle_steer: 0.0,
            device_state: matches!(
                class,
                ObjectClass::Terminal | ObjectClass::Machine | ObjectClass::Control
            )
            .then(DeviceState::default),
            machine_motion: None,
            weapon: None,
            equipment: None,
            mass: 1.0,
            bounding_radius: match class {
                ObjectClass::Vehicle => 2.0,
                ObjectClass::Giant => 5.0,
                _ => 0.5,
            },
            material: if matches!(class, ObjectClass::Biped) {
                RigidBodyMaterial::biped()
            } else {
                RigidBodyMaterial::default()
            },
            damageable: matches!(
                class,
                ObjectClass::Biped | ObjectClass::Vehicle | ObjectClass::Creature | ObjectClass::Crate
            ),
            forge_properties: ForgeObjectProperties::default(),
            map_variant_entry: None,
            hidden: false,
            alive: true,
        }
    }
}

/// Live player datum inside `SimulationWorld::players` (`"players"`, max 16).
#[derive(Debug, Clone)]
pub struct SimPlayer {
    pub local_slot: Option<u8>,
    pub team: i8,
    pub unit_handle: DatumHandle,
    pub director_mode: DirectorMode,
    pub camera_mode: CameraMode,
    pub profile: PlayerProfileConfig,
    pub kills_in_life: u32,
    pub multikill_count: u32,
    pub last_kill_tick: Option<u32>,
    pub medal_queue: MedalBannerQueue,
}

impl SimPlayer {
    pub fn new(local_slot: Option<u8>, team: i8, unit_handle: DatumHandle) -> Self {
        Self {
            local_slot,
            team,
            unit_handle,
            director_mode: DirectorMode::Game,
            camera_mode: CameraMode::FirstPerson,
            profile: PlayerProfileConfig {
                controller_index: local_slot.unwrap_or(0),
                ..Default::default()
            },
            kills_in_life: 0,
            multikill_count: 0,
            last_kill_tick: None,
            medal_queue: MedalBannerQueue::default(),
        }
    }
}

/// Live AI actor datum inside `SimulationWorld::actors` (`"actor"`, max 96).
#[derive(Debug, Clone)]
pub struct SimActor {
    pub unit_handle: DatumHandle,
    pub squad_index: u16,
    pub team: i8,
    pub behavior_mask: AiBehaviorMask,
    pub uses_havok_proxy: bool,
}

/// Staged AI squad datum inside `SimulationWorld::squads` (`"squad"`, max 512).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimSquad {
    pub name: String,
    pub cell_count: usize,
    pub initial_count: usize,
    pub spawned_actors: usize,
    pub team: i8,
    pub zone: Option<String>,
}

/// Blam engine generation/title being simulated by [`SimulationWorld`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum SimEngineProfile {
    #[default]
    CampaignEvolved = 0,
    Halo1Classic = 1,
    Halo1Mcc = 2,
    Halo2Classic = 3,
    Halo2Mcc = 4,
    Halo3Mcc = 5,
    Halo3OdstMcc = 6,
    HaloReachMcc = 7,
    Halo4Mcc = 8,
    Halo2AnniversaryMcc = 9,
}

impl SimEngineProfile {
    /// Canonical slug matching `blam_cache::ir::EngineProfile::source_slug`.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::CampaignEvolved => "campaign_evolved",
            Self::Halo1Classic => "halo1_classic",
            Self::Halo1Mcc => "halo1_mcc",
            Self::Halo2Classic => "halo2_classic",
            Self::Halo2Mcc => "halo2_mcc",
            Self::Halo3Mcc => "halo3_mcc",
            Self::Halo3OdstMcc => "halo3odst_mcc",
            Self::HaloReachMcc => "haloreach_mcc",
            Self::Halo4Mcc => "halo4_mcc",
            Self::Halo2AnniversaryMcc => "halo2a_mcc",
        }
    }
}

/// Simulation-relevant capability flags tracked per engine profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SimEngineCapabilities {
    pub supports_multi_bsp: bool,
    pub supports_instanced_geometry: bool,
    pub supports_decorators: bool,
    pub supports_jmad_codecs: bool,
    pub supports_play_zone_resources: bool,
    pub supports_phantom_lifts: bool,
    pub supports_soft_ceilings: bool,
}

/// Execution state of a deterministic HaloScript thread (`"det hs thread"`, max 320).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HsThreadState {
    Running,
    SleepingUntilTick(u32),
    Finished,
}

/// Live HaloScript thread scheduled by [`SimulationWorld`].
#[derive(Debug, Clone)]
pub struct HsScriptThread {
    pub script_type: HsScriptType,
    pub state: HsThreadState,
    pub pending_commands: Vec<String>,
}

/// Outcome of applying one [`PlayerAction`] frame to a [`SimulationWorld`] player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerActionEffects {
    pub unit_found: bool,
    pub fired_weapon: bool,
    pub jumped: bool,
    pub toggled_equipment: bool,
}

/// Outcome of dispatching one [`SimulationQueueElement`] from a `.film` update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilmQueueDispatchOutcome {
    ForgeEditorRequest {
        request_type: u16,
        applied: bool,
        handle: Option<u32>,
    },
    SimulationEvent {
        event_id: u8,
        event_name: &'static str,
        emitted_incident: bool,
    },
    RecordedQueueElement {
        kind: u8,
        subtype_a: u8,
        subtype_b: u8,
        payload_len: usize,
    },
}

/// Result returned by [`SimulationWorld::apply_damage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageOutcome {
    pub rolled_damage: f32,
    pub shield_damage: f32,
    pub body_damage: f32,
    pub target_killed: bool,
    pub awarded_multikill: bool,
    pub awarded_spree: bool,
}

/// Complete executable clean-room CU4 Blam simulation world.
#[derive(Debug)]
pub struct SimulationWorld {
    pub tick: u32,
    pub engine_profile: SimEngineProfile,
    pub engine_capabilities: SimEngineCapabilities,
    pub game_mode: GameOptionsMode,
    pub survival_active: bool,
    /// `game_options + 0x11` (`5` = networked host).
    pub network_protocol: u8,
    pub objects: DataArray<SimObject>,
    pub players: DataArray<SimPlayer>,
    pub actors: DataArray<SimActor>,
    pub squads: DataArray<SimSquad>,
    pub hs_threads: DataArray<HsScriptThread>,
    pub physics: PhysicsConstants,
    pub contact_solver_config: ContactSolverConfig,
    pub enable_rigid_body_contacts: bool,
    pub rumble: RumbleState,
    pub incident_props: IncidentGlobalProperties,
    pub rng: BlamLcg,
    pub film: SavedFilmControlState,
    pub film_speed: f32,
    pub film_speed_accumulator: f32,
    pub map_variant_tracker: MapVariantReplicationTracker,
    pub settling: SettlingList,
    pub havok_proxies_in_use: usize,
    pub stock_ai_gate_patched: bool,
    pub trigger_volumes: Vec<TriggerVolume>,
    pub safe_volume_indices: Vec<usize>,
    pub kill_volumes: KillVolumeBitset,
    pub soft_ceilings: SoftCeilingBitset,
    pub soft_ceiling_barriers: Vec<SoftCeilingBarrier>,
    pub lift_zones: Vec<PhantomLiftZone>,
    pub device_groups: DeviceGroupTable,
    pub cinematic: CinematicState,
    pub collision: CollisionWorld,
    /// Optional flat world-Z water plane (wu) applying Blam buoyancy and drag
    /// to submerged dynamic objects when set.
    pub water_plane_z: Option<f32>,
    pub projectiles: Vec<ActiveProjectile>,
    /// Scene handles stopped via `cinematic_stop` (`0x211a50`) awaiting flush to `BlamHost::on_cinematic_stop`.
    pub pending_stopped_cinematic_scenes: Vec<i32>,
    next_map_variant_slot: usize,
}

impl SimulationWorld {
    /// Creates a fresh simulation world with exact CU4 `'d@t@'` capacities and seeds.
    pub fn new(game_mode: GameOptionsMode, lcg_seed: u32) -> Self {
        Self {
            tick: 0,
            engine_profile: SimEngineProfile::default(),
            engine_capabilities: SimEngineCapabilities::default(),
            game_mode,
            survival_active: matches!(game_mode, GameOptionsMode::Survival),
            network_protocol: 5,
            objects: DataArray::new("object", 2048),
            players: DataArray::new("players", 16),
            actors: DataArray::new("actor", AI_ACTOR_MAX_COUNT),
            squads: DataArray::new("squad", AI_SQUAD_MAX_COUNT),
            hs_threads: DataArray::new("det hs thread", DET_HS_THREAD_MAX),
            physics: PhysicsConstants::default(),
            contact_solver_config: ContactSolverConfig::default(),
            enable_rigid_body_contacts: true,
            rumble: RumbleState::default(),
            incident_props: IncidentGlobalProperties::default(),
            rng: BlamLcg::new(lcg_seed),
            film: SavedFilmControlState {
                game_options_valid: true,
                game_options_flag0: u8::from(matches!(game_mode, GameOptionsMode::Survival)),
                game_options_flag1: 0,
                mode: SavedFilmMode::None,
                film_subsystem_active: false,
                film_open_state: -1,
                paused_or_blocked: false,
                seeking: false,
                current_tick: 0,
                playback_gate_tick: -1,
            },
            film_speed: 1.0,
            film_speed_accumulator: 0.0,
            map_variant_tracker: MapVariantReplicationTracker::default(),
            settling: SettlingList::default(),
            havok_proxies_in_use: 0,
            stock_ai_gate_patched: false,
            trigger_volumes: Vec::new(),
            safe_volume_indices: Vec::new(),
            kill_volumes: KillVolumeBitset::default(),
            soft_ceilings: SoftCeilingBitset::default(),
            soft_ceiling_barriers: Vec::new(),
            lift_zones: Vec::new(),
            device_groups: DeviceGroupTable::default(),
            cinematic: CinematicState::default(),
            collision: CollisionWorld::default(),
            water_plane_z: None,
            projectiles: Vec::new(),
            pending_stopped_cinematic_scenes: Vec::new(),
            next_map_variant_slot: 0,
        }
    }

    /// Registers a staged AI squad inside `"squad"` (`TLS+0x058`, max 512).
    pub fn register_squad(&mut self, squad: SimSquad) -> Option<DatumHandle> {
        self.squads.allocate(squad)
    }

    /// Returns `true` when `point` lies inside any trigger volume marked `is_safe`.
    pub fn is_point_in_safe_volume(&self, point: [f32; 3]) -> bool {
        self.safe_volume_indices.iter().any(|&idx| {
            self.trigger_volumes
                .get(idx)
                .is_some_and(|tv| tv.contains_point(point))
        })
    }

    /// Spawns a world object into `"object"` (`TLS+0x20`).
    pub fn spawn_object(&mut self, obj: SimObject) -> Option<DatumHandle> {
        self.objects.allocate(obj)
    }

    /// Deletes a world object by handle and frees any AI actor / Havok proxy bound to it.
    pub fn delete_object(&mut self, handle: DatumHandle) -> Option<SimObject> {
        let removed = self.objects.free(handle)?;
        self.release_actors_for_unit(handle);
        Some(removed)
    }

    /// Deletes an AI actor by handle and releases its `havok proxies` budget slot if held.
    pub fn delete_actor(&mut self, handle: DatumHandle) -> Option<SimActor> {
        let actor = self.actors.free(handle)?;
        if actor.uses_havok_proxy {
            self.havok_proxies_in_use = self.havok_proxies_in_use.saturating_sub(1);
        }
        Some(actor)
    }

    /// Releases any AI actors bound to `unit_handle` (freeing their Havok proxy slots).
    fn release_actors_for_unit(&mut self, unit_handle: DatumHandle) {
        let bound: Vec<DatumHandle> = self
            .actors
            .iter()
            .filter_map(|(h, a)| (a.unit_handle == unit_handle).then_some(h))
            .collect();
        for actor_handle in bound {
            let _ = self.delete_actor(actor_handle);
        }
    }

    /// Spawns a player into `"players"` (`TLS+0x30`) and binds ownership on `unit_handle`.
    pub fn spawn_player(
        &mut self,
        local_slot: Option<u8>,
        team: i8,
        unit_handle: DatumHandle,
    ) -> Option<DatumHandle> {
        let player_handle = self
            .players
            .allocate(SimPlayer::new(local_slot, team, unit_handle))?;
        if let Some(unit) = self.objects.get_mut(unit_handle) {
            unit.team = team;
            unit.owner_player = Some(player_handle);
        }
        Some(player_handle)
    }

    /// Spawns an AI actor enforcing CU4's `0xfd810` mode gate, 96-actor cap, and 16-`havok proxies` cap.
    pub fn spawn_actor(
        &mut self,
        unit_handle: DatumHandle,
        squad_index: u16,
        team: i8,
        behavior_mask: AiBehaviorMask,
        uses_havok_proxy: bool,
    ) -> Option<DatumHandle> {
        if !self.stock_ai_gate_patched
            && !allows_ai_place_in_stock_cu4(
                self.game_mode,
                self.film.game_options_flag0,
                self.film.game_options_flag1,
            )
        {
            return None;
        }
        if uses_havok_proxy && self.havok_proxies_in_use >= HAVOK_PROXIES_MAX_COUNT {
            return None;
        }
        let handle = self.actors.allocate(SimActor {
            unit_handle,
            squad_index,
            team,
            behavior_mask,
            uses_havok_proxy,
        })?;
        if uses_havok_proxy {
            self.havok_proxies_in_use += 1;
        }
        if let Some(unit) = self.objects.get_mut(unit_handle) {
            unit.team = team;
        }
        Some(handle)
    }

    /// Applies `object_set_velocity(handle, fwd, left, up)` (`dll+0x663b90`).
    pub fn object_set_velocity(
        &mut self,
        handle: DatumHandle,
        local_fwd: f32,
        local_left: f32,
        local_up: f32,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(handle) else {
            return false;
        };
        obj.velocity =
            local_to_world_velocity(obj.forward, obj.up, local_fwd, local_left, local_up);
        true
    }

    /// Transitions a player's director & camera mode (`c_director::set_camera_mode`).
    pub fn set_player_camera(
        &mut self,
        player: DatumHandle,
        director: DirectorMode,
        camera: CameraMode,
    ) -> bool {
        let Some(p) = self.players.get_mut(player) else {
            return false;
        };
        p.director_mode = director;
        p.camera_mode = camera;
        true
    }

    /// Applies deterministic LCG damage (`0x5b8cb0`) with `jpt!` flag enforcement,
    /// shield/body split, kill/multikill/spree evaluation, unconditional `Host[23]->slot_4`
    /// incident delivery (`0x406560`), mode-gated 4-slot medal FIFO push, and audio impulse.
    pub fn apply_damage(
        &mut self,
        target: DatumHandle,
        attacker_player: Option<DatumHandle>,
        input: &DamageRollInput,
        jpt_flags: u16,
        host: &mut impl BlamHost,
    ) -> Option<DamageOutcome> {
        let attacker_team = attacker_player
            .and_then(|p| self.players.get(p))
            .map(|p| p.team)
            .unwrap_or(-1);
        let attacker_unit = attacker_player
            .and_then(|p| self.players.get(p))
            .map(|p| p.unit_handle)
            .unwrap_or(DatumHandle::NONE);

        let rolled_damage = compute_damage_roll(input, &mut self.rng);
        let obj = self.objects.get_mut(target)?;
        if !obj.alive || !obj.damageable || obj.equipment.is_some_and(|e| e.blocks_damage()) {
            return Some(DamageOutcome {
                rolled_damage,
                shield_damage: 0.0,
                body_damage: 0.0,
                target_killed: false,
                awarded_multikill: false,
                awarded_spree: false,
            });
        }

        // Flag gates (DoesNotHurtOwner, DoesNotHurtFriends)
        if (jpt_flags & DamageEffectFlag::DoesNotHurtOwner.mask()) != 0
            && attacker_player.is_some()
            && obj.owner_player == attacker_player
        {
            return Some(DamageOutcome {
                rolled_damage,
                shield_damage: 0.0,
                body_damage: 0.0,
                target_killed: false,
                awarded_multikill: false,
                awarded_spree: false,
            });
        }
        if (jpt_flags & DamageEffectFlag::DoesNotHurtFriends.mask()) != 0
            && attacker_team >= 0
            && obj.team == attacker_team
        {
            return Some(DamageOutcome {
                rolled_damage,
                shield_damage: 0.0,
                body_damage: 0.0,
                target_killed: false,
                awarded_multikill: false,
                awarded_spree: false,
            });
        }

        let only_shields = (jpt_flags & DamageEffectFlag::OnlyHurtsShields.mask()) != 0;
        let skips_shields = (jpt_flags & DamageEffectFlag::SkipsShields.mask()) != 0;

        let mut remaining = rolled_damage.max(0.0);
        let mut shield_damage = 0.0;
        let mut body_damage = 0.0;

        if !skips_shields && obj.shield_vitality > 0.0 {
            shield_damage = remaining.min(obj.shield_vitality);
            obj.shield_vitality -= shield_damage;
            remaining -= shield_damage;
        }
        if !only_shields && remaining > 0.0 {
            body_damage = remaining.min(obj.body_vitality);
            obj.body_vitality -= body_damage;
        }
        obj.ticks_since_damage = 0;

        let target_killed = obj.body_vitality <= 0.0;
        let victim_player = obj.owner_player;
        let victim_team = obj.team;
        let victim_pos = obj.position;
        if target_killed {
            obj.alive = false;
        }

        let mut awarded_multikill = false;
        let mut awarded_spree = false;

        if target_killed {
            // Free any AI actor / Havok proxy bound to the killed unit
            self.release_actors_for_unit(target);

            // Emit death effect + impulse sound
            host.on_effect_spawn(EffectSpawnEvent {
                effect_tag: 0x0000_0001,
                position: victim_pos,
                parent_handle: target,
            });
            host.on_sound_impulse(SoundImpulseEvent {
                sound_tag: 0x0000_0001,
                kind: SoundEventKind::ObjectAttached,
                object_handle: target,
                position: victim_pos,
                scale: 1.0,
                replicated_over_net: should_replicate_sound_impulse(
                    self.network_protocol,
                    self.film.mode as u8,
                ),
            });

            if let Some(ap_handle) = attacker_player {
                let is_suicide = victim_player == Some(ap_handle);
                let is_betrayal = attacker_team >= 0 && victim_team == attacker_team;
                if !is_suicide && !is_betrayal {
                    let window_secs = match self.game_mode {
                        GameOptionsMode::Multiplayer => {
                            self.incident_props.mp_multikill_window_secs
                        }
                        GameOptionsMode::Campaign | GameOptionsMode::Survival => {
                            self.incident_props.campaign_firefight_multikill_window_secs
                        }
                    };
                    let window_ticks = (window_secs * SIM_TICK_RATE_HZ as f32).round() as u32;
                    let now = self.tick;
                    let mp_or_ff = IncidentModeFlags(
                        IncidentModeFlags::MULTIPLAYER | IncidentModeFlags::SURVIVAL,
                    );
                    let medals_allowed = mp_or_ff.allows_mode(self.game_mode, self.survival_active);

                    if let Some(ap) = self.players.get_mut(ap_handle) {
                        ap.kills_in_life += 1;
                        if let Some(prev) = ap.last_kill_tick {
                            if now.saturating_sub(prev) <= window_ticks {
                                ap.multikill_count += 1;
                            } else {
                                ap.multikill_count = 1;
                            }
                        } else {
                            ap.multikill_count = 1;
                        }
                        ap.last_kill_tick = Some(now);

                        let base_payload = BlamIncidentPayload {
                            incident_string_id: INCIDENT_KILL,
                            cause_player_index: ap_handle.index() as i32,
                            cause_object_handle: attacker_unit.0,
                            effect_player_index: victim_player
                                .map(|v| v.index() as i32)
                                .unwrap_or(-1),
                            effect_object_handle: target.0,
                            value: ap.kills_in_life as i32,
                            flags: 0,
                            cause_team: attacker_team as u8,
                            effect_team: victim_team as u8,
                        };
                        // Unconditional UE5 delivery via Host[23]->slot_4 (0x406560)
                        host.on_incident(base_payload, now);

                        if ap.multikill_count >= 2 {
                            awarded_multikill = true;
                            host.on_incident(
                                BlamIncidentPayload {
                                    incident_string_id: INCIDENT_MULTIKILL,
                                    value: ap.multikill_count as i32,
                                    ..base_payload
                                },
                                now,
                            );
                            if medals_allowed {
                                ap.medal_queue
                                    .push(MEDAL_DOUBLE_KILL, now, SIM_TICK_RATE_HZ);
                            }
                        }
                        if ap.kills_in_life == 5 {
                            awarded_spree = true;
                            host.on_incident(
                                BlamIncidentPayload {
                                    incident_string_id: INCIDENT_KILLING_SPREE,
                                    value: 5,
                                    ..base_payload
                                },
                                now,
                            );
                            if medals_allowed {
                                ap.medal_queue
                                    .push(MEDAL_KILLING_SPREE, now, SIM_TICK_RATE_HZ);
                            }
                        }
                    }
                }
            }
        }

        Some(DamageOutcome {
            rolled_damage,
            shield_damage,
            body_damage,
            target_killed,
            awarded_multikill,
            awarded_spree,
        })
    }

    /// Fires `shooter_unit`'s equipped [`WeaponSlotState`] along `direction`,
    /// spawning an [`ActiveProjectile`] and emitting a replicated weapon fire sound.
    pub fn fire_weapon(
        &mut self,
        shooter_unit: DatumHandle,
        direction: [f32; 3],
        host: &mut impl BlamHost,
    ) -> bool {
        let len_sq = direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2];
        if !len_sq.is_finite() || len_sq <= 1e-12 {
            return false;
        }
        let inv_len = 1.0 / len_sq.sqrt();
        let dir = [
            direction[0] * inv_len,
            direction[1] * inv_len,
            direction[2] * inv_len,
        ];
        let Some(shooter) = self.objects.get_mut(shooter_unit) else {
            return false;
        };
        if !shooter.alive {
            return false;
        }
        let Some(weapon) = shooter.weapon.as_mut() else {
            return false;
        };
        if !weapon.try_fire() {
            return false;
        }
        let proj = ActiveProjectile {
            projectile_tag: weapon.projectile_tag,
            owner_player_handle: shooter.owner_player.map(|h| h.0),
            owner_unit_handle: shooter_unit.0,
            team: shooter.team,
            position: shooter.position,
            velocity: [
                dir[0] * weapon.projectile_speed,
                dir[1] * weapon.projectile_speed,
                dir[2] * weapon.projectile_speed,
            ],
            gravity_scale: weapon.projectile_gravity_scale,
            collision_radius: 0.15,
            age_ticks: 0,
            max_ticks: weapon.projectile_max_ticks,
            detonate_on_expire: weapon.detonate_on_expire,
            splash_inner_radius: weapon.splash_inner_radius,
            splash_outer_radius: weapon.splash_outer_radius,
            damage: weapon.damage,
            jpt_flags: weapon.jpt_flags,
        };
        let pos = shooter.position;
        let wtag = weapon.weapon_tag;
        self.projectiles.push(proj);
        host.on_sound_impulse(SoundImpulseEvent {
            sound_tag: wtag,
            kind: SoundEventKind::ObjectAttached,
            object_handle: shooter_unit,
            position: pos,
            scale: 1.0,
            replicated_over_net: should_replicate_sound_impulse(
                self.network_protocol,
                self.film.mode as u8,
            ),
        });
        true
    }

    /// Evaluates CU4's 64-object bounding-sphere area-damage search (`docs/engine_area_damage.md`)
    /// at `origin` and applies falloff-scaled deterministic damage to every hit target.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_area_damage(
        &mut self,
        origin: [f32; 3],
        inner_radius: f32,
        outer_radius: f32,
        attacker_player: Option<DatumHandle>,
        base_damage: &DamageRollInput,
        jpt_flags: u16,
        host: &mut impl BlamHost,
    ) -> Vec<(DatumHandle, DamageOutcome)> {
        let candidates: Vec<AreaDamageCandidate> = self
            .objects
            .iter()
            .filter(|(_, o)| o.alive && !o.hidden)
            .map(|(h, o)| AreaDamageCandidate {
                handle: h.0,
                position: o.position,
                bounding_radius: o.bounding_radius,
                damageable: o.damageable,
            })
            .collect();
        let hits = evaluate_area_damage_candidates(origin, inner_radius, outer_radius, &candidates);
        let mut outcomes = Vec::with_capacity(hits.len());
        let check_los = !self.collision.is_empty();
        for hit in hits {
            let h = DatumHandle(hit.handle);
            if check_los {
                if let Some(obj) = self.objects.get(h) {
                    if !self.collision.has_line_of_sight(origin, obj.position) {
                        continue;
                    }
                }
            }
            let mut scaled = *base_damage;
            scaled.damage_scale *= hit.falloff_scale;
            if let Some(out) = self.apply_damage(h, attacker_player, &scaled, jpt_flags, host) {
                outcomes.push((h, out));
            }
        }
        outcomes
    }

    /// Executes a typed Forge [`EditorRequest`] against live objects, resolving
    /// exact `0x2fe9f0` [`LivePhysicsState`], updating [`SettlingList`], and
    /// marking dirty bits in [`MapVariantReplicationTracker`] (`0x4d1b70`).
    pub fn execute_editor_request(&mut self, request: &EditorRequest) -> Option<DatumHandle> {
        match *request {
            EditorRequest::PlaceObject {
                palette,
                entry,
                variant,
                position,
                ..
            } => {
                let tag_handle =
                    ((palette as u32) << 16) | ((entry as u32) << 8) | (variant as u32);
                let mut obj = SimObject::new(
                    ObjectClass::Crate,
                    tag_handle,
                    [position.x, position.y, position.z],
                );
                let slot = self.next_map_variant_slot;
                if slot >= crate::sandbox::MAX_MAP_VARIANT_ENTRIES {
                    return None;
                }
                obj.map_variant_entry = Some(slot);
                let handle = self.spawn_object(obj)?;
                self.next_map_variant_slot += 1;
                let _ = self
                    .map_variant_tracker
                    .mark_dirty(slot, EntryDirtyMask::ALL);
                Some(handle)
            }
            EditorRequest::DeleteObject { object, .. } => {
                let h = DatumHandle(object);
                self.settling.remove(object);
                if let Some(obj) = self.delete_object(h) {
                    if let Some(slot) = obj.map_variant_entry {
                        let _ = self
                            .map_variant_tracker
                            .mark_dirty(slot, EntryDirtyMask::ALL);
                    }
                    Some(h)
                } else {
                    None
                }
            }
            EditorRequest::SetProperties {
                object,
                properties,
                ..
            } => {
                let h = DatumHandle(object);
                let obj = self.objects.get_mut(h)?;
                obj.forge_properties = properties;
                obj.physics_mode = properties.flags_typed().physics_mode();
                if obj.physics_mode != PhysicsMode::Normal {
                    self.settling.remove(object);
                }
                let is_settling = self.settling.contains(object);
                obj.live_physics = resolve_physics_state(
                    obj.map_variant_entry.is_some(),
                    properties.flags_typed(),
                    obj.forge_held,
                    is_settling,
                );
                if let Some(slot) = obj.map_variant_entry {
                    let _ = self
                        .map_variant_tracker
                        .mark_dirty(slot, EntryDirtyMask::IDENTITY_AND_PROPS);
                }
                Some(h)
            }
            EditorRequest::GrabObject { object, .. } => {
                let h = DatumHandle(object);
                let obj = self.objects.get_mut(h)?;
                obj.forge_held = true;
                self.settling.remove(object);
                obj.live_physics = resolve_physics_state(
                    obj.map_variant_entry.is_some(),
                    obj.forge_properties.flags_typed(),
                    true,
                    false,
                );
                obj.velocity = [0.0; 3];
                Some(h)
            }
            EditorRequest::ReleaseObject {
                object,
                freeze_fixed,
                ..
            } => {
                let h = DatumHandle(object);
                let obj = self.objects.get_mut(h)?;
                obj.forge_held = false;
                let prev_flags = obj.forge_properties.flags_typed();
                let mut dirty = EntryDirtyMask::TRANSFORM;
                match release_transition(prev_flags, freeze_fixed, false) {
                    ReleaseOutcome::Frozen(new_flags) => {
                        obj.forge_properties.set_flags(new_flags);
                        obj.physics_mode = new_flags.physics_mode();
                        self.settling.remove(object);
                        obj.live_physics = resolve_physics_state(
                            obj.map_variant_entry.is_some(),
                            new_flags,
                            false,
                            false,
                        );
                        if new_flags != prev_flags {
                            dirty = EntryDirtyMask(
                                EntryDirtyMask::IDENTITY_AND_PROPS.0 | EntryDirtyMask::TRANSFORM.0,
                            );
                        }
                    }
                    ReleaseOutcome::ReleasedToSettle(new_flags) => {
                        obj.forge_properties.set_flags(new_flags);
                        obj.physics_mode = new_flags.physics_mode();
                        let _ = self.settling.push(
                            object,
                            Vec3::new(obj.position[0], obj.position[1], obj.position[2]),
                        );
                        let is_settling = self.settling.contains(object);
                        obj.live_physics = resolve_physics_state(
                            obj.map_variant_entry.is_some(),
                            new_flags,
                            false,
                            is_settling,
                        );
                    }
                    ReleaseOutcome::DeleteForbidden => {
                        self.settling.remove(object);
                        let _ = self.delete_object(h);
                        return Some(h);
                    }
                }
                if let Some(slot) = obj.map_variant_entry {
                    let _ = self.map_variant_tracker.mark_dirty(slot, dirty);
                }
                Some(h)
            }
            EditorRequest::SetHeldTransform {
                object,
                basis,
                position,
                ..
            } => {
                let h = DatumHandle(object);
                let obj = self.objects.get_mut(h)?;
                obj.position = [position.x, position.y, position.z];
                obj.forward = [basis.forward.x, basis.forward.y, basis.forward.z];
                obj.up = [basis.up.x, basis.up.y, basis.up.z];
                if let Some(slot) = obj.map_variant_entry {
                    let _ = self
                        .map_variant_tracker
                        .mark_dirty(slot, EntryDirtyMask::TRANSFORM);
                }
                Some(h)
            }
            EditorRequest::DuplicateObject {
                source_object,
                position,
                ..
            } => {
                if !self.settling.allows_duplication() {
                    return None;
                }
                let slot = self.next_map_variant_slot;
                if slot >= crate::sandbox::MAX_MAP_VARIANT_ENTRIES {
                    return None;
                }
                let mut dup = self.objects.get(DatumHandle(source_object))?.clone();
                dup.position = [position.x, position.y, position.z];
                dup.velocity = [0.0; 3];
                dup.forge_held = false;
                dup.map_variant_entry = Some(slot);
                dup.live_physics = resolve_physics_state(
                    true,
                    dup.forge_properties.flags_typed(),
                    false,
                    false,
                );
                let handle = self.spawn_object(dup)?;
                self.next_map_variant_slot += 1;
                let _ = self
                    .map_variant_tracker
                    .mark_dirty(slot, EntryDirtyMask::ALL);
                Some(handle)
            }
            _ => None,
        }
    }

    /// Spawns a deterministic HaloScript thread scheduled to execute `commands`
    /// after `initial_sleep_ticks`.
    pub fn spawn_hs_thread(
        &mut self,
        script_type: HsScriptType,
        initial_sleep_ticks: u32,
        commands: Vec<String>,
    ) -> Option<DatumHandle> {
        let state = if initial_sleep_ticks == 0 {
            HsThreadState::Running
        } else {
            HsThreadState::SleepingUntilTick(self.tick.saturating_add(initial_sleep_ticks))
        };
        self.hs_threads.allocate(HsScriptThread {
            script_type,
            state,
            pending_commands: commands,
        })
    }

    /// Executes a Blam console/HaloScript command string (handling `"determinize "`
    /// prefix via [`parse_shell_determinism_prefix`]). Returns `true` if recognized.
    pub fn execute_shell_command(&mut self, command: &str) -> bool {
        let (_, body) = parse_shell_determinism_prefix(command);
        let trimmed = body.trim().trim_start_matches('(').trim_end_matches(')').trim();
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let Some(&verb) = parts.first() else {
            return false;
        };
        match verb {
            "physics_constants_reset" => {
                self.physics = PhysicsConstants::default();
                true
            }
            "physics_set_gravity" => {
                if let Some(scale) = parts.get(1).and_then(|s| s.parse::<f32>().ok()) {
                    self.physics.set_gravity_scale(scale);
                    true
                } else {
                    false
                }
            }
            "input_suppress_rumble" => {
                if let Some(arg) = parts.get(1) {
                    self.rumble.global_suppressed = matches!(*arg, "1" | "true");
                    true
                } else {
                    false
                }
            }
            "saved_film_set_playback_game_speed" | "saved_film_set_playback_speed" => {
                if let Some(spd) = parts.get(1).and_then(|s| s.parse::<f32>().ok()) {
                    self.film_speed = clamp_playback_speed(spd);
                    true
                } else {
                    false
                }
            }
            "saved_film_toggle_pause" => {
                if self.film.mode.is_playback() {
                    self.film.paused_or_blocked = !self.film.paused_or_blocked;
                    true
                } else {
                    false
                }
            }
            "player_invert_look_y" => {
                let mode = self.film.mode as u8;
                if let Some((_, p)) = self.players.iter_mut().next() {
                    p.profile.toggle_invert_look_y(mode)
                } else {
                    false
                }
            }
            "player_invert_look_x" => {
                let mode = self.film.mode as u8;
                if let Some((_, p)) = self.players.iter_mut().next() {
                    p.profile.toggle_invert_look_x(mode)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Executes one CU4 simulation frame without external HaloScript/Megalo VMs.
    pub fn step(&mut self, host: &mut impl BlamHost) {
        self.step_with_vms(host, None, None);
    }

    /// Executes one CU4 simulation frame (`0x1af6e0` → `0x1af290`), optionally
    /// advancing a live cooperative [`HsVm`] and executable [`MegaloVm`]:
    /// 1. Honors Saved Film playback pause/speed gates (including `3.0x` multi-tick).
    /// 2. Advances simple `hs_threads`, cooperative `HsVm` threads, and `MegaloVm` triggers.
    /// 3. Steps powered `DeviceState` transitions and checks enabled kill volumes.
    /// 4. Integrates 60 Hz gravity & velocity on live dynamic objects and shield recharge.
    /// 5. Expires CHUD medal FIFO banners.
    /// 6. Publishes `Host[29]` object sync records, `Host[21]` `0x50`-byte observer snapshots,
    ///    and calls `Host[23]` `on_effects_flush()`.
    pub fn step_with_vms(
        &mut self,
        host: &mut impl BlamHost,
        mut hs_vm: Option<&mut HsVm>,
        mut megalo_vm: Option<&mut MegaloVm>,
    ) {
        let ticks_to_advance: u32 = if self.film.mode.is_playback() {
            if !self.film.is_playback_controllable() || self.film_speed <= 0.0 {
                0
            } else {
                self.film_speed_accumulator += self.film_speed;
                let mut count = 0u32;
                while self.film_speed_accumulator >= 1.0 {
                    self.film_speed_accumulator -= 1.0;
                    count += 1;
                }
                count
            }
        } else {
            1
        };

        if ticks_to_advance == 0 {
            host.on_tick_begin(self.tick);
        }

        for _ in 0..ticks_to_advance {
            self.tick = self.tick.saturating_add(1);
            if self.film.mode.is_active() {
                self.film.current_tick = self.tick as i32;
            }
            host.on_tick_begin(self.tick);

            // 1. Step legacy shell HS threads + cooperative HsVm threads
            let now = self.tick;
            let mut due_cmds: Vec<String> = Vec::new();
            for (_, thread) in self.hs_threads.iter_mut() {
                match thread.state {
                    HsThreadState::SleepingUntilTick(wake) if now >= wake => {
                        thread.state = HsThreadState::Running;
                    }
                    _ => {}
                }
                if thread.state == HsThreadState::Running {
                    if !thread.pending_commands.is_empty() {
                        due_cmds.push(thread.pending_commands.remove(0));
                    }
                    if thread.pending_commands.is_empty() {
                        thread.state = HsThreadState::Finished;
                    }
                }
            }
            for cmd in due_cmds {
                let _ = self.execute_shell_command(&cmd);
            }
            if let Some(vm) = hs_vm.as_deref_mut() {
                vm.step_threads(now, self);
            }

            // 2. Step Megalo VM main-tick triggers
            if let Some(mvm) = megalo_vm.as_deref_mut() {
                let mut bridge = WorldMegaloBridge {
                    world: self,
                    host,
                    hs_vm: hs_vm.as_deref_mut(),
                };
                mvm.step_role(MegaloTriggerRole::MainTick, SIM_TICK_DT, &mut bridge);
            }

            // 3. Step weapons, equipment, powered/automatic devices, turning machines,
            //    lift phantom zones, 60 Hz physics + soft ceilings + shield recharge
            let g = self.physics.gravity;
            let vf = self.physics.velocity_frame;
            let unit_positions: Vec<[f32; 3]> = self
                .objects
                .iter()
                .filter(|(_, o)| o.alive && o.class.is_unit())
                .map(|(_, o)| o.position)
                .collect();
            let device_groups_ref = &self.device_groups;
            let collision_ref = &self.collision;
            let lift_zones_ref = &self.lift_zones;
            let halo2_lifts = matches!(
                self.engine_profile,
                SimEngineProfile::Halo2Classic | SimEngineProfile::Halo2Mcc
            );
            let soft_ceilings_ref = &self.soft_ceilings;
            let soft_barriers_ref = &self.soft_ceiling_barriers;
            let water_z = self.water_plane_z;
            let water_density = if self.physics.water_density.is_finite() {
                self.physics.water_density.max(0.0)
            } else {
                1.0
            };
            for (_, obj) in self.objects.iter_mut() {
                let mut thrust_z = 0.0f32;
                if obj.alive {
                    if let Some(w) = obj.weapon.as_mut() {
                        w.step(SIM_TICK_DT);
                    }
                    if let Some(eq) = obj.equipment.as_mut() {
                        eq.step(SIM_TICK_DT);
                        thrust_z = eq.jetpack_thrust(g);
                    }
                }
                if let Some(dev) = obj.device_state.as_mut() {
                    if dev.operates_automatically
                        && dev.position_group.is_none()
                        && dev.automatic_radius.is_finite()
                        && dev.automatic_radius > 0.0
                    {
                        let r_sq = dev.automatic_radius * dev.automatic_radius;
                        let triggered = unit_positions.iter().any(|up| {
                            let dx = up[0] - obj.position[0];
                            let dy = up[1] - obj.position[1];
                            let dz = up[2] - obj.position[2];
                            dx * dx + dy * dy + dz * dz <= r_sq
                        });
                        dev.target_position = if triggered { 1.0 } else { 0.0 };
                    }
                    dev.step(device_groups_ref, SIM_TICK_DT);
                }
                if let Some(motion) = obj.machine_motion.as_mut() {
                    let (fwd, up) = motion.step(SIM_TICK_DT);
                    obj.forward = fwd;
                    obj.up = up;
                }
                if matches!(obj.live_physics, LivePhysicsState::Normal) {
                    let mut negate_gravity = false;
                    if obj.alive && !lift_zones_ref.is_empty() {
                        for lift in lift_zones_ref {
                            if lift.contains_point(obj.position) {
                                negate_gravity |= lift.negates_gravity;
                                obj.velocity = lift.apply_lift_pairs(
                                    obj.position, obj.velocity, SIM_TICK_DT, halo2_lifts,
                                );
                            }
                        }
                    }
                    let eff_g = if negate_gravity { 0.0 } else { g };
                    if let (true, Some(spec)) = (obj.alive, obj.vehicle_suspension.as_ref()) {
                        let res = step_vehicle_suspension(
                            obj.position,
                            obj.forward,
                            obj.velocity,
                            vf,
                            obj.vehicle_throttle,
                            obj.vehicle_steer,
                            spec,
                            collision_ref,
                            eff_g,
                            SIM_TICK_DT,
                        );
                        obj.position = res.position;
                        obj.forward = res.forward;
                        obj.velocity = res.velocity;
                    } else {
                        obj.velocity[2] += (thrust_z - eff_g) * SIM_TICK_DT;
                        if let Some(wz) = water_z {
                            if obj.position[2] < wz {
                                let sub = ((wz - obj.position[2]) / 0.6).clamp(0.0, 1.0);
                                let buoyancy_accel = eff_g * 1.15 * water_density * sub;
                                obj.velocity[2] += buoyancy_accel * SIM_TICK_DT;
                                let drag = (1.0 - 2.5 * water_density * sub * SIM_TICK_DT).clamp(0.1, 1.0);
                                obj.velocity[0] *= drag;
                                obj.velocity[1] *= drag;
                                obj.velocity[2] *= drag;
                            }
                        }
                        obj.position[0] += (obj.velocity[0] + vf[0]) * SIM_TICK_DT;
                        obj.position[1] += (obj.velocity[1] + vf[1]) * SIM_TICK_DT;
                        obj.position[2] += (obj.velocity[2] + vf[2]) * SIM_TICK_DT;
                        if !collision_ref.is_empty() {
                            let contact_radius = obj
                                .vehicle_suspension
                                .as_ref()
                                .map(|s| s.hull_radius)
                                .filter(|r| r.is_finite() && *r > 0.0)
                                .unwrap_or(obj.bounding_radius);
                            let (resolved, grounded) =
                                collision_ref.resolve_sphere_contacts(obj.position, contact_radius);
                            if resolved.iter().all(|v| v.is_finite()) {
                                obj.position = resolved;
                            }
                            if grounded && obj.velocity[2] < 0.0 {
                                obj.velocity[2] = 0.0;
                            }
                        }
                    }
                    if obj.alive && !soft_barriers_ref.is_empty() {
                        for barrier in soft_barriers_ref {
                            if !soft_ceilings_ref.is_enabled(barrier.index) {
                                continue;
                            }
                            if matches!(
                                barrier.kind,
                                SoftCeilingKind::SoftCeiling | SoftCeilingKind::SlipSurface
                            ) {
                                if let Some((signed_dist, n)) = barrier.shallowest_penetration(obj.position) {
                                    let vn = obj.velocity[0] * n[0]
                                        + obj.velocity[1] * n[1]
                                        + obj.velocity[2] * n[2];
                                    if vn < 0.0 {
                                        obj.velocity[0] -= n[0] * vn;
                                        obj.velocity[1] -= n[1] * vn;
                                        obj.velocity[2] -= n[2] * vn;
                                    }
                                    if barrier.kind == SoftCeilingKind::SoftCeiling && signed_dist < 0.0 {
                                        let push = (-signed_dist).min(0.5);
                                        obj.position[0] += n[0] * push;
                                        obj.position[1] += n[1] * push;
                                        obj.position[2] += n[2] * push;
                                    }
                                }
                            }
                        }
                    }
                }
                if obj.alive && obj.shield_max > 0.0 {
                    obj.ticks_since_damage = obj.ticks_since_damage.saturating_add(1);
                    if obj.ticks_since_damage >= obj.shield_recharge_delay_ticks
                        && obj.shield_vitality < obj.shield_max
                    {
                        obj.shield_vitality = (obj.shield_vitality
                            + obj.shield_recharge_rate_per_sec * SIM_TICK_DT)
                            .min(obj.shield_max);
                    }
                }
            }

            // 3a. Sequential-impulse rigid-body sphere contact solver across dynamic objects
            if self.enable_rigid_body_contacts {
                let mut dyn_handles = Vec::new();
                let mut bodies = Vec::new();
                for (h, obj) in self.objects.iter() {
                    let is_dynamic_class = matches!(
                        obj.class,
                        ObjectClass::Biped
                            | ObjectClass::Vehicle
                            | ObjectClass::Crate
                            | ObjectClass::Weapon
                            | ObjectClass::Equipment
                            | ObjectClass::Creature
                            | ObjectClass::Giant
                    );
                    if obj.alive
                        && is_dynamic_class
                        && !obj.forge_held
                        && matches!(obj.live_physics, LivePhysicsState::Normal)
                        && obj.vehicle_suspension.is_none()
                        && obj.mass.is_finite()
                        && obj.mass > 0.0
                        && obj.bounding_radius.is_finite()
                        && obj.bounding_radius > 0.0
                    {
                        dyn_handles.push(h);
                        bodies.push(RigidBodyState::from_mass(
                            obj.position,
                            obj.velocity,
                            obj.mass,
                            obj.bounding_radius,
                            obj.material,
                        ));
                    }
                }
                if bodies.len() >= 2 {
                    let contacts = detect_sphere_sphere_contacts(&bodies);
                    if !contacts.is_empty() {
                        solve_contacts(&mut bodies, &contacts, SIM_TICK_DT, &self.contact_solver_config);
                        for (idx, h) in dyn_handles.into_iter().enumerate() {
                            if let Some(obj) = self.objects.get_mut(h) {
                                if bodies[idx].is_finite() {
                                    obj.position = bodies[idx].position;
                                    obj.velocity = bodies[idx].velocity;
                                }
                            }
                        }
                    }
                }
            }

            // 3b. Step active projectiles & resolve direct or 64-object splash impacts
            let mut active_projs = std::mem::take(&mut self.projectiles);
            let mut impacts: Vec<(ActiveProjectile, Option<DatumHandle>)> = Vec::new();
            let mut survivors = Vec::with_capacity(active_projs.len());
            for mut p in active_projs.drain(..) {
                p.age_ticks = p.age_ticks.saturating_add(1);
                let prev_pos = p.position;
                p.velocity[2] -= g * p.gravity_scale * SIM_TICK_DT;
                p.position[0] += p.velocity[0] * SIM_TICK_DT;
                p.position[1] += p.velocity[1] * SIM_TICK_DT;
                p.position[2] += p.velocity[2] * SIM_TICK_DT;

                let p_rad = if p.collision_radius.is_finite() {
                    f64::from(p.collision_radius.max(0.0))
                } else {
                    0.0
                };
                if !prev_pos.iter().all(|v| v.is_finite())
                    || !p.position.iter().all(|v| v.is_finite())
                {
                    continue;
                }
                let seg_dx = f64::from(p.position[0]) - f64::from(prev_pos[0]);
                let seg_dy = f64::from(p.position[1]) - f64::from(prev_pos[1]);
                let seg_dz = f64::from(p.position[2]) - f64::from(prev_pos[2]);
                let seg_len = (seg_dx * seg_dx + seg_dy * seg_dy + seg_dz * seg_dz).sqrt();
                let seg_dir = if seg_len.is_finite() && seg_len > 1e-8 {
                    [seg_dx / seg_len, seg_dy / seg_len, seg_dz / seg_len]
                } else {
                    [0.0; 3]
                };
                let world_hit = self.collision.segment_cast(prev_pos, p.position);
                let has_world = !self.collision.is_empty();
                let mut best_ent: Option<(DatumHandle, f32, [f32; 3])> = None;
                for (h, obj) in self.objects.iter() {
                    if !obj.alive
                        || obj.hidden
                        || h.0 == p.owner_unit_handle
                        || !obj.position.iter().all(|v| v.is_finite())
                    {
                        continue;
                    }
                    let o_rad = if obj.bounding_radius.is_finite() {
                        f64::from(obj.bounding_radius.max(0.0))
                    } else {
                        0.0
                    };
                    let r = o_rad + p_rad;
                    let oc = [
                        f64::from(prev_pos[0]) - f64::from(obj.position[0]),
                        f64::from(prev_pos[1]) - f64::from(obj.position[1]),
                        f64::from(prev_pos[2]) - f64::from(obj.position[2]),
                    ];
                    let oc_sq = oc[0] * oc[0] + oc[1] * oc[1] + oc[2] * oc[2];
                    let r_sq = r * r;
                    let t_ent = if oc_sq.is_finite() && oc_sq <= r_sq {
                        Some(0.0f64)
                    } else if seg_len.is_finite() && seg_len > 1e-8 && oc_sq.is_finite() {
                        let b = oc[0] * seg_dir[0] + oc[1] * seg_dir[1] + oc[2] * seg_dir[2];
                        let c = oc_sq - r_sq;
                        if !b.is_finite() || !c.is_finite() || b > 0.0 {
                            None
                        } else {
                            let disc = b * b - c;
                            if !disc.is_finite() || disc < 0.0 {
                                None
                            } else {
                                let raw_t = -b - disc.sqrt();
                                if raw_t.is_finite() && raw_t <= seg_len {
                                    Some(raw_t.max(0.0))
                                } else {
                                    None
                                }
                            }
                        }
                    } else {
                        None
                    };
                    if let Some(t64) = t_ent {
                        let hit_pt = [
                            (f64::from(prev_pos[0]) + seg_dir[0] * t64) as f32,
                            (f64::from(prev_pos[1]) + seg_dir[1] * t64) as f32,
                            (f64::from(prev_pos[2]) + seg_dir[2] * t64) as f32,
                        ];
                        let t32 = t64 as f32;
                        if !t32.is_finite() || !hit_pt.iter().all(|v| v.is_finite()) {
                            continue;
                        }
                        if has_world && !self.collision.has_line_of_sight(hit_pt, obj.position) {
                            continue;
                        }
                        if best_ent.is_none_or(|(_, prev_t, _)| t32 < prev_t) {
                            best_ent = Some((h, t32, hit_pt));
                        }
                    }
                }
                match (best_ent, world_hit) {
                    (Some((h, t_ent, hit_pt)), Some(wh)) if t_ent <= wh.distance => {
                        p.position = hit_pt;
                        impacts.push((p, Some(h)));
                    }
                    (_, Some(wh)) => {
                        p.position = [
                            wh.point[0] + wh.normal[0] * 1e-3,
                            wh.point[1] + wh.normal[1] * 1e-3,
                            wh.point[2] + wh.normal[2] * 1e-3,
                        ];
                        impacts.push((p, None));
                    }
                    (Some((h, _, hit_pt)), None) => {
                        p.position = hit_pt;
                        impacts.push((p, Some(h)));
                    }
                    (None, None) => {
                        if p.age_ticks >= p.max_ticks {
                            if p.detonate_on_expire {
                                impacts.push((p, None));
                            }
                        } else {
                            survivors.push(p);
                        }
                    }
                }
            }
            self.projectiles = survivors;
            for (p, hit_target) in impacts {
                let attacker = p.owner_player_handle.map(DatumHandle);
                if p.splash_outer_radius > 0.0 {
                    let _ = self.apply_area_damage(
                        p.position,
                        p.splash_inner_radius,
                        p.splash_outer_radius,
                        attacker,
                        &p.damage,
                        p.jpt_flags,
                        host,
                    );
                } else if let Some(target_h) = hit_target {
                    let _ = self.apply_damage(target_h, attacker, &p.damage, p.jpt_flags, host);
                }
            }

            // 4. Step cinematic fade timer and enforce enabled kill volumes (`TLS+0x340`)
            //    and `SoftKill` soft-ceiling barriers, respecting `is_safe` volumes
            self.cinematic.tick();
            let mut kill_targets: Vec<DatumHandle> = Vec::new();
            for (h, obj) in self.objects.iter() {
                if !obj.alive || !(obj.class.is_unit() || obj.class == ObjectClass::Creature) {
                    continue;
                }
                if self.is_point_in_safe_volume(obj.position) {
                    continue;
                }
                let in_kill_vol = self.trigger_volumes.iter().any(|tv| {
                    tv.kill_volume_index.is_some_and(|kv| {
                        self.kill_volumes.is_enabled(kv as usize) && tv.contains_point(obj.position)
                    })
                });
                let in_soft_kill = self.soft_ceiling_barriers.iter().any(|sc| {
                    sc.kind == SoftCeilingKind::SoftKill
                        && self.soft_ceilings.is_enabled(sc.index)
                        && sc.contains_point(obj.position)
                });
                if in_kill_vol || in_soft_kill {
                    kill_targets.push(h);
                }
            }
            for h in kill_targets {
                if let Some(obj) = self.objects.get_mut(h) {
                    obj.body_vitality = 0.0;
                    obj.shield_vitality = 0.0;
                    obj.alive = false;
                }
                self.release_actors_for_unit(h);
            }

            // 5. Expire CHUD medal banners & flush Host[35]->slot_4 cinematic stop notifications
            for (_, player) in self.players.iter_mut() {
                player.medal_queue.expire(now);
            }
            for scene_handle in self.pending_stopped_cinematic_scenes.drain(..) {
                host.on_cinematic_stop(scene_handle, now);
            }
        }

        // Flush any cinematic stops triggered outside an advancing tick (e.g. direct eval_haloscript)
        let snap_tick = self.tick;
        for scene_handle in self.pending_stopped_cinematic_scenes.drain(..) {
            host.on_cinematic_stop(scene_handle, snap_tick);
        }

        // 6. Publish Host[29] per-object snapshot (0x11d20)
        for (handle, obj) in self.objects.iter() {
            host.on_object_sync(ObjectSyncRecord {
                handle,
                class: obj.class,
                tag_handle: obj.tag_handle,
                position: obj.position,
                forward: obj.forward,
                up: obj.up,
                velocity: obj.velocity,
                body_vitality: obj.body_vitality,
                shield_vitality: obj.shield_vitality,
                hidden: obj.hidden,
            });
        }

        // 7. Publish Host[21] 0x50-byte observer/FOV snapshots (0x00cebc..0x00d093)
        let local_user_count = self
            .players
            .iter()
            .filter(|(_, p)| p.local_slot.is_some())
            .count() as u16;
        for (_, player) in self.players.iter() {
            let Some(local_slot) = player.local_slot else {
                continue;
            };
            let (pos, fwd, up, vel) = self
                .objects
                .get(player.unit_handle)
                .map(|u| (u.position, u.forward, u.up, u.velocity))
                .unwrap_or(([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]));
            let (f, l, u) = orthonormalize_basis(fwd, up);
            let default_fov = resolve_default_fov_radians(
                true,
                local_user_count.max(1),
                Some(player.profile.fov_degrees),
            );
            let perspective_raw = match player.camera_mode {
                CameraMode::FirstPerson => 0,
                CameraMode::Following | CameraMode::Orbiting => 1,
                _ => 2,
            };
            host.on_observer_snapshot(
                local_slot,
                ObserverHostSnapshot {
                    scale: 1.0,
                    forward: f,
                    left: l,
                    up: u,
                    position: pos,
                    focus_or_velocity: vel,
                    vertical_fov_rad: default_fov,
                    depth_or_focus: 0.0,
                    fov_ratio: 1.0,
                    perspective_mode: map_perspective_mode(perspective_raw),
                    _pad4d: [0; 3],
                },
            );
        }

        // 8. End-of-tick Host[23] FlushEffects (0x1af3b7)
        host.on_effects_flush(self.tick);
    }

    /// Helper exposing deterministic prefix parsing from HaloScript shell.
    pub fn classify_shell_command(cmd: &str) -> ShellDeterminismPrefix {
        parse_shell_determinism_prefix(cmd).0
    }

    /// Evaluates a nested HaloScript S-expression command against this world using `hs_vm`.
    pub fn eval_haloscript(&mut self, hs_vm: &mut HsVm, command: &str) -> HsStepOutcome {
        let now = self.tick;
        hs_vm.eval_command(command, now, self)
    }

    /// Tests whether object `handle` currently lies inside trigger volume `vol_name`.
    pub fn volume_test_object(&self, vol_name: &str, handle: DatumHandle) -> bool {
        let Some(obj) = self.objects.get(handle) else {
            return false;
        };
        self.trigger_volumes
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(vol_name))
            .is_some_and(|v| v.contains_point(obj.position))
    }

    /// Resolves a player slot index (`local_slot == Some(slot)` or `slot`-th active player).
    pub fn find_player_by_slot(&self, slot: u8) -> Option<DatumHandle> {
        self.players
            .iter()
            .find(|(_, p)| p.local_slot == Some(slot))
            .or_else(|| self.players.iter().nth(usize::from(slot)))
            .map(|(h, _)| h)
    }

    /// Applies one decoded [`PlayerAction`] frame (`0x50fca0`) to the corresponding
    /// player's unit inside [`SimulationWorld`]: updates aim direction, horizontal
    /// movement/vehicle steering, jump impulse, equipment activation, and primary weapon fire.
    pub fn apply_player_action(
        &mut self,
        player_slot: u8,
        action: &PlayerAction,
        host: &mut impl BlamHost,
    ) -> PlayerActionEffects {
        let Some(player_handle) = self.find_player_by_slot(player_slot) else {
            return PlayerActionEffects::default();
        };
        let Some(unit_handle) = self.players.get(player_handle).map(|p| p.unit_handle) else {
            return PlayerActionEffects::default();
        };
        let mut effects = PlayerActionEffects {
            unit_found: true,
            ..PlayerActionEffects::default()
        };

        let yaw = if action.yaw.is_finite() { action.yaw } else { 0.0 };
        let pitch = if action.pitch.is_finite() {
            action.pitch.clamp(-1.48, 1.48)
        } else {
            0.0
        };
        let (sin_y, cos_y) = yaw.sin_cos();
        let (sin_p, cos_p) = pitch.sin_cos();
        let fwd = [cos_y * cos_p, sin_y * cos_p, sin_p];
        let (unit_fwd, _, unit_up) = orthonormalize_basis(fwd, [0.0, 0.0, 1.0]);

        let tx = if action.throttle[0].is_finite() {
            action.throttle[0].clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let ty = if action.throttle[1].is_finite() {
            action.throttle[1].clamp(-1.0, 1.0)
        } else {
            0.0
        };

        if let Some(obj) = self.objects.get_mut(unit_handle) {
            if !obj.alive {
                return effects;
            }
            obj.forward = unit_fwd;
            obj.up = unit_up;

            if obj.vehicle_suspension.is_some() {
                obj.vehicle_throttle = tx;
                obj.vehicle_steer = ty;
            } else {
                let speed_mult = obj
                    .equipment
                    .as_ref()
                    .map_or(1.0, |e| e.movement_speed_multiplier());
                let max_walk = 2.8 * speed_mult;
                let fwd_xy = [cos_y, sin_y];
                let left_xy = [-sin_y, cos_y];
                obj.velocity[0] = (fwd_xy[0] * tx + left_xy[0] * ty) * max_walk;
                obj.velocity[1] = (fwd_xy[1] * tx + left_xy[1] * ty) * max_walk;
                if (action.control_flags & player_control_flag::JUMP) != 0
                    && obj.velocity[2].abs() < 0.05
                {
                    obj.velocity[2] = 2.4;
                    effects.jumped = true;
                }
            }

            if (action.control_flags & player_control_flag::EQUIPMENT) != 0 {
                if let Some(eq) = obj.equipment.as_mut() {
                    if eq.set_active(!eq.active) {
                        effects.toggled_equipment = true;
                    }
                }
            }
        } else {
            return PlayerActionEffects::default();
        }

        if action.primary_trigger > 0.25
            || (action.control_flags & player_control_flag::FIRE_PRIMARY) != 0
        {
            effects.fired_weapon = self.fire_weapon(unit_handle, fwd, host);
        }

        effects
    }

    /// Dispatches one decoded `.film` [`SimulationQueueElement`] (`0x500858`) into
    /// [`SimulationWorld`] (Forge `EditorRequest` kind `0xb` and simulation `Event` kind `2` / `1`).
    pub fn dispatch_film_queue_element<C: ObjectTagCodec>(
        &mut self,
        elem: &SimulationQueueElement,
        bounds: &WorldBounds,
        codec: &C,
        host: &mut impl BlamHost,
    ) -> FilmQueueDispatchOutcome {
        match SimulationQueueKind::from_u8(elem.kind) {
            Some(SimulationQueueKind::EditorRequest) => {
                if let Ok(req) = EditorRequest::decode_local_queue_0b(&elem.payload, bounds, codec) {
                    let request_type = req.request_type();
                    let handle = self.execute_editor_request(&req);
                    FilmQueueDispatchOutcome::ForgeEditorRequest {
                        request_type,
                        applied: handle.is_some(),
                        handle: handle.map(|h| h.0),
                    }
                } else {
                    FilmQueueDispatchOutcome::ForgeEditorRequest {
                        request_type: u16::from(elem.subtype_a),
                        applied: false,
                        handle: None,
                    }
                }
            }
            Some(SimulationQueueKind::SimulationEvent) => {
                let event_raw = if elem.subtype_a == 0 && !elem.payload.is_empty() {
                    elem.payload[0] >> 1
                } else {
                    elem.subtype_a
                };
                if let Some(ev) = SimulationEventType::from_raw(event_raw) {
                    let mut emitted_incident = false;
                    if ev == SimulationEventType::Incident
                        && elem.subtype_a == event_raw
                        && elem.payload.len() >= 20
                    {
                        let incident_id = u32::from_le_bytes([
                            elem.payload[0],
                            elem.payload[1],
                            elem.payload[2],
                            elem.payload[3],
                        ]);
                        let cause_player_index = i32::from_le_bytes([
                            elem.payload[4],
                            elem.payload[5],
                            elem.payload[6],
                            elem.payload[7],
                        ]);
                        let effect_player_index = i32::from_le_bytes([
                            elem.payload[8],
                            elem.payload[9],
                            elem.payload[10],
                            elem.payload[11],
                        ]);
                        let value = i32::from_le_bytes([
                            elem.payload[12],
                            elem.payload[13],
                            elem.payload[14],
                            elem.payload[15],
                        ]);
                        let payload = BlamIncidentPayload {
                            incident_string_id: incident_id,
                            cause_player_index,
                            cause_object_handle: u32::MAX,
                            effect_player_index,
                            effect_object_handle: u32::MAX,
                            value,
                            flags: 0,
                            cause_team: elem.payload[16],
                            effect_team: elem.payload[17],
                        };
                        host.on_incident(payload, self.tick);
                        emitted_incident = true;
                    }
                    FilmQueueDispatchOutcome::SimulationEvent {
                        event_id: ev as u8,
                        event_name: ev.spec().name,
                        emitted_incident,
                    }
                } else {
                    FilmQueueDispatchOutcome::RecordedQueueElement {
                        kind: elem.kind,
                        subtype_a: elem.subtype_a,
                        subtype_b: elem.subtype_b,
                        payload_len: elem.payload.len(),
                    }
                }
            }
            _ => FilmQueueDispatchOutcome::RecordedQueueElement {
                kind: elem.kind,
                subtype_a: elem.subtype_a,
                subtype_b: elem.subtype_b,
                payload_len: elem.payload.len(),
            },
        }
    }
}

impl HsExternHost for SimulationWorld {
    fn call_extern(&mut self, name: &str, args: &[HsValue]) -> Option<HsValue> {
        match name {
            "physics_constants_reset" => {
                self.physics = PhysicsConstants::default();
                Some(HsValue::Void)
            }
            "physics_set_gravity" => {
                let scale = args.first()?.as_f32()?;
                self.physics.set_gravity_scale(scale);
                Some(HsValue::Void)
            }
            "input_suppress_rumble" => {
                let flag = args.first()?.as_bool();
                self.rumble.global_suppressed = flag;
                Some(HsValue::Void)
            }
            "saved_film_set_playback_game_speed" | "saved_film_set_playback_speed" => {
                let spd = args.first()?.as_f32()?;
                self.film_speed = clamp_playback_speed(spd);
                Some(HsValue::Real(self.film_speed))
            }
            "saved_film_toggle_pause" => {
                if self.film.mode.is_playback() {
                    self.film.paused_or_blocked = !self.film.paused_or_blocked;
                    Some(HsValue::Bool(self.film.paused_or_blocked))
                } else {
                    Some(HsValue::Bool(false))
                }
            }
            "player_invert_look_y" => {
                let mode = self.film.mode as u8;
                let ok = self
                    .players
                    .iter_mut()
                    .next()
                    .is_some_and(|(_, p)| p.profile.toggle_invert_look_y(mode));
                Some(HsValue::Bool(ok))
            }
            "player_invert_look_x" => {
                let mode = self.film.mode as u8;
                let ok = self
                    .players
                    .iter_mut()
                    .next()
                    .is_some_and(|(_, p)| p.profile.toggle_invert_look_x(mode));
                Some(HsValue::Bool(ok))
            }
            "volume_test_object" => {
                let vol = args.first()?.as_str()?;
                let handle = DatumHandle(args.get(1)?.as_handle()?);
                Some(HsValue::Bool(self.volume_test_object(vol, handle)))
            }
            "kill_volume_enable" => {
                let Ok(idx) = usize::try_from(args.first()?.as_i32()?) else {
                    return Some(HsValue::Bool(false));
                };
                Some(HsValue::Bool(self.kill_volumes.enable(idx)))
            }
            "kill_volume_disable" => {
                let Ok(idx) = usize::try_from(args.first()?.as_i32()?) else {
                    return Some(HsValue::Bool(false));
                };
                Some(HsValue::Bool(self.kill_volumes.disable(idx)))
            }
            "soft_ceiling_enable" => {
                let Ok(idx) = usize::try_from(args.first()?.as_i32()?) else {
                    return Some(HsValue::Bool(false));
                };
                let enabled = args.get(1)?.as_bool();
                Some(HsValue::Bool(self.soft_ceilings.set_enabled(idx, enabled)))
            }
            "device_group_set" => {
                let Ok(idx) = usize::try_from(args.first()?.as_i32()?) else {
                    return Some(HsValue::Bool(false));
                };
                let val = args.get(1)?.as_f32()?;
                Some(HsValue::Bool(
                    self.device_groups
                        .set_value(idx, val, self.network_protocol),
                ))
            }
            "device_group_get" => {
                let Ok(idx) = usize::try_from(args.first()?.as_i32()?) else {
                    return Some(HsValue::Real(0.0));
                };
                Some(HsValue::Real(self.device_groups.get_value(idx)))
            }
            "device_set_position" => {
                let handle = DatumHandle(args.first()?.as_handle()?);
                let val_raw = args.get(1)?.as_f32()?;
                if !val_raw.is_finite() || self.network_protocol == 4 {
                    return Some(HsValue::Bool(false));
                }
                let val = val_raw.clamp(0.0, 1.0);
                let pos_group = self
                    .objects
                    .get(handle)
                    .and_then(|o| o.device_state)
                    .and_then(|d| d.position_group);
                let ok = if let Some(pg) = pos_group {
                    self.device_groups
                        .set_value(pg, val, self.network_protocol)
                } else if let Some(dev) = self
                    .objects
                    .get_mut(handle)
                    .and_then(|o| o.device_state.as_mut())
                {
                    dev.target_position = val;
                    true
                } else {
                    false
                };
                Some(HsValue::Bool(ok))
            }
            "device_get_position" => {
                let handle = DatumHandle(args.first()?.as_handle()?);
                let pos = self
                    .objects
                    .get(handle)
                    .and_then(|o| o.device_state)
                    .map(|d| d.position)
                    .unwrap_or(0.0);
                Some(HsValue::Real(pos))
            }
            "device_set_power" => {
                let handle = DatumHandle(args.first()?.as_handle()?);
                let val_raw = args.get(1)?.as_f32()?;
                if !val_raw.is_finite() || self.network_protocol == 4 {
                    return Some(HsValue::Bool(false));
                }
                let val = val_raw.clamp(0.0, 1.0);
                let power_group = self
                    .objects
                    .get(handle)
                    .and_then(|o| o.device_state)
                    .and_then(|d| d.power_group);
                if let Some(pg) = power_group {
                    if !self
                        .device_groups
                        .set_value(pg, val, self.network_protocol)
                    {
                        return Some(HsValue::Bool(false));
                    }
                }
                if let Some(dev) = self
                    .objects
                    .get_mut(handle)
                    .and_then(|o| o.device_state.as_mut())
                {
                    dev.power = val;
                }
                Some(HsValue::Void)
            }
            "cinematic_start" => {
                self.cinematic.start();
                Some(HsValue::Void)
            }
            "cinematic_stop" => {
                let stopped_scene = self.cinematic.stop();
                self.pending_stopped_cinematic_scenes.push(stopped_scene);
                Some(HsValue::Void)
            }
            "cinematic_show_letterbox" => {
                let show = args.first()?.as_bool();
                self.cinematic.set_letterbox(show);
                Some(HsValue::Void)
            }
            "cinematic_in_progress" => Some(HsValue::Bool(self.cinematic.in_progress)),
            "object_get_health" => {
                let handle = DatumHandle(args.first()?.as_handle()?);
                let ratio = self
                    .objects
                    .get(handle)
                    .map(|o| if o.body_max > 0.0 { o.body_vitality / o.body_max } else { 0.0 })
                    .unwrap_or(0.0);
                Some(HsValue::Real(ratio))
            }
            "object_get_shield" => {
                let handle = DatumHandle(args.first()?.as_handle()?);
                let ratio = self
                    .objects
                    .get(handle)
                    .map(|o| {
                        if o.shield_max > 0.0 {
                            o.shield_vitality / o.shield_max
                        } else {
                            0.0
                        }
                    })
                    .unwrap_or(0.0);
                Some(HsValue::Real(ratio))
            }
            _ => None,
        }
    }
}

/// Adapter connecting [`MegaloVm`] directly to a live [`SimulationWorld`],
/// [`BlamHost`], and optional [`HsVm`] (for Action `100` `ExecuteHaloScript`).
pub struct WorldMegaloBridge<'a, H: BlamHost> {
    pub world: &'a mut SimulationWorld,
    pub host: &'a mut H,
    pub hs_vm: Option<&'a mut HsVm>,
}

impl<H: BlamHost> MegaloWorldBridge for WorldMegaloBridge<'_, H> {
    fn megalo_players(&self) -> Vec<MegaloPlayerSnapshot> {
        self.world
            .players
            .iter()
            .map(|(ph, p)| {
                let (alive, pos) = self
                    .world
                    .objects
                    .get(p.unit_handle)
                    .map(|u| (u.alive, u.position))
                    .unwrap_or((false, [0.0; 3]));
                MegaloPlayerSnapshot {
                    player_handle: ph.0,
                    unit_handle: p.unit_handle.0,
                    team: p.team,
                    alive,
                    position: pos,
                }
            })
            .collect()
    }

    fn megalo_objects(&self) -> Vec<MegaloObjectSnapshot> {
        self.world
            .objects
            .iter()
            .map(|(oh, o)| {
                let shape = match o.forge_properties.shape_type {
                    1 => BoundaryShapeType::Sphere,
                    2 => BoundaryShapeType::Cylinder,
                    3 => BoundaryShapeType::Box,
                    _ => BoundaryShapeType::None,
                };
                MegaloObjectSnapshot {
                    object_handle: oh.0,
                    position: o.position,
                    label: o.forge_properties.label,
                    shape_type: shape,
                    shape_width_or_radius: o.forge_properties.shape_width_or_radius,
                    shape_length: o.forge_properties.shape_length,
                    shape_top: o.forge_properties.shape_top,
                    shape_bottom: o.forge_properties.shape_bottom,
                }
            })
            .collect()
    }

    fn megalo_spawn_object(&mut self, tag_handle: u32, position: [f32; 3], label: i16) -> Option<u32> {
        let mut obj = SimObject::new(ObjectClass::Crate, tag_handle, position);
        obj.forge_properties.label = label;
        self.world.spawn_object(obj).map(|h| h.0)
    }

    fn megalo_delete_object(&mut self, object_handle: u32) {
        let _ = self.world.delete_object(DatumHandle(object_handle));
    }

    fn megalo_kill_object(&mut self, object_handle: u32) {
        let h = DatumHandle(object_handle);
        if let Some(obj) = self.world.objects.get_mut(h) {
            obj.body_vitality = 0.0;
            obj.shield_vitality = 0.0;
            obj.alive = false;
        }
        self.world.release_actors_for_unit(h);
    }

    fn megalo_set_object_hidden(&mut self, object_handle: u32, hidden: bool) {
        if let Some(obj) = self.world.objects.get_mut(DatumHandle(object_handle)) {
            obj.hidden = hidden;
        }
    }

    fn megalo_spawn_vehicle(&mut self, vehicle_tag: u32, position: [f32; 3], team: i8) -> Option<u32> {
        let mut veh = SimObject::new(ObjectClass::Vehicle, vehicle_tag, position);
        veh.team = team;
        self.world.spawn_object(veh).map(|h| h.0)
    }

    fn megalo_send_incident(&mut self, incident_id: u32, player_handle: Option<u32>, value: i32) {
        let cause_idx = player_handle
            .map(|h| DatumHandle(h).index() as i32)
            .unwrap_or(-1);
        let (cause_obj, cause_team) = player_handle
            .and_then(|h| self.world.players.get(DatumHandle(h)))
            .map(|p| (p.unit_handle.0, p.team as u8))
            .unwrap_or((DatumHandle::NONE.0, 0xff));
        self.host.on_incident(
            BlamIncidentPayload {
                incident_string_id: incident_id,
                cause_player_index: cause_idx,
                cause_object_handle: cause_obj,
                effect_player_index: -1,
                effect_object_handle: DatumHandle::NONE.0,
                value,
                flags: 0,
                cause_team,
                effect_team: 0xff,
            },
            self.world.tick,
        );
    }

    fn megalo_exec_haloscript(&mut self, command: &str) {
        if let Some(vm) = self.hs_vm.as_deref_mut() {
            let now = self.world.tick;
            let _ = vm.eval_command(command, now, self.world);
        } else {
            let _ = self.world.execute_shell_command(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::PhantomLiftShape;
    use crate::sim_core::RecordingHost;

    #[test]
    fn full_60hz_simulation_tick_physics_combat_medals_and_snapshots() {
        let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x1234_5678);
        let mut host = RecordingHost::default();

        // Spawn attacker and two enemies
        let u0 = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 0x0000_0100, [0.0, 0.0, 10.0]))
            .unwrap();
        let u1 = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 0x0000_0100, [5.0, 0.0, 0.0]))
            .unwrap();
        let u2 = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 0x0000_0100, [6.0, 0.0, 0.0]))
            .unwrap();
        let p0 = world.spawn_player(Some(0), 0, u0).unwrap();
        let _p1 = world.spawn_player(None, 1, u1).unwrap();
        let _p2 = world.spawn_player(None, 1, u2).unwrap();

        // Local-to-world launch velocity + 1 second of 60 Hz ballistic ticks
        assert!(world.object_set_velocity(u0, 2.0, 0.0, 4.171_259_4));
        for _ in 0..60 {
            world.step(&mut host);
        }
        assert_eq!(world.tick, 60);
        assert_eq!(host.flush_count, 60);
        assert_eq!(host.object_syncs.len(), 3);
        assert_eq!(host.observer_snapshots.len(), 1);
        assert_eq!(host.observer_snapshots[0].1.perspective_mode, 1);

        // Two rapid lethal hits inside MP 4.0 s multikill window -> Double Kill medal!
        let lethal = DamageRollInput {
            damage_minimum: 200.0,
            damage_lower_bound: 200.0,
            damage_upper_bound: 200.0,
            bonus_damage: 0.0,
            damage_scale: 1.0,
            modifier_scale: 1.0,
            apply_bonus: false,
        };
        let out1 = world.apply_damage(u1, Some(p0), &lethal, 0, &mut host).unwrap();
        assert!(out1.target_killed && !out1.awarded_multikill);

        world.step(&mut host); // 1 tick later (0.0167 s <= 4.0 s)
        let out2 = world.apply_damage(u2, Some(p0), &lethal, 0, &mut host).unwrap();
        assert!(out2.target_killed && out2.awarded_multikill);

        // 3 incidents emitted (kill 1, kill 2, multikill) & Double Kill pushed into 4-slot FIFO
        assert_eq!(host.incidents.len(), 3);
        assert_eq!(world.players.get(p0).unwrap().medal_queue.active_medals(), vec![MEDAL_DOUBLE_KILL]);
    }

    #[test]
    fn forge_requests_hs_threads_theater_and_ai_gates_work_end_to_end() {
        let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 42);
        let mut host = RecordingHost::default();

        // Stock MP blocks ai_place until patched
        let ai_unit = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 0x200, [0.0; 3]))
            .unwrap();
        let mask = AiBehaviorMask::from_names(&["root", "engage", "fight"]);
        assert!(world.spawn_actor(ai_unit, 0, 2, mask, true).is_none());
        world.stock_ai_gate_patched = true;
        assert!(world.spawn_actor(ai_unit, 0, 2, mask, true).is_some());
        assert_eq!(world.havok_proxies_in_use, 1);

        // Forge Place + Grab + Release updates replication tracker and settling list
        let spawned = world
            .execute_editor_request(&EditorRequest::PlaceObject {
                player: Some(0),
                palette: 1,
                entry: 0,
                variant: 2,
                position: Vec3::new(1.0, 2.0, 3.0),
            })
            .unwrap();
        world.execute_editor_request(&EditorRequest::GrabObject {
            player: Some(0),
            object: spawned.0,
        });
        assert_eq!(
            world.objects.get(spawned).unwrap().live_physics,
            LivePhysicsState::HeldOrSettling
        );
        world.execute_editor_request(&EditorRequest::ReleaseObject {
            player: Some(0),
            object: spawned.0,
            freeze_fixed: false,
        });
        assert_eq!(world.settling.len(), 1);

        // Deterministic HaloScript thread wakes at tick 3 and sets half-gravity
        world.spawn_hs_thread(
            HsScriptType::Startup,
            3,
            vec!["determinize (physics_set_gravity 0.5)".to_string()],
        );
        world.step(&mut host);
        world.step(&mut host);
        assert!((world.physics.gravity - crate::physics::DEFAULT_GRAVITY_WU_S2).abs() < 1e-5);
        world.step(&mut host);
        assert!((world.physics.gravity - crate::physics::DEFAULT_GRAVITY_WU_S2 * 0.5).abs() < 1e-5);

        // Saved Film pause freezes tick counter while still publishing snapshots
        world.film.mode = SavedFilmMode::LocalPlayback;
        assert!(world.execute_shell_command("saved_film_toggle_pause"));
        let frozen_tick = world.tick;
        world.step(&mut host);
        assert_eq!(world.tick, frozen_tick);
        assert_eq!(host.flush_count, 4);
    }

    #[test]
    fn only_halo2_lifts_reverse_negative_pushes_and_skip_zero_speed_pairs() {
        use SimEngineProfile::*;
        let tick = |profile, speed| {
            let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 42);
            world.engine_profile = profile;
            world.lift_zones.push(PhantomLiftZone {
                name: "pod".into(),
                shape: PhantomLiftShape::Pill {
                    a: [0.0; 3],
                    b: [0.0, 0.0, 2.0],
                    radius: 0.5,
                },
                bounds: [0.0, 0.0, 1.0, 2.0],
                origin: [0.0; 3],
                forward: [0.0, 0.0, 1.0],
                center: [0.0, 7.0],
                axis: [-3.0, 5.0],
                direction: [3.0, 0.0],
                negates_gravity: true,
            });
            let mut unit = SimObject::new(ObjectClass::Biped, 1, [0.1, 0.0, 1.0]);
            unit.velocity[0] = speed;
            let handle = world.spawn_object(unit).unwrap();
            world.step(&mut RecordingHost::default());
            world.objects.get(handle).unwrap().velocity
        };
        for profile in [Halo2Classic, Halo2Mcc] {
            assert_eq!(tick(profile, 0.0), [3.0 * SIM_TICK_DT, 0.0, 0.0]);
            assert_eq!(tick(profile, 4.99), [5.0, 0.0, 0.0]);
        }
        for profile in [
            CampaignEvolved, Halo1Classic, Halo1Mcc, Halo3Mcc, Halo3OdstMcc, HaloReachMcc,
            Halo4Mcc, Halo2AnniversaryMcc,
        ] {
            assert_eq!(tick(profile, 0.0), [0.0, 0.0, 3.0 * SIM_TICK_DT], "{profile:?}");
        }
    }

    #[test]
    fn lifts_safe_volumes_soft_ceilings_auto_doors_and_squads_step_cleanly() {
        let mut world = SimulationWorld::new(GameOptionsMode::Campaign, 999);
        let mut host = RecordingHost::default();

        // Safe volume protects a unit inside a SoftKill ceiling; unprotected unit dies.
        world.trigger_volumes.push(TriggerVolume::axis_aligned_box(
            "safe_zone",
            [-5.0, -5.0, -5.0],
            [10.0, 10.0, 10.0],
        ));
        world.safe_volume_indices.push(0);
        world.soft_ceilings.set_enabled(0, true);
        world.soft_ceiling_barriers.push(SoftCeilingBarrier {
            name: "kill_all".into(),
            index: 0,
            kind: SoftCeilingKind::SoftKill,
            planes: vec![[0.0, 0.0, -1.0, 100.0]],
        });

        let safe_u = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]))
            .unwrap();
        let doomed_u = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 1, [20.0, 0.0, 0.0]))
            .unwrap();

        // Gravity lift pushes a crate upward
        world.lift_zones.push(PhantomLiftZone {
            name: "grav_lift".into(),
            shape: PhantomLiftShape::Pill {
                a: [0.0, 10.0, 0.0],
                b: [0.0, 10.0, 5.0],
                radius: 2.0,
            },
            bounds: [0.0, 10.0, 2.5, 4.5],
            origin: [0.0, 10.0, 0.0],
            forward: [0.0, 0.0, 1.0],
            center: [0.0, 0.0],
            axis: [0.0, 0.0],
            direction: [30.0, 15.0],
            negates_gravity: true,
        });
        let crate_h = world
            .spawn_object(SimObject::new(ObjectClass::Crate, 2, [0.0, 10.0, 1.0]))
            .unwrap();

        // Automatic door near safe_u opens smoothly
        let mut door = SimObject::new(ObjectClass::Machine, 3, [2.0, 0.0, 0.0]);
        door.live_physics = LivePhysicsState::Fixed;
        door.device_state = Some(DeviceState {
            operates_automatically: true,
            automatic_radius: 5.0,
            position_transition_time_secs: 0.5,
            ..Default::default()
        });
        let door_h = world.spawn_object(door).unwrap();

        let squad_h = world
            .register_squad(SimSquad {
                name: "cov_lance".into(),
                cell_count: 1,
                initial_count: 2,
                spawned_actors: 0,
                team: 1,
                zone: Some("courtyard".into()),
            })
            .unwrap();
        assert_eq!(world.squads.len(), 1);
        assert!(world.squads.get(squad_h).is_some());

        for _ in 0..10 {
            world.step(&mut host);
        }
        assert!(world.objects.get(safe_u).unwrap().alive);
        assert!(!world.objects.get(doomed_u).unwrap().alive);
        assert!(world.objects.get(crate_h).unwrap().position[2] > 1.05);
        assert!(world.objects.get(door_h).unwrap().device_state.unwrap().position > 0.2);
    }

    #[test]
    fn water_plane_applies_buoyancy_and_drag_deterministically() {
        let mut dry = SimulationWorld::new(GameOptionsMode::Multiplayer, 17);
        let dry_h = dry
            .spawn_object(SimObject::new(ObjectClass::Crate, 2, [0.0, 0.0, -0.5]))
            .unwrap();
        dry.objects.get_mut(dry_h).unwrap().velocity = [4.0, 0.0, -1.0];

        let mut wet = SimulationWorld::new(GameOptionsMode::Multiplayer, 17);
        wet.water_plane_z = Some(0.0);
        let wet_h = wet
            .spawn_object(SimObject::new(ObjectClass::Crate, 2, [0.0, 0.0, -0.5]))
            .unwrap();
        wet.objects.get_mut(wet_h).unwrap().velocity = [4.0, 0.0, -1.0];

        let mut host = RecordingHost::default();
        for _ in 0..20 {
            dry.step(&mut host);
            wet.step(&mut host);
        }
        let d_obj = dry.objects.get(dry_h).unwrap();
        let w_obj = wet.objects.get(wet_h).unwrap();
        assert!(w_obj.velocity[0].abs() < d_obj.velocity[0].abs(), "water should damp horizontal speed");
        assert!(w_obj.position[2] > d_obj.position[2], "water buoyancy should hold crate higher than free-fall");
    }

    #[test]
    fn rigid_body_contacts_separate_colliding_crates_and_conserve_momentum() {
        let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 29);
        world.physics.gravity = 0.0;

        let mut left = SimObject::new(ObjectClass::Crate, 1, [-0.55, 0.0, 0.0]);
        left.velocity = [4.0, 0.0, 0.0];
        left.mass = 2.0;
        left.bounding_radius = 0.5;
        left.material = RigidBodyMaterial::elastic();

        let mut right = SimObject::new(ObjectClass::Crate, 2, [0.55, 0.0, 0.0]);
        right.velocity = [-2.0, 0.0, 0.0];
        right.mass = 1.0;
        right.bounding_radius = 0.5;
        right.material = RigidBodyMaterial::elastic();

        let h_left = world.spawn_object(left).unwrap();
        let h_right = world.spawn_object(right).unwrap();
        let p_initial = 2.0 * 4.0 + 1.0 * (-2.0);

        let mut host = RecordingHost::default();
        for _ in 0..10 {
            world.step(&mut host);
        }

        let a = world.objects.get(h_left).unwrap();
        let b = world.objects.get(h_right).unwrap();
        let p_final = a.mass * a.velocity[0] + b.mass * b.velocity[0];
        assert!((p_final - p_initial).abs() < 1e-3);
        assert!(b.position[0] - a.position[0] > 1.0);
        assert!(b.velocity[0] > 0.0);
    }
}
