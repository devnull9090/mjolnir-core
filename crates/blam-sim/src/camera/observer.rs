//! Clean-room executable model of Halo: Campaign Evolved's 6-group quintic
//! minimum-jerk `observer` camera interpolator (`TLS+0x4e8`, `0x410` B per user).
//!
//! Traced directly from CU4 `HaloSimulation_tag_release.dll`:
//! - `0x840488`: 6 storage group widths `[3, 3, 2, 1, 1, 6]` (16 floats total:
//!   `focus_position`, `focus_offset`, `look_offset`, `focus_distance`, `fov`,
//!   and `forward + up`).
//! - `0x840498`: 6 polynomial DOF widths `[3, 3, 2, 1, 1, 3]` (13 floats = `0x34` B;
//!   group 5 uses a 3-float `SO(3)` axis-angle rotation vector).
//! - `0x234720` (`observer_compute_coefficients`): solves the exact minimum-jerk
//!   quintic boundary-value polynomial `P(tau) = c5*tau^5 + c4*tau^4 + c3*tau^3 +
//!   c2*tau^2 + c1*tau + c0` in remaining countdown time `tau in [0, T]` satisfying:
//!   `P(T) = 0`, `P'(T) = v`, `P''(T) = a`, `P(0) = d`, `P'(0) = v_target` (group 0
//!   only when unlocked), `P''(0) = 0`.
//! - `0x234a80`, `0x235010`, `0x2352b0`: evaluate `a = P''(T - dt)`, `v = P'(T - dt)`,
//!   and `delta = P(T - dt)`, advancing `current += delta` (or snapping when `T <= dt`),
//!   then decrementing `T = (T - dt).max(0.0)`.

use crate::camera::director::{observer_user_offsets, OBSERVER_USER_STRIDE};
use crate::geometry::CollisionWorld;

/// Number of independently timed observer interpolation groups (`0..=5`).
pub const OBSERVER_GROUP_COUNT: usize = 6;

/// Storage float widths per group verified at CU4 `0x840488` (sum = 16 floats).
pub const OBSERVER_STORAGE_WIDTHS: [usize; OBSERVER_GROUP_COUNT] = [3, 3, 2, 1, 1, 6];

/// Polynomial / derivative float widths per group verified at CU4 `0x840498` (sum = 13 floats = `0x34` B).
pub const OBSERVER_POLY_WIDTHS: [usize; OBSERVER_GROUP_COUNT] = [3, 3, 2, 1, 1, 3];

/// Total polynomial degrees of freedom per user (`13` floats = `0x34` B).
pub const OBSERVER_POLY_DOF_COUNT: usize = 13;

/// Byte size of one 13-float observer polynomial vector (`v`, `a`, `c5..c0`, `d`).
pub const OBSERVER_POLY_VEC_BYTES: usize = OBSERVER_POLY_DOF_COUNT * 4;

const _: () = {
    assert!(observer_user_offsets::DISPLACEMENTS + OBSERVER_POLY_VEC_BYTES == OBSERVER_USER_STRIDE);
    assert!(
        observer_user_offsets::ACCELERATIONS - observer_user_offsets::VELOCITIES
            == OBSERVER_POLY_VEC_BYTES
    );
    assert!(
        observer_user_offsets::COEFF_T5 - observer_user_offsets::ACCELERATIONS
            == OBSERVER_POLY_VEC_BYTES
    );
    assert!(
        observer_user_offsets::COEFF_T0 - observer_user_offsets::COEFF_T5
            == 5 * OBSERVER_POLY_VEC_BYTES
    );
};

/// Minimum valid countdown timer `T` to avoid division blowup in `1 / T^5`.
const MIN_POLY_TIME_SECS: f64 = 1e-4;

/// Observer channel group indices (`0..=5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ObserverGroup {
    /// Group 0 (`3` floats): world-space focus position `[x, y, z]`.
    FocusPosition = 0,
    /// Group 1 (`3` floats): camera-local focus offset `[x, y, z]`.
    FocusOffset = 1,
    /// Group 2 (`2` floats): aim/reticle look offset `[x, y]`.
    LookOffset = 2,
    /// Group 3 (`1` float): follow arm distance `focus_distance`.
    FocusDistance = 3,
    /// Group 4 (`1` float): vertical field of view in radians.
    FieldOfView = 4,
    /// Group 5 (`3` polynomial DOFs / `6` storage floats): `forward` + `up` basis.
    Orientation = 5,
}

/// Scalar camera parameters tracked by groups `0..=4` (10 floats) plus orthonormal
/// `forward`/`up` orientation basis for group `5`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObserverPose {
    pub focus_position: [f32; 3],
    pub focus_offset: [f32; 3],
    pub look_offset: [f32; 2],
    pub focus_distance: f32,
    pub fov_radians: f32,
    pub forward: [f32; 3],
    pub up: [f32; 3],
}

