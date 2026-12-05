//! Complete CU4 `c_simulation_event_definition` catalog (all 71 event types
//! `0..=70`, registered in `0x4d6b90..0x4d6ea0`).

/// All 71 CU4 simulation event types (`0..=70`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SimulationEventType {
    DamageAftermath = 0,
    DamageSectionResponse = 1,
    BreakableSurfaceBreak = 2,
    BreakableSurfaceDamageAoe = 3,
    ProjectileAttached = 4,
    ProjectileDetonate = 5,
    ProjectileImpactEffect = 6,
    ProjectileObjectImpactEffect = 7,
    BipedBoardVehicle = 8,
    BipedPickup = 9,
    WeaponEffect = 10,
    WeaponEmptyClick = 11,
    BipedMeleeClang = 12,
    PlayerAccountBalanceNotification = 13,
    Incident = 14,
    PlayerMoneyGrant = 15,
    UnitZoom = 16,
    GameCampaignMetagamePointsAwarded = 17,
    SceneryAnimation = 18,
    MoverAction = 19,
    MoverStance = 20,
    UnitSpeech = 21,
    ScriptedSoundStart = 22,
    ScriptedSoundStartNonPositional = 23,
    ScriptedSoundStartUnattached = 24,
    ScriptedSoundStop = 25,
    PlayerControlActionTestReset = 26,
    PlayerControlScaleInput = 27,
    PlayerControlLockGaze = 28,
    GameHudBannerMessage = 29,
    MegaloChudMessage = 30,
    AuthorityIgnoredPredictedPosition = 31,
    GameShowScriptedTraining = 32,
    BipedExitVehicle = 33,
    DeviceTouch = 34,
    BipedDebugTeleport = 35,
    BipedAssassinate = 36,
    BipedEquipmentActivation = 37,
    RequestWeaponFire = 38,
    ActionWeaponFire = 39,
    WeaponReload = 40,
    BipedThrowInitiate = 41,
    BipedMeleeInitiate = 42,
    VehicleTrick = 43,
    BipedDodge = 44,
    WeaponPickup = 45,
    WeaponPutAway = 46,
    WeaponDrop = 47,
    WeaponTrade = 48,
    WeaponTetherRequest = 49,
    WeaponPowerRequest = 50,
    VehicleFlip = 51,
    BipedThrowRelease = 52,
    BipedMeleeDamage = 53,
    BipedEnterVehicle = 54,
    BipedVehicleEvict = 55,
    BipedSeatSwitch = 56,
    GameEngineRequestBootPlayer = 57,
    RequestProjectileAttach = 58,
    BipedPickupItemRequest = 59,
    ProjectileSupercombineRequest = 60,
    ObjectRefresh = 61,
    PlayerEditorRequest = 62,
    PlayerPurchaseRequest = 63,
    PlayerLoadoutRequest = 64,
    BipedLaserDesignation = 65,
    PlayerSetRespawnTargetTransform = 66,
    PlayerSetOrbitingCameraTarget = 67,
    PlayerCallForHelpRequest = 68,
    PlayerForceBaseRespawn = 69,
    InsertSavedFilmMarker = 70,
}

impl SimulationEventType {
    pub const COUNT: usize = 71;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        if (raw as usize) < Self::COUNT {
            Some(SIMULATION_EVENTS[raw as usize].id)
        } else {
            None
        }
    }

    pub const fn spec(self) -> &'static SimulationEventSpec {
        &SIMULATION_EVENTS[self as usize]
    }
}

/// Static CU4 metadata for one `c_simulation_event_definition` vtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimulationEventSpec {
    pub id: SimulationEventType,
    pub name: &'static str,
    pub vtable_rva: u32,
    pub payload_size: u32,
    pub entity_ref_count: u8,
    pub delays_entity_deletion: bool,
    pub encode_rva: u32,
    pub decode_rva: u32,
    pub perform_rva: u32,
}

use SimulationEventType as Ev;

