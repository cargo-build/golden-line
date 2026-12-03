//! Art-directed sky dome, sun, haze and ambient light, driven by the time-of-day
//! key track. Ported from the reference's atmosphere and lighting modules.

use bevy::image::Image;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::config::SUN_AZIMUTH;
use crate::core::mix3;
use crate::mesh::MeshBuilder;
use crate::tod::Params;

const SKY_RADIUS: f32 = 9000.0;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SkyMaterial {
    #[uniform(0)]
    pub uniforms: SkyUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub noise: Handle<Image>,
}

#[derive(Clone, Debug, Default, ShaderType)]
pub struct SkyUniforms {
    pub sun_dir: Vec4,
    pub sun_color: Vec4,
    pub zenith: Vec4,
    pub mid: Vec4,
    pub horizon_sun: Vec4,
    pub horizon_away: Vec4,
    pub glow: Vec4,
    pub fog_sun: Vec4,
    pub fog_away: Vec4,
    pub cloud_lit: Vec4,
    pub cloud_shade: Vec4,
    pub params: Vec4,
    pub cloud_shift: Vec4,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/sky.wesl".into()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WaterMaterial {
    #[uniform(0)]
    pub uniforms: WaterUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub noise: Handle<Image>,
}

#[derive(Clone, Debug, Default, ShaderType)]
pub struct WaterUniforms {
    pub zenith: Vec4,
    pub mid: Vec4,
    pub horizon: Vec4,
    pub sun_dir: Vec4,
    pub sun_color: Vec4,
    pub params: Vec4,
}

impl Material for WaterMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/water.wesl".into()
    }
}

impl WaterMaterial {
    pub fn from_params(p: &Params, noise: Handle<Image>) -> Self {
        let mut this = Self {
            uniforms: WaterUniforms::default(),
            noise,
        };
        this.update(p, 0.0);
        this
    }

    pub fn update(&mut self, p: &Params, elapsed: f32) {
        let c = |v: [f32; 3]| Vec4::new(v[0], v[1], v[2], 1.0);
        self.uniforms.zenith = c(p.sky_zenith);
        self.uniforms.mid = c(p.sky_mid);
        // The river sees the skyline all round, so average the two horizons.
        self.uniforms.horizon = c([
            (p.sky_horizon_sun[0] + p.sky_horizon_away[0]) * 0.5,
            (p.sky_horizon_sun[1] + p.sky_horizon_away[1]) * 0.5,
            (p.sky_horizon_sun[2] + p.sky_horizon_away[2]) * 0.5,
        ]);
        self.uniforms.sun_dir = sun_direction(p.sun_elevation).extend(0.0);
        self.uniforms.sun_color = c(p.sun_color);
        self.uniforms.params = Vec4::new(elapsed, p.sun_intensity * 0.12, 0.10, 1.0);
    }
}

#[derive(Resource)]
pub struct SkyHandles {
    pub material: Handle<SkyMaterial>,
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
    pub water: Handle<WaterMaterial>,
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
pub fn build_sky_mesh() -> Mesh {
    let mut mb = MeshBuilder::with_capacity(2400);
    let rings = 32;
    let segments = 64;
    for r in 0..rings {
        let phi0 = r as f32 / rings as f32 * std::f32::consts::PI;
        let phi1 = (r + 1) as f32 / rings as f32 * std::f32::consts::PI;
        for s in 0..segments {
            let t0 = s as f32 / segments as f32 * std::f32::consts::TAU;
            let t1 = (s + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let point = |phi: f32, theta: f32| {
                Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()) * SKY_RADIUS
            };
            let (a, b, c, d) = (
                point(phi0, t0),
                point(phi0, t1),
                point(phi1, t1),
                point(phi1, t0),
            );
            let ia = mb.vertex_uv(a, Vec3::Y, [1.0, 1.0, 1.0], Vec2::ZERO);
            let ib = mb.vertex_uv(b, Vec3::Y, [1.0, 1.0, 1.0], Vec2::ZERO);
            let ic = mb.vertex_uv(c, Vec3::Y, [1.0, 1.0, 1.0], Vec2::ZERO);
            let id = mb.vertex_uv(d, Vec3::Y, [1.0, 1.0, 1.0], Vec2::ZERO);
            mb.add_index_triangle(ia, ic, ib);
            mb.add_index_triangle(ia, id, ic);
        }
    }
    mb.build()
}

impl SkyMaterial {
    pub fn from_params(p: &Params, noise: Handle<Image>, elapsed: f32) -> Self {
        let c = |v: [f32; 3]| Vec4::new(v[0], v[1], v[2], 1.0);
        Self {
            uniforms: SkyUniforms {
                sun_dir: sun_direction(p.sun_elevation).extend(0.0),
                sun_color: c(p.sun_color),
                zenith: c(p.sky_zenith),
                mid: c(p.sky_mid),
                horizon_sun: c(p.sky_horizon_sun),
                horizon_away: c(p.sky_horizon_away),
                glow: c(p.sky_glow),
                fog_sun: c(p.fog_sun),
                fog_away: c(p.fog_away),
                cloud_lit: c(p.cloud_lit),
                cloud_shade: c(p.cloud_shade),
                params: Vec4::new(
                    p.cloud_amount,
                    p.glow,
                    p.stars,
                    ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0),
                ),
                cloud_shift: Vec4::new(elapsed * 0.0006, elapsed * 0.0002, 0.0, 0.0),
            },
            noise,
        }
    }

    pub fn update(&mut self, p: &Params) {
        let c = |v: [f32; 3]| Vec4::new(v[0], v[1], v[2], 1.0);
        self.uniforms.sun_dir = sun_direction(p.sun_elevation).extend(0.0);
        self.uniforms.sun_color = c(p.sun_color);
        self.uniforms.zenith = c(p.sky_zenith);
        self.uniforms.mid = c(p.sky_mid);
        self.uniforms.horizon_sun = c(p.sky_horizon_sun);
        self.uniforms.horizon_away = c(p.sky_horizon_away);
        self.uniforms.glow = c(p.sky_glow);
        self.uniforms.fog_sun = c(p.fog_sun);
        self.uniforms.fog_away = c(p.fog_away);
        self.uniforms.cloud_lit = c(p.cloud_lit);
        self.uniforms.cloud_shade = c(p.cloud_shade);
        self.uniforms.params = Vec4::new(
            p.cloud_amount,
            p.glow,
            p.stars,
            ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0),
        );
    }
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
