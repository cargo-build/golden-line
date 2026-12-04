// The sky dome: a port of the reference atmosphere's `makeSky` for the visible
// pass. Gradient and glare, cumulus lit toward the sun, cirrus, low cloud bars,
// haze met exactly at the horizon, the sun disc and stars, then four painted
// ridge lines with the veiling glare over them. Everything is scene-linear
// radiance in the reference's own units.

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct SkyUniforms {
    sun_dir: vec4<f32>,        // xyz: toward the sun (it may dip below the horizon)
    sun_color: vec4<f32>,
    zenith: vec4<f32>,
    mid: vec4<f32>,
    horizon_sun: vec4<f32>,    // already lifted by 1.12, as the reference applies it
    horizon_away: vec4<f32>,
    glow: vec4<f32>,
    fog_sun: vec4<f32>,
    fog_away: vec4<f32>,
    cloud_lit: vec4<f32>,
    cloud_shade: vec4<f32>,
    ground_bounce: vec4<f32>,
    params: vec4<f32>,         // cloud amount, glow strength, stars, sun visible
    frame: vec4<f32>,          // cloud drift xy, one pixel in radians, time
    ridge_a: vec4<f32>,        // ring offsets of ridge layers 0 and 1
    ridge_b: vec4<f32>,        // ring offsets of ridge layers 2 and 3
};

@group(3) @binding(0) var<uniform> sky: SkyUniforms;
@group(3) @binding(1) var noise_tex: texture_2d<f32>;
@group(3) @binding(2) var noise_sampler: sampler;

const SUN_FLAT: vec2<f32> = vec2<f32>(0.6156615, 0.7880108);
// No crest, with its woods, reaches this elevation.
const RIDGE_HIGHEST: f32 = 0.156;

// The sheet is read at authored levels: the clouds at full detail, the far
// ranges from a blurred mip so nothing crawls as their ring follows the camera.
fn noise_at(p: vec2<f32>, lod: f32) -> vec4<f32> {
    return textureSampleLevel(noise_tex, noise_sampler, p, lod);
}

fn cloud_density(p: vec2<f32>) -> f32 {
    return noise_at(p, 0.0).r * 0.68
        + noise_at(p * 3.17 + vec2<f32>(0.31, 0.77), 0.0).g * 0.24
        + noise_at(p * 9.3, 0.0).b * 0.08;
}

/// The colour of the air along rd: what distant land dissolves into.
fn haze_color(rd: vec3<f32>) -> vec3<f32> {
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let toward = max(dot(flat, SUN_FLAT), 0.0);
    let base = mix(sky.fog_away.rgb, sky.fog_sun.rgb, pow(toward, 3.0));
    let mu = max(dot(rd, normalize(sky.sun_dir.xyz)), 0.0);
    return base + sky.glow.rgb * (pow(mu, 7.0) * 0.2 + pow(mu, 48.0) * 0.45) * sky.params.y;
}