/// Complete 71-entry CU4 simulation event definition table (`0..=70`).
pub const SIMULATION_EVENTS: [SimulationEventSpec; SimulationEventType::COUNT] = [
    SimulationEventSpec { id: Ev::DamageAftermath, name: "damage_aftermath", vtable_rva: 0x8c5908, payload_size: 80, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x591f70, decode_rva: 0x592700, perform_rva: 0x592be0 },
    SimulationEventSpec { id: Ev::DamageSectionResponse, name: "damage_section_response", vtable_rva: 0x8c5980, payload_size: 16, entity_ref_count: 1, delays_entity_deletion: true, encode_rva: 0x592f70, decode_rva: 0x593090, perform_rva: 0x593110 },
    SimulationEventSpec { id: Ev::BreakableSurfaceBreak, name: "breakable_surface_break", vtable_rva: 0x8c3e18, payload_size: 40, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x577aa0, decode_rva: 0x577bc0, perform_rva: 0x577c80 },
    SimulationEventSpec { id: Ev::BreakableSurfaceDamageAoe, name: "breakable_surface_damage_aoe", vtable_rva: 0x8c3e90, payload_size: 20, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x577e00, decode_rva: 0x577ed0, perform_rva: 0x577fa0 },
    SimulationEventSpec { id: Ev::ProjectileAttached, name: "projectile_attached", vtable_rva: 0x8c53f8, payload_size: 28, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x58cf10, decode_rva: 0x58cf20, perform_rva: 0x58cf40 },
    SimulationEventSpec { id: Ev::ProjectileDetonate, name: "projectile_detonate", vtable_rva: 0x8c5308, payload_size: 76, entity_ref_count: 2, delays_entity_deletion: true, encode_rva: 0x58d000, decode_rva: 0x58d2f0, perform_rva: 0x58d6a0 },
    SimulationEventSpec { id: Ev::ProjectileImpactEffect, name: "projectile_impact_effect", vtable_rva: 0x8c5380, payload_size: 56, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x58da10, decode_rva: 0x58dcb0, perform_rva: 0x58df20 },
    SimulationEventSpec { id: Ev::ProjectileObjectImpactEffect, name: "projectile_object_impact_effect", vtable_rva: 0x8c54e8, payload_size: 68, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x58e600, decode_rva: 0x58e610, perform_rva: 0x58e870 },
    SimulationEventSpec { id: Ev::BipedBoardVehicle, name: "biped_board_vehicle", vtable_rva: 0x8bdcc8, payload_size: 4, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ea3b0, decode_rva: 0x4ea3f0, perform_rva: 0x4eaf10 },
    SimulationEventSpec { id: Ev::BipedPickup, name: "biped_pickup", vtable_rva: 0x8bd980, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4edd90, decode_rva: 0x4ede20, perform_rva: 0x4eded0 },
    SimulationEventSpec { id: Ev::WeaponEffect, name: "weapon_effect", vtable_rva: 0x8c2998, payload_size: 16, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x556400, decode_rva: 0x556470, perform_rva: 0x006130 },
    SimulationEventSpec { id: Ev::WeaponEmptyClick, name: "weapon_empty_click", vtable_rva: 0x8c28a8, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x5564d0, decode_rva: 0x5565b0, perform_rva: 0x556740 },
    SimulationEventSpec { id: Ev::BipedMeleeClang, name: "biped_melee_clang", vtable_rva: 0x8bd9f8, payload_size: 36, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x4ed860, decode_rva: 0x4ed910, perform_rva: 0x4edaf0 },
    SimulationEventSpec { id: Ev::PlayerAccountBalanceNotification, name: "player_account_balance_notification", vtable_rva: 0x8c3648, payload_size: 8, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575310, decode_rva: 0x575380, perform_rva: 0x5753f0 },
    SimulationEventSpec { id: Ev::Incident, name: "incident", vtable_rva: 0x8c5bc8, payload_size: 44, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x596a70, decode_rva: 0x596a80, perform_rva: 0x596aa0 },
    SimulationEventSpec { id: Ev::PlayerMoneyGrant, name: "player_money_grant", vtable_rva: 0x8c3558, payload_size: 8, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575210, decode_rva: 0x575280, perform_rva: 0x006130 },
    SimulationEventSpec { id: Ev::UnitZoom, name: "unit_zoom", vtable_rva: 0x8bd548, payload_size: 4, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4ee9b0, decode_rva: 0x4ee9f0, perform_rva: 0x4eea20 },
    SimulationEventSpec { id: Ev::GameCampaignMetagamePointsAwarded, name: "game_campaign_metagame_points_awarded", vtable_rva: 0x8c42b8, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x57d540, decode_rva: 0x57d650, perform_rva: 0x57d6b0 },
    SimulationEventSpec { id: Ev::SceneryAnimation, name: "scenery_animation", vtable_rva: 0x8c4d88, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x588a90, decode_rva: 0x588c20, perform_rva: 0x588db0 },
    SimulationEventSpec { id: Ev::MoverAction, name: "mover_action", vtable_rva: 0x8c23b0, payload_size: 76, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x54f170, decode_rva: 0x54f900, perform_rva: 0x54fe30 },
    SimulationEventSpec { id: Ev::MoverStance, name: "mover_stance", vtable_rva: 0x8c2338, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x54ff20, decode_rva: 0x550030, perform_rva: 0x550090 },
    SimulationEventSpec { id: Ev::UnitSpeech, name: "unit_speech", vtable_rva: 0x8c2298, payload_size: 16, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x54d4b0, decode_rva: 0x54d5f0, perform_rva: 0x54d690 },
    SimulationEventSpec { id: Ev::ScriptedSoundStart, name: "scripted_sound_start", vtable_rva: 0x8c49f8, payload_size: 16, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x583780, decode_rva: 0x583810, perform_rva: 0x5838b0 },
    SimulationEventSpec { id: Ev::ScriptedSoundStartNonPositional, name: "scripted_sound_start_non_positional", vtable_rva: 0x8c4908, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x583900, decode_rva: 0x583940, perform_rva: 0x5839c0 },
    SimulationEventSpec { id: Ev::ScriptedSoundStartUnattached, name: "scripted_sound_start_unattached", vtable_rva: 0x8c4980, payload_size: 52, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x583a00, decode_rva: 0x583a40, perform_rva: 0x583ab0 },
    SimulationEventSpec { id: Ev::ScriptedSoundStop, name: "scripted_sound_stop", vtable_rva: 0x8c4890, payload_size: 4, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x583b00, decode_rva: 0x583b20, perform_rva: 0x583c80 },
    SimulationEventSpec { id: Ev::PlayerControlActionTestReset, name: "player_control_action_test_reset", vtable_rva: 0x8c3828, payload_size: 2, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575ac0, decode_rva: 0x575b00, perform_rva: 0x575b30 },
    SimulationEventSpec { id: Ev::PlayerControlScaleInput, name: "player_control_scale_input", vtable_rva: 0x8c3918, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575b90, decode_rva: 0x575d10, perform_rva: 0x575dc0 },
    SimulationEventSpec { id: Ev::PlayerControlLockGaze, name: "player_control_lock_gaze", vtable_rva: 0x8c36c0, payload_size: 20, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575e30, decode_rva: 0x575f20, perform_rva: 0x575fb0 },
    SimulationEventSpec { id: Ev::GameHudBannerMessage, name: "game_hud_banner_message", vtable_rva: 0x8c5a30, payload_size: 4, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x593520, decode_rva: 0x593530, perform_rva: 0x593550 },
    SimulationEventSpec { id: Ev::MegaloChudMessage, name: "megalo_chud_message", vtable_rva: 0x8c0e30, payload_size: 32, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x515900, decode_rva: 0x515c00, perform_rva: 0x515d50 },
    SimulationEventSpec { id: Ev::AuthorityIgnoredPredictedPosition, name: "authority_ignored_predicted_position", vtable_rva: 0x8c37b0, payload_size: 0, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x576030 },
    SimulationEventSpec { id: Ev::GameShowScriptedTraining, name: "game_show_scripted_training", vtable_rva: 0x8c5aa8, payload_size: 4, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x58b810, decode_rva: 0x58b850, perform_rva: 0x593560 },
    SimulationEventSpec { id: Ev::BipedExitVehicle, name: "biped_exit_vehicle", vtable_rva: 0x8bda70, payload_size: 8, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ea6b0, decode_rva: 0x4ea750, perform_rva: 0x4ea790 },
    SimulationEventSpec { id: Ev::DeviceTouch, name: "device_touch", vtable_rva: 0x8c5748, payload_size: 0, entity_ref_count: 2, delays_entity_deletion: true, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x591dc0 },
    SimulationEventSpec { id: Ev::BipedDebugTeleport, name: "biped_debug_teleport", vtable_rva: 0x8bd638, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4ee7e0, decode_rva: 0x4ee800, perform_rva: 0x006130 },
    SimulationEventSpec { id: Ev::BipedAssassinate, name: "biped_assassinate", vtable_rva: 0x8bdb60, payload_size: 116, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ea8b0, decode_rva: 0x4eaa50, perform_rva: 0x4eab00 },
    SimulationEventSpec { id: Ev::BipedEquipmentActivation, name: "biped_equipment_activation", vtable_rva: 0x8bd4d0, payload_size: 20, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4ee370, decode_rva: 0x4ee490, perform_rva: 0x4ee670 },
    SimulationEventSpec { id: Ev::RequestWeaponFire, name: "request_weapon_fire", vtable_rva: 0x8c26c8, payload_size: 944, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x5529c0, decode_rva: 0x553060, perform_rva: 0x553840 },
    SimulationEventSpec { id: Ev::ActionWeaponFire, name: "action_weapon_fire", vtable_rva: 0x8c25d8, payload_size: 944, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x553e30, decode_rva: 0x5545c0, perform_rva: 0x553840 },
    SimulationEventSpec { id: Ev::WeaponReload, name: "weapon_reload", vtable_rva: 0x8c2650, payload_size: 4, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x554fb0, decode_rva: 0x5550d0, perform_rva: 0x5552d0 },
    SimulationEventSpec { id: Ev::BipedThrowInitiate, name: "biped_throw_initiate", vtable_rva: 0x8bd818, payload_size: 8, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4eb380, decode_rva: 0x4eb470, perform_rva: 0x4eb640 },
    SimulationEventSpec { id: Ev::BipedMeleeInitiate, name: "biped_melee_initiate", vtable_rva: 0x8bd728, payload_size: 8, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ed2a0, decode_rva: 0x4ed370, perform_rva: 0x4ed510 },
    SimulationEventSpec { id: Ev::VehicleTrick, name: "vehicle_trick", vtable_rva: 0x8c50b8, payload_size: 4, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x58b810, decode_rva: 0x58b850, perform_rva: 0x58b870 },
    SimulationEventSpec { id: Ev::BipedDodge, name: "biped_dodge", vtable_rva: 0x8bd5c0, payload_size: 16, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4ee840, decode_rva: 0x4ee920, perform_rva: 0x4ee970 },
    SimulationEventSpec { id: Ev::WeaponPickup, name: "weapon_pickup", vtable_rva: 0x8c2560, payload_size: 8, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x555e40, decode_rva: 0x555f30, perform_rva: 0x555fc0 },
    SimulationEventSpec { id: Ev::WeaponPutAway, name: "weapon_put_away", vtable_rva: 0x8c24e8, payload_size: 8, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x555990, decode_rva: 0x5559d0, perform_rva: 0x555ce0 },
    SimulationEventSpec { id: Ev::WeaponDrop, name: "weapon_drop", vtable_rva: 0x8c2920, payload_size: 8, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x555990, decode_rva: 0x5559d0, perform_rva: 0x555b70 },
    SimulationEventSpec { id: Ev::WeaponTrade, name: "weapon_trade", vtable_rva: 0x8c2830, payload_size: 0, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x5569e0 },
    SimulationEventSpec { id: Ev::WeaponTetherRequest, name: "weapon_tether_request", vtable_rva: 0x8c2740, payload_size: 8, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x556b20, decode_rva: 0x556b90, perform_rva: 0x556d20 },
    SimulationEventSpec { id: Ev::WeaponPowerRequest, name: "weapon_power_request", vtable_rva: 0x8c27b8, payload_size: 12, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x556e70, decode_rva: 0x556f90, perform_rva: 0x557170 },
    SimulationEventSpec { id: Ev::VehicleFlip, name: "vehicle_flip", vtable_rva: 0x8c5040, payload_size: 0, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x58b690 },
    SimulationEventSpec { id: Ev::BipedThrowRelease, name: "biped_throw_release", vtable_rva: 0x8bd7a0, payload_size: 64, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4eb8d0, decode_rva: 0x4eba70, perform_rva: 0x4ebd20 },
    SimulationEventSpec { id: Ev::BipedMeleeDamage, name: "biped_melee_damage", vtable_rva: 0x8bd6b0, payload_size: 76, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ec470, decode_rva: 0x4ec8b0, perform_rva: 0x4ed1f0 },
    SimulationEventSpec { id: Ev::BipedEnterVehicle, name: "biped_enter_vehicle", vtable_rva: 0x8bdae8, payload_size: 4, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ea3b0, decode_rva: 0x4ea3f0, perform_rva: 0x4ea410 },
    SimulationEventSpec { id: Ev::BipedVehicleEvict, name: "biped_vehicle_evict", vtable_rva: 0x8bdc50, payload_size: 0, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x4eb1e0 },
    SimulationEventSpec { id: Ev::BipedSeatSwitch, name: "biped_seat_switch", vtable_rva: 0x8bdbd8, payload_size: 0, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x4eb2f0 },
    SimulationEventSpec { id: Ev::GameEngineRequestBootPlayer, name: "game_engine_request_boot_player", vtable_rva: 0x8c5b50, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x5966f0, decode_rva: 0x596800, perform_rva: 0x596850 },
    SimulationEventSpec { id: Ev::RequestProjectileAttach, name: "request_projectile_attach", vtable_rva: 0x8c5560, payload_size: 96, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x58ec10, decode_rva: 0x58ec50, perform_rva: 0x58ec90 },
    SimulationEventSpec { id: Ev::BipedPickupItemRequest, name: "biped_pickup_item_request", vtable_rva: 0x8bd908, payload_size: 2, entity_ref_count: 2, delays_entity_deletion: false, encode_rva: 0x4ee080, decode_rva: 0x4ee130, perform_rva: 0x4ee170 },
    SimulationEventSpec { id: Ev::ProjectileSupercombineRequest, name: "projectile_supercombine_request", vtable_rva: 0x8c5470, payload_size: 4, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x58e900, decode_rva: 0x58e920, perform_rva: 0x58ea80 },
    SimulationEventSpec { id: Ev::ObjectRefresh, name: "object_refresh", vtable_rva: 0x8c0800, payload_size: 4, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x006130, decode_rva: 0x067550, perform_rva: 0x50a280 },
    SimulationEventSpec { id: Ev::PlayerEditorRequest, name: "player_editor_request", vtable_rva: 0x8c3a08, payload_size: 64, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x5745f0, decode_rva: 0x574600, perform_rva: 0x574620 },
    SimulationEventSpec { id: Ev::PlayerPurchaseRequest, name: "player_purchase_request", vtable_rva: 0x8c3990, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x574f00, decode_rva: 0x574f80, perform_rva: 0x575000 },
    SimulationEventSpec { id: Ev::PlayerLoadoutRequest, name: "player_loadout_request", vtable_rva: 0x8c3a80, payload_size: 8, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x5750a0, decode_rva: 0x575110, perform_rva: 0x575160 },
    SimulationEventSpec { id: Ev::BipedLaserDesignation, name: "biped_laser_designation", vtable_rva: 0x8bd890, payload_size: 1, entity_ref_count: 1, delays_entity_deletion: false, encode_rva: 0x4ee2c0, decode_rva: 0x4ee300, perform_rva: 0x4ee320 },
    SimulationEventSpec { id: Ev::PlayerSetRespawnTargetTransform, name: "player_set_respawn_target_transform", vtable_rva: 0x8c35d0, payload_size: 28, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575490, decode_rva: 0x5754e0, perform_rva: 0x575560 },
    SimulationEventSpec { id: Ev::PlayerSetOrbitingCameraTarget, name: "player_set_orbiting_camera_target", vtable_rva: 0x8c3468, payload_size: 12, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575640, decode_rva: 0x5756b0, perform_rva: 0x575730 },
    SimulationEventSpec { id: Ev::PlayerCallForHelpRequest, name: "player_call_for_help_request", vtable_rva: 0x8c34e0, payload_size: 2, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575840, decode_rva: 0x575850, perform_rva: 0x006130 },
    SimulationEventSpec { id: Ev::PlayerForceBaseRespawn, name: "player_force_base_respawn", vtable_rva: 0x8c38a0, payload_size: 2, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x575840, decode_rva: 0x575850, perform_rva: 0x575940 },
    SimulationEventSpec { id: Ev::InsertSavedFilmMarker, name: "insert_saved_film_marker", vtable_rva: 0x8c3738, payload_size: 36, entity_ref_count: 0, delays_entity_deletion: false, encode_rva: 0x5760c0, decode_rva: 0x576180, perform_rva: 0x576250 },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_catalog_invariants() {
        let mut delays_count = 0;
        for (idx, spec) in SIMULATION_EVENTS.iter().enumerate() {
            assert_eq!(spec.id as usize, idx);
            assert_eq!(SimulationEventType::from_raw(idx as u8), Some(spec.id));
            assert!(spec.entity_ref_count <= 2);
            if spec.delays_entity_deletion {
                delays_count += 1;
            }
        }
        assert_eq!(delays_count, 3);
        assert_eq!(Ev::PlayerEditorRequest.spec().payload_size, 64);
        assert_eq!(Ev::RequestWeaponFire.spec().payload_size, 944);
        assert_eq!(SimulationEventType::from_raw(71), None);
    }
}
