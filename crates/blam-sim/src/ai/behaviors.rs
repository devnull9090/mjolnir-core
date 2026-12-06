//! Complete 221-entry AI behavior tree catalog (`dll+0x992bc0..0x9932a8`),
//! 256-bit character behavior mask (`0x16e470`), and task/evaluator enums.

/// Total entries (`0xdd`) in `g_behavior_names` (`dll+0x992bc0`).
pub const AI_BEHAVIOR_TOTAL_COUNT: usize = 221;

/// Number of `------*------` category divider headers inside `g_behavior_names`.
pub const AI_BEHAVIOR_CATEGORY_COUNT: usize = 26;

/// Number of non-divider entries inside `g_behavior_names` (188 concrete definitions + 7 `@`-substate decorators).
pub const AI_BEHAVIOR_CONCRETE_COUNT: usize = 195;

/// Number of entries in `g_behavior_definitions` (`0x993320`) with a non-null `behavior_definition*`.
pub const AI_BEHAVIOR_CONCRETE_DEF_COUNT: usize = 188;

/// Number of `@`-qualified substate decorator entries in `0x993320` whose definition pointer is null.
pub const AI_BEHAVIOR_SUBSTATE_DECORATOR_COUNT: usize = 7;

/// Breakdown of the 188 concrete definitions in `0x993320` by `behavior_type` (`+0x02`):
/// 81 impulses (`0`), 27 composites (`1`), 80 leaf actions (`2`).
pub const AI_BEHAVIOR_IMPULSE_COUNT: usize = 81;
pub const AI_BEHAVIOR_COMPOSITE_COUNT: usize = 27;
pub const AI_BEHAVIOR_ACTION_COUNT: usize = 80;

/// Stride in bytes of each descriptor in `g_behavior_definitions[221]` (`0x993320`).
pub const AI_BEHAVIOR_DEF_ENTRY_STRIDE: usize = 0x18;

/// All 7 `@`-qualified substate decorator indices in `0x993320` (null `behavior_definition*`).
pub const AI_BEHAVIOR_SUBSTATE_DECORATORS: [(u16, &str); AI_BEHAVIOR_SUBSTATE_DECORATOR_COUNT] = [
    (44, "perimeter@timeout_morph"),
    (45, "perimeter@infection_spew"),
    (112, "vehicle_fight@boost"),
    (159, "engineer_control@slave"),
    (160, "engineer_control@free"),
    (161, "engineer_control@equipment"),
    (173, "stealth_stalk@thwarted"),
];

/// Node kind (`behavior_definition + 0x02`) verified across all 188 concrete entries at `0x993320`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum BehaviorNodeKind {
    /// Reactive stimulus / transition trigger (`0x18`-byte struct, 81 entries).
    Impulse = 0,
    /// Parent selector / group node (`0x38`-byte struct, 27 entries).
    Composite = 1,
    /// Concrete leaf action behavior (`0x38`-byte struct, 80 entries).
    Action = 2,
}

/// Verified metadata for a composite selector behavior from CU4 `0x993320`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositeBehaviorSpec {
    pub index: u16,
    pub name: &'static str,
    /// Parent behavior index from `behavior_definition + 0x30` (`None` for `-1`).
    pub parent: Option<u16>,
}

