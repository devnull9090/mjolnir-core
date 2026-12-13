//! Sequential-impulse (projected Gauss-Seidel) rigid-body contact solver
//! with restitution, Baumgarte penetration stabilization, and Coulomb friction.
//!
//! Coordinates cleanly with [`crate::geometry::CollisionWorld`] BVH contacts
//! and [`crate::sim_core::SimulationWorld`].

use crate::geometry::CollisionWorld;

/// Surface material properties controlling bounce (restitution) and Coulomb friction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBodyMaterial {
    /// Coefficient of restitution in `[0.0, 1.0]` (`0.0` = inelastic, `1.0` = elastic).
    pub restitution: f32,
    /// Static Coulomb friction coefficient (`>= 0.0`).
    pub static_friction: f32,
    /// Kinetic/dynamic Coulomb friction coefficient (`>= 0.0`).
    pub dynamic_friction: f32,
}

impl Default for RigidBodyMaterial {
    fn default() -> Self {
        Self {
            restitution: 0.2,
            static_friction: 0.5,
            dynamic_friction: 0.35,
        }
    }
}

impl RigidBodyMaterial {
    /// Default material for bipeds (`0.0` restitution so characters do not bounce on landing).
    pub const fn biped() -> Self {
        Self {
            restitution: 0.0,
            static_friction: 0.65,
            dynamic_friction: 0.5,
        }
    }

    /// Perfectly elastic frictionless material.
    pub const fn elastic() -> Self {
        Self {
            restitution: 1.0,
            static_friction: 0.0,
            dynamic_friction: 0.0,
        }
    }

    /// Combines two body materials across a contact pair.
    pub fn combine(a: Self, b: Self) -> Self {
        let clamp_nonneg = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let e_a = if a.restitution.is_finite() {
            a.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let e_b = if b.restitution.is_finite() {
            b.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let sf = (clamp_nonneg(a.static_friction) * clamp_nonneg(b.static_friction)).sqrt();
        let df = (clamp_nonneg(a.dynamic_friction) * clamp_nonneg(b.dynamic_friction)).sqrt();
        Self {
            restitution: e_a.max(e_b),
            static_friction: sf,
            dynamic_friction: df.min(sf),
        }
    }
}

/// Configuration for the iterative projected Gauss-Seidel contact solver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactSolverConfig {
    /// Number of sequential-impulse relaxation passes per tick.
    pub iterations: usize,
    /// Baumgarte position-correction factor (`[0.0, 0.5]`, default `0.2`).
    pub baumgarte_beta: f32,
    /// Allowed overlap before positional stabilization kicks in (wu, default `0.005`).
    pub penetration_slop: f32,
    /// Minimum normal impact speed before restitution triggers (wu/s, default `0.5`).
    pub restitution_velocity_threshold: f32,
}

impl Default for ContactSolverConfig {
    fn default() -> Self {
        Self {
            iterations: 4,
            baumgarte_beta: 0.2,
            penetration_slop: 0.005,
            restitution_velocity_threshold: 0.5,
        }
    }
}

/// Dynamic or kinematic rigid-body sphere state consumed by [`solve_contacts`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBodyState {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    /// Inverse mass (`1.0 / mass`; `0.0` represents a static/kinematic infinite-mass body).
    pub inv_mass: f32,
    pub radius: f32,
    pub material: RigidBodyMaterial,
}

impl RigidBodyState {
    pub fn from_mass(
        position: [f32; 3],
        velocity: [f32; 3],
        mass: f32,
        radius: f32,
        material: RigidBodyMaterial,
    ) -> Self {
        let inv_mass = if mass.is_finite() && mass > 1e-6 {
            1.0 / mass
        } else {
            0.0
        };
        Self {
            position,
            velocity,
            inv_mass,
            radius: if radius.is_finite() && radius > 0.0 {
                radius
            } else {
                0.0
            },
            material,
        }
    }

    pub fn is_finite(&self) -> bool {
        self.position.iter().all(|v| v.is_finite())
            && self.velocity.iter().all(|v| v.is_finite())
            && self.inv_mass.is_finite()
            && self.inv_mass >= 0.0
            && self.radius.is_finite()
            && self.radius >= 0.0
    }
}

/// Single point/normal contact manifold.
///
/// `normal` points **out of `body_b` (or world geometry) into `body_a`**.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactManifold {
    pub body_a: usize,
    pub body_b: Option<usize>,
    pub normal: [f32; 3],
    pub penetration: f32,
    pub material: RigidBodyMaterial,
}

