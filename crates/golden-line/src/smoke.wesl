// Steam lighting uses the entire plume along each view ray.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::prepass::utils::prepass_depth;
import golden_line::aerial;

const ATLAS_COLS: f32 = 4.0;
/// The lobes fill the middle of each tile.
const TILE_CROP: f32 = 0.84;
const FIELD_RANGE: f32 = 6.0;

struct Smoke {
    cam_right: vec4<f32>, // xyz: the lens' right axis
    cam_up: vec4<f32>,    // xyz: its up axis
    light: vec4<f32>,     // xyz: toward the key light; w: the big chase view's heft, 0 .. 1
    sun: vec4<f32>,       // rgb: direct radiance on a fully lit face
    rim: vec4<f32>,       // rgb: forward scatter through the thin silhouette
    core: vec4<f32>,      // rgb: multiplier for the thick heart seen against the sun
    belly: vec4<f32>,     // rgb: multiplier for the underside
    sky: vec4<f32>,       // rgb: fill from above
    side: vec4<f32>,      // rgb: fill from the horizon
    ground: vec4<f32>,    // rgb: bounce from the land below
    glow: vec4<f32>,      // rgb: the firebox and the headlamp
    portal: vec4<f32>,    // rgb: daylight from a tunnel mouth ahead
    ahead: vec4<f32>,     // xyz: which way that mouth lies
    air: aerial::Air,     // the air between the lens and a card
    screen: vec4<f32>,    // xy: sun in screen UV, z: aspect
    drift: vec4<f32>,
    broad: vec4<f32>,
};

/// One puff as the card draws it: the reference's five instance buffers, and its unthinned self.
struct Sprite {
    place: vec4<f32>,  // centre in render space, radius
    sprite: vec4<f32>, // rotation, atlas cell (negative: the mirrored copy of -(cell + 1)), alpha, erosion
    light: vec4<f32>,  // sun on it, sky openness, tunnel light, warm glow
    shape: vec4<f32>,  // stretch direction on screen xy, stretch amount, the land's sun in its whole part and soot in its fraction
    across: vec4<f32>, // where it sits across the tube of the plume xyz, break-up
};

@group(3) @binding(0) var<uniform> smoke: Smoke;
@group(3) @binding(1) var atlas_a: texture_2d<f32>;
@group(3) @binding(2) var atlas_a_sampler: sampler;
@group(3) @binding(3) var atlas_b: texture_2d<f32>;
@group(3) @binding(4) var atlas_b_sampler: sampler;
@group(3) @binding(5) var<storage, read> sprites: array<Sprite>;
@group(3) @binding(6) var plume_field: texture_2d<f32>;
@group(3) @binding(7) var field_sampler: sampler;
@group(3) @binding(8) var noise_map: texture_3d<f32>;
@group(3) @binding(9) var noise_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    // The key light and the zenith, in the turned frame of this card.
    @location(1) sun_dir: vec3<f32>,
    @location(2) up_dir: vec3<f32>,
    // Forward scattering: the phase, and how directly the lens looks into the sun.
    @location(3) phase: vec2<f32>,
    // Where on the tile, the atlas cell, and the erosion.
    @location(4) card: vec4<f32>,
    // Alpha, softness, soot, and how much of the low sun the land lets through.
    @location(5) param: vec4<f32>,
    @location(6) light: vec4<f32>,
    @location(7) across: vec4<f32>,
    // Where on the card, in screen axes.
    @location(8) disc: vec2<f32>,
    // The air between the lens and this card: its colour, and how much of the card gets through.
    @location(9) air: vec4<f32>,
};

/// A world direction in the (turned, maybe mirrored) frame of this card.
fn to_card(
    dir: vec3<f32>,
    right: vec3<f32>,
    up: vec3<f32>,
    to_cam: vec3<f32>,
    cs: f32,
    sn: f32,
    flip: f32,
) -> vec3<f32> {
    let sx = dot(dir, right);
    let sy = dot(dir, up);
    return vec3<f32>((sx * cs + sy * sn) * flip, sy * cs - sx * sn, dot(dir, to_cam));
}


