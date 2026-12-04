//! Art-directed sky dome, sun, haze, the environment light and ambient light,
//! driven by the time-of-day key track. Ported from the reference's atmosphere
//! and lighting modules.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::config::SUN_AZIMUTH;
use crate::core::{mix3, smoothstep};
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
    pub ground_bounce: Vec4,
    /// Cloud amount, glow strength, stars, sun visible.
    pub params: Vec4,
    /// Cloud drift xy, one pixel in radians, time.
    pub frame: Vec4,
    /// Ring offsets of the far ridge layers 0 and 1, then 2 and 3.
    pub ridge_a: Vec4,
    pub ridge_b: Vec4,
}

/// One far ridge line: sampling ring in noise tiles, metres of country a tile
/// stands for, share of the camera's travel the ring follows, crest base and
/// rise in radians, how much air it has taken on, height of its tree line, and
/// where its ring sits in the noise sheet.
pub type RidgeLayer = (f32, f32, f32, f32, f32, f32, f32, [f32; 2]);
pub const RIDGE_LAYERS: [RidgeLayer; 4] = [
    (0.52, 9200.0, 0.5, 0.040, 0.038, 0.31, 0.0030, [0.13, 0.71]),
    (0.60, 11500.0, 0.4, 0.056, 0.046, 0.53, 0.0017, [0.57, 0.23]),
    (0.46, 15000.0, 0.32, 0.071, 0.056, 0.72, 0.0, [0.31, 0.47]),
    (0.40, 19000.0, 0.26, 0.084, 0.068, 0.86, 0.0, [0.83, 0.05]),
];

/// Where each ridge ring sits in the noise sheet for a camera at a true world
/// position: the rings creep along with the camera, farther ones more slowly.
/// The offsets are wrapped in double precision so the parallax stays exact
/// hundreds of kilometres down the line.
pub fn ridge_shifts(camera: Vec3) -> [Vec2; 4] {
    RIDGE_LAYERS.map(|layer| {
        let (_, tile, drift, _, _, _, _, at) = layer;
        let x = camera.x as f64 * drift as f64 / tile as f64 + at[0] as f64;
        let z = camera.z as f64 * drift as f64 / tile as f64 + at[1] as f64;
        Vec2::new((x - x.floor()) as f32, (z - z.floor()) as f32)
    })
}

/// Scene-linear units: the reference renderer's own. A camera exposure of 1
/// keeps Bevy's lights in the reference's light units, so its bloom threshold,
/// sky radiance and tonemapping exposure all carry over unchanged.
pub const UNIT_EXPOSURE: f32 = -0.263_034_4;

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/sky.wesl".into()
    }

    /// The dome is the sky, not a thing standing in the air: it writes no
    /// depth, so the aerial perspective leaves it alone.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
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
    pub fn from_params(p: &Params, noise: Handle<Image>) -> Self {
        Self {
            uniforms: SkyUniforms::of(p),
            noise,
        }
    }

    pub fn update(&mut self, p: &Params) {
        let frame = self.uniforms.frame;
        let (ridge_a, ridge_b) = (self.uniforms.ridge_a, self.uniforms.ridge_b);
        self.uniforms = SkyUniforms::of(p);
        self.uniforms.frame = frame;
        self.uniforms.ridge_a = ridge_a;
        self.uniforms.ridge_b = ridge_b;
    }
}

impl SkyUniforms {
    fn of(p: &Params) -> Self {
        let c = |v: [f32; 3]| Vec4::new(v[0], v[1], v[2], 1.0);
        Self {
            sun_dir: sun_direction(p.sun_elevation).extend(0.0),
            sun_color: c(p.sun_color),
            zenith: c(p.sky_zenith),
            mid: c(p.sky_mid),
            horizon_sun: c(p.sky_horizon_sun.map(|v| v * 1.12)),
            horizon_away: c(p.sky_horizon_away),
            glow: c(p.sky_glow),
            fog_sun: c(p.fog_sun),
            fog_away: c(p.fog_away),
            cloud_lit: c(p.cloud_lit),
            cloud_shade: c(p.cloud_shade),
            ground_bounce: c(p.hemi_ground.map(|v| v * 0.8)),
            params: Vec4::new(
                p.cloud_amount,
                p.glow,
                p.stars,
                ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0),
            ),
            ..default()
        }
    }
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

