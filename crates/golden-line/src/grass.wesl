// Wheat, grass and wildflowers around the camera, a port of the reference's
// BladeMaterial. Each instance is one clump of ribbons turned toward the lens
// in the vertex stage, never letting a blade fall below about one pixel. The
// instance matrix is also the clump's record: its columns carry the field
// (kind and tint), the clump's height, its random stream and its verge share.
// Lighting is Lambert, a shadowed transmission term and an analytic stand-in
// for the sky's ambient light; the train's shadow is cast analytically.

import bevy_pbr::render::forward_io::{FragmentOutput, Vertex, VertexOutput};
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct GrassUniforms {
    wind: vec4<f32>,     // xy: wind direction, z: half a pixel at one metre, w: strength
    frame: vec4<f32>,    // x: time, y: render origin, z: kind (wheat, grass, flower), w: ring
    sun_dir: vec4<f32>,  // xyz: toward the sun, w: sun visible
    sun: vec4<f32>,      // rgb: sun colour, w: intensity
    sky: vec4<f32>,      // rgb: mid sky, w: hemisphere intensity
    hemi: vec4<f32>,     // rgb: hemisphere sky, w: ground fill
    ground: vec4<f32>,   // rgb: hemisphere ground, w: lamps
    horizon: vec4<f32>,  // rgb: horizon toward the sun, w: glow strength
    bounce: vec4<f32>,   // rgb: warm bounce of the sunlit country
    columns: array<vec4<f32>, 14>, // the train: centre and heading, then rail level, half length, half width, height
};

@group(3) @binding(0) var<uniform> grass: GrassUniforms;
@group(3) @binding(1) var noise_tex: texture_2d<f32>;
@group(3) @binding(2) var noise_sampler: sampler;
@group(3) @binding(3) var atlas_tex: texture_2d<f32>;
@group(3) @binding(4) var atlas_sampler: sampler;

const SUN_FLAT: vec2<f32> = vec2<f32>(0.6156615, 0.7880108);
// The centre of the atlas's solid cell: anything sampled elsewhere is a head.
const SOLID_CENTRE: vec2<f32> = vec2<f32>(0.5625, 0.4375);

