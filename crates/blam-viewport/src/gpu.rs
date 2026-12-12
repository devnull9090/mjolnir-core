//! Headless `wgpu` PBR + 2-Cascade Shadow + Atmospheric Sky + Bloom + ACES + R32Uint Picking Renderer.

use crate::camera::Camera;
use crate::gizmo::{GizmoAxis, GizmoMode, GizmoState};
use crate::math::{Mat4, Vec3};
use crate::scene::{
    basis_from_forward_up, placement_matrix, push_wire_box, z_aligned_matrix, DrawCall,
    LineVertex, MeshData, MeshInstance, MeshSubmesh, MeshVertex, PbrMaterial, PickTarget,
    RenderMode, Scene, INST_FLAG_FLAT, INST_FLAG_SKINNED, INST_FLAG_TEXTURED, INST_FLAG_UNLIT,
    INST_FLAG_WIRE_FORCE, PICK_GIZMO_X, PICK_GIZMO_Y, PICK_GIZMO_Z, PICK_NONE,
    encode_live_pick, encode_placement_pick, encode_spawn_pick, encode_trigger_pick,
};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

const MAX_TEX_DIM: u32 = 1024;
const SHADOW_SIZE: u32 = 2048;
const CASCADE0_EXTENT: f32 = 24.0;
const CASCADE1_EXTENT: f32 = 115.0;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    shadow_vp: [[[f32; 4]; 4]; 2],
    cam_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    ground_fog: [f32; 4],
    fog_color: [f32; 4],
    cascade_splits: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniforms {
    base_color: [f32; 4],
    emissive: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadowPassUniforms {
    light_vp: [[f32; 4]; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PostUniforms {
    params: [f32; 4],
}

pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
    pub supports_wireframe: bool,

    mat_layout: wgpu::BindGroupLayout,
    skin_layout: wgpu::BindGroupLayout,
    frame_layout: wgpu::BindGroupLayout,
    shadow_pass_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,

    sampler_aniso: wgpu::Sampler,
    sampler_shadow_cmp: wgpu::Sampler,
    sampler_post: wgpu::Sampler,

    fallback_white_srgb: wgpu::TextureView,
    fallback_flat_normal: wgpu::TextureView,
    fallback_white_linear: wgpu::TextureView,
    default_mat_bg: wgpu::BindGroup,

    shadow_pipe: wgpu::RenderPipeline,
    sky_pipe: wgpu::RenderPipeline,
    mesh_pbr: wgpu::RenderPipeline,
    mesh_pbr_translucent: wgpu::RenderPipeline,
    mesh_wire: Option<wgpu::RenderPipeline>,
    mesh_wire_fallback: wgpu::RenderPipeline,

    bloom_bright_pipe: wgpu::RenderPipeline,
    bloom_blur_pipe: wgpu::RenderPipeline,
    aces_resolve_pipe: wgpu::RenderPipeline,

    mesh_overlay: wgpu::RenderPipeline,
    mesh_gizmo: wgpu::RenderPipeline,
    lines_depth: wgpu::RenderPipeline,
    lines_xray: wgpu::RenderPipeline,
}

impl GpuContext {
    pub fn new() -> Result<Arc<Self>, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no GPU adapter: {e}"))?;

        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        let supports_wireframe = adapter.features().contains(wgpu::Features::POLYGON_MODE_LINE);
        let required_features = if supports_wireframe {
            wgpu::Features::POLYGON_MODE_LINE
        } else {
            wgpu::Features::empty()
        };

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("blam_viewport_device"),
            required_features,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("{adapter_name}: {e}"))?;

        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blam_viewport_main_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blam_viewport_shadow_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders_shadow.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blam_viewport_post_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders_post.wgsl").into()),
        });

        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vp_frame_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let mat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vp_mat_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                tex_entry(5),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let skin_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vp_skin_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let shadow_pass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vp_shadow_pass_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vp_post_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sampler_aniso = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vp_aniso_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let sampler_shadow_cmp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vp_shadow_cmp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let sampler_post = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vp_post_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let fallback_white_srgb = create_1x1_texture(&device, &queue, [255, 255, 255, 255], true, "fb_white_srgb");
        let fallback_flat_normal = create_1x1_texture(&device, &queue, [128, 128, 255, 255], false, "fb_flat_nrm");
        let fallback_white_linear = create_1x1_texture(&device, &queue, [255, 255, 255, 255], false, "fb_white_lin");

        let default_mat = PbrMaterial::default();
        let default_mat_bg = create_material_bg_from_views(
            &device,
            &mat_layout,
            &sampler_aniso,
            &default_mat,
            &fallback_white_srgb,
            &fallback_flat_normal,
            &fallback_white_linear,
            &fallback_white_srgb,
            &fallback_white_linear,
        );

        let main_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vp_main_pipe_layout"),
            bind_group_layouts: &[Some(&frame_layout), Some(&mat_layout), Some(&skin_layout)],
            immediate_size: 0,
        });
        let shadow_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vp_shadow_pipe_layout"),
            bind_group_layouts: &[Some(&shadow_pass_layout), Some(&mat_layout), Some(&skin_layout)],
            immediate_size: 0,
        });
        let post_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vp_post_pipe_layout"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });

        let mesh_vb_layout = mesh_vertex_layout();
        let inst_vb_layout = instance_vertex_layout();
        let mesh_buffers = [Some(mesh_vb_layout.clone()), Some(inst_vb_layout.clone())];

        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vp_shadow_pipe"),
            layout: Some(&shadow_pipe_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &mesh_buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shadow_shader,
                entry_point: Some("fs_shadow_alpha"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let hdr_mrt = [
            Some(wgpu::ColorTargetState {
                format: HDR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::R32Uint,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            }),
        ];

        let sky_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vp_sky_pipe"),
            layout: Some(&main_pipe_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_shader,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &hdr_mrt,
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let mesh_pbr = create_mesh_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            "fs_mesh",
            HDR_FORMAT,
            None,
            wgpu::PolygonMode::Fill,
            true,
            wgpu::CompareFunction::LessEqual,
            &mesh_buffers,
            "vp_mesh_pbr",
        );

        let mesh_pbr_translucent = create_mesh_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            "fs_mesh",
            HDR_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::PolygonMode::Fill,
            false,
            wgpu::CompareFunction::LessEqual,
            &mesh_buffers,
            "vp_mesh_pbr_translucent",
        );

        let mesh_wire = if supports_wireframe {
            Some(create_mesh_pipeline(
                &device,
                &main_pipe_layout,
                &main_shader,
                "fs_wire_forced",
                HDR_FORMAT,
                None,
                wgpu::PolygonMode::Line,
                true,
                wgpu::CompareFunction::LessEqual,
                &mesh_buffers,
                "vp_mesh_wire",
            ))
        } else {
            None
        };

        let mesh_wire_fallback = create_mesh_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            "fs_wire_forced",
            HDR_FORMAT,
            None,
            wgpu::PolygonMode::Fill,
            true,
            wgpu::CompareFunction::LessEqual,
            &mesh_buffers,
            "vp_mesh_wire_fb",
        );

        let bloom_bright_pipe = create_post_pipeline(
            &device,
            &post_pipe_layout,
            &post_shader,
            "fs_bloom_bright",
            HDR_FORMAT,
            "vp_bloom_bright",
        );
        let bloom_blur_pipe = create_post_pipeline(
            &device,
            &post_pipe_layout,
            &post_shader,
            "fs_bloom_blur",
            HDR_FORMAT,
            "vp_bloom_blur",
        );
        let aces_resolve_pipe = create_post_pipeline(
            &device,
            &post_pipe_layout,
            &post_shader,
            "fs_aces_resolve",
            OUT_FORMAT,
            "vp_aces_resolve",
        );

        let mesh_overlay = create_mesh_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            "fs_overlay",
            OUT_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::PolygonMode::Fill,
            false,
            wgpu::CompareFunction::LessEqual,
            &mesh_buffers,
            "vp_mesh_overlay",
        );

        let mesh_gizmo = create_mesh_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            "fs_overlay",
            OUT_FORMAT,
            None,
            wgpu::PolygonMode::Fill,
            false,
            wgpu::CompareFunction::Always,
            &mesh_buffers,
            "vp_mesh_gizmo",
        );

        let lines_depth = create_line_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            wgpu::CompareFunction::LessEqual,
            "vp_lines_depth",
        );
        let lines_xray = create_line_pipeline(
            &device,
            &main_pipe_layout,
            &main_shader,
            wgpu::CompareFunction::Always,
            "vp_lines_xray",
        );

        Ok(Arc::new(Self {
            device,
            queue,
            adapter_name,
            supports_wireframe,
            mat_layout,
            skin_layout,
            frame_layout,
            shadow_pass_layout,
            post_layout,
            sampler_aniso,
            sampler_shadow_cmp,
            sampler_post,
            fallback_white_srgb,
            fallback_flat_normal,
            fallback_white_linear,
            default_mat_bg,
            shadow_pipe,
            sky_pipe,
            mesh_pbr,
            mesh_pbr_translucent,
            mesh_wire,
            mesh_wire_fallback,
            bloom_bright_pipe,
            bloom_blur_pipe,
            aces_resolve_pipe,
            mesh_overlay,
            mesh_gizmo,
            lines_depth,
            lines_xray,
        }))
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn mesh_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 40, shader_location: 3 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 4 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint16x4, offset: 64, shader_location: 5 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Unorm8x4, offset: 72, shader_location: 6 },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<MeshVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

