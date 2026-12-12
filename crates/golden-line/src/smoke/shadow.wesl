import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_ndc_to_world;
import bevy_pbr::prepass::utils::prepass_depth;

struct ProjectionData {
    reference: vec4<f32>,
    u: vec4<f32>,
    v: vec4<f32>,
    window: vec4<f32>,
}

@group(3) @binding(0) var<uniform> shadow: ProjectionData;
@group(3) @binding(1) var cover: texture_2d<f32>;
@group(3) @binding(2) var linear_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    out.color = vec4<f32>(1.0);
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(in.position, 0u);
        if depth <= 0.0 { return out; }
        let uv = (in.position.xy - view.viewport.xy) / view.viewport.zw;
        let ndc = uv * vec2<f32>(2.0,-2.0) + vec2<f32>(-1.0,1.0);
        let surface = position_ndc_to_world(vec3<f32>(ndc,depth));
        let d = surface - shadow.reference.xyz;
        let grid = (vec2<f32>(dot(d,shadow.u.xyz), dot(d,shadow.v.xyz)) - shadow.window.xy) * shadow.window.z;
        let at = (grid + 1.5) / vec2<f32>(textureDimensions(cover));
        let shade = textureSampleLevel(cover,linear_sampler,at,0.0).rg;
        let border = min(at,vec2<f32>(1.0) - at);
        let inside = smoothstep(0.0,0.04,border.x) * smoothstep(0.0,0.04,border.y);
        let below = smoothstep(1.2,4.0,shade.g * 64.0 - 24.0 - d.y);
        let reach = distance(surface,view.world_position);
        let near = (1.0 - smoothstep(120.0,240.0,reach)) * smoothstep(shadow.window.w,shadow.window.w+5.0,reach);
        let amount = saturate((1.0-exp(-7.2*shade.r)) * inside * below * near * shadow.reference.w);
        out.color = vec4<f32>(mix(vec3<f32>(1.0),vec3<f32>(0.46,0.50,0.63),amount),1.0);
    }
    return out;
}