fn noise_at(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(noise_tex, noise_sampler, p, 0.0);
}

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(input.instance_index);
    let base = world_from_local[3].xyz;
    let col0 = world_from_local[0].xyz;
    // The x column is the field (kind and tint), turned by the clump's lean.
    let len0 = max(length(col0), 1e-6);
    let roll = asin(clamp(col0.y / len0, -1.0, 1.0));
    let sx = len0 / max(cos(roll), 0.5);
    let field = round((sx - 1.0) * 524288.0);
    let kind = floor(field / 4096.0);
    let field_tint = (field - kind * 4096.0) / 4095.0;
    // The y column is the clump's random stream and the z column its height.
    let rnd = clamp(length(world_from_local[1].xyz) - 1.0, 0.0, 0.999999);
    let height = length(world_from_local[2].xyz);
    // The yaw and the lean carry the ground's albedo and the verge share.
    let yaw = atan2(-col0.z, col0.x);
    let a = round(yaw * 10430.378);
    let ar = floor(a / 256.0);
    let rest = a - ar * 256.0;
    let verge = floor(rest / 4.0) / 63.0;
    let b_high = (rest - floor(rest / 4.0) * 4.0) / 2.0;
    let c = round((roll / 0.06 + 0.5) * 32768.0);
    let ag = floor(c / 128.0);
    let ground_col = vec3<f32>(ar, ag, b_high * 128.0 + (c - ag * 128.0)) / 255.0;
    let ring = grass.frame.w;
    let cs = cos(yaw);
    let sn = sin(yaw);

    let is_wheat = grass.frame.z < 0.5;
    let is_flower = grass.frame.z > 1.5;
    let blade = input.color;
    let t = input.position.y;
    let part = blade.z;
    let blade_rnd = fract(blade.w * 7.13 + rnd * 3.7);
    let spread = fract(rnd * 5.77) * 0.28 + 0.88;
    let local = input.position.xz * spread;
    var world = base + vec3<f32>(local.x * cs + local.y * sn, t * height, local.y * cs - local.x * sn);

    // Grass clumps lean and splay each their own way; standing wheat stays upright.
    if !is_wheat && !is_flower {
        let heel = fract(rnd * 29.17) * 6.2832;
        let slump = pow(fract(rnd * 43.7), 2.0) * 0.55 * height * t * t;
        world.x += cos(heel) * slump;
        world.z += sin(heel) * slump;
    }

    // Wind: gusts roll across the crop in waves; each stalk adds its own quick flutter.
    let true_xz = world.xz + vec2<f32>(0.0, grass.frame.y);
    let drift = grass.wind.xy * grass.frame.x;
    let gust = clamp((noise_at((true_xz - drift * 5.2) / 128.0).g * 0.72
        + noise_at((true_xz - drift * 7.4) / 32.0 + vec2<f32>(0.37, 0.61)).g * 0.28 - 0.34) * 2.6, 0.0, 1.0);
    let broad = noise_at(true_xz / 64.0 + vec2<f32>(0.19, 0.53));
    let wave = sin(dot(world.xz, grass.wind.xy) * 0.42 - grass.frame.x * 2.5 + broad.r * 7.0) * 0.5 + 0.5;
    let press = gust * (wave * 0.7 + 0.5);
    let bend = (press * 0.26 + 0.035) * height * grass.wind.w * t * t;
    let flutter = sin(grass.frame.x * 4.4 + blade_rnd * 31.0 + t * 2.2) * 0.016 * (gust + 0.35) * t * t;
    world.x += grass.wind.x * bend - grass.wind.y * flutter;
    world.z += grass.wind.y * bend + grass.wind.x * flutter;
    world.y -= bend * bend * 0.55 / max(height, 0.12);

    // Turn ribbons to the camera, never letting a blade fall below about one pixel.
    let to_cam = view.world_position.xyz - world;
    let cam_dist = max(length(to_cam), 0.05);
    let v = to_cam / cam_dist;
    let min_half = cam_dist * grass.wind.z;
    let is_head = part > 1.5 && part < 2.5;
    let is_card = part > 2.5;
    let tan_turned = vec3<f32>(
        input.normal.x * cs + input.normal.z * sn,
        input.normal.y,
        input.normal.z * cs - input.normal.x * sn,
    );
    let along = normalize(tan_turned + vec3<f32>(0.0, 1e-4, 0.0));
    let side_raw = cross(along, v);
    let side = side_raw / max(length(side_raw), 0.05);
    // A far card keeps some turn of its own, so a clump's cards do not lie flat on one another.
    let own3 = fract(blade_rnd * 23.7) * 6.2832;
    let own_dir = vec3<f32>(cos(own3), 0.0, sin(own3));
    let card_side = normalize(mix(
        side,
        own_dir * select(-1.0, 1.0, dot(own_dir, side) < 0.0),
        0.55,
    ));
    let half_width = abs(blade.x);
    let widened = select(max(half_width, min_half), half_width * max(1.0, min_half / 0.016), part > 0.5);
    // Flower heads: a billboard tipped to face the sky.
    let facing = normalize(v + vec3<f32>(0.0, 1.25, 0.0));
    let hx = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), facing) + vec3<f32>(1e-4, 0.0, 0.0));
    let hy = cross(facing, hx);
    let grow = max(1.0, min_half / 0.012);
    let head_offset = (hx * input.normal.x + hy * input.normal.y) * grow;
    world += select(
        select(side, card_side, is_card) * sign(blade.x) * widened,
        head_offset,
        is_head,
    );

    // ---- colour, root dark to tip bright
    let lamps = grass.ground.w;
    let tone = (blade_rnd * 0.42 + 0.8)
        * (fract(rnd * 11.3) * select(0.24, 0.46, is_wheat) + select(0.88, 0.74, is_wheat));
    // The terrain's own broad drifts of tone, so the crop and the bare ground agree.
    let n256 = noise_at(true_xz / 256.0).r;
    let n32 = noise_at(true_xz / 32.0).g;
    var drifts = (n256 - 0.5) * 0.42 + 1.0;
    drifts *= (n32 - 0.5) * 0.36 + 1.0;
    let dry_patch = noise_at(true_xz / 64.0 + vec2<f32>(0.81, 0.27)).g;
    let thick = noise_at(true_xz / 8.0 + vec2<f32>(0.13, 0.67)).g;
    let stand = select(dry_patch, thick, is_wheat);
    var colour = vec3<f32>(0.0);
    if is_wheat {
        let pale = smoothstep(0.4, 0.95, field_tint);
        let straw = mix(vec3<f32>(0.092, 0.052, 0.009), vec3<f32>(0.125, 0.074, 0.015), pale);
        let upper = mix(vec3<f32>(0.235, 0.128, 0.021), vec3<f32>(0.31, 0.188, 0.04), pale);
        let ear = mix(vec3<f32>(0.39, 0.212, 0.033), vec3<f32>(0.49, 0.305, 0.07), pale);
        // Ripeness differs across a field: a few greener stalks among the gold.
        let unripe = smoothstep(0.84, 1.0, blade_rnd);
        colour = mix(vec3<f32>(0.016, 0.01, 0.0025), straw, smoothstep(0.04, 0.46, t));
        colour = mix(colour, upper, smoothstep(0.46, 0.92, t));
        if ring > 1.5 {
            colour = mix(colour, ear, smoothstep(0.6, 0.86, t));
        } else {
            colour = select(
                colour,
                ear * (smoothstep(0.66, 1.12, t) * 0.46 + 0.66) * (1.0 - lamps * 0.42),
                part > 0.5 && part < 1.5,
            );
        }
        colour = mix(colour, colour * vec3<f32>(0.72, 0.9, 0.6), unripe);
        colour *= tone * ((wave - 0.5) * gust * smoothstep(0.4, 1.0, t) * 0.55 + 1.0);
        // Crop: thick and thin places a few metres across.
        colour *= smoothstep(0.3, 0.72, stand) * 0.5 + 0.74;
    } else {
        // Turf: broad dry patches.
        let dryness = clamp(
            (stand - 0.5) * 3.3 + verge * 0.42
                + select(0.0, 0.5, kind > 3.5 && kind < 4.5)
                + select(0.22, -0.12, kind > 0.5 && kind < 1.5)
                + (blade_rnd - 0.5) * 1.15 - select(0.0, 1.0, kind > 4.5),
            0.0, 1.0,
        );
        let green = mix(vec3<f32>(0.016, 0.028, 0.0042), vec3<f32>(0.125, 0.19, 0.03), smoothstep(0.02, 0.9, t));
        let olive = mix(vec3<f32>(0.034, 0.031, 0.006), vec3<f32>(0.29, 0.245, 0.048), smoothstep(0.02, 0.9, t));
        let dry = mix(vec3<f32>(0.075, 0.046, 0.012), vec3<f32>(0.58, 0.41, 0.135), smoothstep(0.0, 0.86, t));
        colour = mix(green, olive, smoothstep(0.1, 0.52, dryness));
        colour = mix(colour, dry, smoothstep(0.52, 0.9, dryness));
        // Take the hue of the land underneath: heath stays brown, meadow stays olive.
        colour = mix(colour, ground_col * (smoothstep(0.0, 0.9, t) * 1.5 + 0.25), select(0.24, 0.42, kind > 0.5 && kind < 1.5));
        let head_colour = mix(vec3<f32>(0.52, 0.36, 0.13), vec3<f32>(0.24, 0.11, 0.05), step(0.72, blade_rnd));
        colour = select(colour, head_colour, part > 0.5 && part < 1.5 && !is_flower);
        if is_flower {
            colour = mix(vec3<f32>(0.02, 0.035, 0.005), vec3<f32>(0.11, 0.165, 0.028), t) * tone;
        }
    }
    colour *= drifts * 0.65 + 0.35;
    if ring > 1.5 {
        colour *= 0.86;
    }
    // Cut stubble is nearly the colour of its field, with only a little relief of its own.
    colour = mix(colour, ground_col * drifts * (t * 0.75 + 0.5), select(0.0, 0.6, kind > 1.5 && kind < 2.5 && !is_flower));
    // Far away the blades melt into the colour of the ground they stand on, so no ring edge shows.
    var melt = smoothstep(34.0, 122.0, cam_dist);
    // Looking down on turf, each blade is a thin stroke over the soil: blend those into it much sooner.
    if !is_wheat {
        let look_down = smoothstep(0.1, 0.45, v.y) * smoothstep(14.0, 34.0, cam_dist);
        melt = max(melt, look_down * 0.82);
    }
    colour = mix(colour, ground_col * drifts * (t * 0.46 + select(0.62, 0.74, !is_wheat)), melt * 0.92);
    // Looking toward the sun the lens sees the shaded sides and the dark foot of the crop; with the sun
    // behind, every stalk shows its lit face, so the shade all but goes and the ears are a paler gold.
    let against = smoothstep(-0.35, 0.55, dot(normalize(-to_cam.xz + vec2<f32>(1e-4, 0.0)), SUN_FLAT));
    if is_wheat {
        colour *= (1.0 - against) * 0.26 + 1.0;
    }

    // Light like a standing crop: mostly from above, leaning to catch the low sun.
    let jitter = vec3<f32>(blade_rnd - 0.5, 0.0, fract(blade_rnd * 13.7) - 0.5) * 0.55;
    let flat_view = vec3<f32>(v.x, 0.0, v.z);
    out.world_normal = normalize(
        vec3<f32>(0.0, 0.9, 0.0) + vec3<f32>(SUN_FLAT.x, 0.0, SUN_FLAT.y) * 0.55 + flat_view * 0.22 + jitter,
    );
    var uv = input.uv;
    if is_head && is_flower {
        uv.x += select(min(kind, 3.0), 1.0, kind > 3.5 && kind < 4.5) * 0.125;
    }
    out.color = vec4<f32>(colour, t);
    out.world_position = vec4<f32>(world, melt);
    out.uv = uv;
    out.position = position_world_to_clip(world);
    return out;
}

