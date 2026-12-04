// The ground's vertex stage: the renderer's own, except that the cover weights
// travel in the tangent slot and reach the fragment as written. The stock
// stage normalizes every non-zero tangent for mikktspace normal mapping, which
// divided bare rock (no grass, crop or floor) by its zero length and kept only
// the direction of every other weight.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput};
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(input.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(input.position, 1.0),
    );
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    out.uv = input.uv;
    out.uv_b = input.uv_b;
    out.world_tangent = input.tangent;
    out.color = input.color;
    out.instance_index = input.instance_index;
    return out;
}
