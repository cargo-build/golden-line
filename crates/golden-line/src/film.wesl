// The display transform, shared by every camera: the reference renderer's
// filmic curve (ACES fitted by Stephen Hill, with its 0.6 exposure scale),
// applied to the bloomed scene-linear frame.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Film {
    exposure: f32,
};

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> film: Film;

fn rrt_and_odt_fit(v: vec3<f32>) -> vec3<f32> {
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return a / b;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let hdr = textureSample(source_texture, source_sampler, in.uv).rgb;
    let scaled = hdr * (film.exposure / 0.6);
    // sRGB => XYZ => D65_2_D60 => AP1
    let to_ap1 = mat3x3<f32>(
        vec3<f32>(0.59719, 0.07600, 0.02840),
        vec3<f32>(0.35458, 0.90834, 0.13383),
        vec3<f32>(0.04823, 0.01566, 0.83777),
    );
    // ODT_SAT => XYZ => D60_2_D65 => sRGB
    let to_srgb = mat3x3<f32>(
        vec3<f32>(1.60475, -0.10208, -0.00327),
        vec3<f32>(-0.53108, 1.10813, -0.07276),
        vec3<f32>(-0.07367, -0.00605, 1.07602),
    );
    let mapped = clamp(to_srgb * rrt_and_odt_fit(to_ap1 * scaled), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(mapped, 1.0);
}
