//! Pure-Rust `wgpu` 3D Sapien viewport renderer.
//!
//! Renders Halo Campaign Evolved worlds (SBSP collision + World Partition Unreal
//! meshes), placements, squad spawns, AI navmeshes, raytest probes, animated
//! models (`blam-jmad`), and live simulation state (`blam-live`) into an
//! offscreen RGBA8 + `R32Uint` picking framebuffer.

pub mod camera;
pub mod gizmo;
pub mod gpu;
pub mod math;
pub mod ray;
pub mod scene;

pub use camera::{Camera, CameraMode};
pub use gizmo::{GizmoAxis, GizmoMode, GizmoState};
pub use gpu::{encode_mesh_flags, write_rgba_png, GpuContext, ViewportGpu};
pub use math::{hsl_to_rgb, hue_of, Mat4, Quat, Vec3, CM_PER_WU};
pub use ray::{CollisionDef, CollisionWorld, HitSource, RayHit};
pub use scene::{
    basis_from_forward_up, compute_tangents, placement_matrix, unit_box_mesh, AtmosphereSettings,
    DrawCall, LayerVisibility, LineVertex, LiveEntityDesc, MeshData, MeshInstance, MeshSubmesh,
    MeshVertex, NavmeshOverlay, PbrMaterial, PickTarget, PlacementItem, RayVisual, RenderMode,
    Scene, SpawnItem, TextureData, TriggerVolumeItem, INST_FLAG_ALPHA_MASK, INST_FLAG_FLAT,
    INST_FLAG_SKINNED, INST_FLAG_TEXTURED, INST_FLAG_UNLIT, PICK_NONE, PICK_WORLD_MIN,
};

use std::path::Path;
use std::sync::Arc;

/// Complete self-contained viewport session (scene + collision + camera + gizmo + GPU state).
pub struct Viewport {
    pub scene: Scene,
    pub collision: CollisionWorld,
    pub camera: Camera,
    pub gizmo: GizmoState,
    gpu: ViewportGpu,
    pub last_width: u32,
    pub last_height: u32,
}

impl Viewport {
    pub fn new(ctx: Arc<GpuContext>) -> Self {
        Self {
            scene: Scene::new(),
            collision: CollisionWorld::default(),
            camera: Camera::default(),
            gizmo: GizmoState::default(),
            gpu: ViewportGpu::new(ctx),
            last_width: 1280,
            last_height: 720,
        }
    }

    pub fn frame_scene(&mut self) {
        self.scene.recompute_bounds();
        self.camera
            .frame_bounds(self.scene.bounds_min, self.scene.bounds_max);
    }

    pub fn render_rgba(&mut self, width: u32, height: u32) -> Result<(u32, u32, Vec<u8>), String> {
        self.last_width = width.max(1);
        self.last_height = height.max(1);
        self.gpu
            .render_rgba(&self.scene, &self.camera, &self.gizmo, self.last_width, self.last_height)
    }

    pub fn render_png(&mut self, path: &Path, width: u32, height: u32) -> Result<(), String> {
        let (w, h, rgba) = self.render_rgba(width, height)?;
        write_rgba_png(path, w, h, &rgba)
    }