impl Default for ObserverPose {
    fn default() -> Self {
        Self {
            focus_position: [0.0, 0.0, 0.0],
            focus_offset: [0.0, 0.0, 0.0],
            look_offset: [0.0, 0.0],
            focus_distance: 0.0,
            fov_radians: 78.0_f32.to_radians(),
            forward: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
        }
    }
}

impl ObserverPose {
    /// Packs the 10 scalar channels (`groups 0..=4`) into a flat array matching `0x235880`.
    pub fn scalars(&self) -> [f32; 10] {
        [
            self.focus_position[0],
            self.focus_position[1],
            self.focus_position[2],
            self.focus_offset[0],
            self.focus_offset[1],
            self.focus_offset[2],
            self.look_offset[0],
            self.look_offset[1],
            self.focus_distance,
            self.fov_radians,
        ]
    }

    /// Writes the 10 scalar channels back into structured fields.
    pub fn set_scalars(&mut self, s: [f32; 10]) {
        self.focus_position = [s[0], s[1], s[2]];
        self.focus_offset = [s[3], s[4], s[5]];
        self.look_offset = [s[6], s[7]];
        self.focus_distance = s[8];
        self.fov_radians = s[9];
    }

    /// Returns `true` when every float in this pose is finite.
    pub fn is_finite(&self) -> bool {
        self.scalars().iter().all(|v| v.is_finite())
            && self.forward.iter().all(|v| v.is_finite())
            && self.up.iter().all(|v| v.is_finite())
    }
}

/// Quintic polynomial coefficients `(c5, c4, c3, c2, c1, c0)` for one DOF matching `0x2348d0..0x2349a4`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct QuinticCoeffs {
    pub c5: f64,
    pub c4: f64,
    pub c3: f64,
    pub c2: f64,
    pub c1: f64,
    pub c0: f64,
}

impl QuinticCoeffs {
    /// Solves the CU4 minimum-jerk quintic (`0x2348d0..0x2349a4`) for remaining time `t > 0`,
    /// displacement `d = target - current`, negated velocity `v`, acceleration `a`, and
    /// optional target velocity `v_target` (used on group 0 `FocusPosition` when unlocked).
    ///
    /// Evaluates in `f64` to prevent `1/T^5` overflow/cancellation when `T` is small.
    pub fn solve(t: f64, d: f64, v: f64, a: f64, v_target: f64) -> Option<Self> {
        if !t.is_finite()
            || t <= MIN_POLY_TIME_SECS
            || !d.is_finite()
            || !v.is_finite()
            || !a.is_finite()
            || !v_target.is_finite()
        {
            return None;
        }
        let inv_t = 1.0 / t;
        let inv_t2 = inv_t * inv_t;
        let inv_t3 = inv_t2 * inv_t;
        let inv_t4 = inv_t3 * inv_t;
        let inv_t5 = inv_t4 * inv_t;

        // Exact coefficients traced from 0x2348d5..0x2349a4:
        //   c5 = 0.5*a/T^3 - 3*v/T^4 - 6*d/T^5 - 3*vt/T^4
        //   c4 = 15*d/T^4 + 7*v/T^3 - a/T^2 + 8*vt/T^3
        //   c3 = 0.5*a/T - 4*v/T^2 - 10*d/T^3 - 6*vt/T^2
        //   c2 = 0, c1 = vt, c0 = d
        let c5 = 0.5 * a * inv_t3 - 3.0 * v * inv_t4 - 6.0 * d * inv_t5 - 3.0 * v_target * inv_t4;
        let c4 = 15.0 * d * inv_t4 + 7.0 * v * inv_t3 - a * inv_t2 + 8.0 * v_target * inv_t3;
        let c3 = 0.5 * a * inv_t - 4.0 * v * inv_t2 - 10.0 * d * inv_t3 - 6.0 * v_target * inv_t2;
        let coeffs = Self {
            c5,
            c4,
            c3,
            c2: 0.0,
            c1: v_target,
            c0: d,
        };
        if coeffs.c5.is_finite() && coeffs.c4.is_finite() && coeffs.c3.is_finite() {
            Some(coeffs)
        } else {
            None
        }
    }

    /// Evaluates `P(tau)` (`0x2354d0..0x235501`).
    pub fn eval_position(&self, tau: f64) -> f64 {
        let t2 = tau * tau;
        let t3 = t2 * tau;
        let t4 = t3 * tau;
        let t5 = t4 * tau;
        self.c5 * t5 + self.c4 * t4 + self.c3 * t3 + self.c2 * t2 + self.c1 * tau + self.c0
    }

