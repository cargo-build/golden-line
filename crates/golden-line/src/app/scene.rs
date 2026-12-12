//! Assemble the first visible frame at the selected camera position.
use bevy::asset::RenderAssetUsages;
use bevy::camera::{Camera3d, Camera3dDepthTextureUsage, Exposure, Hdr, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;

use bevy::light::GeneratedEnvironmentMapLight;
use bevy::pbr::ContactShadows;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::DebandDither;

use super::{
    CameraRig, GroundGrids, RenderOrigin, Ride, WorldRes, capture,
    lighting::{Environment, EnvironmentClock},
    materials::SurfaceAssets,
    ride::DirectorClock,
    snapped_origin, streaming, vehicles,
};
use crate::config::{SEED, START_Z};
use crate::core::Rng;
use crate::film::Film;
use crate::haze::Haze;
use crate::hud::StationBoard;
use crate::shots::{self, CameraMode, ShotState};
use crate::sky::{self, SkyHandles, SkyRefs, SkyState};
use crate::tod::{Params, TimeOfDay};
use crate::world::World;

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: SurfaceAssets,
    mut sky_assets: ResMut<Assets<sky::SkyMaterial>>,
    asset_server: Res<AssetServer>,
    mut grounds: ResMut<GroundGrids>,
) {
    let world = World::new(SEED);
    let (ride, shot_state) = opening(&world);
    // Bridge and tunnel shots can start kilometres from the lake.
    let s_start = ride.s_front;
    let origin_z = snapped_origin(world.track.z_of_s_at(s_start));
    commands.insert_resource(ride);

    let tod = initial_hour();
    let sky_params = tod.params.clone();
    commands.insert_resource(tod);

    commands.insert_resource(shot_state);
    commands.insert_resource(StationBoard::default());

    commands.insert_resource(RenderOrigin(origin_z));
    commands.insert_resource(WorldRes(world.clone()));
    commands.insert_resource(DirectorClock {
        timer: 7.5,
        rng: Rng::new(0x60_1d_e1),
    });

    let scene = surfaces.load(&mut commands, &sky_params);
    let train_materials = vehicles::setup(
        &mut commands,
        &world,
        s_start,
        &mut meshes,
        &mut surfaces.standard,
        &asset_server,
        scene.decals,
    );
    let environment = surfaces.images.add(sky::environment_image(&sky_params, 64));
    commands.insert_resource(Environment(environment.clone()));
    commands.insert_resource(EnvironmentClock::default());
    spawn_camera(&mut commands, &mut surfaces.images, environment);
    spawn_sky(
        &mut commands,
        &mut meshes,
        &mut sky_assets,
        &sky_params,
        scene.sky_noise,
    );
    commands.insert_resource(SkyRefs {
        water: scene.world.water.clone(),
        lamp: train_materials.lamp.clone(),
        window: train_materials.window.clone(),
    });
    streaming::prime(
        &mut commands,
        &world,
        &mut meshes,
        &scene.world,
        &mut grounds,
        s_start,
        origin_z,
    );
    commands.insert_resource(scene.world);
}

fn opening(world: &World) -> (Ride, ShotState) {
    // `GOLDEN_LINE_START_Z` opens the ride at another world depth, for captures.
    let start_z = std::env::var("GOLDEN_LINE_START_Z")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(START_Z);
    let s_start = world.track.s_of_z_at(start_z);

    let mode = match std::env::var("GOLDEN_LINE_MODE").as_deref() {
        Ok("trackside") => CameraMode::Trackside,
        Ok("bridge") => CameraMode::Bridge,
        Ok("interior") => CameraMode::Interior,
        Ok("tunnel") => CameraMode::Tunnel,
        Ok("cab") => CameraMode::Cab,
        _ => CameraMode::Drone,
    };
    let mut ride = Ride {
        s_front: s_start,
        mode,
        ..Default::default()
    };
    let mut shot_state = ShotState::default();
    shots::prepare(ride.mode, world, &mut ride, &mut shot_state);
    let ride = Ride {
        s_front: ride.s_front.clamp(
            world.track.s_of_z_at(crate::config::LAYOUT_BEGIN_Z + 10.0),
            world.track.s_of_z_at(120_000.0),
        ),
        ..ride
    };

    (ride, shot_state)
}

