// Aerial perspective: the air between the lens and each pixel of the depth
// buffer, in scene-linear light. Distant land dissolves into the colour of
// the sky behind it and the valleys fill with mist.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

import golden_line::aerial;

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> haze: aerial::Air;
@if(MULTISAMPLED) {
@group(0) @binding(3) var depth_texture: texture_depth_multisampled_2d;
}
@else {
@group(0) @binding(3) var depth_texture: texture_depth_2d;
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
    let ndc = in.uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    // A point on the view ray one unit along the forward axis.
    let ray = haze.forward.xyz + haze.right.xyz * (ndc.x * haze.right.w) + haze.up.xyz * (ndc.y * haze.up.w);
    let to_point = ray * (haze.eye.w / stored);
    let dist = length(to_point);
    let rd = to_point / dist;
    return vec4<f32>(aerial::veiled(haze, rd, dist, colour.rgb), colour.a);
}
