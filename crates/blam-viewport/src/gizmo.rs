//! 3D translate & rotate transform gizmo geometry and drag math.

use crate::camera::Camera;
use crate::math::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GizmoMode {
    Translate,
    Rotate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    pub fn vector(self) -> Vec3 {
        match self {
            GizmoAxis::X => Vec3::X,
            GizmoAxis::Y => Vec3::Y,
            GizmoAxis::Z => Vec3::Z,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GizmoDrag {
    pub axis: GizmoAxis,
    pub mode: GizmoMode,
    pub start_pos: Vec3,
    pub start_rot: Quat,
    pub start_hit: Vec3,
    pub start_angle: f32,
}

#[derive(Debug, Clone)]
pub struct GizmoState {
    pub mode: GizmoMode,
    pub visible: bool,
    pub position: Vec3,
    pub rotation: Quat,
    pub hovered: Option<GizmoAxis>,
    pub drag: Option<GizmoDrag>,
    /// Lock rotation to Z only (e.g. AI squad spawn points).
    pub yaw_only: bool,
}

impl Default for GizmoState {
    fn default() -> Self {
        Self {
            mode: GizmoMode::Translate,
            visible: false,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            hovered: None,
            drag: None,
            yaw_only: false,
        }
    }
}

impl GizmoState {
    pub fn world_scale(&self, camera: &Camera) -> f32 {
        let dist = (self.position - camera.position).length().max(0.5);
        dist * 0.14
    }

    pub fn begin_drag(
        &mut self,
        axis: GizmoAxis,
        camera: &Camera,
        px: f32,
        py: f32,
        width: f32,
        height: f32,
    ) {
        let (ray_o, ray_d) = camera.screen_ray(px, py, width, height);
        let axis_dir = axis.vector();
        let start_hit = closest_point_on_axis(self.position, axis_dir, ray_o, ray_d)
            .unwrap_or(self.position);
        let start_angle = plane_angle(self.position, axis_dir, ray_o, ray_d).unwrap_or(0.0);
        self.drag = Some(GizmoDrag {
            axis,
            mode: self.mode,
            start_pos: self.position,
            start_rot: self.rotation,
            start_hit,
            start_angle,
        });
    }

    pub fn update_drag(
        &mut self,
        camera: &Camera,
        px: f32,
        py: f32,
        width: f32,
        height: f32,
    ) -> Option<(Vec3, Quat)> {
        let drag = self.drag.as_ref()?;
        let (ray_o, ray_d) = camera.screen_ray(px, py, width, height);
        let axis_dir = drag.axis.vector();
        match drag.mode {
            GizmoMode::Translate => {
                let hit = closest_point_on_axis(drag.start_pos, axis_dir, ray_o, ray_d)?;
                let delta = axis_dir * (hit - drag.start_hit).dot(axis_dir);
                self.position = drag.start_pos + delta;
            }
            GizmoMode::Rotate => {
                if self.yaw_only && drag.axis != GizmoAxis::Z {
                    return None;
                }
                let angle = plane_angle(drag.start_pos, axis_dir, ray_o, ray_d)?;
                let delta_angle = angle - drag.start_angle;
                let dq = Quat::from_axis_angle(axis_dir, delta_angle);
                self.rotation = dq.mul(drag.start_rot).normalized();
            }
        }
        Some((self.position, self.rotation))
    }

    pub fn end_drag(&mut self) -> Option<(Vec3, Quat)> {
        let had = self.drag.take()?;
        let _ = had;
        Some((self.position, self.rotation))
    }
}

/// Closest point along world axis line `origin + t * axis_dir` to screen ray `ray_o + s * ray_d`.
pub fn closest_point_on_axis(origin: Vec3, axis_dir: Vec3, ray_o: Vec3, ray_d: Vec3) -> Option<Vec3> {
    let u = axis_dir.normalized();
    let v = ray_d.normalized();
    let w = origin - ray_o;
    let a = u.dot(u);
    let b = u.dot(v);
    let c = v.dot(v);
    let d = u.dot(w);
    let e = v.dot(w);
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = (b * e - c * d) / denom;
    Some(origin + u * t)
}

/// Angle in radians around `normal` of the intersection of `(ray_o, ray_d)` with the plane through `center`.
pub fn plane_angle(center: Vec3, normal: Vec3, ray_o: Vec3, ray_d: Vec3) -> Option<f32> {
    let n = normal.normalized();
    let denom = n.dot(ray_d);
    if denom.abs() < 1e-5 {
        return None;
    }
    let t = (center - ray_o).dot(n) / denom;
    if t < 0.0 {
        return None;
    }
    let p = ray_o + ray_d * t - center;
    let ref_a = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let u = n.cross(ref_a).normalized();
    let v = n.cross(u).normalized();
    Some(p.dot(v).atan2(p.dot(u)))
}
