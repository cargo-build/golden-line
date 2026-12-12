//! Camera-facing steam lit by the sky, the hills and the surrounding plume.

mod noise;
mod shadow;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::app::{CameraRig, RenderOrigin, Ride, WorldRes};
use crate::consist::Train;
use crate::haze::Haze;
use crate::plume::{Frame, Plume, View, field, lerp, smoothstep};
use crate::shots::{self, CameraMode};
use crate::sky;
use crate::tod::{Params, TimeOfDay};

const ATLAS_A: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/textures/puff-atlas-a.png"
));
const ATLAS_B: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/textures/puff-atlas-b.png"
));

/// The key light never drops below this elevation.
const LOW_SUN: f32 = 1.8;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SmokeMaterial {
    #[uniform(0)]
    pub uniforms: SmokeUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub atlas_a: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub atlas_b: Handle<Image>,
    #[storage(5, read_only)]
    pub sprites: Handle<ShaderBuffer>,
    #[texture(6)]
    #[sampler(7)]
    pub field: Handle<Image>,
    #[texture(8, dimension = "3d")]
    #[sampler(9)]
    pub noise: Handle<Image>,
}

#[derive(Clone, ShaderType)]
pub struct SmokeUniforms {
    pub cam_right: Vec4,
    pub cam_up: Vec4,
    /// Toward the key light; `w`: the big chase view's heft.
    pub light: Vec4,
    pub sun: Vec4,
    pub rim: Vec4,
    pub core: Vec4,
    pub belly: Vec4,
    pub sky: Vec4,
    pub side: Vec4,
    pub ground: Vec4,
    pub glow: Vec4,
    /// Daylight from a tunnel mouth ahead, and which way that mouth lies.
    pub portal: Vec4,
    pub ahead: Vec4,
    /// The air between the lens and a card.
    pub air: Haze,
    /// Where the sun is on screen (UV, top left origin) and the aspect.
    pub screen: Vec4,
    pub drift: Vec4,
    pub broad: Vec4,
}

impl Material for SmokeMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/smoke.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/smoke.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn depth_bias(&self) -> f32 {
        // The haze and the projected steam shadow are behind this draw.
        512.0
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![
            layout
                .0
                .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?,
        ];
        // The cards are turned in the shader, so their winding is not fixed.
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            // A card never hides what is behind it, the next card or the land.
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// How the hour lights the steam.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct SmokeLight {
    pub sun: [f32; 3],
    pub rim: [f32; 3],
    pub core: [f32; 3],
    pub belly: [f32; 3],
    pub sky: [f32; 3],
    pub side: [f32; 3],
    pub ground: [f32; 3],
    pub glow: [f32; 3],
}

fn widen(c: [f32; 3]) -> [f64; 3] {
    c.map(f64::from)
}

fn narrow(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| v as f32)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| lerp(a[i], b[i], t))
}

fn scale(c: [f64; 3], k: f64) -> [f64; 3] {
    c.map(|v| v * k)
}

/// Pulled toward its own luma by `k`.
fn desaturate(c: [f64; 3], k: f64) -> [f64; 3] {
    let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    std::array::from_fn(|i| lerp(c[i], luma, k))
}