fn instance_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 7 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 8 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 9 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 10 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 11 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 80, shader_location: 12 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 84, shader_location: 13 },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<MeshInstance>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: ATTRS,
    }
}

#[allow(clippy::too_many_arguments)]
fn create_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    frag_entry: &str,
    color_format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    polygon_mode: wgpu::PolygonMode,
    depth_write: bool,
    depth_compare: wgpu::CompareFunction,
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_mesh"),
            compilation_options: Default::default(),
            buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(frag_entry),
            compilation_options: Default::default(),
            targets: &[
                Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Uint,
                    blend: None,
                    write_mask: if blend.is_some() { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL },
                }),
            ],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            polygon_mode,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(depth_compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_post_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    frag_entry: &str,
    format: wgpu::TextureFormat,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(frag_entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_line_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    depth_compare: wgpu::CompareFunction,
    label: &str,
) -> wgpu::RenderPipeline {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 28, shader_location: 2 },
    ];
    let vb = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<LineVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_line"),
            compilation_options: Default::default(),
            buffers: &[Some(vb)],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_line"),
            compilation_options: Default::default(),
            targets: &[
                Some(wgpu::ColorTargetState {
                    format: OUT_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Uint,
                    blend: None,
                    write_mask: wgpu::ColorWrites::empty(),
                }),
            ],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(depth_compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

// ---------------------------------------------------------------------------
// Texture Upload + CPU Mipmap Chain

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = v as f32 / 255.0;
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

#[inline]
fn linear_to_srgb_u8(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

fn downscale_rgba(w: u32, h: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let w = w.max(1);
    let h = h.max(1);
    if w <= MAX_TEX_DIM && h <= MAX_TEX_DIM && rgba.len() >= (w * h * 4) as usize {
        return (w, h, rgba[..(w * h * 4) as usize].to_vec());
    }
    let scale = ((w.max(h) as f32) / (MAX_TEX_DIM as f32)).ceil() as u32;
    let nw = (w / scale.max(1)).max(1);
    let nh = (h / scale.max(1)).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy = (y * scale).min(h - 1);
        for x in 0..nw {
            let sx = (x * scale).min(w - 1);
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * nw + x) * 4) as usize;
            if si + 4 <= rgba.len() {
                out[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            }
        }
    }
    (nw, nh, out)
}

fn downsample_mip(pw: u32, ph: u32, src: &[u8], srgb: bool) -> (u32, u32, Vec<u8>) {
    let nw = (pw / 2).max(1);
    let nh = (ph / 2).max(1);
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy0 = (y * 2).min(ph - 1);
        let sy1 = (sy0 + 1).min(ph - 1);
        for x in 0..nw {
            let sx0 = (x * 2).min(pw - 1);
            let sx1 = (sx0 + 1).min(pw - 1);
            let coords = [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)];
            if srgb {
                let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for (cx, cy) in coords {
                    let i = ((cy * pw + cx) * 4) as usize;
                    r += srgb_u8_to_linear(src[i]);
                    g += srgb_u8_to_linear(src[i + 1]);
                    b += srgb_u8_to_linear(src[i + 2]);
                    a += src[i + 3] as f32;
                }
                let di = ((y * nw + x) * 4) as usize;
                dst[di] = linear_to_srgb_u8(r * 0.25);
                dst[di + 1] = linear_to_srgb_u8(g * 0.25);
                dst[di + 2] = linear_to_srgb_u8(b * 0.25);
                dst[di + 3] = (a * 0.25 + 0.5) as u8;
            } else {
                let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
                for (cx, cy) in coords {
                    let i = ((cy * pw + cx) * 4) as usize;
                    r += src[i] as u32;
                    g += src[i + 1] as u32;
                    b += src[i + 2] as u32;
                    a += src[i + 3] as u32;
                }
                let di = ((y * nw + x) * 4) as usize;
                dst[di] = ((r + 2) / 4) as u8;
                dst[di + 1] = ((g + 2) / 4) as u8;
                dst[di + 2] = ((b + 2) / 4) as u8;
                dst[di + 3] = ((a + 2) / 4) as u8;
            }
        }
    }
    (nw, nh, dst)
}

fn create_1x1_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: [u8; 4],
    srgb: bool,
    label: &str,
) -> wgpu::TextureView {
    let format = if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
    let size = wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
        size,
    );
    tex.create_view(&Default::default())
}

struct GpuTexture {
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
}

fn upload_mipmapped_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
    srgb: bool,
) -> GpuTexture {
    let (mut w, mut h, mut mip) = downscale_rgba(width, height, rgba);
    let mip_count = (w.max(h) as f32).log2().floor() as u32 + 1;
    let format = if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vp_pbr_tex"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for level in 0..mip_count {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mip,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        if level + 1 < mip_count {
            (w, h, mip) = downsample_mip(w, h, &mip, srgb);
        }
    }
    let view = tex.create_view(&Default::default());
    GpuTexture { _tex: tex, view }
}

#[allow(clippy::too_many_arguments)]
fn create_material_bg_from_views(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    mat: &PbrMaterial,
    albedo: &wgpu::TextureView,
    normal: &wgpu::TextureView,
    orm: &wgpu::TextureView,
    emissive: &wgpu::TextureView,
    opacity: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let u = MaterialUniforms {
        base_color: mat.base_color,
        emissive: mat.emissive,
        params: [mat.roughness, mat.metallic, mat.ao_strength, mat.alpha_cutoff],
    };
    let ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("vp_mat_u"),
        contents: bytemuck::bytes_of(&u),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vp_mat_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(albedo) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(normal) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(orm) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(emissive) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(opacity) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

// ---------------------------------------------------------------------------
// Targets & Buffers

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    submeshes: Vec<MeshSubmesh>,
    skinned: bool,
}

