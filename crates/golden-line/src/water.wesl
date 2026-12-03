// Water: a dark body under a rippled mirror of the same sky gradient the dome
// uses, with a sun glint. World-space ripples need no UVs on the river mesh.

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct WaterUniforms {
    zenith: vec4<f32>,
    mid: vec4<f32>,
    horizon: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    params: vec4<f32>, // time, glint strength, fresnel base, ripple strength
};

@group(3) @binding(0) var<uniform> water: WaterUniforms;
@group(3) @binding(1) var noise_tex: texture_2d<f32>;
@group(3) @binding(2) var noise_sampler: sampler;

fn sample_noise(p: vec2<f32>) -> f32 {
    return textureSample(noise_tex, noise_sampler, p).r;
}

fn sky_reflect(rd: vec3<f32>) -> vec3<f32> {
    let up = max(rd.y, 0.0);
    var col = mix(water.horizon.rgb, water.mid.rgb, smoothstep(0.0, 0.24, up));
    col = mix(col, water.zenith.rgb, smoothstep(0.08, 0.78, up));
    let sun = normalize(water.sun_dir.xyz);
    let mu = max(dot(rd, sun), 0.0);
    col += water.sun_color.rgb * (pow(mu, 24.0) * 0.35 + pow(mu, 180.0) * 0.9);
    return col;
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let t = water.params.x;
    let world = in.world_position.xyz;
    let p = world.xz;
    let ripple = water.params.w;
    // Two drifting scales of the exact noise sheet make the surface normal.
    let e = 0.35;
    let a = sample_noise(p * 0.055 + vec2<f32>(t * 0.008, t * 0.003));
    let bx = sample_noise((p + vec2<f32>(e, 0.0)) * 0.055 + vec2<f32>(t * 0.008, t * 0.003));
    let bz = sample_noise((p + vec2<f32>(0.0, e)) * 0.055 + vec2<f32>(t * 0.008, t * 0.003));
    let c = sample_noise(p * 0.19 + vec2<f32>(t * 0.021, -t * 0.012));
    let cx = sample_noise((p + vec2<f32>(e, 0.0)) * 0.19 + vec2<f32>(t * 0.021, -t * 0.012));
    let cz = sample_noise((p + vec2<f32>(0.0, e)) * 0.19 + vec2<f32>(t * 0.021, -t * 0.012));
    let dx = ((bx - a) * 0.6 + (cx - c) * 0.4) * ripple;
    let dz = ((bz - a) * 0.6 + (cz - c) * 0.4) * ripple;
    let n = normalize(vec3<f32>(-dx * 2.6, 1.0, -dz * 2.6));

    let to_eye = normalize(view.world_position - world);
    let r = reflect(-to_eye, n);
    let sky = sky_reflect(r);
    let face = max(dot(n, to_eye), 0.0);
    let fresnel = water.params.z + (1.0 - water.params.z) * pow(1.0 - face, 4.0);
    let deep = vec3<f32>(0.012, 0.020, 0.028);
    var col = mix(deep, sky, fresnel);

    let sun = normalize(water.sun_dir.xyz);
    let glint = pow(max(dot(r, sun), 0.0), 320.0) * water.params.y;
    col += water.sun_color.rgb * glint;

    var out: FragmentOutput;
    out.color = vec4<f32>(col, 1.0);
    return out;
}
