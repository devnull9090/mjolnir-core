//! Executable clean-room weapons, projectiles, Reach armor-ability equipment,
//! and 64-object bounding-sphere area-damage candidate search
//! (`docs/engine_combat_weapons.md`, `docs/engine_area_damage.md`).

use crate::combat::{DamageRollInput, EquipmentTypeFlag, AREA_DAMAGE_CANDIDATE_CAP};

/// Runtime state of a single weapon slot (`weap`, `0x330` B datum model).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSlotState {
    pub weapon_tag: u32,
    pub projectile_tag: u32,
    pub rounds_loaded: u16,
    pub magazine_capacity: u16,
    pub reserve_ammo: u16,
    pub battery_heat: f32,
    pub heat_per_shot: f32,
    pub cool_rate_per_sec: f32,
    pub overheated: bool,
    pub cooldown_ticks: u16,
    pub fire_interval_ticks: u16,
    pub reload_ticks_remaining: u16,
    pub reload_duration_ticks: u16,
    pub projectile_speed: f32,
    pub projectile_gravity_scale: f32,
    pub projectile_max_ticks: u32,
    pub detonate_on_expire: bool,
    pub splash_inner_radius: f32,
    pub splash_outer_radius: f32,
    pub damage: DamageRollInput,
    pub jpt_flags: u16,
}

impl WeaponSlotState {
    /// Clean-room Assault Rifle preset (600 RPM = 6 ticks/shot at 60 Hz, 32-round mag).
    pub fn assault_rifle(weapon_tag: u32, projectile_tag: u32) -> Self {
        Self {
            weapon_tag,
            projectile_tag,
            rounds_loaded: 32,
            magazine_capacity: 32,
            reserve_ammo: 192,
            battery_heat: 0.0,
            heat_per_shot: 0.0,
            cool_rate_per_sec: 0.5,
            overheated: false,
            cooldown_ticks: 0,
            fire_interval_ticks: 6,
            reload_ticks_remaining: 0,
            reload_duration_ticks: 90,
            projectile_speed: 60.0,
            projectile_gravity_scale: 0.0,
            projectile_max_ticks: 120,
            detonate_on_expire: false,
            splash_inner_radius: 0.0,
            splash_outer_radius: 0.0,
            damage: DamageRollInput {
                damage_minimum: 8.0,
                damage_lower_bound: 8.0,
                damage_upper_bound: 10.0,
                bonus_damage: 0.0,
                damage_scale: 1.0,
                modifier_scale: 1.0,
                apply_bonus: false,
            },
            jpt_flags: 0,
        }
    }

    /// Clean-room Rocket Launcher preset with linear radial area-damage splash
    /// (`inner=1.5`, `outer=4.5` wu, `damage_minimum=0.0` so falloff scales smoothly to 0 at edge).
    pub fn rocket_launcher(weapon_tag: u32, projectile_tag: u32) -> Self {
        Self {
            weapon_tag,
            projectile_tag,
            rounds_loaded: 2,
            magazine_capacity: 2,
            reserve_ammo: 6,
            battery_heat: 0.0,
            heat_per_shot: 0.0,
            cool_rate_per_sec: 0.5,
            overheated: false,
            cooldown_ticks: 0,
            fire_interval_ticks: 60,
            reload_ticks_remaining: 0,
            reload_duration_ticks: 150,
            projectile_speed: 20.0,
            projectile_gravity_scale: 0.0,
            projectile_max_ticks: 300,
            detonate_on_expire: false,
            splash_inner_radius: 1.5,
            splash_outer_radius: 4.5,
            damage: DamageRollInput {
                damage_minimum: 0.0,
                damage_lower_bound: 220.0,
                damage_upper_bound: 220.0,
                bonus_damage: 0.0,
                damage_scale: 1.0,
                modifier_scale: 1.0,
                apply_bonus: false,
            },
            jpt_flags: 0,
        }
    }

    /// Attempts to fire one round, consuming ammo/adding heat and starting fire cooldown.
    pub fn try_fire(&mut self) -> bool {
        if self.cooldown_ticks > 0 || self.reload_ticks_remaining > 0 || self.overheated {
            return false;
        }
        if self.magazine_capacity > 0 {
            if self.rounds_loaded == 0 {
                return false;
            }
            self.rounds_loaded -= 1;
        }
        if self.heat_per_shot > 0.0 {
            self.battery_heat = (self.battery_heat + self.heat_per_shot).min(1.0);
            if self.battery_heat >= 1.0 {
                self.overheated = true;
            }
        }
        self.cooldown_ticks = self.fire_interval_ticks.max(1);
        true
    }

    /// Starts reloading if the magazine is partial and reserve ammo is available.
    pub fn start_reload(&mut self) -> bool {
        if self.reload_ticks_remaining > 0
            || self.magazine_capacity == 0
            || self.rounds_loaded >= self.magazine_capacity
            || self.reserve_ammo == 0
        {
            return false;
        }
        self.reload_ticks_remaining = self.reload_duration_ticks.max(1);
        true
    }