struct PostStep {
    u_buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
}

impl PostStep {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        tex_a: &wgpu::TextureView,
        tex_b: &wgpu::TextureView,
        label: &str,
    ) -> Self {
        let u = PostUniforms { params: [0.0; 4] };
        let u_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::bytes_of(&u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(tex_a) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(tex_b) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        Self { u_buf, bg }
    }

    fn update(&self, queue: &wgpu::Queue, params: [f32; 4]) {
        queue.write_buffer(&self.u_buf, 0, bytemuck::bytes_of(&PostUniforms { params }));
    }
}

struct FrameTargets {
    width: u32,
    height: u32,
    half_w: u32,
    half_h: u32,
    hdr_view: wgpu::TextureView,
    bloom_a_view: wgpu::TextureView,
    bloom_b_view: wgpu::TextureView,
    color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    pick_tex: wgpu::Texture,
    pick_view: wgpu::TextureView,
    color_readback: wgpu::Buffer,
    pick_readback: wgpu::Buffer,
    color_bytes_per_row: u32,
    pick_bytes_per_row: u32,

    post_bright: PostStep,
    post_blur_h1: PostStep,
    post_blur_v1: PostStep,
    post_blur_h2: PostStep,
    post_blur_v2: PostStep,
    post_resolve: PostStep,
}

impl FrameTargets {
    fn new(ctx: &GpuContext, width: u32, height: u32) -> Self {
        let device = &ctx.device;
        let width = width.max(1);
        let height = height.max(1);
        let half_w = (width / 2).max(1);
        let half_h = (height / 2).max(1);
        let full = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let half = wgpu::Extent3d { width: half_w, height: half_h, depth_or_array_layers: 1 };

        let hdr_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_hdr"),
            size: full,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let hdr_view = hdr_tex.create_view(&Default::default());

        let bloom_a_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_bloom_a"),
            size: half,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let bloom_a_view = bloom_a_tex.create_view(&Default::default());

        let bloom_b_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_bloom_b"),
            size: half,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let bloom_b_view = bloom_b_tex.create_view(&Default::default());

        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_color"),
            size: full,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&Default::default());

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_depth"),
            size: full,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&Default::default());

        let pick_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_pick"),
            size: full,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let pick_view = pick_tex.create_view(&Default::default());

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let color_bytes_per_row = (width * 4).div_ceil(align) * align;
        let pick_bytes_per_row = (width * 4).div_ceil(align) * align;

        let color_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vp_color_readback"),
            size: (color_bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pick_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vp_pick_readback"),
            size: (pick_bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let post_bright = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &hdr_view, &hdr_view, "post_bright");
        let post_blur_h1 = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &bloom_a_view, &bloom_a_view, "post_bh1");
        let post_blur_v1 = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &bloom_b_view, &bloom_b_view, "post_bv1");
        let post_blur_h2 = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &bloom_a_view, &bloom_a_view, "post_bh2");
        let post_blur_v2 = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &bloom_b_view, &bloom_b_view, "post_bv2");
        let post_resolve = PostStep::new(device, &ctx.post_layout, &ctx.sampler_post, &hdr_view, &bloom_a_view, "post_resolve");

        Self {
            width,
            height,
            half_w,
            half_h,
            hdr_view,
            bloom_a_view,
            bloom_b_view,
            color_tex,
            color_view,
            depth_view,
            pick_tex,
            pick_view,
            color_readback,
            pick_readback,
            color_bytes_per_row,
            pick_bytes_per_row,
            post_bright,
            post_blur_h1,
            post_blur_v1,
            post_blur_h2,
            post_blur_v2,
            post_resolve,
        }
    }
}

struct GrowBuf {
    buf: wgpu::Buffer,
    cap: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowBuf {
    fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        let cap = 4096;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage,
            mapped_at_creation: false,
        });
        Self { buf, cap, usage, label }
    }

    fn upload<T: bytemuck::Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[T]) -> bool {
        let bytes = std::mem::size_of_val(data) as u64;
        if bytes == 0 {
            return false;
        }
        let mut reallocated = false;
        if bytes > self.cap {
            let cap = bytes.max(self.cap * 3 / 2).next_multiple_of(256);
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: self.usage,
                mapped_at_creation: false,
            });
            self.cap = cap;
            reallocated = true;
        }
        queue.write_buffer(&self.buf, 0, bytemuck::cast_slice(data));
        reallocated
    }
}

struct DrawBatch {
    mesh_id: u32,
    first_instance: u32,
    instance_count: u32,
    overlay: bool,
    wireframe: bool,
}

/// Per-viewport GPU cache and 5-pass offscreen HDR PBR renderer.
pub struct ViewportGpu {
    ctx: Arc<GpuContext>,
    scene_id: u64,
    meshes: Vec<Option<GpuMesh>>,
    textures: Vec<GpuTexture>,
    materials: Vec<wgpu::BindGroup>,
    legacy_tex_materials: HashMap<Option<u32>, wgpu::BindGroup>,

    _shadow_tex: wgpu::Texture,
    shadow_layer_views: [wgpu::TextureView; 2],
    shadow_u_bufs: [wgpu::Buffer; 2],
    shadow_bgs: [wgpu::BindGroup; 2],

    frame_uniform_buf: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,

    skin_buf: GrowBuf,
    skin_bg: wgpu::BindGroup,
    skin_gen: u64,

    instances: GrowBuf,
    gizmo_instances: GrowBuf,
    lines_depth_buf: GrowBuf,
    lines_xray_buf: GrowBuf,
    targets: Option<FrameTargets>,
}