/// Steam hangs above the ground, so it catches the sun a little longer than the
/// land does, and at dusk it takes the colour of the sky around it: a port of
/// `lightSmoke` in `src/effects/lighting.js`.
pub fn light_smoke(p: &Params) -> SmokeLight {
    let t = f64::from(p.t);
    let sun_up = smoothstep(-2.4, 2.2, f64::from(p.sun_elevation));
    let evening = smoothstep(0.16, 0.46, t);
    let dusk = smoothstep(0.5, 0.74, t);

    // Key light: the low sun, whitened a little because dense steam scatters many times.
    let sun_color = widen(p.sun_color);
    let peak = sun_color[0].max(sun_color[1]).max(sun_color[2]);
    let sun = scale(
        mix(
            sun_color,
            [peak * 0.96, peak * 0.87, peak * 0.74],
            lerp(0.4, 0.07, evening),
        ),
        f64::from(p.sun_intensity) * lerp(0.23, 0.33, evening) * sun_up,
    );
    // Fill from above: the blue of the sky.
    let sky = scale(
        desaturate(mix(widen(p.sky_mid), widen(p.sky_zenith), 0.35), 0.24),
        lerp(lerp(0.64, 0.5, evening), 1.16, dusk),
    );
    // Fill from the horizon: warm grey all round.
    let side = scale(
        desaturate(
            mix(widen(p.sky_horizon_away), widen(p.sky_horizon_sun), 0.38),
            0.22,
        ),
        lerp(lerp(0.36, 0.27, evening), 0.48, dusk),
    );
    // Bounce from the golden land below.
    let ground = std::array::from_fn(|i| {
        f64::from(p.hemi_ground[i]) * 0.72 + f64::from(p.fog_sun[i]) * 0.07
    });
    // Forward-scattered light through the thin silhouette: peach-gold, deepening to orange at sunset.
    let rim = scale(
        mix(widen(p.sky_glow), [1.0, 0.7, 0.42], lerp(0.5, 0.2, evening)),
        (f64::from(p.sun_intensity) * 0.34 * sun_up + f64::from(p.glow) * 0.38)
            * lerp(1.0, 0.4, dusk),
    );
    // Looking into the sun, the thick of the plume stands darker than the sky, a warm brown-grey.
    let core = [
        lerp(lerp(0.79, 0.66, evening), 0.92, dusk),
        lerp(lerp(0.755, 0.52, evening), 0.88, dusk),
        lerp(lerp(0.74, 0.5, evening), 0.9, dusk),
    ];
    // The underside is a warm grey by day; after sundown a cool, soft grey like the rest.
    let belly = [
        lerp(lerp(0.635, 0.64, evening), 0.84, dusk),
        lerp(lerp(0.595, 0.56, evening), 0.85, dusk),
        lerp(lerp(0.55, 0.54, evening), 0.9, dusk),
    ];
    SmokeLight {
        sun: narrow(sun),
        rim: narrow(rim),
        core: narrow(core),
        belly: narrow(belly),
        sky: narrow(sky),
        side: narrow(side),
        ground: narrow(ground),
        glow: [0.55, 0.209, 0.044],
    }
}