/// All 27 composite (`BehaviorNodeKind::Composite`, `btype == 1`) behaviors verified from `0x993320`.
pub const AI_COMPOSITE_BEHAVIORS: [CompositeBehaviorSpec; AI_BEHAVIOR_COMPOSITE_COUNT] = [
    CompositeBehaviorSpec { index: 1, name: "root", parent: None },
    CompositeBehaviorSpec { index: 5, name: "obey", parent: None },
    CompositeBehaviorSpec { index: 7, name: "ready", parent: None },
    CompositeBehaviorSpec { index: 12, name: "combat", parent: Some(1) },
    CompositeBehaviorSpec { index: 18, name: "broken behavior", parent: Some(1) },
    CompositeBehaviorSpec { index: 29, name: "engage", parent: Some(12) },
    CompositeBehaviorSpec { index: 55, name: "presearch", parent: None },
    CompositeBehaviorSpec { index: 64, name: "search", parent: Some(29) },
    CompositeBehaviorSpec { index: 68, name: "self_preservation", parent: Some(12) },
    CompositeBehaviorSpec { index: 84, name: "retreat", parent: Some(1) },
    CompositeBehaviorSpec { index: 88, name: "cower", parent: None },
    CompositeBehaviorSpec { index: 99, name: "ambush", parent: Some(1) },
    CompositeBehaviorSpec { index: 130, name: "postcombat", parent: None },
    CompositeBehaviorSpec { index: 131, name: "post_postcombat", parent: None },
    CompositeBehaviorSpec { index: 133, name: "shoot_corpse", parent: None },
    CompositeBehaviorSpec { index: 136, name: "alert", parent: None },
    CompositeBehaviorSpec { index: 138, name: "idle", parent: None },
    CompositeBehaviorSpec { index: 141, name: "patrol", parent: None },
    CompositeBehaviorSpec { index: 146, name: "swarm_root", parent: None },
    CompositeBehaviorSpec { index: 174, name: "stealth_stalk_group", parent: None },
    CompositeBehaviorSpec { index: 185, name: "scarab_root", parent: None },
    CompositeBehaviorSpec { index: 187, name: "scarab_combat", parent: None },
    CompositeBehaviorSpec { index: 190, name: "scarab_search", parent: None },
    CompositeBehaviorSpec { index: 193, name: "flying_root", parent: None },
    CompositeBehaviorSpec { index: 195, name: "flying_combat", parent: None },
    CompositeBehaviorSpec { index: 204, name: "lod_root", parent: None },
    CompositeBehaviorSpec { index: 210, name: "activity", parent: None },
];

/// CU4 `e_actor_combat_status` thresholds verified against `0x993320` (`min_cs`).
pub const AI_COMBAT_STATUS_ASLEEP: u8 = 0;
pub const AI_COMBAT_STATUS_IDLE: u8 = 1;
pub const AI_COMBAT_STATUS_ALERT: u8 = 2;
pub const AI_COMBAT_STATUS_ACTIVE: u8 = 3;
pub const AI_COMBAT_STATUS_UNINSPECTED: u8 = 4;
pub const AI_COMBAT_STATUS_BROKEN: u8 = 6;

/// Clean-room top-level AI behavior selector operating over a character's 256-bit
/// [`AiBehaviorMask`], actor combat status (`0..=8`), broken-morale state, and
/// active command script presence.
///
/// Mirrors CU4 `0x993320` minimum combat-status thresholds (`obey` when a command
/// script is active, `broken behavior` >= `6` [`AI_COMBAT_STATUS_BROKEN`],
/// `self_preservation` >= `3` [`AI_COMBAT_STATUS_ACTIVE`], `engage`/`combat` >= `3`,
/// `alert` >= `2` [`AI_COMBAT_STATUS_ALERT`], `guard` >= `1` [`AI_COMBAT_STATUS_IDLE`],
/// `idle`/`root`/`null` at `0`).
pub fn select_top_level_behavior(
    mask: &AiBehaviorMask,
    combat_status: u8,
    morale_broken: bool,
    low_health_retreat: bool,
    has_command_script: bool,
) -> Option<u16> {
    let try_pick = |idx: u16| -> Option<u16> {
        if mask.is_enabled(idx as usize) {
            Some(idx)
        } else {
            None
        }
    };

    if has_command_script {
        if let Some(idx) = try_pick(5) {
            // obey
            return Some(idx);
        }
    }
    if morale_broken && combat_status >= AI_COMBAT_STATUS_BROKEN {
        if let Some(idx) = try_pick(18) {
            // broken behavior
            return Some(idx);
        }
        if let Some(idx) = try_pick(84) {
            // retreat
            return Some(idx);
        }
    }
    if low_health_retreat && combat_status >= AI_COMBAT_STATUS_ACTIVE {
        if let Some(idx) = try_pick(68) {
            // self_preservation
            return Some(idx);
        }
        if let Some(idx) = try_pick(84) {
            // retreat
            return Some(idx);
        }
    }
    if combat_status >= AI_COMBAT_STATUS_ACTIVE {
        if let Some(idx) = try_pick(29) {
            // engage
            return Some(idx);
        }
        if let Some(idx) = try_pick(12) {
            // combat
            return Some(idx);
        }
    }
    if combat_status >= AI_COMBAT_STATUS_ALERT {
        if let Some(idx) = try_pick(136) {
            // alert
            return Some(idx);
        }
        if let Some(idx) = try_pick(29) {
            // engage fallback
            return Some(idx);
        }
        if let Some(idx) = try_pick(12) {
            // combat fallback
            return Some(idx);
        }
    }
    if combat_status >= AI_COMBAT_STATUS_IDLE {
        if let Some(idx) = try_pick(6) {
            // guard
            return Some(idx);
        }
    }
    try_pick(138).or_else(|| try_pick(1)).or_else(|| try_pick(2))
}