    /// Steps cooldown, reload completion, and plasma heat dissipation for one tick.
    pub fn step(&mut self, dt: f32) {
        self.cooldown_ticks = self.cooldown_ticks.saturating_sub(1);
        if self.reload_ticks_remaining > 0 {
            self.reload_ticks_remaining -= 1;
            if self.reload_ticks_remaining == 0 {
                let needed = self.magazine_capacity.saturating_sub(self.rounds_loaded);
                let taken = needed.min(self.reserve_ammo);
                self.rounds_loaded += taken;
                self.reserve_ammo -= taken;
            }
        }
        if self.battery_heat > 0.0
            && dt.is_finite()
            && dt > 0.0
            && self.cool_rate_per_sec.is_finite()
            && self.cool_rate_per_sec > 0.0
        {
            self.battery_heat = (self.battery_heat - self.cool_rate_per_sec * dt).clamp(0.0, 1.0);
            if self.overheated && self.battery_heat <= 0.05 {
                self.overheated = false;
            }
        }
    }
}

/// Live in-flight projectile (`proj`, `0x24c` B datum model).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveProjectile {
    pub projectile_tag: u32,
    pub owner_player_handle: Option<u32>,
    pub owner_unit_handle: u32,
    pub team: i8,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub gravity_scale: f32,
    pub collision_radius: f32,
    pub age_ticks: u32,
    pub max_ticks: u32,
    pub detonate_on_expire: bool,
    pub splash_inner_radius: f32,
    pub splash_outer_radius: f32,
    pub damage: DamageRollInput,
    pub jpt_flags: u16,
}

/// Reach armor-ability / equipment runtime state (`eqip`, `eqip_tag+0x230` flags).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquipmentLoadout {
    pub type_flags: u32,
    /// Energy level in `[0.0, 1.0]`.
    pub energy: f32,
    pub drain_per_sec: f32,
    pub recharge_per_sec: f32,
    pub active: bool,
}

impl EquipmentLoadout {
    pub fn new(flag: EquipmentTypeFlag) -> Self {
        Self {
            type_flags: flag.mask(),
            energy: 1.0,
            drain_per_sec: 0.25,
            recharge_per_sec: 0.20,
            active: false,
        }
    }

    pub const fn has_flag(&self, flag: EquipmentTypeFlag) -> bool {
        (self.type_flags & flag.mask()) != 0
    }

    /// Activates or deactivates the equipment ability (requires finite `energy > 0.05` to activate).
    pub fn set_active(&mut self, enable: bool) -> bool {
        if enable {
            if !self.energy.is_finite() || self.energy <= 0.05 {
                return false;
            }
            self.active = true;
            true
        } else {
            self.active = false;
            true
        }
    }

    /// Steps energy drain while active or recharge while inactive (guards non-finite / negative `dt`).
    pub fn step(&mut self, dt: f32) {
        if !self.energy.is_finite() {
            self.energy = 0.0;
            self.active = false;
            return;
        }
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if self.active {
            let drain = if self.drain_per_sec.is_finite() {
                self.drain_per_sec.max(0.0)
            } else {
                0.0
            };
            self.energy = (self.energy - drain * dt).clamp(0.0, 1.0);
            if self.energy <= 0.0 {
                self.active = false;
            }
        } else {
            let recharge = if self.recharge_per_sec.is_finite() {
                self.recharge_per_sec.max(0.0)
            } else {
                0.0
            };
            self.energy = (self.energy + recharge * dt).clamp(0.0, 1.0);
        }
    }

    /// Movement speed multiplier (`1.5x` while Reach `Sprint` is active).
    pub const fn movement_speed_multiplier(&self) -> f32 {
        if self.active && self.has_flag(EquipmentTypeFlag::Sprint) {
            1.5
        } else {
            1.0
        }
    }

    /// True while Reach `InvincibilityMode` (Armor Lock) blocks incoming damage.
    pub const fn blocks_damage(&self) -> bool {
        self.active && self.has_flag(EquipmentTypeFlag::InvincibilityMode)
    }

    /// Vertical jetpack thrust acceleration (`2.2 * gravity`) while `JetPack` is active.
    pub fn jetpack_thrust(&self, gravity: f32) -> f32 {
        if self.active && self.has_flag(EquipmentTypeFlag::JetPack) && gravity.is_finite() {
            2.2 * gravity
        } else {
            0.0
        }
    }
}

/// Candidate input for the CU4 64-object area-damage sphere search (`docs/engine_area_damage.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaDamageCandidate {
    pub handle: u32,
    pub position: [f32; 3],
    pub bounding_radius: f32,
    pub damageable: bool,
}