    pub fn pick_at(&mut self, px: u32, py: u32, width: u32, height: u32) -> Result<PickTarget, String> {
        self.gpu
            .pick_at(&self.scene, &self.camera, &self.gizmo, width, height, px, py)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halo_euler_roundtrips_zyx() {
        let r = [0.72f32, -0.31, 0.48];
        let q = Quat::from_halo_euler(r);
        let back = q.to_halo_euler();
        for i in 0..3 {
            assert!((r[i] - back[i]).abs() < 1e-4, "axis {i}: {} vs {}", r[i], back[i]);
        }
    }

    #[test]
    fn unreal_row_matrix_mirrors_y_and_scales_cm() {
        // 90 deg yaw in UE (row vector: (1,0,0) -> (0,1,0)), translated by (304.8, 609.6, 304.8) cm
        let ue = [
            [0.0, 1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [304.8, 609.6, 304.8, 1.0],
        ];
        let blam = Mat4::from_unreal_row_matrix(&ue);
        // UE vertex (304.8, 0, 0) -> Blam local (1, 0, 0).
        // In UE world: (304.8, 914.4, 304.8) cm -> in Blam world: (1.0, -3.0, 1.0) wu.
        let p = blam.transform_point(Vec3::new(1.0, 0.0, 0.0));
        assert!((p.x - 1.0).abs() < 1e-4);
        assert!((p.y + 3.0).abs() < 1e-4);
        assert!((p.z - 1.0).abs() < 1e-4);
    }

    fn gpu_or_skip() -> Option<std::sync::Arc<GpuContext>> {
        match GpuContext::new() {
            Ok(ctx) => Some(ctx),
            Err(e) => {
                eprintln!("skipped: {e}");
                None
            }
        }
    }

    #[test]
    fn gpu_renders_lit_scene_picks_instance_and_writes_png() {
        // A machine with no GPU adapter (a CI runner without drivers) cannot
        // render: the test has nothing to check there.
        let Some(ctx) = gpu_or_skip() else {
            return;
        };
        let mut vp = Viewport::new(ctx);

        // Add a textured checkerboard mesh + one red tinted box placement.
        let tex_id = vp.scene.add_texture(TextureData::srgb(
            2,
            2,
            vec![
                220, 220, 220, 255, 40, 140, 220, 255,
                40, 140, 220, 255, 220, 220, 220, 255,
            ],
        ));
        let mut floor_mesh = unit_box_mesh();
        floor_mesh.submeshes[0].texture = Some(tex_id);
        floor_mesh.submeshes[0].flags = INST_FLAG_TEXTURED;
        let floor_id = vp.scene.add_mesh(floor_mesh);

        vp.scene.collision_draws.push(DrawCall {
            mesh_id: floor_id,
            instances: vec![MeshInstance::new(
                Mat4::from_scale_rotation_translation(
                    Vec3::new(6.0, 6.0, 0.2),
                    Quat::IDENTITY,
                    Vec3::new(0.0, 0.0, -0.1),
                ),
                [1.0, 1.0, 1.0, 1.0],
                PICK_WORLD_MIN,
                INST_FLAG_TEXTURED,
            )],
        });

        let box_id = vp.scene.prim_box;
        vp.scene.placements.push(PlacementItem {
            category: 2,
            category_name: "vehicles".into(),
            element: 7,
            mesh_id: box_id,
            transform: Mat4::from_scale_rotation_translation(
                Vec3::new(1.2, 1.2, 1.2),
                Quat::from_halo_euler([0.4, 0.0, 0.0]),
                Vec3::new(0.0, 0.0, 0.6),
            ),
            tint: [0.9, 0.35, 0.25, 1.0],
            bounds_min: Vec3::new(-0.5, -0.5, -0.5),
            bounds_max: Vec3::new(0.5, 0.5, 0.5),
        });
        vp.scene.selected = PickTarget::Placement { category: 2, element: 7 };
        vp.gizmo.visible = true;
        vp.gizmo.position = Vec3::new(0.0, 0.0, 0.6);

        vp.camera.look_from(Vec3::new(4.0, -4.0, 3.0), Vec3::new(-4.0, 4.0, -2.4));

        let (w, h, rgba) = vp.render_rgba(320, 240).expect("render");
        assert_eq!((w, h), (320, 240));
        assert_eq!(rgba.len(), 320 * 240 * 4);
        // Must have non-background variation across pixels.
        let lit_pixels = rgba.chunks_exact(4).filter(|p| p[0] > 30 || p[1] > 30 || p[2] > 30).count();
        assert!(lit_pixels > 5000, "expected lit pixels, got {lit_pixels}");

        // Center pixel should hit the placement or gizmo!
        let picked = vp.pick_at(160, 120, 320, 240).expect("pick");
        assert_ne!(picked, PickTarget::None, "center pixel should hit object or gizmo");

        let tmp = std::env::temp_dir().join("blam_viewport_test.png");
        vp.render_png(&tmp, 320, 240).expect("write png");
        let meta = std::fs::metadata(&tmp).expect("png file");
        assert!(meta.len() > 500);
        let _ = std::fs::remove_file(&tmp);

        // Verify replacing `vp.scene = Scene::new()` invalidates cached GPU meshes & textures cleanly.
        let prev_id = vp.scene.scene_id;
        vp.scene = Scene::new();
        assert_ne!(vp.scene.scene_id, prev_id);
        let (w2, h2, rgba2) = vp.render_rgba(160, 120).expect("render after reset");
        assert_eq!((w2, h2), (160, 120));
        assert_eq!(rgba2.len(), 160 * 120 * 4);
    }

    #[test]
    fn quat_from_basis_recovers_rotation() {
        let q = Quat::from_halo_euler([0.62, -0.28, 0.41]);
        let m = Mat4::from_quat(q);
        let x = Vec3::new(m.cols[0][0], m.cols[0][1], m.cols[0][2]);
        let y = Vec3::new(m.cols[1][0], m.cols[1][1], m.cols[1][2]);
        let z = Vec3::new(m.cols[2][0], m.cols[2][1], m.cols[2][2]);
        let back = Quat::from_basis(x, y, z);
        let dot = (q.x * back.x + q.y * back.y + q.z * back.z + q.w * back.w).abs();
        assert!(dot > 0.9999, "dot={dot}");
    }

    #[test]
    fn gpu_pbr_shadows_skinning_and_bloom_render_cleanly() {
        // A machine with no GPU adapter (a CI runner without drivers) cannot
        // render: the test has nothing to check there.
        let Some(ctx) = gpu_or_skip() else {
            return;
        };
        let mut vp = Viewport::new(ctx);

        let albedo = vp.scene.add_texture(TextureData::srgb(4, 4, vec![220u8; 4 * 4 * 4]));
        let nrm = vp.scene.add_texture(TextureData::linear(4, 4, vec![160, 128, 250, 255].repeat(16)));
        let orm = vp.scene.add_texture(TextureData::linear(4, 4, vec![255, 64, 230, 255].repeat(16)));
        let em = vp.scene.add_texture(TextureData::srgb(4, 4, vec![40, 180, 255, 255].repeat(16)));

        let mat_id = vp.scene.add_material(PbrMaterial {
            base_color: [1.0; 4],
            emissive: [3.0, 3.0, 3.0, 0.0],
            roughness: 1.0,
            metallic: 1.0,
            ao_strength: 1.0,
            alpha_cutoff: 0.0,
            albedo_tex: Some(albedo),
            normal_tex: Some(nrm),
            orm_tex: Some(orm),
            emissive_tex: Some(em),
            opacity_tex: None,
            two_sided: true,
        });

        let mut skinned = unit_box_mesh();
        for v in &mut skinned.vertices {
            v.joints = [1, 0, 0, 0];
            v.weights = [255, 0, 0, 0];
        }
        compute_tangents(&mut skinned.vertices, &skinned.indices);
        skinned.submeshes[0].material = Some(mat_id);
        skinned.submeshes[0].flags = INST_FLAG_TEXTURED | INST_FLAG_SKINNED;
        let mesh_id = vp.scene.add_mesh(skinned);

        vp.scene.set_skin_bones(vec![
            Mat4::IDENTITY.cols,
            Mat4::from_translation(Vec3::new(0.0, 0.0, 0.8)).cols,
        ]);
        vp.scene.model_render_draws.push(DrawCall {
            mesh_id,
            instances: vec![MeshInstance::new(
                Mat4::IDENTITY,
                [1.0; 4],
                PICK_WORLD_MIN,
                INST_FLAG_TEXTURED | INST_FLAG_SKINNED,
            )],
        });
        vp.camera.look_from(Vec3::new(3.5, -3.5, 2.5), Vec3::new(-3.5, 3.5, -1.7));

        let (w, h, rgba) = vp.render_rgba(320, 180).expect("render pbr");
        assert_eq!((w, h), (320, 180));
        assert_eq!(rgba.len(), 320 * 180 * 4);
        assert!(rgba.chunks_exact(4).any(|p| p[2] > 100));
    }
}
