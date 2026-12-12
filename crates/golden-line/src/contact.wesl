import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

@group(3) @binding(0) var<uniform> along: vec4<f32>;
@group(3) @binding(1) var profile: texture_2d<f32>;
@group(3) @binding(2) var profile_sampler: sampler;
@group(3) @binding(3) var grain: texture_2d<f32>;
@group(3) @binding(4) var grain_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let u = (along.x - in.uv.x + along.y) / along.z;
    let baked = textureSample(profile, profile_sampler, vec2<f32>(u, 0.5)).rg;
    let side = abs(in.uv.y);
    let dist = distance(view.world_position.xyz, in.world_position.xyz);
    let away = smoothstep(11.0,38.0,dist);
    let spread = 1.0 - smoothstep(mix(1.12,1.58,away),2.88,side);
    let body = baked.r * spread * (spread * 0.4 + 0.6);
    let off = (side - along.w - 0.05) / 0.34;
    let wheel = baked.g * exp(-off * off);
    let stone = textureSample(grain,grain_sampler,in.world_position.xz * 0.25).b * 0.34 + 0.83;
    let shade = (body * mix(0.69,0.86,away) + wheel * mix(0.46,0.56,away)) * stone;
    let dark = clamp(shade,0.0,0.89) * (1.0 - smoothstep(200.0,520.0,dist));
    var out: FragmentOutput;
    out.color = vec4<f32>(mix(vec3<f32>(1.0),vec3<f32>(0.09,0.098,0.122),dark),1.0);
    return out;
}
