// Main HDR PBR + Atmospheric Sky Dome + Post-Tonemap Overlay WGSL Shaders.

const PI: f32 = 3.14159265359;
const FLAG_TEXTURED: u32 = 1u;
const FLAG_FLAT: u32 = 2u;
const FLAG_UNLIT: u32 = 4u;
const FLAG_WIRE_FORCE: u32 = 8u;
const FLAG_SKINNED: u32 = 16u;
const FLAG_ALPHA_MASK: u32 = 32u;

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    shadow_vp: array<mat4x4<f32>, 2>,
    cam_pos: vec4<f32>,        // xyz = cam world pos
    sun_dir: vec4<f32>,        // xyz = normalized dir toward sun, w = sun_intensity
    sun_color: vec4<f32>,      // xyz = color, w = shadows_enabled (1/0)
    sky_zenith: vec4<f32>,     // xyz = color, w = sky_enabled (1/0)
    sky_horizon: vec4<f32>,    // xyz = color, w = fog_enabled (1/0)
    ground_fog: vec4<f32>,     // xyz = ground_color, w = fog_density
    fog_color: vec4<f32>,      // xyz = fog_color, w = textured (1/0)
    cascade_splits: vec4<f32>, // x = split0, y = split1, z = texel0_world, w = texel1_world
};

struct MaterialUniforms {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    params: vec4<f32>, // x = roughness, y = metallic, z = ao_strength, w = alpha_cutoff
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var shadow_tex: texture_depth_2d_array;
@group(0) @binding(2) var shadow_cmp: sampler_comparison;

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

struct MeshOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_nrm: vec3<f32>,
    @location(2) world_tan: vec3<f32>,
    @location(3) tan_sign: f32,
    @location(4) uv: vec2<f32>,
    @location(5) vert_color: vec4<f32>,
    @location(6) inst_color: vec4<f32>,
    @location(7) @interpolate(flat) pick_id: u32,
    @location(8) @interpolate(flat) flags: u32,
};

struct FragOut {
    @location(0) color: vec4<f32>,
    @location(1) pick: u32,
};

fn skin_local(v: VertIn, flags: u32) -> array<vec4<f32>, 3> {
    var pos = vec4<f32>(v.pos, 1.0);
    var nrm = v.normal;
    var tan = v.tangent.xyz;
    if ((flags & FLAG_SKINNED) != 0u) {
        let wsum = v.weights.x + v.weights.y + v.weights.z + v.weights.w;
        if (wsum > 0.0001) {
            let nw = v.weights / wsum;
            let max_b = max(arrayLength(&skin_bones), 1u) - 1u;
            let j0 = min(v.joints.x, max_b);
            let j1 = min(v.joints.y, max_b);
            let j2 = min(v.joints.z, max_b);
            let j3 = min(v.joints.w, max_b);
            let m = skin_bones[j0] * nw.x
                  + skin_bones[j1] * nw.y
                  + skin_bones[j2] * nw.z
                  + skin_bones[j3] * nw.w;
            pos = m * pos;
            let m3 = mat3x3<f32>(m[0].xyz, m[1].xyz, m[2].xyz);
            nrm = m3 * nrm;
            tan = m3 * tan;
        }
    }
    return array<vec4<f32>, 3>(pos, vec4<f32>(nrm, 0.0), vec4<f32>(tan, v.tangent.w));
}

// ---------------------------------------------------------------------------
// Sky Dome

struct SkyOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: SkyOut;
    out.clip_pos = vec4<f32>(p, 0.99999, 1.0);
    out.ndc = p;
    return out;
}

fn eval_sky(ray: vec3<f32>) -> vec3<f32> {
    if (frame.sky_zenith.w < 0.5) {
        let t = clamp(ray.z * 0.5 + 0.5, 0.0, 1.0);
        return mix(vec3<f32>(0.045, 0.052, 0.068), vec3<f32>(0.10, 0.125, 0.165), t);
    }
    let up = clamp(ray.z, 0.0, 1.0);
    let zenith = frame.sky_zenith.rgb;
    let horizon = frame.sky_horizon.rgb;
    let ground = frame.ground_fog.rgb;
    let sun = normalize(frame.sun_dir.xyz);
    let sun_dot = max(dot(ray, sun), 0.0);

    var sky = mix(horizon, zenith, pow(up, 0.52));
    let mie = pow(sun_dot, 8.0) * 0.42 + pow(sun_dot, 64.0) * 0.85;
    let disk = smoothstep(0.9991, 0.99985, dot(ray, sun)) * frame.sun_dir.w * 4.5;
    sky += frame.sun_color.rgb * (mie + disk);

    if (ray.z < 0.0) {
        let down = clamp(-ray.z * 2.5, 0.0, 1.0);
        sky = mix(horizon * 0.82, ground, smoothstep(0.0, 1.0, down));
    }
    return sky;
}

