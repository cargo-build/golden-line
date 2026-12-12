import bevy_pbr::render::forward_io::Vertex;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct PaintedVertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) color: vec4<f32>,
    @location(6) @interpolate(flat) instance: u32,
    @location(8) surface: vec4<f32>,
    @location(9) panel: vec4<f32>,
    @location(10) local: vec3<f32>,
    @location(11) end_normal: f32,
}

@vertex
fn vertex(input: Vertex, @location(8) surface: vec4<f32>, @location(9) panel: vec4<f32>) -> PaintedVertex {
    let transform = mesh_functions::get_world_from_local(input.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(transform, vec4<f32>(input.position,1.0));
    let normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    return PaintedVertex(position_world_to_clip(world.xyz), world, normal, input.uv, input.color,
        input.instance_index, surface, panel, input.position, input.normal.z);
}