/// Hit produced by [`evaluate_area_damage_candidates`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaDamageHit {
    pub handle: u32,
    pub distance: f32,
    /// Radial falloff scale in `[0.0, 1.0]`.
    pub falloff_scale: f32,
}

/// Pure-Rust reimplementation of CU4's area-damage sphere search (`docs/engine_area_damage.md`,
/// `AREA_DAMAGE_CANDIDATE_CAP = 64`):
///
/// 1. Collects at most the **first 64 objects** whose bounding spheres intersect
///    `outer_radius` (`dist(origin, pos) <= outer_radius + bounding_radius.max(0.0)`).
///    Crucially, undamageable objects with large bounding spheres still consume
///    slots in the 64-object cap (matching #526).
/// 2. Evaluates linear radial damage falloff across `[inner_radius, outer_radius]`
///    for each damageable candidate in that 64-slot shortlist.
pub fn evaluate_area_damage_candidates(
    origin: [f32; 3],
    inner_radius: f32,
    outer_radius: f32,
    candidates: &[AreaDamageCandidate],
) -> Vec<AreaDamageHit> {
    if !outer_radius.is_finite() || outer_radius <= 0.0 {
        return Vec::new();
    }
    let inner = if inner_radius.is_finite() {
        inner_radius.clamp(0.0, outer_radius)
    } else {
        0.0
    };

    // Phase 1: 64-object bounding-sphere shortlist (including undamageable objects!)
    let mut shortlist = Vec::with_capacity(AREA_DAMAGE_CANDIDATE_CAP);
    for &c in candidates {
        if shortlist.len() >= AREA_DAMAGE_CANDIDATE_CAP {
            break;
        }
        let br = if c.bounding_radius.is_finite() {
            c.bounding_radius.max(0.0)
        } else {
            0.0
        };
        let dx = c.position[0] - origin[0];
        let dy = c.position[1] - origin[1];
        let dz = c.position[2] - origin[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist <= outer_radius + br {
            shortlist.push((c, dist));
        }
    }

    // Phase 2: radial falloff for damageable targets in the 64-slot shortlist
    let mut hits = Vec::new();
    for (c, dist) in shortlist {
        if !c.damageable || dist > outer_radius {
            continue;
        }
        let falloff_scale = if dist <= inner || (outer_radius - inner) <= 1e-6 {
            1.0
        } else {
            (1.0 - (dist - inner) / (outer_radius - inner)).clamp(0.0, 1.0)
        };
        if falloff_scale > 0.0 {
            hits.push(AreaDamageHit {
                handle: c.handle,
                distance: dist,
                falloff_scale,
            });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_damage_enforces_64_object_cap_including_undamageable_scenery() {
        // 64 undamageable props with large bounding radius saturate the 64-object shortlist (#526)
        let mut candidates = Vec::new();
        for i in 0..AREA_DAMAGE_CANDIDATE_CAP {
            candidates.push(AreaDamageCandidate {
                handle: i as u32 + 1,
                position: [10.0, 0.0, 0.0],
                bounding_radius: 20.0,
                damageable: false,
            });
        }
        // 65th object is a damageable player standing right on the blast origin -> excluded by cap!
        candidates.push(AreaDamageCandidate {
            handle: 999,
            position: [0.0, 0.0, 0.0],
            bounding_radius: 0.5,
            damageable: true,
        });
        let hits = evaluate_area_damage_candidates([0.0; 3], 1.0, 5.0, &candidates);
        assert!(hits.is_empty());

        // With 63 props instead, the 64th candidate (player) gets full 1.0 damage at origin
        candidates.remove(0);
        let hits2 = evaluate_area_damage_candidates([0.0; 3], 1.0, 5.0, &candidates);
        assert_eq!(hits2.len(), 1);
        assert_eq!(hits2[0].handle, 999);
        assert_eq!(hits2[0].falloff_scale, 1.0);
    }

    #[test]
    fn weapon_firing_reload_and_equipment_modifiers_work() {
        let mut ar = WeaponSlotState::assault_rifle(1, 2);
        assert!(ar.try_fire());
        assert_eq!(ar.rounds_loaded, 31);
        assert!(!ar.try_fire()); // cooldown active
        for _ in 0..6 {
            ar.step(1.0 / 60.0);
        }
        assert!(ar.try_fire());
        assert!(ar.start_reload());
        for _ in 0..90 {
            ar.step(1.0 / 60.0);
        }
        assert_eq!(ar.rounds_loaded, 32);

        let mut lock = EquipmentLoadout::new(EquipmentTypeFlag::InvincibilityMode);
        assert!(!lock.blocks_damage());
        assert!(lock.set_active(true));
        assert!(lock.blocks_damage());
        for _ in 0..300 {
            lock.step(1.0 / 60.0);
        }
        assert!(!lock.blocks_damage()); // energy exhausted -> deactivated
    }
}
