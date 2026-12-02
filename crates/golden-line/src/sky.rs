//! Art-directed sky dome, sun, haze and ambient light, driven by the time-of-day
//! key track. Ported from the reference's atmosphere and lighting modules.

use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;

use crate::config::SUN_AZIMUTH;
use crate::core::{mix3, smoothstep};
use crate::mesh::MeshBuilder;
use crate::tod::Params;

const SKY_RADIUS: f32 = 9000.0;

#[derive(Resource)]
pub struct SkyHandles {
    pub dome: Handle<Mesh>,
}

#[derive(Resource)]
pub struct SkyState {
    pub last_t: f32,
    pub timer: f32,
}

#[derive(Component)]
pub struct SkyDome;

#[derive(Component)]
pub struct SunLight;

#[derive(Component)]
pub struct FillLight;

#[derive(Resource)]
pub struct SkyRefs {
    pub water: Handle<StandardMaterial>,
    pub lamp: Handle<StandardMaterial>,
    pub window: Handle<StandardMaterial>,
}

pub fn sun_direction(elevation_deg: f32) -> Vec3 {
    let el = elevation_deg.to_radians();
    Vec3::new(
        SUN_AZIMUTH.sin() * el.cos(),
        el.sin(),
        SUN_AZIMUTH.cos() * el.cos(),
    )
}

pub fn haze_color(dir: Vec3, p: &Params) -> [f32; 3] {
    let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
    let sun_flat = Vec3::new(SUN_AZIMUTH.sin(), 0.0, SUN_AZIMUTH.cos());
    let toward = flat.dot(sun_flat).max(0.0);
    let side = toward.powf(3.0);
    let base = mix3(p.fog_away, p.fog_sun, side);
    let mu = dir.dot(sun_direction(p.sun_elevation)).max(0.0);
    let glow = mu.powf(7.0) * 0.2 + mu.powf(48.0) * 0.45;
    [
        base[0] + p.sky_glow[0] * glow * p.glow,
        base[1] + p.sky_glow[1] * glow * p.glow,
        base[2] + p.sky_glow[2] * glow * p.glow,
    ]
}

#[allow(clippy::excessive_precision)]
pub fn sky_color(dir: Vec3, p: &Params) -> [f32; 3] {
    let el = dir.y;
    let up = el.max(0.0);
    let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
    let sun_flat = Vec3::new(SUN_AZIMUTH.sin(), 0.0, SUN_AZIMUTH.cos());
    let side = (flat.dot(sun_flat) * 0.5 + 0.5).max(0.0).powf(3.2);
    let horizon = mix3(p.sky_horizon_away, p.sky_horizon_sun, side);
    let mut col = mix3(horizon, p.sky_mid, smoothstep(0.0, 0.24, up));
    col = mix3(col, p.sky_zenith, smoothstep(0.03, 0.52, up));

    let sun = sun_direction(p.sun_elevation);
    let mu = dir.dot(sun).max(0.0);
    let glare = mu.powf(7.0) * 0.13 + mu.powf(34.0) * 0.34 + mu.powf(260.0) * 1.0;
    for c in 0..3 {
        col[c] += p.sky_glow[c] * glare * p.glow;
        col[c] += p.sky_glow[c] * (-17.0 * up).exp() * side * 0.14 * p.glow;
    }

    // Meet the haze exactly at the horizon, so land dissolves into sky.
    col = mix3(haze_color(dir, p), col, smoothstep(0.0, 0.22, up));
    if el < 0.0 {
        col = haze_color(dir, p);
    }

    // Sun disc: a white-hot core melting into a wide halo.
    let ang = (dir - sun).length();
    let sun_visible = ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0);
    let core = (-(ang * ang) / (0.0082 * 0.0082)).exp() * 24.0;
    let halo = (-ang / 0.019).exp() * 2.6 + (-ang / 0.075).exp() * 0.42;
    let tint = mix3(p.sun_color, [1.0, 0.93, 0.82], (-ang * 70.0).exp() * 0.55);
    let disc = (core + halo) * sun_visible * smoothstep(-0.004, 0.006, el);
    for c in 0..3 {
        col[c] += tint[c] * disc;
    }

    // A handful of stars once the sky is deep enough; cheap, deterministic.
    if p.stars > 0.05 && up > 0.06 {
        let cell = (dir * 380.0).floor();
        let h = ((cell.x * 12.9898 + cell.y * 78.233 + cell.z * 37.719).sin() * 43758.5453)
            .fract()
            .abs();
        if h > 0.9965 {
            let twinkle = 0.75;
            let star = h * twinkle * p.stars * smoothstep(0.06, 0.35, up) * 1.6;
            col[0] += 0.75 * star;
            col[1] += 0.82 * star;
            col[2] += 1.0 * star;
        }
    }
    col
}

pub fn build_sky_mesh(p: &Params) -> Mesh {
    let mut mb = MeshBuilder::with_capacity(2400);
    let rings = 44;
    let segments = 112;
    for r in 0..rings {
        let phi0 = r as f32 / rings as f32 * std::f32::consts::PI;
        let phi1 = (r + 1) as f32 / rings as f32 * std::f32::consts::PI;
        for s in 0..segments {
            let t0 = s as f32 / segments as f32 * std::f32::consts::TAU;
            let t1 = (s + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let point = |phi: f32, theta: f32| {
                let dir = Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin());
                (dir * SKY_RADIUS, sky_color(dir, p))
            };
            let (a, ca) = point(phi0, t0);
            let (b, cb) = point(phi0, t1);
            let (c, cc) = point(phi1, t1);
            let (d, cd) = point(phi1, t0);
            let ia = mb.vertex(a, Vec3::Y, ca);
            let ib = mb.vertex(b, Vec3::Y, cb);
            let ic = mb.vertex(c, Vec3::Y, cc);
            let id = mb.vertex(d, Vec3::Y, cd);
            mb.add_index_triangle(ia, ib, ic);
            mb.add_index_triangle(ia, ic, id);
        }
    }
    mb.build()
}

pub fn spawn_fill(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            DirectionalLight {
                illuminance: 4000.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_rotation(Quat::from_rotation_arc(
                Vec3::NEG_Z,
                Vec3::new(-0.5, -0.3, -0.8),
            )),
            FillLight,
        ))
        .id()
}

pub fn spawn_sun(commands: &mut Commands) -> Entity {
    let cascade = CascadeShadowConfigBuilder {
        first_cascade_far_bound: 17.0,
        maximum_distance: 650.0,
        num_cascades: 4,
        ..default()
    }
    .build();
    commands
        .spawn((
            DirectionalLight {
                illuminance: 48_000.0,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_rotation(Quat::from_rotation_arc(
                Vec3::NEG_Z,
                -Vec3::new(0.0, 0.2, 1.0),
            )),
            cascade,
            SunLight,
        ))
        .id()
}