/// Complete 221-entry `g_behavior_names` table traced verbatim from `dll+0x992bc0..0x9932a8`.
pub const AI_BEHAVIOR_NAMES: [&str; AI_BEHAVIOR_TOTAL_COUNT] = [
    "------GENERAL------",
    "root",
    "null",
    "null_discrete",
    "interruptable_control",
    "obey",
    "guard",
    "ready",
    "smash_obstacle",
    "destroy_obstacle",
    "perch",
    "blind_panic",
    "combat",
    "interact object behavior",
    "interact object impulse",
    "squad_patrol_behavior",
    "movement_plan_cover_impulse",
    "------BROKEN------",
    "broken behavior",
    "huddle impulse",
    "huddle behavior",
    "kamikaze behavior",
    "broken kamikaze impulse",
    "broken berserk impulse",
    "broken flee impulse",
    "broken scatter impulse",
    "------ENGAGE------",
    "equipment",
    "equipment active camo",
    "engage",
    "fight",
    "fight_positioning",
    "melee_charge",
    "unreachable leap charge",
    "melee_leaping_charge",
    "melee sync attack",
    "grenade_impulse",
    "object throw impulse",
    "anti_vehicle_grenade",
    "stalk",
    "berserk_wander_impulse",
    "leader_abandoned_berserk",
    "unassailable grenade impulse",
    "perimeter",
    "perimeter@timeout_morph",
    "perimeter@infection_spew",
    "suppressing_fire_vehicle",
    "------BERSERK------",
    "shield_depleted_berserk",
    "shield_down_berserk",
    "last_man_berserk",
    "stuck_with_grenade_berserk",
    "surprise_berserk",
    "proximity_berserk",
    "------PRESEARCH------",
    "presearch",
    "uncover",
    "destroy_cover",
    "suppressing fire",
    "grenade_uncover",
    "leap_on_cover",
    "------LEADER------",
    "engage_sync",
    "------SEARCH------",
    "search",
    "find_pursuit",
    "investigate",
    "------SELF-DEFENSE------",
    "self_preservation",
    "cover",
    "avoid",
    "evasion_impulse",
    "dive_impulse",
    "juke_impulse",
    "danger cover impulse",
    "danger crouch impulse",
    "proximity_melee",
    "proximity_self_preservation",
    "unreachable_enemy_cover",
    "unassailable_enemy_cover",
    "scary_target_cover",
    "group_emerge",
    "kungfu_cover",
    "------RETREAT------",
    "retreat",
    "retreat_grenade",
    "flee",
    "flee impulse",
    "cower",
    "low_shield_retreat",
    "scary_target_retreat",
    "leader_dead_retreat",
    "peer_dead_retreat",
    "danger_retreat",
    "proximity_retreat",
    "charge when cornered",
    "surprise_retreat",
    "overheated_weapon_retreat",
    "------AMBUSH------",
    "ambush",
    "coordinated_ambush",
    "proximity_ambush",
    "vulnerable_enemy_ambush",
    "nowhere_to_run_ambush",
    "------VEHICLE------",
    "enter_vehicle",
    "enter_friendly_vehicle",
    "switch_to_friendly_vehicle",
    "vehicle_enter_impulse",
    "vehicle_entry_engage_impulse",
    "vehicle_board",
    "vehicle_fight",
    "vehicle_fight@boost",
    "vehicle_charge",
    "vehicle_ram_behavior",
    "vehicle_cover",
    "damage_vehicle_cover",
    "exposed_rear_cover_impulse",
    "player_endagered_cover_impulse",
    "vehicle_avoid",
    "vehicle_pickup",
    "vehicle_player_pickup",
    "vehicle_exit_impulse",
    "danger_vehicle_exit_impulse",
    "vehicle_flip_impulse",
    "vehicle_flip",
    "vehicle_turtle",
    "vehicle_engage_patrol_impulse",
    "vehicle_engage_wander_impulse",
    "------POSTCOMBAT------",
    "postcombat",
    "post_postcombat",
    "check_friend",
    "shoot_corpse",
    "postcombat_approach",
    "------ALERT------",
    "alert",
    "------IDLE------",
    "idle",
    "wander behavior",
    "flight_wander",
    "patrol",
    "fall_sleep",
    "------BUGGERS------",
    "bugger_ground_uncover",
    "------SWARMS------",
    "swarm_root",
    "swarm_attack",
    "support_attack",
    "infect",
    "scatter",
    "------COMBATFORMS------",
    "combat form berserk control",
    "eject parasite",
    "------SENTINELS------",
    "enforcer weapon control",
    "grapple",
    "------ENGINEER------",
    "engineer_control",
    "engineer_control@slave",
    "engineer_control@free",
    "engineer_control@equipment",
    "engineer_explode",
    "engineer_broken_detonation",
    "boost_allies",
    "------PUREFORMS------",
    "group_morph_impulse",
    "arrival_morph_impulse",
    "pureform_default_impulse",
    "search_morph",
    "stealth_active_camo_control",
    "stealth_damage_morph",
    "stealth_stalk",
    "stealth_stalk@thwarted",
    "stealth_stalk_group",
    "stealth_charge_recover",
    "ranged_proximity_morph",
    "tank_distance_damage_morph",
    "tank_throttle_control",
    "stealth_morph",
    "tank_morph",
    "ranged_morph",
    "ranged_turtle",
    "ranged_uncover",
    "------SCARAB------",
    "scarab_root",
    "scarab_cure_isolation",
    "scarab_combat",
    "scarab_fight",
    "scarab_target_lock",
    "scarab_search",
    "scarab_search_pause",
    "------FLYING------",
    "flying_root",
    "flying_idle",
    "flying_combat",
    "flying_approach",
    "flying_cover",
    "flying_evade",
    "flying_retreat",
    "flying_tail",
    "flying_strafe",
    "flying_dodge_impulse",
    "------LOD------",
    "lod_root",
    "lod_idle",
    "lod_combat",
    "------ATOMS------",
    "go_to",
    "------ACTIVITIES------",
    "activity",
    "posture",
    "activity_default",
    "------SPECIAL------",
    "formation",
    "grunt scared by elite",
    "stunned",
    "cure_isolation",
    "deploy_turret",
    "control",
    "arrange sync action",
];