/// The alpha of each puff atlas stores an independent light coefficient.
fn atlas(png: &[u8]) -> Image {
    let image = Image::from_buffer(
        png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("puff atlas");
    crate::app::with_mips(image, crate::app::Sheet::Data)
}

/// An eight-sided card hugging the unit disc for every puff of the pool (17%
/// less overdraw than a quad): a centre, eight corners, eight triangles.
fn cards() -> Mesh {
    let k = 1.0 / (std::f64::consts::PI / 8.0).cos();
    let mut corners = Vec::with_capacity(crate::plume::CAPACITY * 9);
    let mut indices = Vec::with_capacity(crate::plume::CAPACITY * 24);
    for card in 0..crate::plume::CAPACITY {
        let base = (card * 9) as u32;
        // The GPU vertex index includes Bevy's mesh allocation offset.
        // Keep the card number in the otherwise unused third coordinate.
        corners.push([0.0, 0.0, card as f32]);
        for i in 0..8 {
            let a = std::f64::consts::PI / 8.0 + (i as f64) * std::f64::consts::PI / 4.0;
            corners.push([(a.cos() * k) as f32, (a.sin() * k) as f32, card as f32]);
        }
        for i in 0..8u32 {
            indices.extend([base, base + 1 + i, base + 1 + (i + 1) % 8]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// The steam's one draw: its material and the buffer the cards are read from.
#[derive(Resource)]
pub struct Steam {
    material: Handle<SmokeMaterial>,
    sprites: Handle<ShaderBuffer>,
    field: field::Field,
    /// The ride's clock and shot as they were: their steps tell this frame's.
    time: f32,
    take: Option<Frame>,
    mode: Option<CameraMode>,
    mode_time: f32,
    /// Numbers the cuts, so that a new shot snaps instead of easing.
    cut: i64,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let words = crate::plume::CAPACITY * 20;
    let sprites = buffers.add(ShaderBuffer::new(
        vec![0.0f32; words],
        RenderAssetUsages::default(),
    ));
    let mut field = Image::new_fill(
        Extent3d {
            width: field::WIDTH as u32,
            height: field::HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 178, 200, 255],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    field.sampler = ImageSampler::linear();
    let material = materials.add(SmokeMaterial {
        uniforms: SmokeUniforms {
            cam_right: Vec4::X,
            cam_up: Vec4::Y,
            light: Vec4::W,
            sun: Vec4::W,
            rim: Vec4::W,
            core: Vec4::W,
            belly: Vec4::W,
            sky: Vec4::W,
            side: Vec4::W,
            ground: Vec4::W,
            glow: Vec4::W,
            portal: Vec4::W,
            ahead: Vec4::W,
            air: Haze::default(),
            screen: Vec4::new(0.5, -4.0, 16.0 / 9.0, 0.0),
            drift: Vec4::ZERO,
            broad: Vec4::ZERO,
        },
        atlas_a: images.add(atlas(ATLAS_A)),
        atlas_b: images.add(atlas(ATLAS_B)),
        sprites: sprites.clone(),
        field: images.add(field),
        noise: images.add(noise::volume()),
    });
    commands.spawn((
        Mesh3d(meshes.add(cards())),
        MeshMaterial3d(material.clone()),
        // The cards stand wherever their puffs are, not at the mesh's origin.
        bevy::camera::visibility::NoFrustumCulling,
        bevy::light::NotShadowCaster,
        bevy::camera::primitives::Aabb::default(),
        Visibility::default(),
    ));
    commands.insert_resource(Plume::new());
    commands.insert_resource(Steam {
        material,
        sprites,
        field: field::Field::default(),
        time: 0.0,
        take: None,
        mode: None,
        mode_time: 0.0,
        cut: 0,
    });
}

const TICK: f64 = 1.0 / 60.0;

fn compose_start(plume: &mut Plume, world: &crate::world::World, start: f64, speed: f64) -> Frame {
    // The opening runs during shader warm-up. Composing a new shot rebuilds
    // the trail without reseeding either random stream (main.js).
    let mut frame = Frame {
        s_front: world.track.s_of_z_f64_at(f64::from(crate::config::START_Z)),
        speed: f64::from(crate::config::CRUISE),
        ..default()
    };
    plume.reset(world, &frame);
    for _ in 0..2 {
        frame.dt = TICK;
        frame.time += TICK;
        frame.s_front += frame.speed * TICK;
        plume.advance(world, &frame);
    }
    frame.dt = 0.0;
    frame.s_front = start;
    frame.speed = speed;
    plume.reset(world, &frame);
    frame
}

fn compose_until(
    plume: &mut Plume,
    world: &crate::world::World,
    cursor: &mut Frame,
    ride: Frame,
) -> Frame {
    let end = ride.time + 2.0 * TICK;
    if (cursor.s_front - ride.s_front).abs() > 25.0 {
        *cursor = Frame {
            time: end,
            dt: 0.0,
            ..ride
        };
        plume.reset(world, cursor);
    }
    while cursor.time + 1e-6 < end {
        cursor.dt = if end - cursor.time >= TICK - 1e-6 {
            TICK
        } else {
            end - cursor.time
        };
        cursor.time += cursor.dt;
        cursor.speed = ride.speed;
        cursor.s_front += cursor.speed * cursor.dt;
        plume.advance(world, cursor);
    }
    Frame {
        dt: ride.dt,
        ..*cursor
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    ride: Res<Ride>,
    world: Res<WorldRes>,
    train: Res<Train>,
    tod: Res<TimeOfDay>,
    origin: Res<RenderOrigin>,
    mut steam: ResMut<Steam>,
    mut plume: ResMut<Plume>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    camera: Query<(&GlobalTransform, &Projection, &Haze), With<CameraRig>>,
) {
    // The ride may be held at one instant: its clock's step is this frame's.
    let mut frame = Frame {
        dt: f64::from((ride.time - steam.time).clamp(0.0, 0.05)),
        time: f64::from(ride.time),
        s_front: f64::from(ride.s_front),
        speed: f64::from(ride.speed),
    };
    if crate::app::FREEZE.is_some() {
        let held = steam.take.get_or_insert_with(|| {
            compose_start(
                &mut plume,
                &world.0,
                frame.s_front - frame.speed * frame.time,
                frame.speed,
            )
        });
        frame = compose_until(&mut plume, &world.0, held, frame);
    } else {
        plume.advance(&world.0, &frame);
    }
    steam.time = ride.time;
    if steam.mode != Some(ride.mode) || ride.mode_time < steam.mode_time {
        steam.cut += 1;
    }
    steam.mode = Some(ride.mode);
    steam.mode_time = ride.mode_time;
    let Ok((transform, projection, haze)) = camera.single() else {
        return;
    };
    let (right, up, back) = (transform.right(), transform.up(), transform.back());
    let (tan_v, aspect) = match projection {
        Projection::Perspective(lens) => ((lens.fov * 0.5).tan(), lens.aspect_ratio.max(0.2)),
        _ => (0.296, 16.0 / 9.0),
    };
    let eye = transform.translation() + Vec3::Z * origin.0;
    let view = View {
        at: [f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)],
        right: [f64::from(right.x), f64::from(right.y), f64::from(right.z)],
        up: [f64::from(up.x), f64::from(up.y), f64::from(up.z)],
        back: [f64::from(back.x), f64::from(back.y), f64::from(back.z)],
        drone: ride.mode == CameraMode::Drone,
        interior: matches!(ride.mode, CameraMode::Interior | CameraMode::Cab),
        tunnel: f64::from(shots::inside_tunnel(&world.0, eye)),
        cut: steam.cut,
    };
    let lamps = f64::from(tod.params.lamps);
    plume.evaluate(
        &world.0,
        &frame,
        &view,
        &crate::plume::Consist::of(&train),
        lamps,
    );
    plume.shade();
    plume.write(&view);
    let p = &tod.params;
    let key = sky::sun_direction(p.sun_elevation.max(LOW_SUN));
    plume.illuminate(&world.0, key, &frame);
    if let Some(mut buffer) = buffers.get_mut(&steam.sprites) {
        let data = buffer
            .cast_slice_mut::<[f32; 20]>()
            .expect("allocated sprite pool");
        let mut slots = data.iter_mut();
        for sprite in plume.sprites(origin.0) {
            let slot = slots.next().expect("puff from the fixed pool");
            for (dst, src) in slot.iter_mut().zip(sprite.words()) {
                *dst = src;
            }
        }
        slots.into_slice().fill([0.0; 20]);
    }

    let tunnel = view.tunnel as f32;
    let light = light_smoke(p);
    let rgb = |c: [f32; 3]| Vec4::new(c[0], c[1], c[2], 0.0);
    let mouth = tunnel * (1.0 - 0.8 * p.lamps);
    // No sun reaches round the plume in the bore.
    let rim = Vec4::new(light.rim[0], light.rim[1], light.rim[2], 0.0) * (1.0 - 0.85 * tunnel);
    let forward = train.vehicles[0].pose.rotation * Vec3::Z;
    if let Some(mut material) = materials.get_mut(&steam.material) {
        if let Some(mut image) = images.get_mut(&material.field) {
            steam.field.project(
                &plume,
                &view,
                tan_v,
                aspect,
                image.data.as_deref_mut().expect("steam field"),
            );
        }
        let u = &mut material.uniforms;
        u.cam_right = Vec4::new(right.x, right.y, right.z, 0.0);
        u.cam_up = Vec4::new(up.x, up.y, up.z, 0.0);
        u.light = Vec4::new(key.x, key.y, key.z, plume.aerial() as f32);
        // Hold back some of the tunnel-exit glare to keep the plume's relief.
        let held = (1.0 + ride.dazzle * 0.55).recip();
        u.sun = rgb(light.sun) * held;
        u.rim = rim * held;
        u.core = rgb(light.core);
        u.belly = rgb(light.belly);
        u.sky = rgb(light.sky) * held;
        u.side = rgb(light.side) * held;
        u.ground = rgb(light.ground) * held;
        u.glow = rgb(light.glow);
        u.portal = Vec4::new(1.0, 0.82, 0.58, 0.0) * (0.6 * mouth);
        u.ahead = Vec4::new(forward.x, forward.y, forward.z, 0.0);
        // Where the key light points on screen; behind the lens, straight up, where no march goes.
        let far = key * 1000.0;
        let ahead = far.dot(*(-back));
        u.screen = if ahead > 150.0 {
            Vec4::new(
                0.5 + 0.5 * far.dot(*right) / (ahead * tan_v * aspect),
                0.5 - 0.5 * far.dot(*up) / (ahead * tan_v),
                aspect,
                0.0,
            )
        } else {
            Vec4::new(0.5, -4.0, aspect, 0.0)
        };
        u.air = *haze;
        let drift = |v: Vec4| {
            let offset = v * frame.time as f32;
            offset - offset.floor()
        };
        u.drift = drift(Vec4::new(-0.045, -0.062, 0.036, 0.0));
        u.broad = drift(Vec4::new(-0.0255, -0.034, 0.021, 0.0));
    }
}

pub struct SmokePlugin;

impl Plugin for SmokePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "smoke.wesl");
        app.add_plugins((
            MaterialPlugin::<SmokeMaterial>::default(),
            shadow::ShadowPlugin,
        ))
        .add_systems(Startup, setup)
        // After the lens has settled for this frame and the air it looks through is known.
        .add_systems(PostUpdate, update.after(bevy::camera::CameraUpdateSystems));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../tests/fixtures/plume-sunset.json");

    /// The hour as the reference's `lightSmoke` read it, in the fixture.
    fn hour(params: &Value) -> Params {
        let scalar = |name: &str| params[name].as_f64().expect("scalar") as f32;
        let colour = |name: &str| {
            std::array::from_fn(|i| params[name][i].as_f64().expect("colour channel") as f32)
        };
        Params {
            t: scalar("t"),
            sun_elevation: scalar("sunElevation"),
            sun_intensity: scalar("sunIntensity"),
            hemi_intensity: scalar("hemiIntensity"),
            ground_fill: scalar("groundFill"),
            fog_density: scalar("fogDensity"),
            valley_density: scalar("valleyDensity"),
            exposure: scalar("exposure"),
            lamps: scalar("lamps"),
            cloud_amount: scalar("cloudAmount"),
            glow: scalar("glow"),
            stars: scalar("stars"),
            sun_color: colour("sunColor"),
            sky_zenith: colour("skyZenith"),
            sky_mid: colour("skyMid"),
            sky_horizon_sun: colour("skyHorizonSun"),
            sky_horizon_away: colour("skyHorizonAway"),
            sky_glow: colour("skyGlow"),
            fog_sun: colour("fogSun"),
            fog_away: colour("fogAway"),
            hemi_sky: colour("hemiSky"),
            hemi_ground: colour("hemiGround"),
            cloud_lit: colour("cloudLit"),
            cloud_shade: colour("cloudShade"),
        }
    }

    /// The eight lights of the steam against `lightSmoke` run in node at four
    /// hours, from the hour the fixture holds. The port's hour is `f32`, so the
    /// lights agree to a few parts in ten million.
    #[test]
    fn light_smoke_matches_the_reference() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        for at in ["0.1", "0.36", "0.6", "0.78"] {
            let mine = light_smoke(&hour(&fixture["light"][at]["params"]));
            let theirs = &fixture["light"][at]["light"];
            for (name, mine) in [
                ("sun", mine.sun),
                ("rim", mine.rim),
                ("core", mine.core),
                ("belly", mine.belly),
                ("sky", mine.sky),
                ("side", mine.side),
                ("ground", mine.ground),
                ("glow", mine.glow),
            ] {
                for axis in 0..3 {
                    let want = theirs[name][axis].as_f64().expect("light");
                    assert!(
                        (f64::from(mine[axis]) - want).abs() <= 1.0e-6f64.max(want.abs() * 1.0e-6),
                        "at {at}, {name}[{axis}]: {} against the reference's {want}",
                        mine[axis]
                    );
                }
            }
        }
    }

    /// The key light at the sunset take is the reference's own direction to its sun.
    #[test]
    fn key_light_is_the_references() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        let tod = &fixture["tod"];
        let elevation = tod["sunElevation"].as_f64().expect("elevation") as f32;
        let key = sky::sun_direction(elevation.max(LOW_SUN));
        for (axis, mine) in key.to_array().into_iter().enumerate() {
            let want = tod["lightDir"][axis].as_f64().expect("direction") as f32;
            assert!(
                (mine - want).abs() < 1.0e-6,
                "axis {axis}: {mine} against {want}"
            );
        }
    }

    #[test]
    fn held_composition_keeps_streams_independent_of_render_cadence() {
        let world = crate::world::World::new(crate::config::SEED);
        let start = world.track.s_of_z_f64_at(1675.0);
        let replay = |stride| {
            let mut plume = Plume::new();
            let mut cursor = compose_start(&mut plume, &world, start, 18.0);
            for i in (0..=180).step_by(stride) {
                let time = i as f64 * TICK;
                let ride = Frame {
                    dt: TICK,
                    time,
                    s_front: start + 18.0 * time,
                    speed: 18.0,
                };
                compose_until(&mut plume, &world, &mut cursor, ride);
            }
            let lens = View {
                at: [-25.1, 1.5, 1703.5],
                right: [1.0, 0.0, 0.0],
                up: [0.0, 1.0, 0.0],
                back: [0.0, 0.0, -1.0],
                drone: true,
                interior: false,
                tunnel: 0.0,
                cut: 1,
            };
            let mut train = Train::new();
            train.update(&world.track, cursor.s_front as f32, 3.0, 18.0);
            plume.evaluate(
                &world,
                &cursor,
                &lens,
                &crate::plume::Consist::of(&train),
                0.0,
            );
            plume.shade();
            plume.write(&lens);
            let sprites = plume.sprites(1024.0).collect::<Vec<_>>();
            assert!(!sprites.is_empty());
            for (p, q) in sprites.iter().zip(plume.sprites(2048.0)) {
                let a = p.place[2] - (lens.at[2] as f32 - 1024.0);
                let b = q.place[2] - (lens.at[2] as f32 - 2048.0);
                assert!((a - b).abs() < 0.0001);
            }
            sprites
        };
        assert_eq!(replay(1), replay(3));
    }

    #[test]
    fn each_puff_has_one_octagon_without_duplicate_triangles() {
        let mesh = cards();
        let indices = mesh.indices().expect("card index buffer");
        assert_eq!(indices.len(), 24 * crate::plume::CAPACITY);
        for (i, &face) in indices
            .iter()
            .collect::<Vec<_>>()
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
        {
            let centre = (i / 8) * 9;
            assert_eq!(face, [centre, centre + i % 8 + 1, centre + (i + 1) % 8 + 1]);
        }
    }

    #[test]
    fn atlas_has_box_filtered_mips_down_to_one_texel() {
        let image = atlas(ATLAS_A);
        assert_eq!(image.texture_descriptor.mip_level_count, 11);
        let data = image.data.as_ref().expect("pixels");
        let levels = (0..11).map(|i| 1usize << (20 - 2 * i)).sum::<usize>();
        assert_eq!(data.len(), 4 * levels);
        // All four light coefficients are filtered as independent channels.
        let last = data.len() - 4;
        for channel in 0..4 {
            let sum = (0..4)
                .map(|i| u32::from(data[last - 16 + i * 4 + channel]))
                .sum::<u32>();
            assert_eq!(u32::from(data[last + channel]), (sum + 2) / 4);
        }
    }
}
