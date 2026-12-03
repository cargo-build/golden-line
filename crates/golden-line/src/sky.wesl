// Per-pixel sky: gradient, glare, cumulus, cirrus, low bars, sun disc and
// stars. A port of the upstream atmosphere's `makeSky` for the directional
// dome, evaluated in the fragment stage so the sun stays a disc instead of a
// vertex blob.

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct SkyUniforms {
    sun_dir: vec4<f32>,        // xyz: direction toward the sun
    sun_color: vec4<f32>,
    zenith: vec4<f32>,
    mid: vec4<f32>,
    horizon_sun: vec4<f32>,
    horizon_away: vec4<f32>,
    glow: vec4<f32>,
    fog_sun: vec4<f32>,
    fog_away: vec4<f32>,
    cloud_lit: vec4<f32>,
    cloud_shade: vec4<f32>,
    params: vec4<f32>,         // cloud amount, glow strength, stars, sun visible
    cloud_shift: vec4<f32>,    // xy: slow drift
};

@group(3) @binding(0) var<uniform> sky: SkyUniforms;
@group(3) @binding(1) var noise_tex: texture_2d<f32>;
@group(3) @binding(2) var noise_sampler: sampler;

fn noise_at(p: vec2<f32>) -> vec4<f32> {
    // The sky mesh has no meaningful UVs, so implicit mip selection blurs the
    // cloud sheet into a grey wash. The coverage is authored for level zero.
    return textureSampleLevel(noise_tex, noise_sampler, p, 0.0);
}

fn cloud_density(p: vec2<f32>) -> f32 {
    let a = noise_at(p).r;
    let b = noise_at(p * 3.17 + vec2<f32>(0.31, 0.77)).g;
    let c = noise_at(p * 9.3).b;
    return a * 0.68 + b * 0.24 + c * 0.08;
}

fn haze_color(rd: vec3<f32>) -> vec3<f32> {
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let sun_flat = normalize(sky.sun_dir.xz + vec2<f32>(1e-5, 0.0));
    let toward = max(dot(flat, sun_flat), 0.0);
    let side = pow(toward, 3.0);
    var base = mix(sky.fog_away.rgb, sky.fog_sun.rgb, side);
    let mu = max(dot(rd, normalize(sky.sun_dir.xyz)), 0.0);
    base += sky.glow.rgb * (pow(mu, 7.0) * 0.2 + pow(mu, 48.0) * 0.45) * sky.params.y;
    return base;
}

const RIDGE_HIGHEST: f32 = 0.154;