/// Returns `true` when `name` is one of the 26 `------*------` section dividers.
pub fn is_behavior_category_header(name: &str) -> bool {
    name.starts_with("------") && name.ends_with("------")
}

/// Resolves a behavior name into its `0..221` index inside `g_behavior_names` (`0x16e470`).
pub fn find_behavior_index(name: &str) -> Option<usize> {
    AI_BEHAVIOR_NAMES.iter().position(|&n| n == name)
}

/// Exact 256-bit (`32`-byte) character behavior enable mask built by
/// `character_resolve_behavior_tree` (`dll+0x16e470`, `[rbp-0x28..rbp-0x08]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct AiBehaviorMask {
    pub words: [u64; 4],
}

impl AiBehaviorMask {
    /// Builds a mask by resolving a slice of behavior names from `char_tag+0x50`.
    pub fn from_names(names: &[&str]) -> Self {
        let mut mask = Self::default();
        for &name in names {
            if let Some(idx) = find_behavior_index(name) {
                mask.enable(idx);
            }
        }
        mask
    }

    /// Sets bit `index` (`0..221`).
    pub fn enable(&mut self, index: usize) {
        if index < AI_BEHAVIOR_TOTAL_COUNT {
            self.words[index / 64] |= 1u64 << (index % 64);
        }
    }

    /// Clears bit `index` (`0..221`).
    pub fn disable(&mut self, index: usize) {
        if index < AI_BEHAVIOR_TOTAL_COUNT {
            self.words[index / 64] &= !(1u64 << (index % 64));
        }
    }

    /// Tests whether behavior `index` is enabled.
    pub const fn is_enabled(&self, index: usize) -> bool {
        if index >= AI_BEHAVIOR_TOTAL_COUNT {
            return false;
        }
        (self.words[index / 64] & (1u64 << (index % 64))) != 0
    }

    /// Tests whether a named behavior is enabled.
    pub fn is_name_enabled(&self, name: &str) -> bool {
        find_behavior_index(name).is_some_and(|i| self.is_enabled(i))
    }

    /// Number of enabled behavior bits.
    pub const fn count_enabled(&self) -> u32 {
        self.words[0].count_ones()
            + self.words[1].count_ones()
            + self.words[2].count_ones()
            + self.words[3].count_ones()
    }
}

/// Backed HaloScript AI task status values (`0x97ca20..0x97ca28`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum AiTaskStatus {
    Never = 0,
    Occupied = 1,
    Empty = 2,
    Inactive = 3,
    Exhausted = 4,
}

