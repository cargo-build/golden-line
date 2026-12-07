// The permanent way as the reference's `track` material shades it
// (`structures/materials.js`): ballast out of the surface sheets and the noise
// sheet, steel and rust by the part of the rail, and the low sun caught on
// upturned stone faces and on the crown, over the renderer's own lit pipeline.

import bevy_pbr::render::forward_io::{FragmentOutput, VertexOutput};
import bevy_pbr::render::mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT;
import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::shadows;

struct Track {
    sun_dir: vec4<f32>,      // xyz: toward the true sun, w: sun visible
    sun_tan: vec4<f32>,      // x: tangent of the true elevation, y: ground fill, z: time, w: render origin
    hemi: vec4<f32>,         // rgb: hemisphere sky less its ground, w: hemisphere intensity
    horizon_sun: vec4<f32>,  // rgb: the sky at the horizon toward the sun
};

// The extension's bindings follow the base material's own, in its bind group.
@group(3) @binding(100) var<uniform> track: Track;
@group(3) @binding(101) var noise_tex: texture_2d<f32>;
@group(3) @binding(102) var noise_sampler: sampler;
@group(3) @binding(103) var albedo_tex: texture_2d<f32>;
@group(3) @binding(104) var albedo_sampler: sampler;
@group(3) @binding(105) var slopes_tex: texture_2d<f32>;
@group(3) @binding(106) var slopes_sampler: sampler;