/// Detects overlapping dynamic/kinematic sphere pairs and emits [`ContactManifold`] entries.
pub fn detect_sphere_sphere_contacts(bodies: &[RigidBodyState]) -> Vec<ContactManifold> {
    let mut contacts = Vec::new();
    for i in 0..bodies.len() {
        let a = &bodies[i];
        if !a.is_finite() || a.radius <= 0.0 {
            continue;
        }
        for (j, b) in bodies.iter().enumerate().skip(i + 1) {
            if !b.is_finite() || b.radius <= 0.0 {
                continue;
            }
            if a.inv_mass == 0.0 && b.inv_mass == 0.0 {
                continue;
            }
            let sum_r = a.radius + b.radius;
            let dx = a.position[0] - b.position[0];
            let dy = a.position[1] - b.position[1];
            let dz = a.position[2] - b.position[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if !dist_sq.is_finite() || dist_sq >= sum_r * sum_r {
                continue;
            }
            let (normal, dist) = if dist_sq > 1e-12 {
                let d = dist_sq.sqrt();
                ([dx / d, dy / d, dz / d], d)
            } else {
                ([0.0, 0.0, 1.0], 0.0)
            };
            let penetration = (sum_r - dist).max(0.0);
            contacts.push(ContactManifold {
                body_a: i,
                body_b: Some(j),
                normal,
                penetration,
                material: RigidBodyMaterial::combine(a.material, b.material),
            });
        }
    }
    contacts
}

/// Detects static world BVH contacts for dynamic bodies using downward/omni probes via
/// [`CollisionWorld::resolve_sphere_contacts`] and emits `body_b = None` manifolds.
pub fn detect_world_sphere_contacts(
    bodies: &[RigidBodyState],
    world: &CollisionWorld,
    world_material: RigidBodyMaterial,
) -> Vec<ContactManifold> {
    if world.is_empty() {
        return Vec::new();
    }
    let mut contacts = Vec::new();
    for (idx, body) in bodies.iter().enumerate() {
        if !body.is_finite() || body.inv_mass <= 0.0 || body.radius <= 0.0 {
            continue;
        }
        let (resolved, _) = world.resolve_sphere_contacts(body.position, body.radius);
        let dx = resolved[0] - body.position[0];
        let dy = resolved[1] - body.position[1];
        let dz = resolved[2] - body.position[2];
        let pen_sq = dx * dx + dy * dy + dz * dz;
        if pen_sq.is_finite() && pen_sq > 1e-10 {
            let pen = pen_sq.sqrt();
            contacts.push(ContactManifold {
                body_a: idx,
                body_b: None,
                normal: [dx / pen, dy / pen, dz / pen],
                penetration: pen,
                material: RigidBodyMaterial::combine(body.material, world_material),
            });
        }
    }
    contacts
}

/// Solves a batch of contact manifolds via projected Gauss-Seidel sequential impulses,
/// updating `bodies[..].velocity` and applying bounded positional depenetration.
pub fn solve_contacts(
    bodies: &mut [RigidBodyState],
    contacts: &[ContactManifold],
    dt: f32,
    cfg: &ContactSolverConfig,
) {
    if contacts.is_empty() || !dt.is_finite() || dt <= 0.0 || cfg.iterations == 0 {
        return;
    }

    let valid_normal = |n: [f32; 3]| -> Option<[f32; 3]> {
        if !n.iter().all(|v| v.is_finite()) {
            return None;
        }
        let lsq = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        if lsq <= 1e-12 || !lsq.is_finite() {
            return None;
        }
        let inv = 1.0 / lsq.sqrt();
        Some([n[0] * inv, n[1] * inv, n[2] * inv])
    };

    let beta = if cfg.baumgarte_beta.is_finite() {
        cfg.baumgarte_beta.clamp(0.0, 0.8)
    } else {
        0.2
    };
    let slop = if cfg.penetration_slop.is_finite() {
        cfg.penetration_slop.max(0.0)
    } else {
        0.005
    };
    let rest_thresh = if cfg.restitution_velocity_threshold.is_finite() {
        cfg.restitution_velocity_threshold.max(0.0)
    } else {
        0.5
    };

    struct PreparedContact {
        body_a: usize,
        body_b: Option<usize>,
        n: [f32; 3],
        inv_mass_sum: f32,
        penetration: f32,
        restitution_bias: f32,
        pos_bias: f32,
        static_friction: f32,
        dynamic_friction: f32,
        jn_accum: f32,
        jt_accum: [f32; 3],
    }

    let mut prepared = Vec::with_capacity(contacts.len());
    for c in contacts {
        if c.body_a >= bodies.len() || !c.penetration.is_finite() || c.penetration < 0.0 {
            continue;
        }
        let a = &bodies[c.body_a];
        if !a.is_finite() {
            continue;
        }
        let (inv_b, vb) = match c.body_b {
            Some(b_idx) => {
                if b_idx >= bodies.len() || b_idx == c.body_a || !bodies[b_idx].is_finite() {
                    continue;
                }
                (bodies[b_idx].inv_mass, bodies[b_idx].velocity)
            }
            None => (0.0, [0.0; 3]),
        };
        let inv_sum = a.inv_mass + inv_b;
        if inv_sum <= 1e-12 || !inv_sum.is_finite() {
            continue;
        }
        let Some(n) = valid_normal(c.normal) else {
            continue;
        };

        let rel = [
            a.velocity[0] - vb[0],
            a.velocity[1] - vb[1],
            a.velocity[2] - vb[2],
        ];
        let vn_init = rel[0] * n[0] + rel[1] * n[1] + rel[2] * n[2];
        let e = if c.material.restitution.is_finite() {
            c.material.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let restitution_bias = if vn_init < -rest_thresh {
            e * (-vn_init)
        } else {
            0.0
        };
        let pos_bias = (beta / dt) * (c.penetration - slop).max(0.0);
        let sf = if c.material.static_friction.is_finite() {
            c.material.static_friction.max(0.0)
        } else {
            0.0
        };
        let df = if c.material.dynamic_friction.is_finite() {
            c.material.dynamic_friction.max(0.0).min(sf)
        } else {
            0.0
        };

        prepared.push(PreparedContact {
            body_a: c.body_a,
            body_b: c.body_b,
            n,
            inv_mass_sum: inv_sum,
            penetration: c.penetration,
            restitution_bias,
            pos_bias,
            static_friction: sf,
            dynamic_friction: df,
            jn_accum: 0.0,
            jt_accum: [0.0; 3],
        });
    }

    for _ in 0..cfg.iterations {
        for pc in &mut prepared {
            let (va, inv_a) = (bodies[pc.body_a].velocity, bodies[pc.body_a].inv_mass);
            let (vb, inv_b) = match pc.body_b {
                Some(b_idx) => (bodies[b_idx].velocity, bodies[b_idx].inv_mass),
                None => ([0.0; 3], 0.0),
            };
            let rel = [va[0] - vb[0], va[1] - vb[1], va[2] - vb[2]];
            let vn = rel[0] * pc.n[0] + rel[1] * pc.n[1] + rel[2] * pc.n[2];

            // 1. Normal impulse (non-negative clamping on accumulated impulse).
            let delta_jn = (pc.restitution_bias + pc.pos_bias - vn) / pc.inv_mass_sum;
            let next_jn = (pc.jn_accum + delta_jn).max(0.0);
            let applied_jn = next_jn - pc.jn_accum;
            pc.jn_accum = next_jn;

            if applied_jn != 0.0 {
                let imp_n = [
                    pc.n[0] * applied_jn,
                    pc.n[1] * applied_jn,
                    pc.n[2] * applied_jn,
                ];
                bodies[pc.body_a].velocity[0] += imp_n[0] * inv_a;
                bodies[pc.body_a].velocity[1] += imp_n[1] * inv_a;
                bodies[pc.body_a].velocity[2] += imp_n[2] * inv_a;
                if let Some(b_idx) = pc.body_b {
                    bodies[b_idx].velocity[0] -= imp_n[0] * inv_b;
                    bodies[b_idx].velocity[1] -= imp_n[1] * inv_b;
                    bodies[b_idx].velocity[2] -= imp_n[2] * inv_b;
                }
            }

            // 2. Coulomb friction tangent impulse clamped to cone mu * jn_accum.
            if pc.static_friction > 0.0 && pc.jn_accum > 0.0 {
                let va2 = bodies[pc.body_a].velocity;
                let vb2 = pc.body_b.map_or([0.0; 3], |b_idx| bodies[b_idx].velocity);
                let rel2 = [va2[0] - vb2[0], va2[1] - vb2[1], va2[2] - vb2[2]];
                let vn2 = rel2[0] * pc.n[0] + rel2[1] * pc.n[1] + rel2[2] * pc.n[2];
                let vt = [
                    rel2[0] - vn2 * pc.n[0],
                    rel2[1] - vn2 * pc.n[1],
                    rel2[2] - vn2 * pc.n[2],
                ];
                let vt_sq = vt[0] * vt[0] + vt[1] * vt[1] + vt[2] * vt[2];
                if vt_sq > 1e-12 && vt_sq.is_finite() {
                    let vt_len = vt_sq.sqrt();
                    let t = [vt[0] / vt_len, vt[1] / vt_len, vt[2] / vt_len];
                    let delta_jt_mag = -vt_len / pc.inv_mass_sum;
                    let candidate = [
                        pc.jt_accum[0] + t[0] * delta_jt_mag,
                        pc.jt_accum[1] + t[1] * delta_jt_mag,
                        pc.jt_accum[2] + t[2] * delta_jt_mag,
                    ];
                    let cand_mag = (candidate[0] * candidate[0]
                        + candidate[1] * candidate[1]
                        + candidate[2] * candidate[2])
                        .sqrt();
                    let max_static = pc.static_friction * pc.jn_accum;
                    let next_jt = if cand_mag <= max_static || cand_mag <= 1e-12 {
                        candidate
                    } else {
                        let scale = (pc.dynamic_friction * pc.jn_accum) / cand_mag;
                        [
                            candidate[0] * scale,
                            candidate[1] * scale,
                            candidate[2] * scale,
                        ]
                    };
                    let d_jt = [
                        next_jt[0] - pc.jt_accum[0],
                        next_jt[1] - pc.jt_accum[1],
                        next_jt[2] - pc.jt_accum[2],
                    ];
                    pc.jt_accum = next_jt;

                    bodies[pc.body_a].velocity[0] += d_jt[0] * inv_a;
                    bodies[pc.body_a].velocity[1] += d_jt[1] * inv_a;
                    bodies[pc.body_a].velocity[2] += d_jt[2] * inv_a;
                    if let Some(b_idx) = pc.body_b {
                        bodies[b_idx].velocity[0] -= d_jt[0] * inv_b;
                        bodies[b_idx].velocity[1] -= d_jt[1] * inv_b;
                        bodies[b_idx].velocity[2] -= d_jt[2] * inv_b;
                    }
                }
            }
        }
    }

    // Direct bounded positional depenetration so multi-body stacks remain crisp.
    let pos_percent = 0.4_f32;
    for pc in &prepared {
        let excess = (pc.penetration - slop).max(0.0);
        if excess <= 0.0 {
            continue;
        }
        let corr = (excess / pc.inv_mass_sum) * pos_percent;
        let inv_a = bodies[pc.body_a].inv_mass;
        bodies[pc.body_a].position[0] += pc.n[0] * corr * inv_a;
        bodies[pc.body_a].position[1] += pc.n[1] * corr * inv_a;
        bodies[pc.body_a].position[2] += pc.n[2] * corr * inv_a;
        if let Some(b_idx) = pc.body_b {
            let inv_b = bodies[b_idx].inv_mass;
            bodies[b_idx].position[0] -= pc.n[0] * corr * inv_b;
            bodies[b_idx].position[1] -= pc.n[1] * corr * inv_b;
            bodies[b_idx].position[2] -= pc.n[2] * corr * inv_b;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::geometry::CollisionTriangle;

    use super::*;

    fn kinetic_energy(bodies: &[RigidBodyState]) -> f32 {
        bodies
            .iter()
            .filter(|b| b.inv_mass > 0.0)
            .map(|b| {
                let m = 1.0 / b.inv_mass;
                let v2 = b.velocity[0] * b.velocity[0]
                    + b.velocity[1] * b.velocity[1]
                    + b.velocity[2] * b.velocity[2];
                0.5 * m * v2
            })
            .sum()
    }

    fn linear_momentum(bodies: &[RigidBodyState]) -> [f32; 3] {
        let mut p = [0.0f32; 3];
        for b in bodies.iter().filter(|b| b.inv_mass > 0.0) {
            let m = 1.0 / b.inv_mass;
            p[0] += m * b.velocity[0];
            p[1] += m * b.velocity[1];
            p[2] += m * b.velocity[2];
        }
        p
    }

    #[test]
    fn elastic_sphere_collision_conserves_momentum_and_energy() {
        let mut bodies = [
            RigidBodyState::from_mass(
                [-0.49, 0.0, 0.0],
                [6.0, 0.0, 0.0],
                2.0,
                0.5,
                RigidBodyMaterial::elastic(),
            ),
            RigidBodyState::from_mass(
                [0.49, 0.0, 0.0],
                [-3.0, 0.0, 0.0],
                1.0,
                0.5,
                RigidBodyMaterial::elastic(),
            ),
        ];
        let p_before = linear_momentum(&bodies);
        let ke_before = kinetic_energy(&bodies);

        let contacts = detect_sphere_sphere_contacts(&bodies);
        assert_eq!(contacts.len(), 1);
        let cfg = ContactSolverConfig {
            baumgarte_beta: 0.0,
            ..ContactSolverConfig::default()
        };
        solve_contacts(&mut bodies, &contacts, 1.0 / 60.0, &cfg);

        let p_after = linear_momentum(&bodies);
        let ke_after = kinetic_energy(&bodies);
        assert!((p_after[0] - p_before[0]).abs() < 1e-4);
        assert!((ke_after - ke_before).abs() < 1e-3);
        assert!(bodies[0].velocity[0] < 6.0);
        assert!(bodies[1].velocity[0] > 0.0);
    }

    #[test]
    fn coulomb_friction_decelerates_sliding_body_on_static_floor() {
        let mat = RigidBodyMaterial {
            restitution: 0.0,
            static_friction: 0.6,
            dynamic_friction: 0.5,
        };
        let mut bodies = [RigidBodyState::from_mass(
            [0.0, 0.0, 0.49],
            [5.0, 0.0, -2.0],
            1.0,
            0.5,
            mat,
        )];
        let contacts = [ContactManifold {
            body_a: 0,
            body_b: None,
            normal: [0.0, 0.0, 1.0],
            penetration: 0.01,
            material: mat,
        }];
        let cfg = ContactSolverConfig::default();
        solve_contacts(&mut bodies, &contacts, 1.0 / 60.0, &cfg);
        assert!(bodies[0].velocity[2] >= 0.0);
        assert!(bodies[0].velocity[0] < 5.0);
    }

    #[test]
    fn vertical_three_sphere_stack_remains_stable_above_floor() {
        let mat = RigidBodyMaterial::biped();
        let floor = CollisionWorld::build(vec![
            CollisionTriangle {
                v0: [-20.0, -20.0, 0.0],
                v1: [20.0, -20.0, 0.0],
                v2: [20.0, 20.0, 0.0],
                material_index: 0,
                double_sided: true,
            },
            CollisionTriangle {
                v0: [-20.0, -20.0, 0.0],
                v1: [20.0, 20.0, 0.0],
                v2: [-20.0, 20.0, 0.0],
                material_index: 0,
                double_sided: true,
            },
        ]);
        let mut bodies = [
            RigidBodyState::from_mass([0.0, 0.0, 0.49], [0.0, 0.0, 0.0], 1.0, 0.5, mat),
            RigidBodyState::from_mass([0.0, 0.0, 1.48], [0.0, 0.0, 0.0], 1.0, 0.5, mat),
            RigidBodyState::from_mass([0.0, 0.0, 2.47], [0.0, 0.0, 0.0], 1.0, 0.5, mat),
        ];
        let cfg = ContactSolverConfig {
            iterations: 8,
            ..ContactSolverConfig::default()
        };
        let dt = 1.0 / 60.0;
        for _ in 0..30 {
            for b in &mut bodies {
                b.velocity[2] -= 4.17 * dt;
                b.position[2] += b.velocity[2] * dt;
            }
            let mut contacts = detect_world_sphere_contacts(&bodies, &floor, mat);
            contacts.extend(detect_sphere_sphere_contacts(&bodies));
            solve_contacts(&mut bodies, &contacts, dt, &cfg);
        }
        assert!(bodies[0].position[2] > 0.45);
        assert!(bodies[2].position[2] > bodies[1].position[2] + 0.85);
        assert!(bodies.iter().all(|b| b.is_finite()));
    }

    #[test]
    fn non_finite_dt_and_zero_iterations_are_noops() {
        let mat = RigidBodyMaterial::default();
        let mut bodies = [RigidBodyState::from_mass([0.0, 0.0, 0.4], [1.0, 0.0, -3.0], 1.0, 0.5, mat)];
        let snap = bodies;
        let contacts = [ContactManifold {
            body_a: 0,
            body_b: None,
            normal: [0.0, 0.0, 1.0],
            penetration: 0.1,
            material: mat,
        }];
        solve_contacts(&mut bodies, &contacts, f32::NAN, &ContactSolverConfig::default());
        assert_eq!(bodies, snap);
        solve_contacts(
            &mut bodies,
            &contacts,
            1.0 / 60.0,
            &ContactSolverConfig {
                iterations: 0,
                ..ContactSolverConfig::default()
            },
        );
        assert_eq!(bodies, snap);
    }
}
