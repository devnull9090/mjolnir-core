//! Complete 221-entry AI behavior tree catalog (`dll+0x992bc0..0x9932a8`),
//! 256-bit character behavior mask (`0x16e470`), and task/evaluator enums.

/// Total entries (`0xdd`) in `g_behavior_names` (`dll+0x992bc0`).
pub const AI_BEHAVIOR_TOTAL_COUNT: usize = 221;

/// Number of `------*------` category divider headers inside `g_behavior_names`.
pub const AI_BEHAVIOR_CATEGORY_COUNT: usize = 26;

/// Number of concrete executable AI behaviors inside `g_behavior_names`.
pub const AI_BEHAVIOR_CONCRETE_COUNT: usize = 195;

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
}