/// Backed HaloScript AI evaluator combination modes (`0x97ca20..0x97ca24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum AiEvaluatorMode {
    Preference = 0,
    Avoidance = 1,
    Sum = 2,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn behavior_catalog_counts_and_anchors_match_0x992bc0() {
        assert_eq!(AI_BEHAVIOR_NAMES.len(), AI_BEHAVIOR_TOTAL_COUNT);
        let dividers = AI_BEHAVIOR_NAMES
            .iter()
            .filter(|n| is_behavior_category_header(n))
            .count();
        assert_eq!(dividers, AI_BEHAVIOR_CATEGORY_COUNT);
        assert_eq!(AI_BEHAVIOR_TOTAL_COUNT - dividers, AI_BEHAVIOR_CONCRETE_COUNT);

        assert_eq!(find_behavior_index("root"), Some(1));
        assert_eq!(find_behavior_index("engage"), Some(29));
        assert_eq!(find_behavior_index("fight"), Some(30));
        assert_eq!(find_behavior_index("melee_charge"), Some(32));
        assert_eq!(find_behavior_index("scarab_root"), Some(185));
        assert_eq!(find_behavior_index("flying_root"), Some(193));
        assert_eq!(find_behavior_index("arrange sync action"), Some(220));
    }

    #[test]
    fn behavior_mask_256bit_layout_and_resolution() {
        assert_eq!(size_of::<AiBehaviorMask>(), 32);
        let mut mask = AiBehaviorMask::from_names(&["root", "engage", "fight", "flying_strafe"]);
        assert_eq!(mask.count_enabled(), 4);
        assert!(mask.is_name_enabled("engage"));
        assert!(mask.is_name_enabled("flying_strafe"));
        assert!(!mask.is_name_enabled("scarab_root"));
        mask.disable(30); // fight
        assert!(!mask.is_name_enabled("fight"));
        assert_eq!(mask.count_enabled(), 3);
    }

    #[test]
    fn behavior_definitions_taxonomy_and_selector_fallbacks() {
        assert_eq!(BehaviorNodeKind::Impulse as u16, 0);
        assert_eq!(BehaviorNodeKind::Composite as u16, 1);
        assert_eq!(BehaviorNodeKind::Action as u16, 2);
        assert_eq!(
            AI_BEHAVIOR_IMPULSE_COUNT + AI_BEHAVIOR_COMPOSITE_COUNT + AI_BEHAVIOR_ACTION_COUNT,
            AI_BEHAVIOR_CONCRETE_DEF_COUNT
        );
        for &(idx, name) in &AI_BEHAVIOR_SUBSTATE_DECORATORS {
            assert_eq!(AI_BEHAVIOR_NAMES[idx as usize], name);
        }
        for spec in &AI_COMPOSITE_BEHAVIORS {
            assert_eq!(AI_BEHAVIOR_NAMES[spec.index as usize], spec.name);
        }

        // Empty mask returns None.
        let empty = AiBehaviorMask::default();
        assert_eq!(select_top_level_behavior(&empty, 3, false, false, false), None);

        // Fallback chains: broken -> retreat, self_preservation -> retreat, engage -> combat, alert -> combat, guard -> idle -> root -> null.
        let retreat_only = AiBehaviorMask::from_names(&["retreat"]);
        assert_eq!(
            select_top_level_behavior(&retreat_only, AI_COMBAT_STATUS_BROKEN, true, false, false),
            Some(84)
        );
        assert_eq!(
            select_top_level_behavior(&retreat_only, AI_COMBAT_STATUS_ACTIVE, false, true, false),
            Some(84)
        );

        let combat_only = AiBehaviorMask::from_names(&["combat"]);
        assert_eq!(
            select_top_level_behavior(&combat_only, AI_COMBAT_STATUS_ACTIVE, false, false, false),
            Some(12)
        );
        assert_eq!(
            select_top_level_behavior(&combat_only, AI_COMBAT_STATUS_ALERT, false, false, false),
            Some(12)
        );

        let guard_and_root = AiBehaviorMask::from_names(&["guard", "root"]);
        assert_eq!(
            select_top_level_behavior(&guard_and_root, AI_COMBAT_STATUS_IDLE, false, false, false),
            Some(6)
        );
        assert_eq!(
            select_top_level_behavior(&guard_and_root, AI_COMBAT_STATUS_ASLEEP, false, false, false),
            Some(1)
        );

        let null_only = AiBehaviorMask::from_names(&["null"]);
        assert_eq!(
            select_top_level_behavior(&null_only, AI_COMBAT_STATUS_ASLEEP, false, false, false),
            Some(2)
        );
    }
}
