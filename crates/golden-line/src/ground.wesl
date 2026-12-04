// The ground: per-vertex albedo broken up by tiling noise, standing-crop
// lighting for a low sun, and the baked hill shadows. A port of the
// reference's terrain material over the renderer's own lit pipeline, so the
// sun's cascaded shadows and the environment light arrive as for any surface.

import bevy_pbr::render::forward_io::{FragmentOutput, VertexOutput};
import bevy_pbr::render::mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT;
import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::shadows;

struct Ground {
    sun_dir: vec4<f32>,  // xyz: toward the true sun, w: sun visible
    sun_tan: vec4<f32>,  // x: tangent of the true elevation, y: ground fill, z: time, w: render origin
    bounce: vec4<f32>,   // rgb: warm light the sunlit country throws back
    hemi: vec4<f32>,     // rgb: hemisphere sky less its ground, w: hemisphere intensity
};

// The extension's bindings follow the base material's own, in its bind group.
@group(3) @binding(100) var<uniform> ground: Ground;
@group(3) @binding(101) var noise_tex: texture_2d<f32>;
@group(3) @binding(102) var noise_sampler: sampler;
@group(3) @binding(103) var slopes_tex: texture_2d<f32>;
@group(3) @binding(104) var slopes_sampler: sampler;

const SUN_FLAT: vec3<f32> = vec3<f32>(0.6156615, 0.0, 0.7880108);
const TAU: f32 = 6.2831853;