    /// Evaluates `P'(tau)` (`0x235150..0x23518c`).
    pub fn eval_velocity(&self, tau: f64) -> f64 {
        let t2 = tau * tau;
        let t3 = t2 * tau;
        let t4 = t3 * tau;
        5.0 * self.c5 * t4
            + 4.0 * self.c4 * t3
            + 3.0 * self.c3 * t2
            + 2.0 * self.c2 * tau
            + self.c1
    }

    /// Evaluates `P''(tau)` (`0x234a80`).
    pub fn eval_acceleration(&self, tau: f64) -> f64 {
        let t2 = tau * tau;
        let t3 = t2 * tau;
        20.0 * self.c5 * t3 + 12.0 * self.c4 * t2 + 6.0 * self.c3 * tau + 2.0 * self.c2
    }
}

/// Executable clean-room CU4 `s_observer` (`0x410` B) smooth camera interpolator.
#[derive(Debug, Clone, PartialEq)]
pub struct ObserverCamera {
    pub current: ObserverPose,
    pub target: ObserverPose,
    /// Optional target focus velocity `[f32; 3]` (`+0x5c`, applied to group 0).
    pub target_velocity: [f32; 3],
    /// Remaining countdown timers `[f32; 6]` (`+0xf0..+0x108`), one per [`ObserverGroup`].
    pub timers: [f32; OBSERVER_GROUP_COUNT],
    /// Current 13-DOF velocities (`+0x23c`, stored negated per `0x235010` convention).
    pub velocities: [f32; OBSERVER_POLY_DOF_COUNT],
    /// Current 13-DOF accelerations (`+0x270`).
    pub accelerations: [f32; OBSERVER_POLY_DOF_COUNT],
}

impl ObserverCamera {
    /// Creates an observer camera snapped to `initial_pose` with zero velocity/acceleration.
    pub fn new(initial_pose: ObserverPose) -> Self {
        Self {
            current: initial_pose,
            target: initial_pose,
            target_velocity: [0.0; 3],
            timers: [0.0; OBSERVER_GROUP_COUNT],
            velocities: [0.0; OBSERVER_POLY_DOF_COUNT],
            accelerations: [0.0; OBSERVER_POLY_DOF_COUNT],
        }
    }

    /// Sets a new camera target with uniform blend duration `blend_secs` across all 6 groups.
    /// Non-finite poses are ignored; negative/non-finite durations snap immediately (`0.0`).
    pub fn set_target(&mut self, target: ObserverPose, blend_secs: f32) {
        if !target.is_finite() {
            return;
        }
        self.target = target;
        let t = if blend_secs.is_finite() && blend_secs > 0.0 {
            blend_secs
        } else {
            0.0
        };
        self.timers = [t; OBSERVER_GROUP_COUNT];
    }

    /// Sets an independent blend duration for one [`ObserverGroup`].
    pub fn set_group_timer(&mut self, group: ObserverGroup, blend_secs: f32) {
        self.timers[group as usize] = if blend_secs.is_finite() && blend_secs > 0.0 {
            blend_secs
        } else {
            0.0
        };
    }

    /// Steps the CU4 quintic minimum-jerk interpolator by `dt` seconds (`0x233370`).
    ///
    /// Rejects non-finite or `<= 0.0` `dt`, or any non-finite internal state
    /// (`current`, `target`, `target_velocity`, `timers`, `velocities`,
    /// `accelerations`), without mutating the camera.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite()
            || dt <= 0.0
            || !self.current.is_finite()
            || !self.target.is_finite()
            || !self.target_velocity.iter().all(|v| v.is_finite())
            || !self.timers.iter().all(|v| v.is_finite())
            || !self.velocities.iter().all(|v| v.is_finite())
            || !self.accelerations.iter().all(|v| v.is_finite())
        {
            return;
        }

        let dt64 = dt as f64;
        let cur_s = self.current.scalars();
        let tgt_s = self.target.scalars();
        let mut next_s = cur_s;
        let mut next_v = self.velocities;
        let mut next_a = self.accelerations;
        let mut next_timers = self.timers;

