//! Camera controller supporting Sapien Flycam, Orbit, and Halo Walk (MC eye height + floor clamp).

use crate::math::{Mat4, Vec3};
use crate::ray::CollisionWorld;
use serde::{Deserialize, Serialize};

/// Master Chief eye height in Blam world units (~1.89 m = 0.62 wu).
pub const MC_EYE_HEIGHT: f32 = 0.62;
/// Step-up clearance in Walk mode (`0.1 wu`, matching `blam_sbsp::pathfinding::STEP_HEIGHT`).
pub const MC_STEP_HEIGHT: f32 = 0.12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraMode {
    Orbit,
    Fly,
    Walk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camera {
    pub mode: CameraMode,
    pub position: Vec3,
    pub target: Vec3,
    /// Yaw in radians (around +Z). 0 looks along +X.
    pub yaw: f32,
    /// Pitch in radians (`-1.52..1.52`). Positive looks up.
    pub pitch: f32,
    pub fov_deg: f32,
    pub near: f32,
    pub far: f32,
    /// Fly / Walk base speed in wu/sec.
    pub speed: f32,
    /// Orbit distance.
    pub distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        let mut c = Self {
            mode: CameraMode::Orbit,
            position: Vec3::new(12.0, -12.0, 8.0),
            target: Vec3::ZERO,
            yaw: std::f32::consts::FRAC_PI_4 * 3.0,
            pitch: -0.45,
            fov_deg: 55.0,
            near: 0.05,
            far: 4000.0,
            speed: 12.0,
            distance: 18.0,
        };
        c.sync_orbit_position();
        c
    }
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let cp = self.pitch.cos();
        Vec3::new(self.yaw.cos() * cp, self.yaw.sin() * cp, self.pitch.sin()).normalized()
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::Z).normalized()
    }

    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward()).normalized()
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position, self.position + self.forward(), Vec3::Z)
    }

    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_wgpu(self.fov_deg.to_radians(), aspect, self.near, self.far)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect).mul(self.view_matrix())
    }

    /// Recompute `position` from `target`, `distance`, `yaw`, `pitch` in Orbit mode.
    pub fn sync_orbit_position(&mut self) {
        let fwd = self.forward();
        self.position = self.target - fwd * self.distance;
    }

    /// Recompute `target` from `position`, `yaw`, `pitch` in Fly/Walk mode.
    pub fn sync_target_from_pos(&mut self) {
        self.target = self.position + self.forward() * self.distance.max(2.0);
    }

    pub fn set_mode(&mut self, mode: CameraMode, collision: Option<&CollisionWorld>) {
        if self.mode == mode {
            return;
        }
        match mode {
            CameraMode::Orbit => {
                self.distance = (self.target - self.position).length().clamp(0.5, 1000.0);
                self.target = self.position + self.forward() * self.distance;
            }
            CameraMode::Fly => {
                self.sync_target_from_pos();
            }
            CameraMode::Walk => {
                if let Some(col) = collision {
                    if let Some(hit) = col.raycast(
                        self.position + Vec3::new(0.0, 0.0, 1.0),
                        Vec3::new(0.0, 0.0, -1.0),
                        250.0,
                        false,
                    ) {
                        self.position.z = hit.position[2] + MC_EYE_HEIGHT;
                    }
                }
                self.sync_target_from_pos();
            }
        }
        self.mode = mode;
    }

    pub fn frame_bounds(&mut self, min: Vec3, max: Vec3) {
        let center = (min + max) * 0.5;
        let extent = (max - min).length().max(2.0);
        self.target = center;
        self.distance = extent * 0.72;
        self.yaw = std::f32::consts::FRAC_PI_4 * 3.0;
        self.pitch = -0.45;
        self.near = (extent * 0.015).clamp(0.02, 0.35);
        self.far = (extent * 35.0).clamp(80.0, 4000.0);
        self.sync_orbit_position();
    }

    pub fn focus_point(&mut self, point: Vec3) {
        if self.mode == CameraMode::Orbit {
            let offset = self.position - self.target;
            let dist = offset.length().clamp(1.0, 80.0);
            self.target = point;
            self.distance = dist;
            self.sync_orbit_position();
        } else {
            let dir = self.forward();
            self.position = point - dir * 5.0;
            self.target = point;
        }
    }

    pub fn look_from(&mut self, eye: Vec3, dir: Vec3) {
        let d = dir.normalized();
        self.position = eye;
        self.yaw = d.y.atan2(d.x);
        self.pitch = d.z.clamp(-0.99, 0.99).asin();
        self.target = eye + d * self.distance.max(4.0);
    }

    pub fn rotate_delta(&mut self, dx_rad: f32, dy_rad: f32) {
        self.yaw -= dx_rad;
        self.pitch = (self.pitch - dy_rad).clamp(-1.52, 1.52);
        if self.mode == CameraMode::Orbit {
            self.sync_orbit_position();
        } else {
            self.sync_target_from_pos();
        }
    }

    pub fn pan_delta(&mut self, dx: f32, dy: f32) {
        let scale = self.distance.max(1.0) * 0.0015;
        let delta = self.right() * (-dx * scale) + self.up() * (dy * scale);
        self.target = self.target + delta;
        self.position = self.position + delta;
    }

    pub fn zoom_delta(&mut self, wheel: f32) {
        match self.mode {
            CameraMode::Orbit => {
                let factor = (1.0 - wheel * 0.0012).clamp(0.5, 2.0);
                self.distance = (self.distance * factor).clamp(0.25, 2000.0);
                self.sync_orbit_position();
            }
            CameraMode::Fly | CameraMode::Walk => {
                let factor = (1.0 + wheel * 0.0015).clamp(0.5, 2.0);
                self.speed = (self.speed * factor).clamp(0.5, 200.0);
            }
        }
    }

    /// Advance Fly or Walk camera by `dt` seconds given local axes `move_local = [forward, right, up]`.
    pub fn step_move(
        &mut self,
        move_local: [f32; 3],
        boost: bool,
        dt: f32,
        collision: Option<&CollisionWorld>,
    ) {
        let mult = if boost { 3.0 } else { 1.0 };
        let step = self.speed * mult * dt.clamp(0.0, 0.1);
        match self.mode {
            CameraMode::Fly | CameraMode::Orbit => {
                if self.mode == CameraMode::Orbit {
                    self.mode = CameraMode::Fly;
                }
                let fwd = self.forward();
                let right = self.right();
                let delta = (fwd * move_local[0] + right * move_local[1] + Vec3::Z * move_local[2]) * step;
                self.position = self.position + delta;
                self.sync_target_from_pos();
            }
            CameraMode::Walk => {
                let walk_speed = if boost { 4.2 } else { 2.4 };
                let horiz_fwd = Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0).normalized();
                let horiz_right = Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0).normalized();
                let horiz = (horiz_fwd * move_local[0] + horiz_right * move_local[1])
                    * (walk_speed * dt.clamp(0.0, 0.1));
                let mut next = self.position + horiz;
                if let Some(col) = collision {
                    // Check wall collision in front before moving.
                    let horiz_len = horiz.length();
                    if horiz_len > 1e-5 {
                        let chest = Vec3::new(self.position.x, self.position.y, self.position.z - 0.18);
                        if let Some(wall) = col.raycast(chest, horiz * (1.0 / horiz_len), horiz_len + 0.18, false) {
                            if wall.normal[2].abs() < 0.55 {
                                next = self.position;
                            }
                        }
                    }
                    // Clamp eye height to walkable floor below feet + step clearance.
                    let feet_probe = Vec3::new(next.x, next.y, next.z - MC_EYE_HEIGHT + MC_STEP_HEIGHT + 0.15);
                    if let Some(floor) = col.raycast(feet_probe, Vec3::new(0.0, 0.0, -1.0), 12.0, false) {
                        next.z = floor.position[2] + MC_EYE_HEIGHT;
                    }
                }
                self.position = next;
                self.sync_target_from_pos();
            }
        }
    }

    /// World-space ray `(origin, dir_unit)` for screen pixel `(px, py)` in `[0..width, 0..height]`.
    pub fn screen_ray(&self, px: f32, py: f32, width: f32, height: f32) -> (Vec3, Vec3) {
        let nx = (px / width.max(1.0)) * 2.0 - 1.0;
        let ny = 1.0 - (py / height.max(1.0)) * 2.0;
        let vp = self.view_proj(width / height.max(1.0));
        if let Some(inv_vp) = vp.inverse() {
            let near_pt = inv_vp.transform_point(Vec3::new(nx, ny, 0.0));
            let far_pt = inv_vp.transform_point(Vec3::new(nx, ny, 1.0));
            let dir = (far_pt - near_pt).normalized();
            (near_pt, dir)
        } else {
            (self.position, self.forward())
        }
    }
}