fn noise_at(p: vec2<f32>) -> vec4<f32> {
    return textureSample(noise_tex, noise_sampler, p);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // The part of the way (0 ballast, 1 running surface, 2 rail web and foot, 3 fishplate,
    // 4 polished head side, 5 weathered head side), the baked skyline toward the sun;
    // metres along the rail and metres out from the line; how far a thin rail was widened.
    let kind = in.color.x;
    let horizon = in.color.y;
    let tunnel = in.color.z;
    let st = in.uv;
    let d = st.y;
    let widen = in.world_tangent.x;
    let is_ballast = kind < 0.5;
    let is_top = abs(kind - 1.0) < 0.5;
    let is_head_side = abs(kind - 4.0) < 0.5;
    let is_head_outer = abs(kind - 5.0) < 0.5;
    let is_plate = abs(kind - 3.0) < 0.5;
    let is_web = abs(kind - 6.0) < 0.5;
    // Every tile closes over 1024 m, so the grain does not swim when the origin jumps.
    let xz = in.world_position.xz + vec2<f32>(0.0, track.sun_tan.w);
    let broad = noise_at(xz / 16.0).g;
    let fine = noise_at(xz / 2.0).b;
    let a = textureSample(albedo_tex, albedo_sampler, st);
    let b = textureSample(slopes_tex, slopes_sampler, st);

    var stone = vec3<f32>(0.283149, 0.223228, 0.162029)
        * ((a.r - 0.5) * 0.92 + 1.0) * ((a.b - 0.5) * 0.5 + 1.0);
    // Stones lie in drifts of different size and weathering, and clump a hand or two across.
    let drift = noise_at(xz / 4.0 + vec2<f32>(0.17, 0.71)).b;
    let lump = noise_at(xz / 2.0).a;
    stone *= (drift - 0.5) * 0.7 + 1.0;
    stone *= (lump - 0.45) * 0.75 + 1.0;
    stone *= vec3<f32>(1.0) + vec3<f32>(0.42, 0.06, -0.34) * (b.b - 0.5);
    // Brake dust under the wheels; soot between the rails; a paler shoulder toward the grass.
    let brake = 1.0 - smoothstep(0.06, 0.55, abs(abs(d) - 0.75));
    stone = mix(stone, stone * vec3<f32>(1.05, 0.72, 0.5), brake * 0.85);
    stone *= 1.0 - (1.0 - smoothstep(0.08, 0.42, abs(d))) * 0.34 * (broad + 0.45);
    stone *= smoothstep(1.55, 2.3, abs(d)) * 0.16 + 1.0;
    stone *= (a.a * 0.86 + 0.14) * ((broad - 0.5) * 0.34 + 1.0);
    // Beyond the reach of the real sleepers they are painted into the ballast, filtered so they never shimmer.
    let dist = length((view.view_from_world * in.world_position).xyz);
    let phase = fract(st.x / 0.65);
    let blur = fwidth(st.x / 0.65);
    let bar = mix(step(phase, 0.39), 0.39, smoothstep(0.18, 0.55, blur));
    let far_sleeper = bar * step(abs(d), 1.28) * smoothstep(300.0, 380.0, dist);
    stone = mix(stone, vec3<f32>(0.042311, 0.026241, 0.015996), far_sleeper);
    // The shoulder ends in a ragged edge of stone and grit.
    let edge = abs(d) + (noise_at(xz / 2.0).g - 0.5) * 1.1 - (a.a - 0.6) * 0.22;
    if (is_ballast && edge >= 3.02 && !(tunnel > 0.0005 && abs(d) < 2.95)) {
        discard;
    }

    let grime = noise_at(vec2<f32>(xz.x * 2.0, xz.y) / 4.0).g;
    let rust = mix(vec3<f32>(0.107023, 0.039546, 0.015996), vec3<f32>(0.201556, 0.068478, 0.021219), grime)
        * ((fine - 0.5) * 0.6 + 1.0);
    let head_side = mix(rust, vec3<f32>(0.323143, 0.262251, 0.201556), smoothstep(0.35, 0.65, grime) * 0.65);
    let steel = mix(vec3<f32>(0.610496, 0.552011, 0.467784), vec3<f32>(0.391572, 0.318547, 0.254152), smoothstep(0.45, 0.75, broad));
    let joint_phase = fract(st.x / 18.3) * 18.3;
    let gap = step(joint_phase, 0.014);
    let head_outer = mix(rust, vec3<f32>(0.215861, 0.130136, 0.076185), smoothstep(0.3, 0.7, grime) * 0.5);
    var metal_colour = rust;
    metal_colour = select(metal_colour, rust * 0.3, is_web);
    metal_colour = select(metal_colour, rust * 0.62, is_plate);
    metal_colour = select(metal_colour, head_outer, is_head_outer);
    metal_colour = select(metal_colour, head_side, is_head_side);
    metal_colour = select(metal_colour, steel, is_top);
    metal_colour *= 1.0 - gap * select(0.0, 0.85, is_top || is_head_side);
    // Seen from afar the head is the line that matters: it takes on the shine of the running surface.
    let far_head = (is_head_side || is_head_outer) && widen > 1.02;
    let far_shine = smoothstep(1.05, 1.9, widen);
    metal_colour = select(metal_colour, mix(metal_colour, steel * 0.8, far_shine), far_head);
    let thinned = 1.0 - 1.0 / widen;
    metal_colour = mix(metal_colour, vec3<f32>(0.254152, 0.205079, 0.162029), thinned * 0.3);

    // On the steep shoulder the stored slopes follow the bank.
    let geometric = normalize(in.world_normal);
    let flat = abs(geometric.y) > 0.93;
    let tangent = normalize(select(vec3<f32>(geometric.z, 0.0, -geometric.x), vec3<f32>(1.0, 0.0, 0.0), flat));
    let bitangent = select(cross(geometric, tangent), vec3<f32>(0.0, 0.0, 1.0), flat);
    let lean = (tangent * (b.r - 0.5) + bitangent * (b.g - 0.5)) * 4.8;
    let n = select(geometric, normalize(geometric + lean), is_ballast);
    let side_rough = select(select(0.74, 0.4, is_head_side), mix(0.5, 0.3, far_shine), far_head);
    let side_metal = select(select(0.3, 0.72, is_head_side), mix(0.5, 0.92, far_shine), far_head);
    let c = select(metal_colour, stone, is_ballast);

    let ground_fill = track.sun_tan.y;
    // The way shades itself from the open sky; rail and plate take it whole.
    let occlusion = (1.0 - tunnel * 0.9) * select(1.0, ground_fill * 0.7 + 0.3, is_ballast);
    // The sun of the hour as the lens sees it: the key never drops below the horizon.
    let key = &lights.directional_lights[0];
    pbr_input.N = n;
    // The shadow lookup is offset along this normal by so many texels of its cascade. On ground lit
    // at a grazing angle only an offset straight toward the sun clears the map's own slope.
    pbr_input.world_normal = (*key).direction_to_light.xyz;
    pbr_input.material.base_color = vec4<f32>(c, 1.0);
    pbr_input.material.perceptual_roughness = select(select(side_rough, broad * 0.16 + 0.2, is_top), 0.95, is_ballast);
    pbr_input.material.metallic = select(select(side_metal, 0.96, is_top), 0.0, is_ballast);
    // Bevy maps dielectric reflectance to F0 as 0.16 * reflectance².
    pbr_input.material.reflectance = vec3<f32>(0.5 * select(1.0, sqrt(0.12), is_ballast));
    let ridge = smoothstep(horizon - 0.014, horizon + 0.03, track.sun_tan.x);
    pbr_input.directional_shadow_factor *= ridge * (1.0 - tunnel);
    pbr_input.diffuse_occlusion = vec3<f32>(occlusion);
    pbr_input.specular_occlusion = occlusion * select(1.0, 0.12, is_ballast);
    let colour = apply_pbr_lighting(pbr_input);
    // The hemisphere light leans with the surface: sky above it, ground below.
    let hemi_lean = c * track.hemi.rgb * (0.5 * n.y) * track.hemi.w * 0.3183099 * occlusion;

    // The low sun catches whatever stands up from the ground. It is the sun's own light, so
    // every shadow that falls across the way, and every distant ridge, takes it away.
    let view_z = (view.view_from_world * in.world_position).z;
    var arriving = vec3<f32>(0.0);
    if (lights.n_directional_lights > 0u) {
        var shadow = 1.0;
        if ((pbr_input.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u
            && ((*key).flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            shadow = shadows::fetch_directional_shadow(
                0u, pbr_input.world_position, pbr_input.world_normal, view_z, pbr_input.frag_coord.xy);
        }
        // 0 where a distant ridge hides the sun, 1 where it is seen.
        arriving = (*key).color.rgb * shadow * pbr_input.directional_shadow_factor;
    }
    // Broken stone catches the low sun on its upturned faces, whichever way the shoulder slopes.
    let stone_face = clamp((b.r - 0.5) * 1.5 + (b.b - 0.5) * 0.7 + 0.46, 0.04, 0.9);
    let facing = clamp(dot(n, (*key).direction_to_light.xyz), 0.0, 1.0);
    let lift = select(0.0, stone_face * (1.0 - tunnel), is_ballast);
    let standing_light = arriving * c * max(lift - facing, 0.0) * 0.3183099;
    // The crown of a rail is rounded, so it carries a sliver of sun far along the line: the bright thread.
    let to_eye = normalize(view.world_position.xyz - in.world_position.xyz);
    let bisector = normalize(to_eye + track.sun_dir.xyz);
    let along = bisector.z;
    let lobe = exp(along * along * -120.0) + exp(along * along * -9.0) * 0.16;
    let glint = lobe * (1.0 - smoothstep(0.35, 0.92, abs(bisector.x))) * step(0.0, bisector.y);
    let grazing = pow(1.0 - clamp(to_eye.y, 0.0, 1.0), 2.0) * 0.8 + 0.2;
    let glint_share = glint * grazing * 0.46 * track.sun_dir.w * (1.0 - tunnel);
    let head_share = select(select(0.0, far_shine * 0.35, far_head), 1.0 - thinned * 0.35, is_top);
    // A thread of sky light stays on the crown whatever the angle, as it does on any polished rail.
    let sheen = track.horizon_sun.rgb * ((1.0 - smoothstep(6.0, 40.0, dist)) * 0.13 + 0.07) * (1.0 - tunnel);

    let lit = colour.rgb + hemi_lean + standing_light + arriving * (glint_share * head_share) + sheen * head_share;
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(
        pbr_input,
        vec4<f32>(lit, colour.a),
    );
    return out;
}
