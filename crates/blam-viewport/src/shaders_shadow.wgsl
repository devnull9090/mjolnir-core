// Pass 1: 2-Cascade Directional Shadow Map (Rigid + Skinned + Alpha-Cutout).

const FLAG_SKINNED: u32 = 16u;
const FLAG_ALPHA_MASK: u32 = 32u;

struct ShadowPassUniforms {
    light_vp: mat4x4<f32>,
    flags: vec4<f32>,
};

struct MaterialUniforms {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    params: vec4<f32>, // w = alpha_cutoff
};

@group(0) @binding(0) var<uniform> shadow_u: ShadowPassUniforms;

@group(1) @binding(0) var<uniform> mat_u: MaterialUniforms;
@group(1) @binding(1) var t_albedo: texture_2d<f32>;
@group(1) @binding(2) var t_normal: texture_2d<f32>;
@group(1) @binding(3) var t_orm: texture_2d<f32>;
@group(1) @binding(4) var t_emissive: texture_2d<f32>;
@group(1) @binding(5) var t_opacity: texture_2d<f32>;
@group(1) @binding(6) var s_mat: sampler;

@group(2) @binding(0) var<storage, read> skin_bones: array<mat4x4<f32>>;

struct VertIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) joints: vec4<u32>,
    @location(6) weights: vec4<f32>,
};

struct InstIn {
    @location(7) m0: vec4<f32>,
    @location(8) m1: vec4<f32>,
    @location(9) m2: vec4<f32>,
    @location(10) m3: vec4<f32>,
    @location(11) inst_color: vec4<f32>,
    @location(12) pick_id: u32,
    @location(13) flags: u32,
};

struct ShadowOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) flags: u32,
};

@vertex
fn vs_shadow(v: VertIn, inst: InstIn) -> ShadowOut {
    let model = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
    var pos = vec4<f32>(v.pos, 1.0);
    if ((inst.flags & FLAG_SKINNED) != 0u) {
        let wsum = v.weights.x + v.weights.y + v.weights.z + v.weights.w;
        if (wsum > 0.0001) {
            let nw = v.weights / wsum;
            let max_b = max(arrayLength(&skin_bones), 1u) - 1u;
            let m = skin_bones[min(v.joints.x, max_b)] * nw.x
                  + skin_bones[min(v.joints.y, max_b)] * nw.y
                  + skin_bones[min(v.joints.z, max_b)] * nw.z
                  + skin_bones[min(v.joints.w, max_b)] * nw.w;
            pos = m * pos;
        }
    }
    var out: ShadowOut;
    out.clip_pos = shadow_u.light_vp * (model * pos);
    out.uv = v.uv;
    out.flags = inst.flags;
    return out;
}

@fragment
fn fs_shadow_alpha(in: ShadowOut) {
    let a = textureSample(t_albedo, s_mat, in.uv).a;
    let o = textureSample(t_opacity, s_mat, in.uv).r;
    if (mat_u.params.w > 0.001 || (in.flags & FLAG_ALPHA_MASK) != 0u) {
        let cutoff = select(0.35, mat_u.params.w, mat_u.params.w > 0.001);
        if (min(a, o) < cutoff) {
            discard;
        }
    }
}