@fragment
fn fs_sky(in: SkyOut) -> FragOut {
    let far_h = frame.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_far = far_h.xyz / max(abs(far_h.w), 1e-5) * sign(far_h.w);
    let ray = normalize(world_far - frame.cam_pos.xyz);
    var out: FragOut;
    out.color = vec4<f32>(eval_sky(ray), 1.0);
    out.pick = 0u;
    return out;
}

// ---------------------------------------------------------------------------
// Main Mesh Vertex Shader

@vertex
fn vs_mesh(v: VertIn, inst: InstIn) -> MeshOut {
    let model = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
    let sk = skin_local(v, inst.flags);
    let wp = model * sk[0];
    let nmat = mat3x3<f32>(model[0].xyz, model[1].xyz, model[2].xyz);
    var out: MeshOut;
    out.clip_pos = frame.view_proj * wp;
    out.world_pos = wp.xyz;
    out.world_nrm = normalize(nmat * sk[1].xyz);
    out.world_tan = normalize(nmat * sk[2].xyz);
    out.tan_sign = sk[2].w;
    out.uv = v.uv;
    out.vert_color = v.color;
    out.inst_color = inst.inst_color;
    out.pick_id = inst.pick_id;
    out.flags = inst.flags;
    return out;
}

// ---------------------------------------------------------------------------
// Cook-Torrance GGX PBR, CSM Shadows & Analytical Sky IBL

fn d_ggx(ndh: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let d = (ndh * ndh) * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d + 1e-6);
}

fn g_schlick(ndv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndv / (ndv * (1.0 - k) + k + 1e-6);
}