impl ViewportGpu {
    pub fn new(ctx: Arc<GpuContext>) -> Self {
        let shadow_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vp_shadow_csm"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 2 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_all_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let make_layer_view = |layer: u32| {
            shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let shadow_layer_views = [make_layer_view(0), make_layer_view(1)];

        let make_shadow_pass = |layer: u32| {
            let u = ShadowPassUniforms { light_vp: Mat4::IDENTITY.cols, flags: [1.0; 4] };
            let buf = ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(if layer == 0 { "vp_shadow_u0" } else { "vp_shadow_u1" }),
                contents: bytemuck::bytes_of(&u),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vp_shadow_pass_bg"),
                layout: &ctx.shadow_pass_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
            });
            (buf, bg)
        };
        let (su0, sbg0) = make_shadow_pass(0);
        let (su1, sbg1) = make_shadow_pass(1);

        let frame_uniform_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vp_frame_uniform"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vp_frame_bg"),
            layout: &ctx.frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_all_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&ctx.sampler_shadow_cmp) },
            ],
        });

        let mut skin_buf = GrowBuf::new(&ctx.device, "vp_skin_bones", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        skin_buf.upload(&ctx.device, &ctx.queue, &[Mat4::IDENTITY.cols]);
        let skin_bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vp_skin_bg"),
            layout: &ctx.skin_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: skin_buf.buf.as_entire_binding() }],
        });

        Self {
            instances: GrowBuf::new(&ctx.device, "vp_instances", wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST),
            gizmo_instances: GrowBuf::new(&ctx.device, "vp_gizmo_instances", wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST),
            lines_depth_buf: GrowBuf::new(&ctx.device, "vp_lines_depth", wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST),
            lines_xray_buf: GrowBuf::new(&ctx.device, "vp_lines_xray", wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST),
            ctx,
            scene_id: 0,
            meshes: Vec::new(),
            textures: Vec::new(),
            materials: Vec::new(),
            legacy_tex_materials: HashMap::new(),
            _shadow_tex: shadow_tex,
            shadow_layer_views,
            shadow_u_bufs: [su0, su1],
            shadow_bgs: [sbg0, sbg1],
            frame_uniform_buf,
            frame_bg,
            skin_buf,
            skin_bg,
            skin_gen: 0,
            targets: None,
        }
    }

    fn sync_scene_resources(&mut self, scene: &Scene) {
        if self.scene_id != scene.scene_id
            || self.textures.len() > scene.textures.len()
            || self.meshes.len() > scene.meshes.len()
            || self.materials.len() > scene.materials.len()
        {
            self.textures.clear();
            self.meshes.clear();
            self.materials.clear();
            self.legacy_tex_materials.clear();
            self.scene_id = scene.scene_id;
            self.skin_gen = 0;
        }

        while self.textures.len() < scene.textures.len() {
            let td = &scene.textures[self.textures.len()];
            self.textures.push(upload_mipmapped_texture(
                &self.ctx.device,
                &self.ctx.queue,
                td.width,
                td.height,
                &td.rgba,
                td.srgb,
            ));
        }

        while self.materials.len() < scene.materials.len() {
            let mat = &scene.materials[self.materials.len()];
            let albedo = mat.albedo_tex.and_then(|i| self.textures.get(i as usize)).map_or(&self.ctx.fallback_white_srgb, |t| &t.view);
            let normal = mat.normal_tex.and_then(|i| self.textures.get(i as usize)).map_or(&self.ctx.fallback_flat_normal, |t| &t.view);
            let orm = mat.orm_tex.and_then(|i| self.textures.get(i as usize)).map_or(&self.ctx.fallback_white_linear, |t| &t.view);
            let emissive = mat.emissive_tex.and_then(|i| self.textures.get(i as usize)).map_or(&self.ctx.fallback_white_srgb, |t| &t.view);
            let opacity = mat.opacity_tex.and_then(|i| self.textures.get(i as usize)).map_or(&self.ctx.fallback_white_linear, |t| &t.view);
            self.materials.push(create_material_bg_from_views(
                &self.ctx.device,
                &self.ctx.mat_layout,
                &self.ctx.sampler_aniso,
                mat,
                albedo,
                normal,
                orm,
                emissive,
                opacity,
            ));
        }

        while self.meshes.len() < scene.meshes.len() {
            let m = &scene.meshes[self.meshes.len()];
            self.meshes.push(upload_mesh(&self.ctx.device, m));
        }

        if self.skin_gen != scene.skin_generation {
            let bones: &[[[f32; 4]; 4]] = if scene.skin_bones.is_empty() {
                std::slice::from_ref(&Mat4::IDENTITY.cols)
            } else {
                &scene.skin_bones
            };
            if self.skin_buf.upload(&self.ctx.device, &self.ctx.queue, bones) {
                self.skin_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("vp_skin_bg"),
                    layout: &self.ctx.skin_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: self.skin_buf.buf.as_entire_binding() }],
                });
            }
            self.skin_gen = scene.skin_generation;
        }
    }

    fn resolve_submesh_bg_key(&mut self, mat_id: Option<u32>, tex_key: Option<u32>) -> wgpu::BindGroup {
        // Prefer full PBR material when specified; otherwise synthesize/cache a legacy material wrapping `sub.texture`.
        if let Some(mid) = mat_id {
            if let Some(bg) = self.materials.get(mid as usize) {
                return bg.clone();
            }
        }
        if let Some(bg) = self.legacy_tex_materials.get(&tex_key) {
            return bg.clone();
        }
        let albedo = tex_key
            .and_then(|i| self.textures.get(i as usize))
            .map_or(&self.ctx.fallback_white_srgb, |t| &t.view);
        let mat = PbrMaterial::default();
        let bg = create_material_bg_from_views(
            &self.ctx.device,
            &self.ctx.mat_layout,
            &self.ctx.sampler_aniso,
            &mat,
            albedo,
            &self.ctx.fallback_flat_normal,
            &self.ctx.fallback_white_linear,
            &self.ctx.fallback_white_srgb,
            &self.ctx.fallback_white_linear,
        );
        self.legacy_tex_materials.insert(tex_key, bg.clone());
        bg
    }

    fn ensure_targets(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        let needs_new = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != w || t.height != h);
        if needs_new {
            self.targets = Some(FrameTargets::new(&self.ctx, w, h));
        }
    }

    pub fn render_rgba(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        gizmo: &GizmoState,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        self.encode_and_submit(scene, camera, gizmo, width, height, true)?;
        let targets = self.targets.as_ref().unwrap();
        let slice = targets.color_readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| format!("map recv: {e}"))?
            .map_err(|e| format!("map color: {e}"))?;

        let view = slice.get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
        let row_bytes = (targets.width * 4) as usize;
        let stride = targets.color_bytes_per_row as usize;
        let mut rgba = Vec::with_capacity(row_bytes * targets.height as usize);
        for y in 0..targets.height as usize {
            rgba.extend_from_slice(&view[y * stride..y * stride + row_bytes]);
        }
        drop(view);
        targets.color_readback.unmap();
        Ok((targets.width, targets.height, rgba))
    }

    pub fn pick_at(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        gizmo: &GizmoState,
        width: u32,
        height: u32,
        px: u32,
        py: u32,
    ) -> Result<PickTarget, String> {
        self.encode_and_submit(scene, camera, gizmo, width, height, false)?;
        let targets = self.targets.as_ref().unwrap();
        if px >= targets.width || py >= targets.height {
            return Ok(PickTarget::None);
        }

        let mut enc = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vp_pick_copy"),
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.pick_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &targets.pick_readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(targets.pick_bytes_per_row),
                    rows_per_image: Some(targets.height),
                },
            },
            wgpu::Extent3d { width: targets.width, height: targets.height, depth_or_array_layers: 1 },
        );
        self.ctx.queue.submit([enc.finish()]);

        let slice = targets.pick_readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| format!("map recv: {e}"))?
            .map_err(|e| format!("map pick: {e}"))?;

        let view = slice.get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
        let off = py as usize * targets.pick_bytes_per_row as usize + px as usize * 4;
        let id = u32::from_le_bytes(view[off..off + 4].try_into().unwrap());
        drop(view);
        targets.pick_readback.unmap();
        Ok(crate::scene::decode_pick_id(id))
    }

    fn encode_and_submit(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        gizmo: &GizmoState,
        width: u32,
        height: u32,
        copy_color: bool,
    ) -> Result<(), String> {
        self.sync_scene_resources(scene);
        self.ensure_targets(width, height);

        let supports_wire = self.ctx.supports_wireframe;
        let is_wire_all = matches!(scene.render_mode, RenderMode::Wireframe);
        let show_unreal = scene.layers.unreal_visuals
            && matches!(scene.render_mode, RenderMode::Visuals | RenderMode::Hybrid | RenderMode::Wireframe);
        let show_collision = scene.layers.collision_bsp
            && matches!(scene.render_mode, RenderMode::Collision | RenderMode::Hybrid | RenderMode::Wireframe);

        let mut all_instances: Vec<MeshInstance> = Vec::new();
        let mut batches: Vec<DrawBatch> = Vec::new();

        if show_unreal {
            for draws in scene.unreal_cells.values() {
                push_draws(&mut all_instances, &mut batches, draws, &self.meshes, false, false, supports_wire, is_wire_all);
            }
        }
        if show_collision {
            let wire_coll = matches!(scene.render_mode, RenderMode::Hybrid | RenderMode::Wireframe);
            push_draws(&mut all_instances, &mut batches, &scene.collision_draws, &self.meshes, false, wire_coll, supports_wire, is_wire_all);
        }
        if scene.layers.invisible_surfaces {
            push_draws(&mut all_instances, &mut batches, &scene.invisible_collision_draws, &self.meshes, true, false, supports_wire, false);
        }
        if scene.layers.placements && !scene.placements.is_empty() {
            let mut by_mesh: HashMap<u32, Vec<MeshInstance>> = HashMap::new();
            for p in &scene.placements {
                if scene.layers.hidden_categories.iter().any(|h| h == &p.category_name) {
                    continue;
                }
                let pick_id = encode_placement_pick(p.category as u16, p.element as u16);
                by_mesh
                    .entry(p.mesh_id)
                    .or_default()
                    .push(MeshInstance::new(p.transform, p.tint, pick_id, INST_FLAG_TEXTURED));
            }
            for (mesh_id, insts) in by_mesh {
                let dc = DrawCall { mesh_id, instances: insts };
                push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, false, false, supports_wire, is_wire_all);
            }
        }
        if scene.layers.spawn_points && !scene.spawns.is_empty() {
            let mut insts = Vec::with_capacity(scene.spawns.len());
            for sp in &scene.spawns {
                let m = placement_matrix(sp.position, [sp.yaw, 0.0, 0.0], 1.0);
                let pick = encode_spawn_pick(sp.squad as u16, sp.point as u16);
                insts.push(MeshInstance::new(m, sp.color, pick, INST_FLAG_FLAT));
            }
            let dc = DrawCall { mesh_id: scene.prim_cone, instances: insts };
            push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, false, false, supports_wire, is_wire_all);
        }
        if scene.layers.player_starts && !scene.player_starts.is_empty() {
            let mut insts = Vec::with_capacity(scene.player_starts.len());
            for (pos, yaw) in &scene.player_starts {
                let m = placement_matrix(*pos, [*yaw, 0.0, 0.0], 1.15);
                insts.push(MeshInstance::new(m, [0.18, 0.92, 0.55, 1.0], PICK_NONE, INST_FLAG_FLAT));
            }
            let dc = DrawCall { mesh_id: scene.prim_cone, instances: insts };
            push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, false, false, supports_wire, is_wire_all);
        }
        if scene.layers.trigger_volumes && !scene.trigger_boxes.is_empty() {
            let mut insts = Vec::with_capacity(scene.trigger_boxes.len());
            for tb in &scene.trigger_boxes {
                let is_sel = matches!(scene.selected, PickTarget::TriggerVolume { index } if index == tb.index);
                let col = if is_sel {
                    [1.0, 0.85, 0.25, 0.24]
                } else {
                    [0.95, 0.58, 0.14, 0.05]
                };
                insts.push(MeshInstance::new(
                    tb.matrix(),
                    col,
                    encode_trigger_pick(tb.index as u32),
                    INST_FLAG_UNLIT,
                ));
            }
            let dc = DrawCall { mesh_id: scene.prim_box, instances: insts };
            push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, true, false, supports_wire, false);
        }
        if scene.layers.navmesh {
            if let Some(nav) = &scene.navmesh {
                if let Some(mid) = nav.overlay_mesh {
                    let dc = DrawCall {
                        mesh_id: mid,
                        instances: vec![MeshInstance::new(Mat4::IDENTITY, [0.16, 0.84, 0.92, 0.34], PICK_NONE, INST_FLAG_UNLIT)],
                    };
                    push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, true, false, supports_wire, false);
                }
            }
        }
        if scene.layers.live_entities && !scene.live_entities.is_empty() {
            let mut insts = Vec::with_capacity(scene.live_entities.len());
            for ent in &scene.live_entities {
                let color = if ent.is_player {
                    [0.24, 0.95, 0.45, 1.0]
                } else if ent.kind == "vehicle" {
                    [0.32, 0.68, 0.98, 1.0]
                } else {
                    [0.98, 0.42, 0.28, 1.0]
                };
                let m = basis_from_forward_up(
                    Vec3::from_array(ent.position),
                    Vec3::from_array(ent.forward),
                    Vec3::from_array(ent.up),
                    ent.scale.max(0.4),
                );
                insts.push(MeshInstance::new(m, color, encode_live_pick(ent.index as u32), INST_FLAG_FLAT));
            }
            let dc = DrawCall { mesh_id: scene.prim_capsule, instances: insts };
            push_draws(&mut all_instances, &mut batches, &[dc], &self.meshes, false, false, supports_wire, is_wire_all);
        }

        if show_unreal || !scene.model_render_draws.is_empty() {
            push_draws(&mut all_instances, &mut batches, &scene.model_render_draws, &self.meshes, false, false, supports_wire, is_wire_all);
        }
        if show_collision && !scene.model_collision_draws.is_empty() {
            push_draws(&mut all_instances, &mut batches, &scene.model_collision_draws, &self.meshes, false, is_wire_all, supports_wire, is_wire_all);
        }

        // Line overlays
        let mut depth_lines: Vec<LineVertex> = Vec::new();
        let mut xray_lines: Vec<LineVertex> = Vec::new();
        if scene.layers.skeleton {
            xray_lines.extend_from_slice(&scene.skeleton_lines);
        }
        if scene.layers.markers {
            xray_lines.extend_from_slice(&scene.marker_lines);
        }
        if scene.layers.navmesh {
            if let Some(nav) = &scene.navmesh {
                depth_lines.extend_from_slice(&nav.lines);
            }
        }
        if scene.layers.trigger_volumes {
            for tb in &scene.trigger_boxes {
                push_wire_box(
                    &mut depth_lines,
                    Vec3::new(-0.5, -0.5, -0.5),
                    Vec3::new(0.5, 0.5, 0.5),
                    Some(tb.matrix()),
                    [0.98, 0.65, 0.18, 0.92],
                    encode_trigger_pick(tb.index as u32),
                );
            }
        }
        match &scene.selected {
            PickTarget::Placement { category, element } => {
                if let Some(p) = scene.placements.iter().find(|x| x.category == *category && x.element == *element) {
                    push_wire_box(&mut xray_lines, p.bounds_min, p.bounds_max, Some(p.transform), [0.98, 0.82, 0.28, 1.0], PICK_NONE);
                }
            }
            PickTarget::Spawn { squad, point } => {
                if let Some(sp) = scene.spawns.iter().find(|s| s.squad == *squad && s.point == *point) {
                    let c = Vec3::from_array(sp.position);
                    push_wire_box(&mut xray_lines, c - Vec3::new(0.24, 0.24, 0.05), c + Vec3::new(0.24, 0.24, 0.5), None, [0.98, 0.82, 0.28, 1.0], PICK_NONE);
                }
            }
            PickTarget::LiveEntity { index } => {
                if let Some(ent) = scene.live_entities.iter().find(|e| e.index == *index) {
                    let c = Vec3::from_array(ent.position);
                    push_wire_box(&mut xray_lines, c - Vec3::new(0.35, 0.35, 0.05), c + Vec3::new(0.35, 0.35, 0.75), None, [0.25, 0.95, 0.95, 1.0], PICK_NONE);
                }
            }
            PickTarget::TriggerVolume { index } => {
                if let Some(tb) = scene.trigger_boxes.iter().find(|t| t.index == *index) {
                    push_wire_box(
                        &mut xray_lines,
                        Vec3::new(-0.5, -0.5, -0.5),
                        Vec3::new(0.5, 0.5, 0.5),
                        Some(tb.matrix()),
                        [1.0, 0.9, 0.28, 1.0],
                        PICK_NONE,
                    );
                }
            }
            _ => {}
        }
        for ray in &scene.rays {
            depth_lines.push(LineVertex::new(ray.origin, [0.25, 0.95, 1.0, 1.0], PICK_NONE));
            depth_lines.push(LineVertex::new(ray.end, [0.25, 0.95, 1.0, 1.0], PICK_NONE));
            if let Some(hit) = &ray.hit {
                let hp = Vec3::from_array(hit.position);
                let hn = Vec3::from_array(hit.normal).normalized();
                xray_lines.push(LineVertex::new(hp.to_array(), [1.0, 0.88, 0.2, 1.0], PICK_NONE));
                xray_lines.push(LineVertex::new((hp + hn * 0.6).to_array(), [1.0, 0.88, 0.2, 1.0], PICK_NONE));
                push_wire_box(&mut xray_lines, hp - Vec3::new(0.08, 0.08, 0.08), hp + Vec3::new(0.08, 0.08, 0.08), None, [1.0, 0.35, 0.25, 1.0], PICK_NONE);
            }
        }

        // Solid 3D gizmo handles
        let mut gizmo_insts: Vec<MeshInstance> = Vec::new();
        let mut gizmo_batches: Vec<(u32, u32, u32)> = Vec::new();
        if gizmo.visible {
            let s = gizmo.world_scale(camera);
            let pos = gizmo.position;
            let axes = [
                (GizmoAxis::X, Vec3::X, PICK_GIZMO_X, [0.95, 0.26, 0.24, 1.0]),
                (GizmoAxis::Y, Vec3::Y, PICK_GIZMO_Y, [0.28, 0.90, 0.36, 1.0]),
                (GizmoAxis::Z, Vec3::Z, PICK_GIZMO_Z, [0.28, 0.56, 0.98, 1.0]),
            ];
            match gizmo.mode {
                GizmoMode::Translate => {
                    let first_cyl = gizmo_insts.len() as u32;
                    for (ax, dir, pid, col) in axes {
                        let hl = gizmo.hovered == Some(ax) || gizmo.drag.as_ref().is_some_and(|d| d.axis == ax);
                        let color = if hl { [1.0, 0.88, 0.22, 1.0] } else { col };
                        gizmo_insts.push(MeshInstance::new(z_aligned_matrix(pos, dir, s * 1.0), color, pid, INST_FLAG_UNLIT));
                    }
                    gizmo_batches.push((scene.prim_cylinder, first_cyl, 3));

                    let first_cone = gizmo_insts.len() as u32;
                    for (ax, dir, pid, col) in axes {
                        let hl = gizmo.hovered == Some(ax) || gizmo.drag.as_ref().is_some_and(|d| d.axis == ax);
                        let color = if hl { [1.0, 0.88, 0.22, 1.0] } else { col };
                        gizmo_insts.push(MeshInstance::new(z_aligned_matrix(pos + dir * s, dir, s * 0.72), color, pid, INST_FLAG_UNLIT));
                    }
                    gizmo_batches.push((scene.prim_cone, first_cone, 3));
                }
                GizmoMode::Rotate => {
                    let first_ring = gizmo_insts.len() as u32;
                    for (ax, dir, pid, col) in axes {
                        let hl = gizmo.hovered == Some(ax) || gizmo.drag.as_ref().is_some_and(|d| d.axis == ax);
                        let color = if hl { [1.0, 0.88, 0.22, 1.0] } else { col };
                        gizmo_insts.push(MeshInstance::new(z_aligned_matrix(pos, dir, s), color, pid, INST_FLAG_UNLIT));
                    }
                    gizmo_batches.push((scene.prim_ring, first_ring, 3));
                }
                GizmoMode::Scale => {
                    let first_cyl = gizmo_insts.len() as u32;
                    for (ax, dir, pid, col) in axes {
                        let hl = gizmo.hovered == Some(ax) || gizmo.drag.as_ref().is_some_and(|d| d.axis == ax);
                        let color = if hl { [1.0, 0.88, 0.22, 1.0] } else { col };
                        gizmo_insts.push(MeshInstance::new(z_aligned_matrix(pos, dir, s * 1.0), color, pid, INST_FLAG_UNLIT));
                    }
                    gizmo_batches.push((scene.prim_cylinder, first_cyl, 3));

                    let first_box = gizmo_insts.len() as u32;
                    for (ax, dir, pid, col) in axes {
                        let hl = gizmo.hovered == Some(ax) || gizmo.drag.as_ref().is_some_and(|d| d.axis == ax);
                        let color = if hl { [1.0, 0.88, 0.22, 1.0] } else { col };
                        gizmo_insts.push(MeshInstance::new(z_aligned_matrix(pos + dir * s, dir, s * 0.2), color, pid, INST_FLAG_UNLIT));
                    }
                    gizmo_batches.push((scene.prim_box, first_box, 3));
                }
            }
        }

        let resolved_bgs: Vec<Vec<wgpu::BindGroup>> = batches
            .iter()
            .map(|b| {
                let keys: Vec<(Option<u32>, Option<u32>)> = self
                    .meshes
                    .get(b.mesh_id as usize)
                    .and_then(|o| o.as_ref())
                    .map(|gm| gm.submeshes.iter().map(|s| (s.material, s.texture)).collect())
                    .unwrap_or_default();
                keys.into_iter()
                    .map(|(mat_id, tex_id)| self.resolve_submesh_bg_key(mat_id, tex_id))
                    .collect()
            })
            .collect();

        self.instances.upload(&self.ctx.device, &self.ctx.queue, &all_instances);
        self.gizmo_instances.upload(&self.ctx.device, &self.ctx.queue, &gizmo_insts);
        self.lines_depth_buf.upload(&self.ctx.device, &self.ctx.queue, &depth_lines);
        self.lines_xray_buf.upload(&self.ctx.device, &self.ctx.queue, &xray_lines);

        let aspect = (width as f32 / height as f32).max(1e-3);
        let vp = camera.view_proj(aspect);
        let inv_vp = vp.inverse().unwrap_or(Mat4::IDENTITY);
        let atmo = &scene.atmosphere;
        let sun = Vec3::from_array(atmo.sun_dir).normalized();

        let (shadow_vp0, texel0) = compute_cascade_vp(camera, sun, CASCADE0_EXTENT);
        let (shadow_vp1, texel1) = compute_cascade_vp(camera, sun, CASCADE1_EXTENT);

        let fu = FrameUniforms {
            view_proj: vp.cols,
            inv_view_proj: inv_vp.cols,
            shadow_vp: [shadow_vp0.cols, shadow_vp1.cols],
            cam_pos: [camera.position.x, camera.position.y, camera.position.z, 1.0],
            sun_dir: [sun.x, sun.y, sun.z, atmo.sun_intensity],
            sun_color: [atmo.sun_color[0], atmo.sun_color[1], atmo.sun_color[2], if atmo.shadows_enabled { 1.0 } else { 0.0 }],
            sky_zenith: [atmo.sky_zenith[0], atmo.sky_zenith[1], atmo.sky_zenith[2], if atmo.sky_enabled { 1.0 } else { 0.0 }],
            sky_horizon: [atmo.sky_horizon[0], atmo.sky_horizon[1], atmo.sky_horizon[2], if atmo.fog_enabled { 1.0 } else { 0.0 }],
            ground_fog: [atmo.ground_color[0], atmo.ground_color[1], atmo.ground_color[2], atmo.fog_density],
            fog_color: [atmo.fog_color[0], atmo.fog_color[1], atmo.fog_color[2], if scene.textured { 1.0 } else { 0.0 }],
            cascade_splits: [CASCADE0_EXTENT, CASCADE1_EXTENT, texel0, texel1],
        };
        self.ctx.queue.write_buffer(&self.frame_uniform_buf, 0, bytemuck::bytes_of(&fu));

        self.ctx.queue.write_buffer(
            &self.shadow_u_bufs[0],
            0,
            bytemuck::bytes_of(&ShadowPassUniforms { light_vp: shadow_vp0.cols, flags: [1.0; 4] }),
        );
        self.ctx.queue.write_buffer(
            &self.shadow_u_bufs[1],
            0,
            bytemuck::bytes_of(&ShadowPassUniforms { light_vp: shadow_vp1.cols, flags: [1.0; 4] }),
        );

        let targets = self.targets.as_ref().unwrap();
        let dx = 1.0 / targets.half_w as f32;
        let dy = 1.0 / targets.half_h as f32;
        targets.post_bright.update(&self.ctx.queue, [atmo.bloom_threshold, 0.0, 0.0, 0.0]);
        targets.post_blur_h1.update(&self.ctx.queue, [dx, 0.0, 0.0, 0.0]);
        targets.post_blur_v1.update(&self.ctx.queue, [0.0, dy, 0.0, 0.0]);
        targets.post_blur_h2.update(&self.ctx.queue, [dx * 2.0, 0.0, 0.0, 0.0]);
        targets.post_blur_v2.update(&self.ctx.queue, [0.0, dy * 2.0, 0.0, 0.0]);
        targets.post_resolve.update(
            &self.ctx.queue,
            [
                0.0,
                atmo.bloom_intensity,
                atmo.exposure,
                if atmo.bloom_enabled { 1.0 } else { 0.0 },
            ],
        );

        let mut enc = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vp_frame_enc"),
        });

        let is_translucent = |sub: &MeshSubmesh| -> bool {
            sub.material
                .and_then(|mi| scene.materials.get(mi as usize))
                .is_some_and(|m| m.base_color[3] < 0.99)
        };

        // Pass 1: 2-Cascade Shadow Maps
        if atmo.shadows_enabled && !all_instances.is_empty() {
            for ci in 0..2 {
                let mut sp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(if ci == 0 { "vp_shadow_c0" } else { "vp_shadow_c1" }),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_layer_views[ci],
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                sp.set_pipeline(&self.ctx.shadow_pipe);
                sp.set_bind_group(0, &self.shadow_bgs[ci], &[]);
                sp.set_bind_group(2, &self.skin_bg, &[]);
                for (bi, batch) in batches.iter().enumerate() {
                    if batch.overlay {
                        continue;
                    }
                    let Some(Some(gm)) = self.meshes.get(batch.mesh_id as usize) else { continue };
                    sp.set_vertex_buffer(0, gm.vb.slice(..));
                    sp.set_vertex_buffer(1, self.instances.buf.slice(..));
                    sp.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    for (si, sub) in gm.submeshes.iter().enumerate() {
                        if sub.index_count == 0 || is_translucent(sub) { continue; }
                        let bg = resolved_bgs[bi].get(si).unwrap_or(&self.ctx.default_mat_bg);
                        sp.set_bind_group(1, bg, &[]);
                        sp.draw_indexed(sub.first_index..sub.first_index + sub.index_count, 0, batch.first_instance..batch.first_instance + batch.instance_count);
                    }
                }
            }
        }

        // Pass 2: Main HDR Scene + Sky Dome + Pick + Depth
        {
            let mut mp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vp_hdr_main"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.hdr_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.pick_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            mp.set_pipeline(&self.ctx.sky_pipe);
            mp.set_bind_group(0, &self.frame_bg, &[]);
            mp.set_bind_group(1, &self.ctx.default_mat_bg, &[]);
            mp.set_bind_group(2, &self.skin_bg, &[]);
            mp.draw(0..3, 0..1);

            if !all_instances.is_empty() {
                for (bi, batch) in batches.iter().enumerate() {
                    if batch.overlay {
                        continue;
                    }
                    let Some(Some(gm)) = self.meshes.get(batch.mesh_id as usize) else { continue };
                    let pipe = if batch.wireframe {
                        self.ctx.mesh_wire.as_ref().unwrap_or(&self.ctx.mesh_wire_fallback)
                    } else {
                        &self.ctx.mesh_pbr
                    };
                    mp.set_pipeline(pipe);
                    mp.set_bind_group(0, &self.frame_bg, &[]);
                    mp.set_bind_group(2, &self.skin_bg, &[]);
                    mp.set_vertex_buffer(0, gm.vb.slice(..));
                    mp.set_vertex_buffer(1, self.instances.buf.slice(..));
                    mp.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    for (si, sub) in gm.submeshes.iter().enumerate() {
                        if sub.index_count == 0 || (!batch.wireframe && is_translucent(sub)) {
                            continue;
                        }
                        let bg = resolved_bgs[bi].get(si).unwrap_or(&self.ctx.default_mat_bg);
                        mp.set_bind_group(1, bg, &[]);
                        mp.draw_indexed(sub.first_index..sub.first_index + sub.index_count, 0, batch.first_instance..batch.first_instance + batch.instance_count);
                    }
                }

                // Alpha-blended translucent PBR submeshes (glass, canopies) after opaque pass.
                mp.set_pipeline(&self.ctx.mesh_pbr_translucent);
                mp.set_bind_group(0, &self.frame_bg, &[]);
                mp.set_bind_group(2, &self.skin_bg, &[]);
                for (bi, batch) in batches.iter().enumerate() {
                    if batch.overlay || batch.wireframe {
                        continue;
                    }
                    let Some(Some(gm)) = self.meshes.get(batch.mesh_id as usize) else { continue };
                    if !gm.submeshes.iter().any(|s| s.index_count > 0 && is_translucent(s)) {
                        continue;
                    }
                    mp.set_vertex_buffer(0, gm.vb.slice(..));
                    mp.set_vertex_buffer(1, self.instances.buf.slice(..));
                    mp.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    for (si, sub) in gm.submeshes.iter().enumerate() {
                        if sub.index_count == 0 || !is_translucent(sub) {
                            continue;
                        }
                        let bg = resolved_bgs[bi].get(si).unwrap_or(&self.ctx.default_mat_bg);
                        mp.set_bind_group(1, bg, &[]);
                        mp.draw_indexed(sub.first_index..sub.first_index + sub.index_count, 0, batch.first_instance..batch.first_instance + batch.instance_count);
                    }
                }
            }
        }

        // Pass 3: Half-Res Separable Bloom
        if atmo.bloom_enabled {
            run_post_pass(&mut enc, &targets.bloom_a_view, &self.ctx.bloom_bright_pipe, &targets.post_bright.bg, "vp_bloom_bright");
            run_post_pass(&mut enc, &targets.bloom_b_view, &self.ctx.bloom_blur_pipe, &targets.post_blur_h1.bg, "vp_bloom_h1");
            run_post_pass(&mut enc, &targets.bloom_a_view, &self.ctx.bloom_blur_pipe, &targets.post_blur_v1.bg, "vp_bloom_v1");
            run_post_pass(&mut enc, &targets.bloom_b_view, &self.ctx.bloom_blur_pipe, &targets.post_blur_h2.bg, "vp_bloom_h2");
            run_post_pass(&mut enc, &targets.bloom_a_view, &self.ctx.bloom_blur_pipe, &targets.post_blur_v2.bg, "vp_bloom_v2");
        }

        // Pass 4: ACES Filmic Resolve -> Rgba8UnormSrgb
        run_post_pass(&mut enc, &targets.color_view, &self.ctx.aces_resolve_pipe, &targets.post_resolve.bg, "vp_aces_resolve");

        // Pass 5: Post-Tonemap Crisp Overlays, Wire Boxes & Gizmo (LoadOp::Load)
        {
            let mut op = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vp_post_overlay"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.color_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.pick_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            op.set_bind_group(0, &self.frame_bg, &[]);
            op.set_bind_group(2, &self.skin_bg, &[]);

            if !all_instances.is_empty() {
                op.set_pipeline(&self.ctx.mesh_overlay);
                for (bi, batch) in batches.iter().enumerate() {
                    if !batch.overlay { continue; }
                    let Some(Some(gm)) = self.meshes.get(batch.mesh_id as usize) else { continue };
                    op.set_vertex_buffer(0, gm.vb.slice(..));
                    op.set_vertex_buffer(1, self.instances.buf.slice(..));
                    op.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                    for (si, sub) in gm.submeshes.iter().enumerate() {
                        if sub.index_count == 0 { continue; }
                        let bg = resolved_bgs[bi].get(si).unwrap_or(&self.ctx.default_mat_bg);
                        op.set_bind_group(1, bg, &[]);
                        op.draw_indexed(sub.first_index..sub.first_index + sub.index_count, 0, batch.first_instance..batch.first_instance + batch.instance_count);
                    }
                }
            }

            if !depth_lines.is_empty() {
                op.set_pipeline(&self.ctx.lines_depth);
                op.set_bind_group(1, &self.ctx.default_mat_bg, &[]);
                op.set_vertex_buffer(0, self.lines_depth_buf.buf.slice(..));
                op.draw(0..depth_lines.len() as u32, 0..1);
            }
            if !xray_lines.is_empty() {
                op.set_pipeline(&self.ctx.lines_xray);
                op.set_bind_group(1, &self.ctx.default_mat_bg, &[]);
                op.set_vertex_buffer(0, self.lines_xray_buf.buf.slice(..));
                op.draw(0..xray_lines.len() as u32, 0..1);
            }
            if !gizmo_insts.is_empty() {
                op.set_pipeline(&self.ctx.mesh_gizmo);
                op.set_bind_group(1, &self.ctx.default_mat_bg, &[]);
                for (mesh_id, first, count) in gizmo_batches {
                    if let Some(Some(gm)) = self.meshes.get(mesh_id as usize) {
                        op.set_vertex_buffer(0, gm.vb.slice(..));
                        op.set_vertex_buffer(1, self.gizmo_instances.buf.slice(..));
                        op.set_index_buffer(gm.ib.slice(..), wgpu::IndexFormat::Uint32);
                        for sub in &gm.submeshes {
                            op.draw_indexed(sub.first_index..sub.first_index + sub.index_count, 0, first..first + count);
                        }
                    }
                }
            }
        }

        if copy_color {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &targets.color_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &targets.color_readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(targets.color_bytes_per_row),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }

        self.ctx.queue.submit([enc.finish()]);
        Ok(())
    }
}