fn ridge_layer(
    sky: vec3<f32>,
    rd: vec3<f32>,
    el: f32,
    toward: f32,
    pixel: f32,
    ring: f32,
    tile: f32,
    drift: f32,
    base: f32,
    rise: f32,
    air_amount: f32,
    woods: f32,
    at: vec2<f32>,
    far: bool,
) -> vec3<f32> {
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let camera_shift = view.world_position.xz * drift / tile;
    let p = flat * ring + at + camera_shift;
    let lod = select(1.0, 1.4, far);
    let s = textureSampleLevel(noise_tex, noise_sampler, p, lod);
    let broad = smoothstep(0.22, 0.8, s.r);
    let peaks = 1.0 - abs(s.g * 2.0 - 1.0);
    let shape = broad * 0.78 + peaks * peaks * 0.22;
    // The ranges step down into a saddle under the sun, so the glow pours through the gap.
    let saddle = 1.0 - exp((toward - 1.0) * 16.0) * 0.46;
    let height = (shape * rise + base) * saddle;
    var serrated = height;
    if woods > 0.0 {
        let crowns = textureSampleLevel(noise_tex, noise_sampler, p * 7.0, 0.6).b;
        serrated += (crowns - 0.45) * woods * 2.2
            * (smoothstep(0.34, 0.62, s.g) * 0.75 + 0.25);
    }

    // Dark wooded land before the air takes it: warm earth by day, blue-black at night.
    let land = haze_color(rd) * 0.20;
    let air = haze_color(rd);
    let noise_tone = textureSampleLevel(
        noise_tex,
        noise_sampler,
        p * 5.0 + vec2<f32>(el * 9.0, el * -23.0),
        1.0,
    ).g;
    let ground = land * (noise_tone - 0.5) * 1.1 + land;
    let amount = air_amount + pow(max(toward, 0.0), 5.0) * (1.0 - air_amount) * 0.42;
    var body = mix(ground, air, amount);
    let under = serrated - el;
    let mist = air * 1.06;
    let pooled = 0.60;
    let patchy = textureSampleLevel(
        noise_tex,
        noise_sampler,
        p * 2.3 + vec2<f32>(el * 5.0, el * -11.0),
        1.2,
    ).r * 0.7 + 0.65;
    body = mix(body, mist, clamp(smoothstep(0.003, 0.03, under) * pooled * patchy, 0.0, 1.0));
    // Nothing keeps its own colour at the horizon itself.
    body = mix(body, air, smoothstep(0.011, -0.002, el));
    let cover = smoothstep(-pixel, pixel, serrated - el);
    return mix(sky, body, cover);
}
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let rd = normalize(in.world_position.xyz - view.world_position);
    let el = rd.y;
    let up = max(el, 0.0);
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let sun = normalize(sky.sun_dir.xyz);
    let sun_flat = normalize(sun.xz + vec2<f32>(1e-5, 0.0));
    let side = pow(max(dot(flat, sun_flat) * 0.5 + 0.5, 0.0), 3.2);

    let horizon = mix(sky.horizon_away.rgb, sky.horizon_sun.rgb, side);
    var col = mix(horizon, sky.mid.rgb, smoothstep(0.0, 0.24, up));
    col = mix(col, sky.zenith.rgb, smoothstep(0.08, 0.78, up));

    let mu = max(dot(rd, sun), 0.0);
    let glare = pow(mu, 5.0) * 0.2 + pow(mu, 28.0) * 0.42 + pow(mu, 240.0) * 1.1;
    col += sky.glow.rgb * glare * sky.params.y;
    col += sky.glow.rgb * exp(up * -13.0) * side * 0.22 * sky.params.y;

    // Fair-weather cumulus: shape from broad noise, lit by comparing the
    // density a step toward the sun.
    let proj = rd.xz / (up + 0.11);
    let p = proj * 0.115 + sky.cloud_shift.xy;
    let d0 = cloud_density(p);
    let d1 = cloud_density(p + sun_flat * 0.012);
    let cover = sky.params.x;
    let body = pow(smoothstep(0.50 - cover * 0.28, 0.72 - cover * 0.20, d0), 1.2);
    let lit = 0.65;
    let thin = body * (1.0 - body) * 4.0;
    var cumulus = mix(sky.cloud_shade.rgb, sky.cloud_lit.rgb * 1.35 + vec3<f32>(0.06, 0.05, 0.035), 0.8);
    cumulus += sky.glow.rgb * (pow(mu, 10.0) * thin * 0.6 + pow(mu, 3.0) * 0.05);
    let fade = smoothstep(0.012, 0.2, up);
    col = mix(col, cumulus, body * fade * 0.92);

    // High streaks of cirrus catching the last light.
    let q = proj * vec2<f32>(0.032, 0.115) + vec2<f32>(0.37, 0.13);
    let streak = noise_at(q).g * 0.7 + noise_at(q * 4.1).b * 0.3;
    let veil = smoothstep(0.56, 0.86, streak) * smoothstep(0.05, 0.3, up) * 0.32 * (1.0 - body);
    col = mix(col, sky.cloud_lit.rgb * 1.08 + sky.glow.rgb * pow(mu, 4.0) * 0.35, veil);

    // Low cloud bars were tried here; on a 33-degree lens they read as
    // radial spokes around the sun, so the cumulus and cirrus carry the sky.

    // Meet the haze exactly at the horizon so land dissolves into sky.
    col = mix(haze_color(rd), col, smoothstep(0.0, 0.075, up));
    if el < 0.0 {
        col = haze_color(rd);
    }

    // Sun: a white-hot core melting into a wide halo, no hard edge.
    let ang = length(rd - sun);
    let core = exp(-(ang * ang) / (0.0082 * 0.0082)) * 24.0;
    let halo = exp(-ang / 0.019) * 2.6 + exp(-ang / 0.075) * 0.42;
    let tint = mix(sky.sun_color.rgb, vec3<f32>(1.0, 0.93, 0.82), exp(-ang * 70.0) * 0.55);
    col += tint * (core + halo) * sky.params.w * smoothstep(-0.004, 0.006, el);

    // Stars once the sky is deep enough.
    if sky.params.z > 0.05 && up > 0.06 {
        let cell = floor(rd * 380.0);
        let h = fract(sin(dot(cell, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
        let dot_shape = smoothstep(0.38, 0.0, length(fract(rd * 380.0) - 0.5));
        let star = step(0.9965, h) * dot_shape * sky.params.z * smoothstep(0.06, 0.35, up) * 1.6;
        col += vec3<f32>(0.75, 0.82, 1.0) * star;
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(col, 1.0);
    return out;
}