        // Groups 0..=4: 10 scalar channels with widths [3, 3, 2, 1, 1].
        let mut dof_off = 0usize;
        for (group, &width) in OBSERVER_POLY_WIDTHS.iter().enumerate().take(5) {
            let timer = self.timers[group] as f64;
            let arrival_vel = |i: usize| -> f32 {
                if group == 0 {
                    // Countdown convention: P'(0) = vt = -target_velocity.
                    -self.target_velocity[i]
                } else {
                    0.0
                }
            };

            if timer > dt64 && timer > MIN_POLY_TIME_SECS {
                let tau = timer - dt64;
                let mut group_ok = true;
                for i in 0..width {
                    let idx = dof_off + i;
                    let d = (tgt_s[idx] as f64) - (cur_s[idx] as f64);
                    let v = self.velocities[idx] as f64;
                    let a = self.accelerations[idx] as f64;
                    let vt = arrival_vel(i) as f64;
                    if let Some(coeffs) = QuinticCoeffs::solve(timer, d, v, a, vt) {
                        let c32 = ((cur_s[idx] as f64) + coeffs.eval_position(tau)) as f32;
                        let v32 = coeffs.eval_velocity(tau) as f32;
                        let a32 = coeffs.eval_acceleration(tau) as f32;
                        if c32.is_finite() && v32.is_finite() && a32.is_finite() {
                            next_s[idx] = c32;
                            next_v[idx] = v32;
                            next_a[idx] = a32;
                        } else {
                            group_ok = false;
                            break;
                        }
                    } else {
                        group_ok = false;
                        break;
                    }
                }
                if group_ok {
                    next_timers[group] = (tau.max(0.0)) as f32;
                } else {
                    // Overflow or degenerate polynomial: snap group cleanly & zero timer (no deadlock).
                    for i in 0..width {
                        let idx = dof_off + i;
                        next_s[idx] = tgt_s[idx];
                        next_v[idx] = arrival_vel(i);
                        next_a[idx] = 0.0;
                    }
                    next_timers[group] = 0.0;
                }
            } else {
                // Timer expired (T <= dt): snap scalar channels to target; preserve group 0 target velocity.
                for i in 0..width {
                    let idx = dof_off + i;
                    next_s[idx] = tgt_s[idx];
                    next_v[idx] = arrival_vel(i);
                    next_a[idx] = 0.0;
                }
                next_timers[group] = 0.0;
            }
            dof_off += width;
        }

        // Group 5 (Orientation): 3-DOF SO(3) axis-angle quintic interpolation across full (forward, up) basis.
        let orient_timer = self.timers[5] as f64;
        let (next_fwd, next_up) = if orient_timer > dt64 && orient_timer > MIN_POLY_TIME_SECS {
            let tau = orient_timer - dt64;
            let rot_vec = relative_rotation_log(
                self.current.forward,
                self.current.up,
                self.target.forward,
                self.target.up,
            );
            let mut axis_delta = [0.0_f64; 3];
            let mut ok = true;
            for i in 0..3 {
                let idx = 10 + i;
                let d = rot_vec[i];
                let v = self.velocities[idx] as f64;
                let a = self.accelerations[idx] as f64;
                if let Some(coeffs) = QuinticCoeffs::solve(orient_timer, d, v, a, 0.0) {
                    let pd = coeffs.eval_position(tau);
                    let v32 = coeffs.eval_velocity(tau) as f32;
                    let a32 = coeffs.eval_acceleration(tau) as f32;
                    if pd.is_finite() && v32.is_finite() && a32.is_finite() {
                        axis_delta[i] = pd;
                        next_v[idx] = v32;
                        next_a[idx] = a32;
                    } else {
                        ok = false;
                        break;
                    }
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                next_timers[5] = (tau.max(0.0)) as f32;
                let rot_fwd = rotate_by_axis_angle(self.current.forward, axis_delta);
                let rot_up = rotate_by_axis_angle(self.current.up, axis_delta);
                orthonormalize_basis(rot_fwd, rot_up, self.target.forward, self.target.up)
            } else {
                for i in 10..13 {
                    next_v[i] = 0.0;
                    next_a[i] = 0.0;
                }
                next_timers[5] = 0.0;
                orthonormalize_basis(
                    self.target.forward,
                    self.target.up,
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                )
            }
        } else {
            for i in 10..13 {
                next_v[i] = 0.0;
                next_a[i] = 0.0;
            }
            next_timers[5] = 0.0;
            orthonormalize_basis(
                self.target.forward,
                self.target.up,
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
            )
        };

        if !next_s.iter().all(|v| v.is_finite())
            || !next_v.iter().all(|v| v.is_finite())
            || !next_a.iter().all(|v| v.is_finite())
            || !next_fwd.iter().all(|v| v.is_finite())
            || !next_up.iter().all(|v| v.is_finite())
        {
            return;
        }

        self.current.set_scalars(next_s);
        self.current.forward = next_fwd;
        self.current.up = next_up;
        self.velocities = next_v;
        self.accelerations = next_a;
        self.timers = next_timers;
    }