fn run_post_pass(
    enc: &mut wgpu::CommandEncoder,
    target_view: &wgpu::TextureView,
    pipe: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
    label: &str,
) {
    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        ..Default::default()
    });
    pass.set_pipeline(pipe);
    pass.set_bind_group(0, bg, &[]);
    pass.draw(0..3, 0..1);
}

fn compute_cascade_vp(camera: &Camera, sun_dir: Vec3, half_extent: f32) -> (Mat4, f32) {
    let sun = sun_dir.normalized();
    let focus = camera.position + camera.forward() * (half_extent * 0.65);
    let up_ref = if sun.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let right = up_ref.cross(sun).normalized();
    let up2 = sun.cross(right).normalized();

    let texel_world = (2.0 * half_extent) / SHADOW_SIZE as f32;
    let u = (focus.dot(right) / texel_world).round() * texel_world;
    let v = (focus.dot(up2) / texel_world).round() * texel_world;
    let w = focus.dot(sun);
    let snapped = right * u + up2 * v + sun * w;

    let dist = 240.0f32.max(half_extent * 2.2);
    let view = Mat4::look_at_rh(snapped + sun * dist, snapped, up2);
    let proj = Mat4::orthographic_rh_wgpu(-half_extent, half_extent, -half_extent, half_extent, 0.5, dist * 2.5);
    (proj.mul(view), texel_world)
}

