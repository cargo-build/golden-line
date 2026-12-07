// The permanent way's vertex stage: the renderer's own, except that a rail
// narrower than a pixel is widened to about one along the direction it leans
// away from its centre, so it draws one steady line instead of shimmering
// dots. How far it was widened travels in the tangent slot; the colour slot
// reaches the fragment un-normalized.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput};
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(input.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(input.position, 1.0),
    );
    // Metres to a pixel at this depth; a rail is widened once it is thinner than most of one.
    let depth = max(-(view.view_from_world * world).z, 0.5);
    let pixel = depth * 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    let widen = clamp(pixel * 0.85 / 0.075, 1.0, 3.4);
    world = vec4<f32>(
        world.xyz + vec3<f32>(input.uv_b.x, 0.0, input.uv_b.y) * (widen - 1.0),
        world.w,
    );
    out.world_position = world;
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    out.uv = input.uv;
    out.uv_b = input.uv_b;
    out.world_tangent = vec4<f32>(widen, 0.0, 0.0, 0.0);
    out.color = input.color;
    out.instance_index = input.instance_index;
    return out;
}
