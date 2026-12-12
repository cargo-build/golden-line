// The air between the lens and a point of the scene, in scene-linear light:
// what a distant thing fades into, and how much of its own light gets through.
// The fullscreen pass over the depth buffer (haze.wesl) reads it for every
// pixel, and the steam (smoke.wesl), which writes no depth, for each of its cards.

struct Air {
    eye: vec4<f32>,      // xyz: the lens in true world space, w: near plane
    right: vec4<f32>,    // xyz: camera axis, w: tangent of the half field, across
    up: vec4<f32>,       // xyz: camera axis, w: tangent of the half field, up
    forward: vec4<f32>,  // xyz: camera axis, w: how much air the shot sees
    sun: vec4<f32>,      // xyz: toward the true sun, w: glow strength
    glow: vec4<f32>,     // rgb: the glow colour
    fog_sun: vec4<f32>,  // rgb: air toward the sun, w: its density per metre
    fog_away: vec4<f32>, // rgb: air away from the sun, w: valley mist density
    valley: vec4<f32>,   // x: height the mist pools above, y: its falloff
    entrance: vec4<f32>, // xyz: spring at entry, w: arch radius
    exit: vec4<f32>,
};

const SUN_FLAT: vec2<f32> = vec2<f32>(0.6156615, 0.7880108);

/// The colour of the air looking along rd: what distant things fade into.
fn air_color(air: Air, rd: vec3<f32>) -> vec3<f32> {
    let flat = normalize(rd.xz + vec2<f32>(1e-5, 0.0));
    let toward = max(dot(flat, SUN_FLAT), 0.0);
    let base = mix(air.fog_away.rgb, air.fog_sun.rgb, pow(toward, 3.0));
    let mu = max(dot(rd, air.sun.xyz), 0.0);
    return base + air.glow.rgb * (pow(mu, 7.0) * 0.2 + pow(mu, 48.0) * 0.45) * air.sun.w;
}

/// Optical depth of the valley mist integrated analytically along the view ray.
fn valley_depth(air: Air, rd: vec3<f32>, dist: f32) -> f32 {
    let k = air.valley.y;
    let x = max(k * rd.y * dist, -40.0);
    let flat = abs(x) < 1e-3;
    let safe_x = select(1.0, x, !flat);
    let factor = select(1.0 - x * 0.5, (1.0 - exp(-safe_x)) / safe_x, !flat);
    let at_eye = exp(min(-k * (air.eye.y - air.valley.x), 2.2));
    return air.fog_away.w * at_eye * dist * factor;
}

// Outside air only veils the first few metres inside a portal. A ray
// crossing the hill above or beside the opening still sees normal air.
fn outside(air: Air, rd: vec3<f32>, dist: f32) -> f32 {
    let eye = air.eye.xyz;
    if air.exit.w == 0.0 || abs(rd.z) < 1e-5 { return 1.0; }
    let z = eye.z + dist*rd.z;
    if z < air.entrance.z || z > air.exit.z { return 1.0; }
    if eye.z >= air.entrance.z && eye.z <= air.exit.z {
        return select(1.0,0.0,air.forward.w < 0.999);
    }
    let aperture = select(air.entrance,air.exit,eye.z > air.exit.z);
    let uv = eye.xy + rd.xy*((aperture.z-eye.z)/rd.z) - aperture.xy;
    let radius = length(vec2<f32>(uv.x,max(0.0,uv.y)));
    if radius > aperture.w+0.04 || uv.y < -4.1 { return 1.0; }
    return 0.4*(1.0-smoothstep(0.6,6.5,abs(aperture.z-z)));
}

/// Optical depth of the air along `dist` metres of `rd`, the valley mist included.
fn air_depth(air: Air, rd: vec3<f32>, dist: f32) -> f32 {
    // Nothing happens in the first stretch, so near subjects keep their full contrast.
    let clear = max(dist - 35.0, 0.0);
    let depth = air.fog_sun.w * clear + valley_depth(air, rd, dist) * smoothstep(20.0, 220.0, dist);
    return depth * outside(air,rd,dist);
}

/// How much of a point's own light gets through that air, channel by channel.
fn air_through(air: Air, depth: f32) -> vec3<f32> {
    return exp(-vec3<f32>(0.9, 1.0, 1.16) * (depth * air.forward.w));
}

/// A point's colour as the lens sees it, `dist` metres away along `rd`.
fn veiled(air: Air, rd: vec3<f32>, dist: f32, colour: vec3<f32>) -> vec3<f32> {
    let through = air_through(air, air_depth(air, rd, dist));
    return colour * through + air_color(air, rd) * (1.0 - through);
}

/// The air a card of steam hangs in: in `rgb` the colour it fades into, in `a`
/// how much of its light gets through, the mean over the channels.
fn air_along(air: Air, rd: vec3<f32>, dist: f32) -> vec4<f32> {
    let through = air_through(air, air_depth(air, rd, dist));
    return vec4<f32>(air_color(air, rd), dot(through, vec3<f32>(1.0 / 3.0)));
}