    /// Computes the final world camera eye position (`focus_position + focus_offset - forward * focus_distance`).
    pub fn world_eye_position(&self) -> [f32; 3] {
        let p = self.current.focus_position;
        let o = self.current.focus_offset;
        let f = self.current.forward;
        let dist = self.current.focus_distance;
        [
            p[0] + o[0] - f[0] * dist,
            p[1] + o[1] - f[1] * dist,
            p[2] + o[2] - f[2] * dist,
        ]
    }

    /// Evaluates third-person frustum/sphere camera collision (`dll+0x233640` `observer_collide`)
    /// against `world` static collision geometry, pulling the camera eye along the focus arm and
    /// pushing out of corner bevels by `camera_radius`.
    pub fn collide(&self, world: &CollisionWorld, camera_radius: f32) -> ObserverCollisionResult {
        let p = self.current.focus_position;
        let o = self.current.focus_offset;
        let pivot = [p[0] + o[0], p[1] + o[1], p[2] + o[2]];
        let fwd_raw = self.current.forward;
        let fwd_len_sq =
            fwd_raw[0] * fwd_raw[0] + fwd_raw[1] * fwd_raw[1] + fwd_raw[2] * fwd_raw[2];
        let fwd = if fwd_len_sq.is_finite() && fwd_len_sq > 1e-12 {
            let inv = 1.0 / fwd_len_sq.sqrt();
            [fwd_raw[0] * inv, fwd_raw[1] * inv, fwd_raw[2] * inv]
        } else {
            [1.0, 0.0, 0.0]
        };
        let desired_dist = if self.current.focus_distance.is_finite() {
            self.current.focus_distance.max(0.0)
        } else {
            0.0
        };
        let desired_eye = [
            pivot[0] - fwd[0] * desired_dist,
            pivot[1] - fwd[1] * desired_dist,
            pivot[2] - fwd[2] * desired_dist,
        ];

        if !self.current.is_finite() || world.is_empty() || !desired_eye.iter().all(|v| v.is_finite())
        {
            return ObserverCollisionResult {
                eye_position: desired_eye,
                effective_distance: desired_dist,
                collided: false,
                hit_normal: None,
            };
        }

        let r = if camera_radius.is_finite() {
            camera_radius.max(0.05)
        } else {
            0.05
        };

        let mut candidate = desired_eye;
        let mut collided = false;
        let mut hit_normal = None;

        if desired_dist > 1e-4 {
            if let Some(hit) = world.segment_cast(pivot, desired_eye) {
                let pulled = (hit.distance - r).max(0.0);
                candidate = [
                    pivot[0] - fwd[0] * pulled,
                    pivot[1] - fwd[1] * pulled,
                    pivot[2] - fwd[2] * pulled,
                ];
                collided = true;
                hit_normal = Some(hit.normal);
            }
        }

        let (resolved, _) = world.resolve_sphere_contacts(candidate, r);
        if resolved.iter().all(|v| v.is_finite()) {
            let dx = resolved[0] - candidate[0];
            let dy = resolved[1] - candidate[1];
            let dz = resolved[2] - candidate[2];
            if dx * dx + dy * dy + dz * dz > 1e-8 {
                candidate = resolved;
                collided = true;
            }
        }

        let ex = candidate[0] - pivot[0];
        let ey = candidate[1] - pivot[1];
        let ez = candidate[2] - pivot[2];
        let effective_distance = (ex * ex + ey * ey + ez * ez).sqrt();

        ObserverCollisionResult {
            eye_position: candidate,
            effective_distance,
            collided,
            hit_normal,
        }
    }

    /// Steps the minimum-jerk interpolator by `dt` seconds and resolves camera world collision.
    pub fn step_and_collide(
        &mut self,
        dt: f32,
        world: &CollisionWorld,
        camera_radius: f32,
    ) -> ObserverCollisionResult {
        self.step(dt);
        self.collide(world, camera_radius)
    }
}

/// Output of [`ObserverCamera::collide`] (`dll+0x233640`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObserverCollisionResult {
    pub eye_position: [f32; 3],
    pub effective_distance: f32,
    pub collided: bool,
    pub hit_normal: Option<[f32; 3]>,
}

fn normalize3_f64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !len_sq.is_finite() || len_sq <= 1e-18 {
        return None;
    }
    let inv = 1.0 / len_sq.sqrt();
    Some([v[0] * inv, v[1] * inv, v[2] * inv])
}