fn g_smith(ndv: f32, ndl: f32, roughness: f32) -> f32 {
    return g_schlick(ndv, roughness) * g_schlick(ndl, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (1.0 - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn sample_cascade_pcf(world_pos: vec3<f32>, world_nrm: vec3<f32>, sun_dir: vec3<f32>, cascade: i32, texel_w: f32) -> f32 {
    let ndl = clamp(dot(world_nrm, sun_dir), 0.0, 1.0);
    let offset_pos = world_pos + world_nrm * (texel_w * (1.1 + 1.2 * (1.0 - ndl)));
    let lclip = frame.shadow_vp[cascade] * vec4<f32>(offset_pos, 1.0);
    let lndc = lclip.xyz / max(lclip.w, 1e-5);
    let suv = vec2<f32>(lndc.x * 0.5 + 0.5, 0.5 - lndc.y * 0.5);
    if (suv.x <= 0.002 || suv.x >= 0.998 || suv.y <= 0.002 || suv.y >= 0.998 || lndc.z <= 0.0 || lndc.z >= 1.0) {
        return 1.0;
    }
    let bias = 0.00035 + 0.0009 * (1.0 - ndl);
    let dref = lndc.z - bias;
    let step = 1.0 / 2048.0;
    var sum = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let off = vec2<f32>(f32(x), f32(y)) * step;
            sum += textureSampleCompareLevel(shadow_tex, shadow_cmp, suv + off, cascade, dref);
        }
    }
    return sum / 9.0;
}

fn eval_shadows(world_pos: vec3<f32>, world_nrm: vec3<f32>, sun_dir: vec3<f32>) -> f32 {
    if (frame.sun_color.w < 0.5) {
        return 1.0;
    }
    let dist = length(world_pos - frame.cam_pos.xyz);
    let s0 = frame.cascade_splits.x;
    let s1 = frame.cascade_splits.y;
    if (dist > s1) {
        return 1.0;
    }
    let t0 = frame.cascade_splits.z;
    let t1 = frame.cascade_splits.w;
    if (dist < s0 * 0.8) {
        return sample_cascade_pcf(world_pos, world_nrm, sun_dir, 0, t0);
    }
    if (dist < s0) {
        let a = sample_cascade_pcf(world_pos, world_nrm, sun_dir, 0, t0);
        let b = sample_cascade_pcf(world_pos, world_nrm, sun_dir, 1, t1);
        let t = smoothstep(s0 * 0.8, s0, dist);
        return mix(a, b, t);
    }
    let c1 = sample_cascade_pcf(world_pos, world_nrm, sun_dir, 1, t1);
    let fade = smoothstep(s1 * 0.85, s1, dist);
    return mix(c1, 1.0, fade);
}

fn eval_ibl_env(dir: vec3<f32>, roughness: f32) -> vec3<f32> {
    let sky_z = select(vec3<f32>(0.22, 0.25, 0.30), frame.sky_zenith.rgb, frame.sky_zenith.w > 0.5);
    let sky_h = select(vec3<f32>(0.36, 0.40, 0.46), frame.sky_horizon.rgb, frame.sky_zenith.w > 0.5);
    let ground = select(vec3<f32>(0.08, 0.09, 0.11), frame.ground_fog.rgb, frame.sky_zenith.w > 0.5);
    let h_weight = smoothstep(-0.35, 0.85, dir.z);
    let upper = mix(sky_h, sky_z, clamp(dir.z, 0.0, 1.0));
    let base = mix(ground, upper, h_weight);
    let sun = normalize(frame.sun_dir.xyz);
    let spec_pow = mix(36.0, 2.5, roughness * roughness);
    let sun_lobe = pow(max(dot(dir, sun), 0.0), spec_pow) * (1.0 - roughness * 0.7) * 0.55;
    return base * 0.48 + frame.sun_color.rgb * sun_lobe * (frame.sun_dir.w * 0.25);
}

@fragment
fn fs_mesh(in: MeshOut, @builtin(front_facing) front_facing: bool) -> FragOut {
    let tex_albedo = textureSample(t_albedo, s_mat, in.uv);
    let tex_nrm_raw = textureSample(t_normal, s_mat, in.uv).xyz;
    let tex_orm = textureSample(t_orm, s_mat, in.uv);
    let tex_emissive = textureSample(t_emissive, s_mat, in.uv).rgb;
    let tex_opacity = textureSample(t_opacity, s_mat, in.uv).r;

    if (mat_u.params.w > 0.001 || (in.flags & FLAG_ALPHA_MASK) != 0u) {
        let cutoff = select(0.35, mat_u.params.w, mat_u.params.w > 0.001);
        if (min(tex_albedo.a, tex_opacity) < cutoff) {
            discard;
        }
    }

    let tint = in.vert_color * in.inst_color * mat_u.base_color;
    let use_tex = frame.fog_color.w > 0.5 && (in.flags & FLAG_TEXTURED) != 0u;
    let albedo_rgba = select(tint, tex_albedo * tint, use_tex);

    if ((in.flags & FLAG_UNLIT) != 0u) {
        var out: FragOut;
        out.color = albedo_rgba;
        out.pick = in.pick_id;
        return out;
    }

    var n_geo = normalize(in.world_nrm);
    if ((in.flags & FLAG_FLAT) != 0u) {
        n_geo = normalize(cross(dpdx(in.world_pos), dpdy(in.world_pos)));
    }
    if (!front_facing) {
        n_geo = -n_geo;
    }

    var n = n_geo;
    if (use_tex) {
        var ts = tex_nrm_raw * 2.0 - 1.0;
        ts.y = -ts.y;
        let t_raw = in.world_tan - n_geo * dot(n_geo, in.world_tan);
        if (dot(t_raw, t_raw) > 1e-6) {
            let t = normalize(t_raw);
            let b = normalize(cross(n_geo, t) * in.tan_sign);
            n = normalize(t * ts.x + b * ts.y + n_geo * max(ts.z, 0.05));
        }
    }

    let ao = mix(1.0, tex_orm.r, mat_u.params.z);
    let roughness = clamp(tex_orm.g * mat_u.params.x, 0.045, 0.99);
    let metallic = clamp(tex_orm.b * mat_u.params.y, 0.0, 1.0);

    let v = normalize(frame.cam_pos.xyz - in.world_pos);
    let l = normalize(frame.sun_dir.xyz);
    let h = normalize(v + l);

    let ndv = max(dot(n, v), 0.001);
    let ndl = max(dot(n, l), 0.0);
    let ndh = max(dot(n, h), 0.0);
    let hdv = max(dot(h, v), 0.0);

    let albedo = albedo_rgba.rgb;
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    let d_term = d_ggx(ndh, roughness);
    let g_term = g_smith(ndv, ndl, roughness);
    let f_term = fresnel_schlick(hdv, f0);
    let specular = (d_term * g_term * f_term) / max(4.0 * ndv * ndl, 0.001);
    let kd = (vec3<f32>(1.0) - f_term) * (1.0 - metallic);
    let diffuse = kd * albedo / PI;

    let shadow = eval_shadows(in.world_pos, n_geo, l);
    let radiance = frame.sun_color.rgb * frame.sun_dir.w;
    let lo = (diffuse + specular) * radiance * ndl * shadow;

    let f_ibl = fresnel_schlick_roughness(ndv, f0, roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let irr_up = smoothstep(-0.6, 0.85, n.z);
    let sky_top = mix(vec3<f32>(0.24, 0.26, 0.30), frame.sky_zenith.rgb * 0.55 + frame.sky_horizon.rgb * 0.45, 0.72);
    let sky_irr = mix(
        select(vec3<f32>(0.14, 0.15, 0.18), frame.sky_horizon.rgb * 0.48, frame.sky_zenith.w > 0.5),
        select(vec3<f32>(0.24, 0.26, 0.30), sky_top, frame.sky_zenith.w > 0.5),
        irr_up
    );
    let gnd_irr = select(vec3<f32>(0.07, 0.075, 0.085), frame.ground_fog.rgb * 0.72, frame.sky_zenith.w > 0.5);
    let amb_diffuse = kd_ibl * albedo * mix(gnd_irr, sky_irr, irr_up) * 0.58;

    let refl = reflect(-v, n);
    let prefiltered = eval_ibl_env(refl, roughness);
    let env_brdf_scale = clamp(1.0 - roughness * 0.65, 0.2, 1.0);
    let amb_specular = prefiltered * f_ibl * env_brdf_scale;
    let ambient = (amb_diffuse + amb_specular) * ao;

    let emissive = select(vec3<f32>(0.0), tex_emissive * mat_u.emissive.rgb, use_tex || dot(mat_u.emissive.rgb, mat_u.emissive.rgb) > 0.0001);

    var hdr = lo + ambient + emissive;

    if (frame.sky_horizon.w > 0.5 && frame.sky_zenith.w > 0.5) {
        let dist = length(in.world_pos - frame.cam_pos.xyz);
        let height_falloff = exp(-max(in.world_pos.z + 10.0, 0.0) * 0.012);
        let fog_amount = 1.0 - exp(-dist * frame.ground_fog.w * (0.45 + 0.55 * height_falloff));
        hdr = mix(hdr, frame.fog_color.rgb * 0.85, clamp(fog_amount, 0.0, 0.85));
    }

    var out_alpha = albedo_rgba.a;
    if (out_alpha < 0.99) {
        let glass_fresnel = pow(clamp(1.0 - ndv, 0.0, 1.0), 4.0) * 0.45;
        out_alpha = clamp(out_alpha * tex_opacity + glass_fresnel, 0.12, 0.92);
    }

    var out: FragOut;
    out.color = vec4<f32>(hdr, out_alpha);
    out.pick = in.pick_id;
    return out;
}

@fragment
fn fs_wire_forced(in: MeshOut) -> FragOut {
    var out: FragOut;
    if ((in.flags & FLAG_WIRE_FORCE) != 0u) {
        out.color = vec4<f32>(0.06, 0.82, 0.92, 1.0);
    } else {
        out.color = vec4<f32>(in.inst_color.rgb * 0.9, 1.0);
    }
    out.pick = in.pick_id;
    return out;
}

// ---------------------------------------------------------------------------
// Post-Tonemap Crisp Overlays & Lines (render to Rgba8UnormSrgb + R32Uint)

@fragment
fn fs_overlay(in: MeshOut) -> FragOut {
    let albedo = in.vert_color * in.inst_color * mat_u.base_color;
    var col = albedo;
    if ((in.flags & FLAG_UNLIT) == 0u) {
        let n = normalize(in.world_nrm);
        let l = normalize(frame.sun_dir.xyz);
        let rim = clamp(dot(n, l) * 0.5 + 0.5, 0.35, 1.0);
        col = vec4<f32>(albedo.rgb * rim, albedo.a);
    }
    var out: FragOut;
    out.color = col;
    out.pick = in.pick_id;
    return out;
}

struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) pick_id: u32,
};

struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) pick_id: u32,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip_pos = frame.view_proj * vec4<f32>(v.pos, 1.0);
    out.color = v.color;
    out.pick_id = v.pick_id;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> FragOut {
    var out: FragOut;
    out.color = in.color;
    out.pick = in.pick_id;
    return out;
}
