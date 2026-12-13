// Passes 3 & 4: Half-Res Separable Bloom + ACES Filmic Tonemap Resolve.

struct PostUniforms {
    params: vec4<f32>, // x = dx or threshold, y = dy or bloom_intensity, z = exposure, w = bloom_enabled
};

@group(0) @binding(0) var<uniform> post_u: PostUniforms;
@group(0) @binding(1) var t_post_a: texture_2d<f32>;
@group(0) @binding(2) var t_post_b: texture_2d<f32>;
@group(0) @binding(3) var s_post: sampler;

struct PostOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> PostOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: PostOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_bloom_bright(in: PostOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(t_post_a));
    let c0 = textureSample(t_post_a, s_post, in.uv + vec2<f32>(-texel.x, -texel.y) * 0.5).rgb;
    let c1 = textureSample(t_post_a, s_post, in.uv + vec2<f32>( texel.x, -texel.y) * 0.5).rgb;
    let c2 = textureSample(t_post_a, s_post, in.uv + vec2<f32>(-texel.x,  texel.y) * 0.5).rgb;
    let c3 = textureSample(t_post_a, s_post, in.uv + vec2<f32>( texel.x,  texel.y) * 0.5).rgb;
    let c = (c0 + c1 + c2 + c3) * 0.25;

    let thresh = post_u.params.x;
    let knee = thresh * 0.45 + 1e-4;
    let lum = max(c.r, max(c.g, c.b));
    let soft = clamp(lum - thresh + knee, 0.0, 2.0 * knee);
    let contrib = max(soft * soft / (4.0 * knee), max(lum - thresh, 0.0));
    let ratio = contrib / max(lum, 1e-4);
    return vec4<f32>(c * clamp(ratio, 0.0, 4.0), 1.0);
}

@fragment
fn fs_bloom_blur(in: PostOut) -> @location(0) vec4<f32> {
    let dir = post_u.params.xy;
    let w0 = 0.227027027;
    let w1 = 0.194594595;
    let w2 = 0.121621622;
    let w3 = 0.054054054;
    let w4 = 0.016216216;
    var acc = textureSample(t_post_a, s_post, in.uv).rgb * w0;
    acc += textureSample(t_post_a, s_post, in.uv + dir * 1.0).rgb * w1;
    acc += textureSample(t_post_a, s_post, in.uv - dir * 1.0).rgb * w1;
    acc += textureSample(t_post_a, s_post, in.uv + dir * 2.0).rgb * w2;
    acc += textureSample(t_post_a, s_post, in.uv - dir * 2.0).rgb * w2;
    acc += textureSample(t_post_a, s_post, in.uv + dir * 3.0).rgb * w3;
    acc += textureSample(t_post_a, s_post, in.uv - dir * 3.0).rgb * w3;
    acc += textureSample(t_post_a, s_post, in.uv + dir * 4.0).rgb * w4;
    acc += textureSample(t_post_a, s_post, in.uv - dir * 4.0).rgb * w4;
    return vec4<f32>(acc, 1.0);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_aces_resolve(in: PostOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(t_post_a, s_post, in.uv).rgb;
    let bloom = textureSample(t_post_b, s_post, in.uv).rgb;
    let b_amt = select(0.0, post_u.params.y, post_u.params.w > 0.5);
    let exposed = (hdr + bloom * b_amt) * post_u.params.z;
    return vec4<f32>(aces_filmic(exposed), 1.0);
}