fn noise_at(p: vec2<f32>) -> vec4<f32> {
    return textureSample(noise_tex, noise_sampler, p);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // Cover: grass, crop, forest floor, rock, as written by the vertex stage
    // (`ground_vertex.wesl` keeps the tangent slot un-normalized); then cinders,
    // shore and road; the field's drill rows with their direction; and the
    // baked skyline toward the sun.
    let weights = in.world_tangent;
    let grass = weights.x;
    let wheat = weights.y;
    let forest = weights.z;
    let rock = weights.w;
    let raw_cinder = in.color.a;
    let shore = in.uv_b.x;
    let road = in.uv_b.y;
    let horizon = in.uv.y;
    let field_x = in.uv.x - 2.0 * floor(in.uv.x / 2.0);
    let field_y = floor(in.uv.x / 2.0);
    // Every tile closes over 1024 m, so the grain does not swim when the origin jumps.
    let xz = in.world_position.xz + vec2<f32>(0.0, ground.sun_tan.w);
    let x = xz.x;
    let z = xz.y;
    let along_view = -(view.view_from_world * in.world_position).z;
    let normal_geometry = in.world_normal;
    let time = ground.sun_tan.z;

    // The mesh only knows the cinder edge to about a metre. Break it up into ragged tongues.
    let cinder = smoothstep(0.34, 0.66, raw_cinder + (noise_at(xz / 4.0).g - 0.5) * 0.9
        + (noise_at(xz / 2.0).r - 0.5) * 0.35) * smoothstep(0.02, 0.14, raw_cinder);

    var c = in.color.rgb;
    let n2 = noise_at(xz / 2.0);
    let n8 = noise_at(xz / 8.0);
    let n32 = noise_at(xz / 32.0);
    let n256 = noise_at(xz / 256.0);
    // Two turned lattices break up the repeat of any single tile.
    let turned_a = noise_at(vec2<f32>(x + z * 2.0, x * 2.0 - z) / 512.0);
    let turned_b = noise_at(vec2<f32>(x * 3.0 - z, x + z * 3.0) / 256.0);

    // Broad drifts of tone so no field reads as one flat colour.
    c *= (n256.r - 0.5) * 0.42 + 1.0;
    c *= (n32.g - 0.5) * 0.22 + 1.0;
    c *= (turned_b.g - 0.5) * 0.3 + 1.0;

    // Grass: tufts and shadowed gaps, with straw showing through in irregular patches.
    let tuft = (n8.g - 0.5) * 0.75 + (n2.b - 0.5) * 0.8;
    c *= 1.0 + tuft * grass;
    let strawed = turned_b.r * 0.62 + turned_a.g * 0.38;
    c = mix(c, c * vec3<f32>(1.34, 1.16, 0.68), smoothstep(0.5, 0.72, strawed) * grass * 0.7);
    // Damp hollows and green regrowth in big soft-edged patches.
    let green = smoothstep(0.53, 0.72, turned_a.r) * max(grass, field_x) * 0.55;
    c = mix(c, c * vec3<f32>(0.74, 0.9, 0.62), green);

    // Standing crop: grain in clumps, drawn out along the drills.
    let run = mix(vec2<f32>(x, z), vec2<f32>(z, -x), step(0.5, field_y));
    let drill = noise_at(run * vec2<f32>(0.5, 0.0625)).b;
    c *= 1.0 + (drill - 0.5) * wheat * 0.55 * smoothstep(0.2, 0.6, wheat);
    c *= 1.0 + (n8.a - 0.5) * wheat * 0.34;

    // Drill rows about a metre apart along each field's own direction; too fine for the pixels, they fade.
    let along = mix((x * 4.0 - z) * 0.25, (x + z * 4.0) * 0.25, step(0.5, field_y));
    let row = along + (n8.g - 0.5) * 0.22 + (n32.r - 0.5) * 0.55;
    let fine = fwidth(along);
    let shown = smoothstep(0.46, 0.16, fine) * field_x;
    // A row is a string of tufts, not a painted line.
    let clumps = (n2.a - 0.5) * 1.5 + (n2.b - 0.5) * 0.9;
    let straw = smoothstep(-0.55, 0.7, cos(row * TAU) + clumps);
    // The rows thin out, thicken and vanish altogether in places.
    let broken = smoothstep(0.24, 0.72, turned_b.b * 0.55 + n8.r * 0.45);
    c *= mix(vec3<f32>(1.0), mix(vec3<f32>(0.7, 0.65, 0.58), vec3<f32>(1.18, 1.15, 1.08), straw), shown * broken);

    // The combine leaves a windrow of loose straw every eight rows: a narrow ridge of
    // straw with a thinner line of shade against it. No two swaths lie alike.
    let swathe = row * 0.7853982;
    let wide = smoothstep(2.2, 0.7, fine) * field_x;
    let swath_index = u32(floor(swathe / TAU + 0.5)) % 32u;
    let weight = min(fract(f32(swath_index) * 0.381966 + n32.g * 0.35) * 1.25, 1.0);
    let windrow = (broken * 0.55 + 0.45) * weight
        * smoothstep(360.0, 150.0, along_view) * smoothstep(0.035, 0.012, 1.0 - normal_geometry.y);
    let heap = smoothstep(0.89, 0.96, cos(swathe) + (n2.b - 0.5) * 0.2) * min(n2.g * 0.9 + 0.55, 1.0);
    c *= mix(vec3<f32>(1.0), vec3<f32>(1.32, 1.28, 1.15), heap * wide * windrow);
    c *= 1.0 - smoothstep(0.92, 0.985, cos(swathe + 0.66) + (n2.b - 0.5) * 0.12) * wide * windrow * 0.3;

    // Clumps of regrowth and bare scuffed soil a few metres across, which carry the grain to the horizon.
    let clump = n32.b * 0.45 + n8.g * 0.55;
    c *= 1.0 + (clump - 0.5) * field_x * 0.6;
    c = mix(c, vec3<f32>(0.19, 0.125, 0.06), smoothstep(0.6, 0.74, clump * 0.6 + n8.r * 0.4) * field_x * 0.5);
    // Chaff and bare soil between the stalks.
    c *= 1.0 + (n2.a - 0.5) * field_x * 0.45;
    // Pairs of wheel tracks every sixteen rows.
    let tram = smoothstep(0.972, 0.996, abs(cos(along * 0.1963496))) * field_x
        * smoothstep(0.9, 0.35, fine) * smoothstep(700.0, 140.0, along_view);
    c *= 1.0 - tram * 0.2;

    // At a grazing angle the fine grain averages away, so turf and crop also carry tussocks and
    // thin places a few metres across, which still read at half a kilometre.
    let tussock = noise_at(vec2<f32>(x + z, z - x) / 64.0).b;
    let thin = noise_at(vec2<f32>(x * 2.0 + z, z * 2.0 - x) / 128.0).g;
    let cover = max(grass, wheat * 0.7);
    c *= 1.0 + (tussock - 0.5) * cover * 0.55;
    c = mix(c, c * vec3<f32>(0.68, 0.66, 0.55), smoothstep(0.58, 0.74, thin) * cover * 0.65);

    // Rough hillsides are a patchwork: rust bracken, dark olive scrub, and rock showing through.
    let steep = smoothstep(0.012, 0.085, 1.0 - normal_geometry.y) * (1.0 - wheat) * (1.0 - cinder) * (1.0 - field_x);
    let bracken = smoothstep(0.52, 0.66, turned_b.r * 0.55 + tussock * 0.45);
    c = mix(c, vec3<f32>(0.17, 0.082, 0.021) * (n8.g + 0.5), bracken * steep * 0.85);
    let scrub = smoothstep(0.55, 0.68, thin * 0.5 + n32.g * 0.5);
    c = mix(c, vec3<f32>(0.036, 0.047, 0.013) * (n8.b * 1.4 + 0.35), scrub * steep * 0.85);
    let outcrop = smoothstep(0.62, 0.76, turned_a.g * 0.6 + turned_b.r * 0.4 + rock * 0.1);
    c = mix(c, vec3<f32>(0.2, 0.18, 0.15) * (n8.a * 1.1 + 0.35), outcrop * steep * 0.8);

    // Far crop is a deeper gold than the bare vertex colour suggests, deepest looking into the
    // sun, where it also has to stand darker than the bright sky behind.
    let away = smoothstep(45.0, 170.0, along_view);
    let into0 = smoothstep(-0.35, 0.55, dot(normalize(xz - view.world_position.xz + vec2<f32>(1e-4, 0.0)), SUN_FLAT.xz));
    c *= mix(vec3<f32>(1.0), mix(vec3<f32>(0.86, 0.74, 0.52), vec3<f32>(0.74, 0.6, 0.37), into0), wheat * away);
    // Wind lays the standing crop over in long travelling patches.
    let blow = vec2<f32>(0.86, 0.51) * time;
    let gust = noise_at(vec2<f32>(x + z * 0.5, z * 2.0 - x) / 64.0 - blow * 0.045).g;
    c *= 1.0 + (gust - 0.5) * wheat * 0.72;
    // Grain that holds right out to the horizon.
    c *= 1.0 + (turned_b.b - 0.5) * max(wheat, field_x * 0.7) * 0.55 * away;
    // Scalds and wet corners: great uneven areas of bare earth and rank green.
    let scald = n256.g * 0.7 + turned_a.r * 0.3;
    let worked = max(field_x, wheat * 0.6);
    c = mix(c, c * vec3<f32>(0.62, 0.5, 0.38), smoothstep(0.56, 0.7, scald) * worked * 0.8);
    c = mix(c, c * vec3<f32>(1.2, 1.18, 1.08), smoothstep(0.4, 0.26, scald) * worked * 0.7);
    // Sprayer wheelings every sixteen metres, and strips that ripen at different rates.
    let lanes = mix((x * 4.0 - z) * 0.25, (x + z * 4.0) * 0.25, step(0.5, field_y));
    let wheelings = smoothstep(0.95, 0.99, abs(cos(lanes * 0.1963496))) * wheat * smoothstep(2.4, 0.6, fwidth(lanes));
    c *= 1.0 - wheelings * 0.42;
    let strip = sin(lanes * 0.0981748 + n256.g * 7.0);
    c *= mix(vec3<f32>(1.0), mix(vec3<f32>(0.84, 0.86, 0.82), vec3<f32>(1.14, 1.1, 1.02), smoothstep(-0.5, 0.5, strip)), wheat * away);
    // Lodged patches where the wind has laid the crop over.
    let lodged = smoothstep(0.6, 0.76, turned_a.g * 0.5 + n32.r * 0.5);
    c = mix(c, c * vec3<f32>(1.2, 1.18, 1.12), lodged * wheat * 0.7);

    // Woodland floor: leaf litter flecks over dark soil.
    let litter = smoothstep(0.58, 0.82, n2.g) * forest;
    c = mix(c, vec3<f32>(0.13, 0.072, 0.024), litter * 0.6);
    c *= 1.0 + (n8.r - 0.5) * forest * 0.7;

    // Rock: bedding planes stretched along the slope, with lichen-pale faces.
    let bed = noise_at(vec2<f32>((x + z) / 64.0, in.world_position.y / 8.0)).g;
    c = mix(c, c * (bed * 1.5 + 0.25), rock);
    c = mix(c, vec3<f32>(0.21, 0.2, 0.17), smoothstep(0.62, 0.86, n8.r) * rock * 0.45);

    // Cinders beside the track and gravel on the roads: two sizes of stone, so it reads as loose grit.
    let pebble = noise_at(xz / 4.0).a;
    let grit = noise_at(xz).a;
    c *= mix(1.0, pebble * 0.7 + 0.7, max(cinder, road * 0.45));
    c *= mix(1.0, grit * 0.34 + 0.86, cinder);
    // Warm brown dirt has worked in among the grit in places; its outer edge is ragged.
    c = mix(c, c * vec3<f32>(1.5, 1.14, 0.72), cinder * smoothstep(0.42, 0.72, n8.g));
    let toe = cinder * (1.0 - cinder) * 4.0;
    c = mix(c, vec3<f32>(0.19, 0.135, 0.065), toe * smoothstep(0.38, 0.68, n2.g) * 0.9);
    c = mix(c, vec3<f32>(0.17, 0.128, 0.058) * (n2.b + 0.5), clamp(max(raw_cinder - cinder, 0.0) * 1.4, 0.0, 1.0));

    // Seen close, the soil between the blades lies in their shade.
    let under = max(grass, wheat * 0.75) * (1.0 - cinder) * smoothstep(75.0, 24.0, along_view);
    c *= mix(vec3<f32>(1.0), vec3<f32>(0.6, 0.62, 0.5), under);
    let soil = smoothstep(0.45, 0.9, wheat) * (1.0 - cinder) * smoothstep(96.0, 34.0, along_view);
    c = mix(c, vec3<f32>(0.055, 0.037, 0.013) * (n2.b + 0.55), soil * 0.88);
    c *= 1.0 - shore * 0.42;

    // The shading normal: slopes near the lens, and leaning toward a low sun where crop and grass stand.
    let near = smoothstep(320.0, 30.0, along_view);
    let a = textureSample(slopes_tex, slopes_sampler, xz / 8.0).xy - 0.5;
    let b = textureSample(slopes_tex, slopes_sampler, xz / 64.0).xy - 0.5;
    // Broad bumps on bare cinders catch a grazing sun like ripples on water, so they are kept flat.
    let rough = 0.55 + rock * 1.4 - raw_cinder * 0.4;
    let standing = wheat * 0.85 + grass * 0.55;
    let n = normalize(normal_geometry
        + vec3<f32>(a.x, 0.0, a.y) * (near * rough)
        + vec3<f32>(b.x, 0.0, b.y) * (rough * 0.55)
        + SUN_FLAT * (standing * 0.6));

    let ground_fill = ground.sun_tan.y;
    // The sun of the hour as the lens sees it: the key never drops below the horizon.
    let key = &lights.directional_lights[0];
    pbr_input.N = n;
    // The shadow lookup is offset along this normal by so many texels of its cascade. On ground lit
    // at a grazing angle only an offset straight toward the sun clears the map's own slope.
    pbr_input.world_normal = (*key).direction_to_light.xyz;
    pbr_input.material.base_color = vec4<f32>(c, 1.0);
    pbr_input.material.perceptual_roughness = 1.0 - shore * 0.42;
    pbr_input.material.metallic = 0.0;
    // Soil, turf and loose stone are not smooth sheets: only wet shore and mud keep a real sheen.
    pbr_input.material.reflectance = vec3<f32>(0.5 * sqrt(mix(0.07, 1.0, shore)));
    // Warm light thrown back by the sunlit country all round, so ground in shadow keeps its colour.
    pbr_input.material.emissive = vec4<f32>(c * ground.bounce.rgb * 0.75, 1.0);
    // The ground shades itself from the open sky: less while the sun is up, so sunlit and shaded stand apart.
    pbr_input.diffuse_occlusion = vec3<f32>(ground_fill);
    pbr_input.specular_occlusion = ground_fill;
    var colour = apply_pbr_lighting(pbr_input);
    // The hemisphere light leans with the surface: sky above it, ground below.
    let hemi_lean = c * ground.hemi.rgb * (0.5 * n.y) * ground.hemi.w * 0.3183099 * ground_fill;

    // The low sun catches whatever stands up from the ground. It is the sun's own light, so
    // every shadow that falls across the field, and every distant ridge, takes it away.
    let sun = key;
    var arriving = vec3<f32>(0.0);
    if (lights.n_directional_lights > 0u) {
        var shadow = 1.0;
        if ((pbr_input.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u
            && ((*sun).flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            shadow = shadows::fetch_directional_shadow(
                0u, pbr_input.world_position, pbr_input.world_normal, -along_view, pbr_input.frag_coord.xy);
            shadow *= pbr_input.directional_shadow_factor;
        }
        // 0 where a distant ridge hides the sun, 1 where it is seen.
        let ridge = smoothstep(horizon - 0.014, horizon + 0.03, ground.sun_tan.x);
        arriving = (*sun).color.rgb * shadow * ridge;
    }
    let facing = clamp(dot(n, (*sun).direction_to_light.xyz), 0.0, 1.0);
    let stones = (noise_at(xz / 2.0).a - 0.5) * 0.5;
    let standing_cover = clamp(max(grass, wheat) * 0.85 + field_x * 0.6, 0.0, 1.0);
    // The least sun-facing cosine the ground can have: bare rock and woodland floor are left to plain shading.
    var lift = mix(0.13, 0.46, standing_cover) + raw_cinder * (stones + 0.2);
    lift *= (1.0 - rock) * (1.0 - forest * 0.8) * (1.0 - shore * 0.6);
    let standing_light = arriving * c * max(lift - facing, 0.0) * 0.3183099;
    // Looking into the sun, crops and grass glow along their edges.
    let to_eye = normalize(view.world_position.xyz - in.world_position.xyz);
    let into = pow(max(dot(-to_eye, ground.sun_dir.xyz), 0.0), 5.0);
    let edge_glow = arriving * c * (into * (wheat + grass * 0.6) * 0.11) * ground.sun_dir.w;

    let lit = colour.rgb + hemi_lean + standing_light + edge_glow;
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(
        pbr_input,
        vec4<f32>(lit, colour.a),
    );
    return out;
}