/// Forward scattering through the puff: how much light comes straight back out
/// toward the lens, the more so the more directly it looks into the light.
fn through_the_puff(cos_view: f32, g: f32) -> f32 {
    return (1.0 - g * g) / pow(max(1.0 + g * g - cos_view * (2.0 * g), 0.05), 1.5);
}

@vertex
fn vertex(@location(0) corner: vec3<f32>) -> VertexOutput {
    let sprite = sprites[u32(corner.z)];
    let radius = sprite.place.w;
    let centre = sprite.place.xyz;
    let cs = cos(sprite.sprite.x);
    let sn = sin(sprite.sprite.x);
    let turned = vec2<f32>(corner.x * cs - corner.y * sn, corner.x * sn + corner.y * cs);
    // Drawn out along the streak of the jet.
    let stretched = turned + sprite.shape.xy * dot(turned, sprite.shape.xy) * sprite.shape.z;
    let world = centre
        + smoke.cam_right.xyz * (stretched.x * radius)
        + smoke.cam_up.xyz * (stretched.y * radius);

    let mirrored = sprite.sprite.y < 0.0;
    let flip = select(1.0, -1.0, mirrored);
    let to_cam = normalize(view.world_position - centre);
    let sun_dir = normalize(to_card(smoke.light.xyz, smoke.cam_right.xyz, smoke.cam_up.xyz, to_cam, cs, sn, flip));
    let up_dir = normalize(to_card(vec3<f32>(0.0, 1.0, 0.0), smoke.cam_right.xyz, smoke.cam_up.xyz, to_cam, cs, sn, flip));
    let cos_view = dot(-to_cam, smoke.light.xyz);
    let crop = TILE_CROP * 0.5;
    let to_point = centre - view.world_position;
    let dist = length(to_point);


    var out: VertexOutput;
    out.position = view.clip_from_world * vec4<f32>(world, 1.0);
    out.world = world;
    out.sun_dir = sun_dir;
    out.up_dir = up_dir;
    out.phase = vec2<f32>(through_the_puff(cos_view, 0.55), smoothstep(0.1, 0.95, cos_view));
    out.card = vec4<f32>(corner.x * flip * crop + 0.5, corner.y * crop + 0.5, select(sprite.sprite.y, -sprite.sprite.y - 1.0, mirrored), sprite.sprite.w);
    out.param = vec4<f32>(sprite.sprite.z, clamp(radius * 0.5, 0.1, 2.4), fract(sprite.shape.w) / 0.96, floor(sprite.shape.w) / 31.0);
    out.light = sprite.light;
    out.across = sprite.across;
    out.disc = turned;
    // A card centred on the lens sees no fragments; only its air must stay finite.
    let sight = select(vec3<f32>(0.0, 0.0, 1.0), to_point / dist, dist > 0.0);
    out.air = aerial::air_along(smoke.air, sight, dist);
    return out;
}

/// Six-way lookup: light arriving from direction d (card space).
fn six_way(a: vec4<f32>, b: vec4<f32>, d: vec3<f32>, scale: f32) -> f32 {
    let d2 = d * d;
    let lit = select(a.b, a.r, d.x > 0.0) * d2.x + select(a.a, a.g, d.y > 0.0) * d2.y + select(b.g, b.r, d.z > 0.0) * d2.z;
    return saturate(lit * scale);
}