fn initial_hour() -> TimeOfDay {
    // The sunset preset is the reference's, whose clock reads 0.36 three seconds into the take.
    let start_t = std::env::var("GOLDEN_LINE_TOD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if crate::shots::sunset() {
            TimeOfDay::before(0.36, 3.0)
        } else {
            0.1
        });
    let mut tod = TimeOfDay::new(start_t);
    tod.update(0.0, 1.0);

    tod
}

pub(super) const SKY_INTENSITY: f32 = 0.55;

fn spawn_camera(commands: &mut Commands, images: &mut Assets<Image>, environment: Handle<Image>) {
    let capture_target = capture::offscreen().then(|| {
        let mut image = Image::new_target_texture(1920, 1080, TextureFormat::Rgba8UnormSrgb, None);
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        images.add(image)
    });
    let mut camera_entity = commands.spawn((
        // The aerial perspective reads the depth buffer once the scene is drawn.
        Camera3d {
            depth_texture_usages: Camera3dDepthTextureUsage::from(
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            ),
            ..default()
        },
        Hdr,
        Projection::Perspective(PerspectiveProjection {
            fov: 33.0f32.to_radians(),
            near: 0.4,
            far: 16_000.0,
            ..default()
        }),
        Transform::from_translation(Vec3::new(0.0, 6.0, -20.0)),
        DebandDither::Disabled,
        ContactShadows {
            length: 3.5,
            thickness: 0.55,
            ..default()
        },
        // Foliage is cut out to the samples, as the reference's four-sample frame.
        Msaa::Sample4,
        // Scene-linear units and the display curve are the reference's own.
        Tonemapping::None,
        Film { exposure: 1.0 },
        // The sky is the environment: sky light on every side of things
        // and its reflections on glossy paint and glass.
        GeneratedEnvironmentMapLight {
            environment_map: environment,
            intensity: SKY_INTENSITY,
            rotation: Quat::IDENTITY,
            affects_lightmapped_mesh_diffuse: false,
        },
        Exposure {
            ev100: sky::UNIT_EXPOSURE,
        },
        Haze::default(),
        Bloom {
            intensity: 0.2,
            prefilter: BloomPrefilter {
                threshold: 1.35,
                threshold_softness: 0.01,
            },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        },
        CameraRig,
    ));
    if let Some(target) = &capture_target {
        camera_entity.insert(RenderTarget::Image(target.clone().into()));
        camera_entity.insert(bevy::camera::ShadowLodOrigin);
    }
    let camera = camera_entity.id();
    if let Some(target) = capture_target {
        commands.insert_resource(capture::CaptureCamera(camera));
        commands.insert_resource(capture::CaptureTarget(target));
    }
}

fn spawn_sky(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    sky_assets: &mut Assets<sky::SkyMaterial>,
    sky_params: &Params,
    sky_noise: Handle<Image>,
) {
    // Sky dome and the one sun.
    let sky_mesh = meshes.add(sky::build_sky_mesh());
    let sky_material = sky_assets.add(sky::SkyMaterial::from_params(sky_params, sky_noise));
    commands.spawn((
        Mesh3d(sky_mesh),
        MeshMaterial3d(sky_material.clone()),
        Transform::default(),
        sky::SkyDome,
    ));
    sky::spawn_sun(commands);
    commands.insert_resource(SkyHandles {
        material: sky_material,
    });

    commands.insert_resource(SkyState {
        last_t: -1.0,
        timer: 0.0,
    });
}