#[allow(clippy::too_many_arguments)]
fn push_draws(
    all_instances: &mut Vec<MeshInstance>,
    batches: &mut Vec<DrawBatch>,
    draws: &[DrawCall],
    meshes: &[Option<GpuMesh>],
    overlay: bool,
    wire: bool,
    supports_wireframe: bool,
    is_wire_all: bool,
) {
    for d in draws {
        if d.instances.is_empty() {
            continue;
        }
        let skinned = meshes
            .get(d.mesh_id as usize)
            .and_then(|o| o.as_ref())
            .is_some_and(|m| m.skinned);
        let first = all_instances.len() as u32;
        if (wire && !supports_wireframe) || skinned {
            for inst in &d.instances {
                let mut copy = *inst;
                if wire && !supports_wireframe {
                    copy.flags |= INST_FLAG_WIRE_FORCE;
                }
                if skinned {
                    copy.flags |= INST_FLAG_SKINNED;
                }
                all_instances.push(copy);
            }
        } else {
            all_instances.extend_from_slice(&d.instances);
        }
        batches.push(DrawBatch {
            mesh_id: d.mesh_id,
            first_instance: first,
            instance_count: d.instances.len() as u32,
            overlay,
            wireframe: wire || is_wire_all,
        });
    }
}

fn upload_mesh(device: &wgpu::Device, mesh: &MeshData) -> Option<GpuMesh> {
    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return None;
    }
    let skinned = mesh.submeshes.iter().any(|s| (s.flags & INST_FLAG_SKINNED) != 0);
    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("vp_mesh_vb"),
        contents: bytemuck::cast_slice(&mesh.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("vp_mesh_ib"),
        contents: bytemuck::cast_slice(&mesh.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some(GpuMesh {
        vb,
        ib,
        submeshes: mesh.submeshes.clone(),
        skinned,
    })
}

pub fn write_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

pub fn encode_mesh_flags(textured: bool, flat: bool, unlit: bool) -> u32 {
    let mut f = 0;
    if textured {
        f |= INST_FLAG_TEXTURED;
    }
    if flat {
        f |= INST_FLAG_FLAT;
    }
    if unlit {
        f |= INST_FLAG_UNLIT;
    }
    f
}