fn field_at(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(plume_field, field_sampler, uv, 0.0).r * FIELD_RANGE;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // ---------------------------------------------------------------- shape
    let erosion = in.card.w;
    let break_up = in.across.w;
    // Each period divides the floating origin step, including the stretched
    // volume that pulls the grain into the slipstream.
    let mid_uv = in.world * (1.0 / 16.0) + smoke.drift.xyz;
    let fine_uv = in.world * 0.25 + smoke.drift.xyz * 3.0;
    let nz = textureSample(noise_map, noise_sampler, mid_uv);
    let fine = textureSample(noise_map, noise_sampler, fine_uv);
    let broad = textureSample(noise_map, noise_sampler, in.world * (1.0 / 32.0) + smoke.broad.xyz);
    let drawn = textureSample(noise_map, noise_sampler, in.world * vec3<f32>(0.25, 0.25, 0.125) + smoke.drift.xyz * 2.0);
    let warp = (nz.rb - 0.5) * (erosion * 0.07 + 0.062) + (fine.rg - 0.5) * (erosion * 0.06 + 0.02);
    let local = clamp(in.card.xy + warp, vec2<f32>(0.006), vec2<f32>(0.994));
    let cell = floor(in.card.z + 0.5);
    let tile = vec2<f32>(cell % ATLAS_COLS, floor(cell / ATLAS_COLS));
    let atlas_uv = (local + tile) / ATLAS_COLS;
    // Old steam is soft and diffuse: lean on smaller mips as it erodes.
    let soften = erosion * erosion * 1.25 - 0.32;
    let lm_a = textureSampleBias(atlas_a, atlas_a_sampler, atlas_uv, soften);
    let lm_b = textureSampleBias(atlas_b, atlas_b_sampler, atlas_uv, soften);
    let coverage = lm_b.b;
    let inv = 1.0 / max(coverage, 0.004);
    // The same card blurred right down: its own round shading, subtracted away below.
    let low_a = textureSampleLevel(atlas_a, atlas_a_sampler, atlas_uv, 4.2);
    let low_b = textureSampleLevel(atlas_b, atlas_b_sampler, atlas_uv, 4.2);
    let inv_low = 1.0 / max(low_b.b, 0.02);

    let lumps = nz.g * 0.42 + nz.b * 0.2 + fine.g * 0.38;
    let bite = saturate((0.52 - lumps) * 1.9 + 0.5);
    let gap = saturate((0.6 - (broad.r * 0.72 + nz.r * 0.28)) * 3.8) * break_up;
    let fray = saturate(0.58 - (fine.g * 0.55 + fine.b * 0.45)) * (1.0 - coverage) * (erosion * 1.1 + 0.8);
    let cut = min(erosion * bite * 1.22 + gap * (0.95 - fine.g * 0.55) + fray, 0.985);
    let torn = saturate((coverage - cut) / max(1.0 - cut * 0.86, 0.12));
    // Young steam keeps a firm lumpy outline; as it ages the low end is cut
    // harder, so a fading puff dies away instead of ending on the edge of its card.
    let plate = smoothstep(erosion * 0.13 + 0.025, mix(0.74, 1.0, erosion), torn);
    // A thinning puff loses its outline: it dies away softly toward its rim.
    let feather = 1.0 - smoothstep(0.3, 1.0, length(in.disc));
    let grain = drawn.r * 0.46 + fine.g * 0.3 + nz.r * 0.24;
    let strands = smoothstep(0.33, 0.7, grain);
    let crisp = plate
        * mix(1.0, min(strands * 1.4, 1.12), break_up * 0.92)
        * mix(1.0, min(feather * 1.45, 1.0), break_up * 0.9);

    // ---------------------------------------------------------------- light
    // With the sun behind the lens the view-side map is flat, so lean the key
    // toward the flank and the top: front-lit steam keeps its rounded billows.
    let key_dir = normalize(vec3<f32>(
        in.sun_dir.x,
        in.sun_dir.y + max(in.sun_dir.z, 0.0) * 0.3,
        in.sun_dir.z - max(in.sun_dir.z, 0.0) * 0.55,
    ));
    let sun_card = six_way(lm_a, lm_b, key_dir, inv);
    let detail = clamp(sun_card - six_way(low_a, low_b, key_dir, inv_low), -0.4, 0.4);
    let up_card = six_way(lm_a, lm_b, in.up_dir, inv);
    let down_card = six_way(lm_a, lm_b, -in.up_dir, inv);
    let back = saturate(lm_b.g * inv);
    let thickness = lm_b.a;
    // The view-side map minus its own average: creases between billows.
    let front = saturate(lm_b.r * inv);
    let creases = clamp((front - saturate(low_b.r * inv_low)) * 1.5 + 1.0, 0.62, 1.24);

    // The normal of the whole plume at this point, roughened by the card's own roundness.
    let disc = in.disc * 0.9;
    let dome = sqrt(max(1.0 - dot(disc, disc), 0.1));
    let card_normal = normalize(
        smoke.cam_right.xyz * disc.x + smoke.cam_up.xyz * disc.y + normalize(view.world_position - in.world) * dome,
    );
    // The two can cancel to nothing at some pixel, so no bare normalize() here (it would give NaN).
    let lean = in.across.xyz * 1.3 + card_normal * 0.62 + vec3<f32>(0.0, 0.05, 0.0);
    let body = lean / max(length(lean), 0.001);

    let uv = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let seen = textureSampleLevel(plume_field, field_sampler, uv, 0.0);
    let bulk = seen.r * FIELD_RANGE * (nz.r * 0.30 + fine.g * 0.15 + 0.78);
    let along = seen.r * FIELD_RANGE * (nz.r * 0.90 + fine.g * 0.45 + 0.34);
    let aspect = vec2<f32>(smoke.screen.z, 1.0);
    let away = (smoke.screen.xy - uv) * aspect;
    let toward = away / max(length(away), 0.08) / aspect;
    let between = field_at(uv + toward * 0.022) * 0.55 + field_at(uv + toward * 0.058) * 0.45;
    let above = field_at(uv - vec2<f32>(0.0, 0.03)) * 0.5 + field_at(uv - vec2<f32>(0.0, 0.075)) * 0.5;
    let lining = exp(between * -0.85);
    let under = 1.0 - exp(above * -0.62);
    let seen_lit = seen.g;
    let seen_belly = seen.b;

    let daylight = in.light.z;
    let open = in.light.y;
    let soot = in.param.z;
    // Self-shadow: mostly the value the eye sees across the plume here, a little
    // of the card's own. Where the plume is thin, light gets right through it.
    let shadow = max(mix(in.light.x, seen_lit, 0.6), (1.0 - smoothstep(0.15, 1.5, bulk)) * 0.58);

    // The broad key stands a little higher than the true sun: the sky round a low
    // sun lights the crown too, a lit top and a shaded underside.
    let key_body = normalize(smoke.light.xyz + vec3<f32>(0.0, 0.55, 0.0));
    let wrapped = saturate(dot(body, key_body) * 0.56 + 0.44);
    let heft = smoke.light.w;
    let farther = textureSample(noise_map, noise_sampler, mid_uv + smoke.light.xyz * (0.75 / 16.0)).g;
    let nearer = textureSample(noise_map, noise_sampler, fine_uv + smoke.light.xyz * 0.05).g;
    let relief = clamp((nz.g - farther) * 1.5 + (fine.g - nearer) * 0.9, -0.42, 0.42) * (heft * 0.35 + 1.0);
    let cleft = saturate((0.5 - (nz.g * 0.62 + fine.g * 0.38)) * 1.6) * (heft * 0.6 + 1.0);
    let key = (pow(wrapped, 1.7) * 0.96 + sun_card * 0.22) * clamp(detail * 1.5 + relief * 1.25 + 1.0, 0.42, 1.6);
    let direct = smoke.sun.rgb * (key * shadow);

    let crown = saturate(body.y * 0.5 + 0.5);
    let fill = (smoke.sky.rgb * (crown * crown * 0.72 + up_card * 0.24 + 0.12)
        + smoke.side.rgb * (front * 0.2 + 0.4)
        + smoke.ground.rgb * (saturate(-body.y) * 0.7 + 0.2))
        * (open * mix(0.74, 1.0, shadow));

    // Against the sun the deep part of the plume is darker than the sky, and warm.
    let against = in.phase.y;
    let deep = smoothstep(0.3, 3.4, along) * (1.0 - lining * 0.7) * (smoothstep(0.1, 1.9, between) * 0.55 + 0.45);
    let heart = mix(vec3<f32>(1.0), smoke.core.rgb, deep * against * (1.0 - break_up * 0.3));

    // Warm grey underside: the belly sees the land and the shaded roofs, not the sky.
    let belly = saturate(-body.y * (heft * 0.55 + 0.8) + (0.86 - seen_belly) * 0.7 + under * 0.72 + heft * 0.1 - 0.04);
    let albedo = mix(vec3<f32>(0.93, 0.93, 0.935), vec3<f32>(0.4, 0.36, 0.34), soot)
        * mix(vec3<f32>(1.0), smoke.belly.rgb, belly);

    // Forward scatter: only where the plume as a whole is thin, its outer edge and its wisps.
    // It passes through the steam, so only the land can block it, not the plume's own self-shadow.
    let edge = 1.0 - smoothstep(0.08, 1.35, bulk);
    let sun_reach = in.param.w * 0.8 + 0.2;
    // Confined to the thin parts of the card, so that a thin lobe glows in a lining and never as a pane.
    let thin_part = 1.0 - coverage * 0.68;
    let rim = smoke.rim.rgb * against
        * (edge * (back * 0.85 + 0.3) * (in.phase.x * 0.1 + 0.82) * (lining * 0.85 + 0.28)
            + exp(bulk * -1.1) * 0.07
            + lining * lining * back * (edge * 0.8 + 0.2) * 0.22)
        * (thin_part * 0.4 + 0.62)
        * saturate(relief * 0.9 + 0.92)
        * (drawn.r * 0.9 + 0.55)
        * sun_reach;

    // In a tunnel the light that matters comes in at the mouth ahead and shines through the thin edges.
    let into_mouth = smoothstep(0.45, 0.97, dot(normalize(in.world - view.world_position), smoke.ahead.xyz));
    let mouth = smoke.portal.rgb * (into_mouth * 0.85 + 0.15) * (edge * 0.7 + 0.15)
        * (1.0 - coverage * 0.82) * (back * 0.7 + 0.3) * max(1.0 - soot * 1.1, 0.0);

    let sunlit = daylight * daylight;
    // Deep in the heart seen against the sun the cards' own creases are mostly quietened.
    let quiet = deep * against * 0.5;
    // In a bore the only fill is what drifts in from the mouth: dim and blue-grey, never warm.
    let bore_fill = mix(vec3<f32>(0.55, 0.74, 1.06), vec3<f32>(1.0), daylight);
    let reflected = fill * bore_fill * (daylight * 0.86 + 0.14)
        * ((relief * 0.55 - cleft * 0.26) * (1.0 - shadow) + 1.0);
    let lit = albedo * (direct * sunlit * (lining * 0.3 + 0.8) + reflected)
        * heart * mix(vec3<f32>(creases), vec3<f32>(1.0), quiet) * (relief * 0.26 - cleft * 0.15 + 1.03)
        + rim * sunlit * (1.0 - soot * 0.5)
        + mouth
        + smoke.glow.rgb * in.light.w * (down_card * 0.75 + 0.25)
        // A touch of light bounced about inside thick steam, so lit cores never look chalky-flat.
        + smoke.sun.rgb * (thickness * 0.03) * shadow * sunlit;
    let mottle = ((drawn.r - 0.5) * 0.3 + (fine.b - 0.5) * 0.2) * break_up + 1.0;
    let hazed = mix(in.air.rgb, lit * mottle, in.air.a);

    // ---------------------------------------------------------------- fading
    // Never right against the lens.
    let distance_z = -(view.view_from_world * vec4<f32>(in.world, 1.0)).z;
    var soft = 1.0;
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(in.position, 0u);
        let surface = view.clip_from_view[3][2] / max(depth, 1e-8);
        soft = saturate((surface - distance_z) / in.param.y);
    }
    let near_cut = smoothstep(0.5, 3.2, distance_z);
    // Out of the daylight, in a bore, the card also dies away softly toward its rim, into haze.
    let haze = mix(1.0, min(feather * 1.35, 1.0), (1.0 - daylight) * 0.85);
    let weave = saturate((fine.b - 0.5) * break_up * 1.5 + 1.0);
    let density = saturate(crisp * weave) * in.param.x * haze;
    // As it breaks up, half-transparent areas are pushed one way or the other: into steam or into sky.
    let resolved = mix(density, smoothstep(0.07, 0.78, density), break_up * 0.85);
    // Where the plume lies thick, no card may open a pale window through it.
    let inner = smoothstep(0.5, 1.9, bulk) * (1.0 - break_up * 0.55);
    let alpha = (resolved + resolved * (1.0 - resolved) * (inner * 1.15)) * near_cut * soft;
    if alpha < 0.004 {
        discard;
    }
    return vec4<f32>(hazed, alpha);
}