/// How much of the sun reaches a point: each vehicle is a slab, and a point is
/// in its shadow when its ray toward the sun crosses the slab's mid height
/// inside its footprint.
fn train_shadow(p: vec3<f32>) -> f32 {
    let sun = normalize(grass.sun_dir.xyz);
    let flat_len = max(length(sun.xz), 1e-4);
    let toward = sun.xz / flat_len;
    var lit = 1.0;
    for (var i = 0u; i < 7u; i = i + 1u) {
        let a = grass.columns[i * 2u];
        let b = grass.columns[i * 2u + 1u];
        let rise = b.x + b.w * 0.5 - p.y;
        if rise <= 0.0 {
            continue;
        }
        let run = rise * flat_len / max(sun.y, 0.02);
        let q = p.xz + toward * run - a.xy;
        let along = clamp(dot(q, a.zw), -b.y, b.y);
        let lateral = length(q - a.zw * along);
        let soft = 0.6 + run * 0.05;
        let cover = 1.0 - smoothstep(b.z - soft, b.z + soft, lateral);
        lit = min(lit, 1.0 - cover);
    }
    return lit;
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let atlas = textureSample(atlas_tex, atlas_sampler, in.uv);
    // The cut-out's edge softens over one pixel, then spreads over the samples.
    let coverage = clamp((atlas.a - 0.4) / max(fwidth(atlas.a), 0.03) + 0.5, 0.0, 1.0);
    if coverage <= 0.0 {
        discard;
    }
    let is_wheat = grass.frame.z < 0.5;
    let is_flower = grass.frame.z > 1.5;
    let is_head = distance(in.uv, SOLID_CENTRE) > 1e-4;
    let t = clamp(in.color.a, 0.0, 1.0);
    let melt = in.world_position.w;
    let own = 1.0 - melt * 0.86;
    let lamps = grass.ground.w;
    let ground_fill = grass.hemi.w;
    let sun_visible = grass.sun_dir.w;

    var surface = in.color.rgb * (atlas.r * 0.95 + 0.34);
    var glow = pow(t, 2.0) * select(0.5, 0.4, is_wheat);
    if is_head {
        if is_wheat {
            // Plump grain reads darker and browner; the fine awns stay pale straw.
            let grain = smoothstep(0.86, 0.98, atlas.g);
            surface *= mix(vec3<f32>(1.0), vec3<f32>(0.84, 0.76, 0.66), grain);
            // The whiskers carry the light; the plump grain between them lets far less through.
            let awn = smoothstep(0.62, 0.74, atlas.g) * (1.0 - smoothstep(0.86, 0.96, atlas.g));
            glow *= awn * 2.3 + 0.46;
        } else if is_flower {
            // 0 oxeye daisy, 1 hawkbit, 2 poppy, 3 scabious, 4 ragwort.
            let kind = floor(fract(noise_at(in.world_position.xz / 64.0 + vec2<f32>(0.43, 0.87)).g * 5.3) * 5.0);
            var petals = vec3<f32>(0.54, 0.33, 0.022);
            if kind < 0.5 {
                petals = vec3<f32>(0.54, 0.52, 0.44);
            } else if kind < 1.5 {
                petals = vec3<f32>(0.6, 0.38, 0.03);
            } else if kind < 2.5 {
                petals = vec3<f32>(0.3, 0.03, 0.012);
            } else if kind < 3.5 {
                petals = vec3<f32>(0.17, 0.11, 0.3);
            }
            // As the light goes, colour goes out of the petals first.
            let grey = vec3<f32>(dot(petals, vec3<f32>(0.3, 0.55, 0.15)));
            var petal = mix(petals, grey * vec3<f32>(0.92, 0.9, 1.05), lamps * 0.72);
            petal *= 0.97 * (1.0 - lamps * 0.62);
            let heart = vec3<f32>(0.62, 0.36, 0.015) * (atlas.r + 0.2);
            surface = mix(petal * (atlas.r * 0.75 + 0.35), heart, atlas.b);
        }
    }

    // A low sun barely reaches down into a standing crop: `deep` is the share that gets through.
    let n = normalize(in.world_normal);
    let sun = normalize(grass.sun_dir.xyz);
    let to_eye = normalize(view.world_position.xyz - in.world_position.xyz);
    let floor_ao = select(0.46, 0.28, is_wheat);
    let ao = mix(smoothstep(0.0, 0.75, t) * (1.0 - floor_ao) + floor_ao, 1.0, melt);
    let against = smoothstep(-0.35, 0.55, dot(normalize(-to_eye.xz + vec2<f32>(1e-4, 0.0)), SUN_FLAT));
    let in_crop = select(
        mix(smoothstep(0.05, 0.7, t) * 0.62 + 0.38, 1.0, melt),
        mix(smoothstep(0.3, 0.92, t) * 0.84 + 0.16, 0.86, melt),
        is_wheat,
    );
    let deep = mix(mix(in_crop * 0.4 + 0.66, in_crop, against), 1.0, lamps);
    let light = grass.sun.rgb * grass.sun.w * deep * train_shadow(in.world_position.xyz);

    let facing = clamp(dot(n, sun), 0.0, 1.0);
    // Looking toward the sun through the leaf, plus a soft wrap onto the side facing away from it.
    let through = pow(clamp(dot(to_eye, -sun), 0.0, 1.0), 3.0);
    let back = clamp(0.3 - 0.7 * dot(n, sun), 0.0, 1.0);
    let transmit = surface * vec3<f32>(1.35, 1.12, 0.5) * glow * own * (1.0 - lamps * 0.78);
    let bloom_dim = select(1.0, 0.25, is_flower && is_head);
    let into = pow(clamp(dot(-to_eye, sun), 0.0, 1.0), 4.0);
    // The lower the sun, the hotter the tips.
    let rim = surface * vec3<f32>(1.7, 1.28, 0.46) * (sun_visible * 0.2) * into * pow(t, 2.6)
        * select(0.4, 0.16, grass.frame.w > 1.5)
        * ((1.0 - smoothstep(0.03, 0.2, sun.y)) * 1.5 + 1.0) * own * bloom_dim;
    let direct = light * (facing * surface * 0.3183099 + transmit * (through + back * 0.24) + rim);

    // The sky over the crop, warmed by the light the sunlit crop all round throws back.
    let irradiance = mix(grass.ground.rgb, grass.hemi.rgb, 0.5 * n.y + 0.5) * grass.sky.w;
    let sky = (grass.sky.rgb * 0.5 + grass.horizon.rgb * (sun_visible * 0.1 + 0.1) + grass.bounce.rgb * 1.4)
        * ground_fill;
    let indirect = (irradiance * 0.3183099 * (ground_fill * 0.5 + 0.5) + sky) * surface * ao;
    let emissive = surface * mix(grass.sky.rgb, grass.horizon.rgb, sun_visible * 0.45) * 0.2
        * (t * 0.8 + 0.2) * bloom_dim * own * ground_fill;

    var out: FragmentOutput;
    out.color = vec4<f32>(direct + indirect + emissive, coverage);
    return out;
}