/// One painted ridge line over `colour`. shape: ring radius, base, rise, air.
fn ridge(
    colour: vec3<f32>,
    air: vec3<f32>,
    land: vec3<f32>,
    flat: vec2<f32>,
    toward: f32,
    near_sun: f32,
    mu: f32,
    el: f32,
    pixel: f32,
    shift: vec2<f32>,
    shape: vec4<f32>,
    woods: f32,
    detail: vec4<f32>,        // pooled mist, mist reach, lod, ground patches
) -> vec3<f32> {
    let p = flat * shape.x + shift;
    let s = noise_at(p, detail.z);
    let broad = smoothstep(0.22, 0.8, s.r);
    let peaks = 1.0 - abs(s.g * 2.0 - 1.0);
    let form = broad * 0.78 + peaks * peaks * 0.22;
    // The ranges step down into a saddle under the sun, so the glow pours
    // through the gap.
    let saddle = 1.0 - exp((toward - 1.0) * 16.0) * 0.46;
    let height = (form * shape.z + shape.y) * saddle;
    var serrated = height;
    if woods > 0.0 {
        let crowns = noise_at(p * 7.0, 0.6).b;
        serrated += (crowns - 0.45) * woods * 2.2 * (smoothstep(0.34, 0.62, s.g) * 0.75 + 0.25);
    }
    let under = height - el;
    let cover = smoothstep(-pixel, pixel, serrated - el);
    // The air thickens and lights up toward the sun, so the same ridge goes
    // pale gold there.
    let amount = shape.w + near_sun * (1.0 - shape.w) * 0.42;
    var ground = land;
    if detail.w > 0.5 {
        ground = land * (noise_at(p * 5.0 + vec2<f32>(el * 9.0, el * -23.0), 1.0).g - 0.5) * 1.1 + land;
    }
    var body = mix(ground, air, amount);
    // Mist pooled in the valley at its foot.
    let mist = air * 1.06 + sky.glow.rgb * near_sun * 0.05;
    let patchy = noise_at(p * 2.3 + vec2<f32>(el * 5.0, el * -11.0), 1.2).r * 0.7 + 0.65;
    body = mix(
        body,
        mist,
        clamp(smoothstep(0.003, detail.y, under) * detail.x * patchy, 0.0, 1.0),
    );
    // A breath of light along the crest where it stands against the sun.
    body += sky.glow.rgb * sky.params.y
        * pow(mu, 22.0) * exp(-max(under, 0.0) * 420.0) * (1.0 - shape.w) * 0.42;
    // Nothing keeps its own colour at the horizon itself.
    body = mix(body, air, 1.0 - smoothstep(-0.002, 0.011, el));
    return mix(colour, body, cover);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let rd = normalize(in.world_position.xyz - view.world_position);
    let el = rd.y;
    let up = max(el, 0.0);
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let sun = normalize(sky.sun_dir.xyz);
    // Rounding can push the base a hair below zero opposite the sun.
    let side = pow(max(dot(flat, SUN_FLAT) * 0.5 + 0.5, 0.0), 3.2);

    let horizon = mix(sky.horizon_away.rgb, sky.horizon_sun.rgb, side);
    var col = mix(horizon, sky.mid.rgb, smoothstep(0.0, 0.24, up));
    col = mix(col, sky.zenith.rgb, smoothstep(0.08, 0.78, up));

    let mu = max(dot(rd, sun), 0.0);
    // The wide soft glare around a low sun, widening into a warm band along
    // the horizon.
    let glare = pow(mu, 5.0) * 0.2 + pow(mu, 28.0) * 0.42 + pow(mu, 240.0) * 1.1;
    col += sky.glow.rgb * glare * sky.params.y;
    col += sky.glow.rgb * exp(up * -13.0) * side * 0.22 * sky.params.y;

    // Fair-weather cumulus: shape from broad noise, lit by comparing the
    // density a step toward the sun.
    let proj = rd.xz / (up + 0.11);
    let p = proj * 0.115 + sky.frame.xy;
    let d0 = cloud_density(p);
    let d1 = cloud_density(p + SUN_FLAT * 0.012);
    let cover = sky.params.x;
    let body = smoothstep(0.74 - cover * 0.34, 0.9 - cover * 0.26, d0);
    let lit = clamp((d0 - d1) * 7.0 + 0.45, 0.0, 1.0);
    let thin = body * (1.0 - body) * 4.0;
    var cumulus = mix(sky.cloud_shade.rgb, sky.cloud_lit.rgb, lit);
    cumulus += sky.glow.rgb * (pow(mu, 10.0) * thin * 1.5 + pow(mu, 3.0) * 0.1);
    let fade = smoothstep(0.012, 0.2, up);
    col = mix(col, cumulus, body * fade * 0.92);

    // High streaks of cirrus catch the last light.
    let q = proj * vec2<f32>(0.032, 0.115) + sky.frame.xy * 0.4 + vec2<f32>(0.37, 0.13);
    let streak = noise_at(q, 0.0).g * 0.7 + noise_at(q * 4.1, 0.0).b * 0.3;
    let veil = smoothstep(0.56, 0.86, streak) * smoothstep(0.05, 0.3, up) * 0.5 * (1.0 - body);
    col = mix(col, sky.cloud_lit.rgb * 1.08 + sky.glow.rgb * pow(mu, 4.0) * 0.35, veil);

    // Long thin bars of cloud low in the sky, across the sun's bearing, lit
    // along their undersides: bright gold toward the sun, pale away from it.
    let reach = up + 0.085;
    let along = dot(rd.xz, SUN_FLAT) / reach;
    let across = (rd.x * SUN_FLAT.y - rd.z * SUN_FLAT.x) / reach;
    let drift = sky.frame.xy * 0.55;
    let field = noise_at(vec2<f32>(across * 0.042, along * 0.21) + drift, 0.0).g * 0.68
        + noise_at(
            vec2<f32>(across * 0.15, along * 0.62) + drift * 1.6 + vec2<f32>(0.43, 0.29),
            0.0,
        ).b * 0.32;
    let bar_body = smoothstep(0.545, 0.72, field);
    let band = smoothstep(0.03, 0.085, up) * (1.0 - smoothstep(0.17, 0.46, up));
    let burning = sky.cloud_lit.rgb * 1.1
        + sky.glow.rgb * (pow(mu, 3.0) * 0.42 + pow(mu, 16.0) * 0.75) * sky.params.y;
    let dull = mix(col, sky.cloud_shade.rgb, 0.42);
    let bar = mix(dull, burning, smoothstep(0.6, 0.76, field));
    col = mix(col, bar, bar_body * band * 0.78);

    // Meet the haze exactly at the horizon, so there is never a seam between
    // land and sky.
    col = mix(haze_color(rd), col, smoothstep(0.0, 0.075, up));
    col = mix(col, haze_color(rd), step(el, 0.0));

    // A white-hot core that melts into a wide halo, the way a lens sees a low
    // sun.
    let ang = length(rd - sun);
    let core = exp(-(ang * ang) / (0.0082 * 0.0082)) * 24.0;
    let halo = exp(-ang / 0.019) * 2.6 + exp(-ang / 0.075) * 0.42;
    let tint = mix(sky.sun_color.rgb, vec3<f32>(1.0, 0.93, 0.82), exp(-ang * 70.0) * 0.55);
    col += tint * (core + halo) * sky.params.w * smoothstep(-0.004, 0.006, el);

    // Stars once the sky is deep enough.
    if sky.params.z > 0.001 {
        let cell = rd * 380.0;
        let h = fract(sin(dot(floor(cell), vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
        let dot_shape = 1.0 - smoothstep(0.0, 0.38, length(fract(cell) - vec3<f32>(0.5)));
        let twinkle = sin(sky.frame.w * 2.3 + h * 400.0) * 0.25 + 0.75;
        col += vec3<f32>(0.75, 0.82, 1.0)
            * smoothstep(0.9965, 1.0, h) * dot_shape * twinkle * sky.params.z
            * smoothstep(0.06, 0.35, up) * 1.6;
    }

    // The far country beyond the streamed terrain, farthest first.
    if el < RIDGE_HIGHEST {
        let toward = dot(flat, SUN_FLAT);
        let near_sun = pow(max(toward, 0.0), 5.0);
        let air = haze_color(rd);
        // Dark wooded hill colour before the air gets to it.
        let land = sky.ground_bounce.rgb * 0.42 + sky.fog_away.rgb * 0.07;
        col = ridge(col, air, land, flat, toward, near_sun, mu, el, sky.frame.z, sky.ridge_b.zw,
            vec4<f32>(0.40, 0.084, 0.068, 0.86), 0.0, vec4<f32>(0.74, 0.042, 1.4, 0.0));
        col = ridge(col, air, land, flat, toward, near_sun, mu, el, sky.frame.z, sky.ridge_b.xy,
            vec4<f32>(0.46, 0.071, 0.056, 0.72), 0.0, vec4<f32>(0.72, 0.038, 1.4, 0.0));
        col = ridge(col, air, land, flat, toward, near_sun, mu, el, sky.frame.z, sky.ridge_a.zw,
            vec4<f32>(0.60, 0.056, 0.046, 0.53), 0.0017, vec4<f32>(0.60, 0.034, 1.0, 1.0));
        col = ridge(col, air, land, flat, toward, near_sun, mu, el, sky.frame.z, sky.ridge_a.xy,
            vec4<f32>(0.52, 0.040, 0.038, 0.31), 0.0030, vec4<f32>(0.46, 0.03, 1.0, 1.0));
    }
    // Veiling glare washes back over whatever stands under the sun.
    col += sky.glow.rgb * (pow(mu, 60.0) * 0.16 + pow(mu, 12.0) * 0.035) * sky.params.y * sky.params.w;

    var out: FragmentOutput;
    out.color = vec4<f32>(col, 1.0);
    return out;
}