fn cross3_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn build_frame_f64(fwd: [f32; 3], up: [f32; 3]) -> [[f64; 3]; 3] {
    let f = normalize3_f64([fwd[0] as f64, fwd[1] as f64, fwd[2] as f64]).unwrap_or([1.0, 0.0, 0.0]);
    let u_raw =
        normalize3_f64([up[0] as f64, up[1] as f64, up[2] as f64]).unwrap_or([0.0, 0.0, 1.0]);
    let dot = f[0] * u_raw[0] + f[1] * u_raw[1] + f[2] * u_raw[2];
    let u_proj = [u_raw[0] - f[0] * dot, u_raw[1] - f[1] * dot, u_raw[2] - f[2] * dot];
    let u = normalize3_f64(u_proj).unwrap_or_else(|| {
        let alt = if f[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let l = normalize3_f64(cross3_f64(alt, f)).unwrap_or([0.0, 1.0, 0.0]);
        normalize3_f64(cross3_f64(f, l)).unwrap_or([0.0, 0.0, 1.0])
    });
    // Right-handed basis: forward (X), left = up x forward (Y), up (Z).
    let l = normalize3_f64(cross3_f64(u, f)).unwrap_or([0.0, 1.0, 0.0]);
    [f, l, u]
}

/// Computes the exact `SO(3)` logarithm `theta * axis` of `R_delta = R_target * R_current^T`,
/// capturing yaw, pitch, AND roll simultaneously without flipping on 180-degree turns.
fn relative_rotation_log(
    cur_fwd: [f32; 3],
    cur_up: [f32; 3],
    tgt_fwd: [f32; 3],
    tgt_up: [f32; 3],
) -> [f64; 3] {
    // Columns of R_c are rc[0..3] = [f_c, l_c, u_c]; columns of R_t are rt[0..3].
    let rc = build_frame_f64(cur_fwd, cur_up);
    let rt = build_frame_f64(tgt_fwd, tgt_up);

    // R_delta[row][col] = sum_k rt[k][row] * rc[k][col]
    let mut r = [[0.0_f64; 3]; 3];
    for row in 0..3 {
        for col in 0..3 {
            r[row][col] =
                rt[0][row] * rc[0][col] + rt[1][row] * rc[1][col] + rt[2][row] * rc[2][col];
        }
    }

    let trace = r[0][0] + r[1][1] + r[2][2];
    let cos_theta = ((trace - 1.0) * 0.5).clamp(-1.0, 1.0);
    let theta = cos_theta.acos();
    if !theta.is_finite() || theta < 1e-7 {
        return [0.0, 0.0, 0.0];
    }

    // Near 180 degrees: R_delta = 2 * k * k^T - I => (R_delta + I) / 2 = k * k^T.
    // Pick the largest diagonal column for maximum numerical stability (preserves yaw axis +Z!).
    if std::f64::consts::PI - theta < 1e-4 {
        let m = [
            [(r[0][0] + 1.0) * 0.5, (r[0][1] + r[1][0]) * 0.25, (r[0][2] + r[2][0]) * 0.25],
            [(r[0][1] + r[1][0]) * 0.25, (r[1][1] + 1.0) * 0.5, (r[1][2] + r[2][1]) * 0.25],
            [(r[0][2] + r[2][0]) * 0.25, (r[1][2] + r[2][1]) * 0.25, (r[2][2] + 1.0) * 0.5],
        ];
        let best = if m[0][0] >= m[1][1] && m[0][0] >= m[2][2] {
            0
        } else if m[1][1] >= m[2][2] {
            1
        } else {
            2
        };
        let col = [m[0][best], m[1][best], m[2][best]];
        let axis = normalize3_f64(col).unwrap_or([0.0, 0.0, 1.0]);
        return [axis[0] * theta, axis[1] * theta, axis[2] * theta];
    }

    let denom = 2.0 * theta.sin();
    let w = [
        (r[2][1] - r[1][2]) / denom,
        (r[0][2] - r[2][0]) / denom,
        (r[1][0] - r[0][1]) / denom,
    ];
    if let Some(axis) = normalize3_f64(w) {
        [axis[0] * theta, axis[1] * theta, axis[2] * theta]
    } else {
        [0.0, 0.0, 0.0]
    }
}

fn rotate_by_axis_angle(v: [f32; 3], axis_angle: [f64; 3]) -> [f32; 3] {
    let angle = (axis_angle[0] * axis_angle[0]
        + axis_angle[1] * axis_angle[1]
        + axis_angle[2] * axis_angle[2])
        .sqrt();
    if !angle.is_finite() || angle < 1e-9 {
        return v;
    }
    let k = [axis_angle[0] / angle, axis_angle[1] / angle, axis_angle[2] / angle];
    let vf = [v[0] as f64, v[1] as f64, v[2] as f64];
    let (s, c) = angle.sin_cos();
    let k_cross_v = cross3_f64(k, vf);
    let k_dot_v = k[0] * vf[0] + k[1] * vf[1] + k[2] * vf[2];
    let out = [
        vf[0] * c + k_cross_v[0] * s + k[0] * k_dot_v * (1.0 - c),
        vf[1] * c + k_cross_v[1] * s + k[1] * k_dot_v * (1.0 - c),
        vf[2] * c + k_cross_v[2] * s + k[2] * k_dot_v * (1.0 - c),
    ];
    [out[0] as f32, out[1] as f32, out[2] as f32]
}

fn orthonormalize_basis(
    fwd: [f32; 3],
    up: [f32; 3],
    fallback_fwd: [f32; 3],
    fallback_up: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let f = normalize3_f64([fwd[0] as f64, fwd[1] as f64, fwd[2] as f64])
        .or_else(|| {
            normalize3_f64([
                fallback_fwd[0] as f64,
                fallback_fwd[1] as f64,
                fallback_fwd[2] as f64,
            ])
        })
        .unwrap_or([1.0, 0.0, 0.0]);
    let u_raw = normalize3_f64([up[0] as f64, up[1] as f64, up[2] as f64])
        .or_else(|| {
            normalize3_f64([
                fallback_up[0] as f64,
                fallback_up[1] as f64,
                fallback_up[2] as f64,
            ])
        })
        .unwrap_or([0.0, 0.0, 1.0]);
    let dot = f[0] * u_raw[0] + f[1] * u_raw[1] + f[2] * u_raw[2];
    let u_proj = [u_raw[0] - f[0] * dot, u_raw[1] - f[1] * dot, u_raw[2] - f[2] * dot];
    let u = normalize3_f64(u_proj).unwrap_or_else(|| {
        let alt = if f[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let r = normalize3_f64(cross3_f64(f, alt)).unwrap_or([0.0, 1.0, 0.0]);
        normalize3_f64(cross3_f64(r, f)).unwrap_or([0.0, 0.0, 1.0])
    });
    ([f[0] as f32, f[1] as f32, f[2] as f32], [u[0] as f32, u[1] as f32, u[2] as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quintic_boundary_conditions_and_reparameterization_invariance() {
        let q = QuinticCoeffs::solve(1.0, 10.0, 0.0, 0.0, 0.0).unwrap();
        assert!(q.eval_position(1.0).abs() < 1e-12);
        assert!(q.eval_velocity(1.0).abs() < 1e-12);
        assert!(q.eval_acceleration(1.0).abs() < 1e-12);
        assert!((q.eval_position(0.0) - 10.0).abs() < 1e-12);
        assert!(q.eval_velocity(0.0).abs() < 1e-12);
        assert!(q.eval_acceleration(0.0).abs() < 1e-12);
        assert!((q.eval_position(0.5) - 5.0).abs() < 1e-12);

        let mut cam = ObserverCamera::new(ObserverPose::default());
        let tgt = ObserverPose {
            focus_position: [10.0, 0.0, 0.0],
            focus_distance: 4.0,
            forward: [0.0, 1.0, 0.0], // 90 deg yaw
            ..Default::default()
        };
        cam.set_target(tgt, 1.0);

        cam.step(0.25);
        assert!(((cam.current.focus_position[0] as f64) - 1.03515625).abs() < 1e-4);
        cam.step(0.25);
        assert!((cam.current.focus_position[0] - 5.0).abs() < 1e-4);
        assert!((cam.current.focus_distance - 2.0).abs() < 1e-4);
        assert!((cam.current.forward[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!((cam.current.forward[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!((cam.current.up[2] - 1.0).abs() < 1e-5);

        cam.step(0.25);
        assert!(((cam.current.focus_position[0] as f64) - 8.96484375).abs() < 1e-4);
        cam.step(0.25);
        assert_eq!(cam.current.focus_position, [10.0, 0.0, 0.0]);
        assert_eq!(cam.current.focus_distance, 4.0);
        assert!((cam.current.forward[1] - 1.0).abs() < 1e-5);
        assert_eq!(cam.timers, [0.0; 6]);
    }

    #[test]
    fn pure_roll_and_180_yaw_preserve_up_and_never_deadlock_on_overflow() {
        // Pure roll: forward stays [1,0,0], up rotates smoothly from [0,0,1] to [0,1,0].
        let mut roll_cam = ObserverCamera::new(ObserverPose::default());
        let roll_tgt = ObserverPose {
            forward: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        roll_cam.set_target(roll_tgt, 1.0);
        roll_cam.step(0.5);
        assert!((roll_cam.current.forward[0] - 1.0).abs() < 1e-5);
        assert!((roll_cam.current.up[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!((roll_cam.current.up[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);

        // 180-degree horizontal yaw keeps up == [0,0,1] on EVERY tick (no upside-down flip!).
        let mut yaw_cam = ObserverCamera::new(ObserverPose::default());
        yaw_cam.set_target(
            ObserverPose {
                forward: [-1.0, 0.0, 0.0],
                up: [0.0, 0.0, 1.0],
                ..Default::default()
            },
            0.5,
        );
        for _ in 0..30 {
            yaw_cam.step(1.0 / 60.0);
            assert!(
                yaw_cam.current.up[2] > 0.999,
                "180-deg yaw must not invert camera up: {:?}",
                yaw_cam.current.up
            );
        }
        assert!((yaw_cam.current.forward[0] - (-1.0)).abs() < 1e-4);

        // Huge displacement (1e36) + tiny T (1e-3) makes velocity ~ -1.875e39 > f32::MAX,
        // triggering f64->f32 overflow -> snaps cleanly & clears timer (no deadlock).
        let mut big = ObserverCamera::new(ObserverPose::default());
        big.set_target(
            ObserverPose {
                focus_position: [1e36, 0.0, 0.0],
                ..Default::default()
            },
            1e-3,
        );
        big.step(5e-4);
        assert_eq!(big.current.focus_position[0], 1e36);
        assert_eq!(big.timers[0], 0.0);
    }

    #[test]
    fn non_finite_dt_target_and_internal_state_are_safely_ignored() {
        let mut cam = ObserverCamera::new(ObserverPose::default());
        let snap = cam.clone();
        cam.step(f32::NAN);
        cam.step(-0.1);
        cam.step(f32::INFINITY);
        assert_eq!(cam, snap);

        let mut bad_tgt = ObserverPose::default();
        bad_tgt.focus_position[0] = f32::NAN;
        cam.set_target(bad_tgt, 0.5);
        assert_eq!(cam, snap);

        // Non-finite velocity or timer must reject without mutating any field.
        let mut bad_vel = ObserverCamera::new(ObserverPose::default());
        bad_vel.target.focus_position = [5.0, 0.0, 0.0];
        bad_vel.timers = [1.0; 6];
        bad_vel.velocities[0] = f32::NAN;
        let bad_snap = bad_vel.clone();
        bad_vel.step(1.0 / 60.0);
        assert_eq!(bad_vel.current, bad_snap.current);
        assert_eq!(bad_vel.timers, bad_snap.timers);
    }

    #[test]
    fn observer_collide_pulls_in_for_walls_and_pushes_corner_bevels() {
        use crate::geometry::CollisionTriangle;

        let wall_tris = vec![
            CollisionTriangle {
                v0: [-2.0, -5.0, -5.0],
                v1: [-2.0, 5.0, -5.0],
                v2: [-2.0, 5.0, 5.0],
                material_index: 0,
                double_sided: true,
            },
            CollisionTriangle {
                v0: [-2.0, -5.0, -5.0],
                v1: [-2.0, 5.0, 5.0],
                v2: [-2.0, -5.0, 5.0],
                material_index: 0,
                double_sided: true,
            },
        ];
        let world = CollisionWorld::build(wall_tris);

        // Unobstructed arm looking away from wall (+x = -1 -> eye extends along +x)
        let unobstructed = ObserverCamera::new(ObserverPose {
            focus_position: [2.0, 0.0, 1.0],
            forward: [-1.0, 0.0, 0.0],
            focus_distance: 4.0,
            ..Default::default()
        });
        let clear = unobstructed.collide(&world, 0.25);
        assert!(!clear.collided);
        assert!((clear.effective_distance - 4.0).abs() < 1e-4);

        // Obstructed arm: pivot at x=0 looking along +x, arm extends back to x=-4 through wall x=-2
        let obstructed = ObserverCamera::new(ObserverPose {
            focus_position: [0.0, 0.0, 1.0],
            forward: [1.0, 0.0, 0.0],
            focus_distance: 4.0,
            ..Default::default()
        });
        let blocked = obstructed.collide(&world, 0.25);
        assert!(blocked.collided);
        assert!(blocked.eye_position[0] > -2.0);
        assert!((blocked.effective_distance - 1.75).abs() < 1e-3);
        assert!(blocked.hit_normal.is_some());

        // First-person zero distance
        let fp = ObserverCamera::new(ObserverPose {
            focus_position: [5.0, 0.0, 1.0],
            focus_distance: 0.0,
            ..Default::default()
        });
        let fp_res = fp.collide(&world, 0.25);
        assert!(!fp_res.collided);
        assert_eq!(fp_res.effective_distance, 0.0);

        // Corner/surface bevel sphere clearance without segment hit (eye near x=-1.9 inside radius 0.25)
        let near_surface = ObserverCamera::new(ObserverPose {
            focus_position: [-1.9, 0.0, 0.0],
            focus_distance: 0.0,
            ..Default::default()
        });
        let pushed = near_surface.collide(&world, 0.25);
        assert!(pushed.collided);
        assert!(pushed.eye_position[0] >= -1.75 - 1e-4);
    }
}
