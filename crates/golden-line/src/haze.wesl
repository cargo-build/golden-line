// Aerial perspective: the air between the lens and each pixel of the depth
// buffer, in scene-linear light. Distant land dissolves into the colour of
// the sky behind it and the valleys fill with mist.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Haze {
    eye: vec4<f32>,      // xyz: the lens in true world space, w: near plane
    right: vec4<f32>,    // xyz: camera axis, w: tangent of the half field, across
    up: vec4<f32>,       // xyz: camera axis, w: tangent of the half field, up
    forward: vec4<f32>,  // xyz: camera axis, w: how much air the shot sees
    sun: vec4<f32>,      // xyz: toward the true sun, w: glow strength
    glow: vec4<f32>,     // rgb: the glow colour
    fog_sun: vec4<f32>,  // rgb: air toward the sun, w: its density per metre
    fog_away: vec4<f32>, // rgb: air away from the sun, w: valley mist density
    valley: vec4<f32>,   // x: height the mist pools above, y: its falloff
};

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> haze: Haze;
@if(MULTISAMPLED) {
@group(0) @binding(3) var depth_texture: texture_depth_multisampled_2d;
}
@else {
@group(0) @binding(3) var depth_texture: texture_depth_2d;
}

const SUN_FLAT: vec2<f32> = vec2<f32>(0.6156615, 0.7880108);

/// The colour of the air looking along rd: what distant things fade into.
fn haze_color(rd: vec3<f32>) -> vec3<f32> {
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let toward = max(dot(flat, SUN_FLAT), 0.0);
    let base = mix(haze.fog_away.rgb, haze.fog_sun.rgb, pow(toward, 3.0));
    let mu = max(dot(rd, haze.sun.xyz), 0.0);
    return base + haze.glow.rgb * (pow(mu, 7.0) * 0.2 + pow(mu, 48.0) * 0.45) * haze.sun.w;
}

/// Optical depth of the valley mist integrated analytically along the view ray.
fn valley_depth(rd: vec3<f32>, dist: f32) -> f32 {
    let k = haze.valley.y;
    let x = max(k * rd.y * dist, -40.0);
    let flat = abs(x) < 1e-3;
    let safe_x = select(1.0, x, !flat);
    let factor = select(1.0 - x * 0.5, (1.0 - exp(-safe_x)) / safe_x, !flat);
    let at_eye = exp(min(-k * (haze.eye.y - haze.valley.x), 2.2));
    return haze.fog_away.w * at_eye * dist * factor;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSample(source_texture, source_sampler, in.uv);
    // Reverse-Z depth over an infinite far plane: the distance along the
    // forward axis is the near plane over the stored value.
    let texel = vec2<i32>(floor(in.position.xy));
    var stored: f32;
    // A multisampled depth is read from one sample; the others sit within the pixel.
    @if(MULTISAMPLED)
    stored = textureLoad(depth_texture, texel, 0u);
    @else
    stored = textureLoad(depth_texture, texel, 0u);
    // The sky writes no depth and carries its own air; nothing is that near,
    // and the lens is unknown before its first update.
    if stored <= 0.0 || stored >= 1.0 || haze.eye.w <= 0.0 {
        return colour;
    }
    let ndc = in.uv * 2.0 - vec2<f32>(1.0);
    // A point on the view ray one unit along the forward axis.
    let ray = haze.forward.xyz + haze.right.xyz * (ndc.x * haze.right.w) + haze.up.xyz * (ndc.y * haze.up.w);
    let to_point = ray * (haze.eye.w / stored);
    let dist = length(to_point);
    let rd = to_point / dist;
    // Nothing happens in the first stretch, so near subjects keep their full contrast.
    let air = max(dist - 35.0, 0.0);
    let depth = haze.fog_sun.w * air + valley_depth(rd, dist) * smoothstep(20.0, 220.0, dist);
    let t = exp(-vec3<f32>(0.9, 1.0, 1.16) * (depth * haze.forward.w));
    return vec4<f32>(colour.rgb * t + haze_color(rd) * (1.0 - t), colour.a);
}