/// The same sky without its clouds, bars, ridges, stars and sun core: what
/// the environment light is filtered from. Below the horizon it is the ground.
pub fn sky_radiance(rd: Vec3, p: &Params) -> [f32; 3] {
    let flat = Vec2::new(rd.x, rd.z).normalize_or_zero();
    let sun_flat = Vec2::new(SUN_AZIMUTH.sin(), SUN_AZIMUTH.cos());
    let side = (flat.dot(sun_flat) * 0.5 + 0.5).max(0.0).powf(3.2);
    let up = rd.y.max(0.0);
    let mut col = mix3(
        p.sky_horizon_away,
        p.sky_horizon_sun.map(|v| v * 1.12),
        side,
    );
    col = mix3(col, p.sky_mid, smoothstep(0.0, 0.24, up));
    col = mix3(col, p.sky_zenith, smoothstep(0.08, 0.78, up));
    let sun = sun_direction(p.sun_elevation);
    let mu = rd.dot(sun).max(0.0);
    let glare = mu.powi(5) * 0.2 + mu.powi(28) * 0.42 + mu.powi(240) * 1.1;
    let glow = p.glow;
    for c in 0..3 {
        col[c] += p.sky_glow[c] * (glare + (-up * 13.0).exp() * side * 0.22) * glow;
    }
    // Clouds on average: between their lit and shaded colours, over their share of the sky.
    let cloud = mix3(p.cloud_shade, p.cloud_lit, 0.5);
    let overcast = smoothstep(0.012, 0.2, up) * p.cloud_amount * 0.46;
    col = mix3(col, cloud, overcast);
    col = mix3(haze_color(rd, p), col, smoothstep(0.0, 0.075, up));
    col = mix3(
        col,
        p.hemi_ground.map(|v| v * 0.8),
        smoothstep(0.0, 0.22, -rd.y),
    );
    // The halo only: the white-hot core is smaller than a face texel.
    let ang = (rd - sun).length();
    let halo = (-ang / 0.019).exp() * 2.6 + (-ang / 0.075).exp() * 0.42;
    let visible = ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0) * smoothstep(-0.004, 0.006, rd.y);
    let tint = mix3(p.sun_color, [1.0, 0.93, 0.82], (-ang * 70.0).exp() * 0.55);
    for c in 0..3 {
        col[c] += tint[c] * halo * visible;
    }
    col
}

/// An HDR cubemap of [`sky_radiance`], six faces largest first. A view
/// environment map is read with the world x, y and negated z, so each texel
/// is filled from the direction the renderer will look up there.
pub fn environment_image(p: &Params, size: u32) -> Image {
    let mut data = Vec::with_capacity((size * size * 6 * 8) as usize);
    for face in 0..6 {
        for y in 0..size {
            let t = 2.0 * (y as f32 + 0.5) / size as f32 - 1.0;
            for x in 0..size {
                let s = 2.0 * (x as f32 + 0.5) / size as f32 - 1.0;
                let cubemap = match face {
                    0 => Vec3::new(1.0, -t, -s),
                    1 => Vec3::new(-1.0, -t, s),
                    2 => Vec3::new(s, 1.0, t),
                    3 => Vec3::new(s, -1.0, -t),
                    4 => Vec3::new(s, -t, 1.0),
                    _ => Vec3::new(-s, -t, -1.0),
                }
                .normalize();
                let rgb = sky_radiance(Vec3::new(cubemap.x, cubemap.y, -cubemap.z), p);
                for v in [rgb[0], rgb[1], rgb[2], 1.0] {
                    data.extend_from_slice(&to_half(v).to_le_bytes());
                }
            }
        }
    }
    Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// `f32` to IEEE half, round toward zero, without another dependency.
fn to_half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if exponent >= 0x1f {
        return sign | 0x7c00;
    }
    if exponent < -10 {
        return sign;
    }
    if exponent <= 0 {
        return sign | (((mantissa | 0x80_0000) >> (14 - exponent)) as u16);
    }
    sign | ((exponent as u16) << 10) | ((mantissa >> 13) as u16)
}
