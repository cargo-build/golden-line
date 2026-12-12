//! Application shell: resources, streaming, input, the camera and the frame loop.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::{AssetPlugin, RenderAssetUsages, embedded_asset};
use bevy::camera::{Camera3d, Camera3dDepthTextureUsage, Exposure, Hdr, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{
    CompressedImageFormats, Image, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::input::mouse::MouseMotion;
use bevy::light::{DirectionalLightShadowMap, GeneratedEnvironmentMapLight, NotShadowCaster};
use bevy::pbr::ContactShadows;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::DebandDither;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use bevy::window::{ExitCondition, WindowResolution};
use bevy::winit::{UpdateMode, WinitPlugin, WinitSettings};

use crate::chunk::{self, ChunkData};
use crate::config::{CHUNK_LEN, CRUISE, MAX_SPEED, ORIGIN_STEP, SEED, START_Z};
use crate::consist::Train;
use crate::core::Rng;
use crate::film::{Film, FilmPlugin};
use crate::haze::Haze;
use crate::hud::StationBoard;
use crate::layout::SegmentType;
use crate::shots::{self, CameraMode, ShotState};
use crate::sky::{self, SkyHandles, SkyRefs, SkyState, SunLight};
use crate::tod::TimeOfDay;
use crate::train;
use crate::world::World;

#[derive(Resource)]
pub struct WorldRes(pub Arc<World>);

#[derive(Resource)]
pub struct RenderOrigin(pub f32);

fn snapped_origin(z: f32) -> f32 {
    (z / ORIGIN_STEP).floor() * ORIGIN_STEP
}

/// The sky as the view's environment map, filtered by the renderer.
#[derive(Resource)]
pub struct Environment(pub Handle<Image>);

/// The ground strip of every loaded chunk, read by the crop's placement.
#[derive(Resource, Default)]
pub struct GroundGrids(pub Vec<(i32, std::sync::Arc<crate::chunk::GroundGrid>)>);

impl GroundGrids {
    pub fn insert(&mut self, index: i32, grid: std::sync::Arc<crate::chunk::GroundGrid>) {
        if self.0.iter().any(|(i, _)| *i == index) {
            return;
        }
        self.0.push((index, grid));
        self.0.sort_by_key(|(i, _)| *i);
    }

    pub fn at(&self, z: f32) -> Option<&crate::chunk::GroundGrid> {
        let index = (z / CHUNK_LEN).floor() as i32;
        self.0
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, grid)| grid.as_ref())
    }
}

#[derive(Resource, Default)]
pub struct EnvironmentClock {
    pub last_t: f32,
    pub timer: f32,
}

#[derive(Resource)]
pub struct Ride {
    pub s_front: f32,
    pub speed: f32,
    pub time: f32,
    pub throttle: f32,
    pub director: bool,
    pub photo: bool,
    pub mode: CameraMode,
    pub mode_time: f32,
    pub look_yaw: f32,
    pub look_pitch: f32,
    /// The eye's exposure, 1 in daylight and up to [`EYE_OPEN`] after a stay in
    /// the dark of a tunnel.
    pub eye: f32,
    pub dazzle: f32,
    pub glare: f32,
    pub interior_lamps: f32,
}

/// Exposure multiplier of an eye used to the dark.
const EYE_OPEN: f32 = 3.8;

impl Default for Ride {
    fn default() -> Self {
        Self {
            s_front: 0.0,
            speed: CRUISE,
            time: 0.0,
            throttle: 0.0,
            director: false,
            photo: std::env::var_os("GOLDEN_LINE_PHOTO").is_some(),
            mode: CameraMode::Drone,
            mode_time: 0.0,
            look_yaw: 0.0,
            look_pitch: 0.0,
            eye: 0.0,
            dazzle: 0.0,
            glare: 0.0,
            interior_lamps: 0.0,
        }
    }
}

#[derive(Resource, Clone)]
pub struct WorldMaterials {
    pub ground: Handle<crate::ground::GroundMaterial>,
    pub track: Handle<crate::trackway::TrackMaterial>,
    pub opaque: Handle<StandardMaterial>,
    pub leaves: Handle<StandardMaterial>,
    pub grass: Handle<StandardMaterial>,
    pub water: Handle<sky::WaterMaterial>,
}

#[derive(Resource, Default)]
pub struct Chunks {
    pub loaded: HashMap<i32, Entity>,
    pub pending: HashMap<i32, Entity>,
}

impl Chunks {
    fn ready_at(&self, z: f32) -> bool {
        let from = ((z - 600.0) / CHUNK_LEN).floor() as i32;
        let to = ((z + 1500.0) / CHUNK_LEN).floor() as i32;
        (from..=to).all(|i| self.loaded.contains_key(&i))
    }
}

#[derive(Component)]
pub struct ChunkTask {
    pub index: i32,
    pub task: Task<ChunkData>,
}

#[derive(Component)]
pub struct ChunkAnchor {
    pub z0: f32,
}

#[derive(Component)]
pub struct CameraRig;

/// A lamp inside one vehicle of the train. The reference has no lamp that
/// lights the world: its interiors carry their own light in their materials,
/// and from outside the firebox glow is paint alone. A lamp is therefore shown
/// only to the camera that sits in its vehicle.
#[derive(Component)]
struct CabinLamp {
    mode: CameraMode,
    flux: f32,
}

#[derive(Resource)]
pub struct DirectorClock {
    pub timer: f32,
    pub rng: Rng,
}

pub fn run() {
    let capture = std::env::var_os("GOLDEN_LINE_SHOT").is_some()
        && std::env::var_os("GOLDEN_LINE_WINDOW").is_none();
    // Assets stay relative to the executable: a dev/release binary under
    // `target/<profile>/` reaches the repository's `assets/` with `../../assets`.
    // An installed binary falls back to the conventional `assets/` beside it.
    let asset_root = if std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("../../assets").is_dir()))
        .unwrap_or(false)
    {
        "../../assets".to_string()
    } else {
        "assets".to_string()
    };
    let mut app = App::new();
    app.insert_resource(ClearColor(Color::srgb(0.04, 0.03, 0.03)))
        .insert_resource(DirectionalLightShadowMap { size: 4096 })
        .insert_resource(GlobalAmbientLight::default())
        .insert_resource(if capture {
            WinitSettings {
                focused_mode: UpdateMode::Continuous,
                unfocused_mode: UpdateMode::Continuous,
            }
        } else {
            WinitSettings::game()
        });
    if capture {
        app.add_plugins(
            DefaultPlugins
                .set(bevy::render::RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(crate::livery::gltf_plugin())
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: asset_root.clone(),
                    ..default()
                })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::from_millis(16)));
    } else {
        app.add_plugins(
            DefaultPlugins
                .set(crate::livery::gltf_plugin())
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        name: Some("golden-line".into()),
                        title: "The Golden Line".into(),
                        resolution: WindowResolution::new(1600, 900),
                        focused: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: asset_root.clone(),
                    ..default()
                }),
        );
    }
    embedded_asset!(app, "src/", "sky.wesl");
    embedded_asset!(app, "src/", "water.wesl");
    app.add_plugins((
        FilmPlugin,
        crate::grass::GrassPlugin,
        crate::haze::HazePlugin,
        crate::smoke::SmokePlugin,
    ));
    app.add_plugins((
        MaterialPlugin::<sky::SkyMaterial>::default(),
        MaterialPlugin::<sky::WaterMaterial>::default(),
        crate::ground::GroundPlugin,
        crate::shadows::ShadowReachPlugin,
        crate::trackway::TrackwayPlugin,
        crate::livery::LiveryPlugin,
        crate::glazing::GlazingPlugin,
        crate::motion::MotionPlugin,
        crate::contact::ContactPlugin,
    ));
    app.add_systems(
        Startup,
        (
            setup,
            crate::contact::setup,
            crate::hud::setup_hud,
            crate::audio::setup,
            setup_capture,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (
            simulate,
            cabin_lamps,
            update_train_transforms,
            train::update_wheels,
            update_chunk_anchors,
            stream_chunks,
            poll_chunks,
            update_sky,
            crate::audio::handle,
            crate::hud::update_hud,
            hide_train_proxies,
            debug_capture,
        )
            .chain(),
    )
    .add_systems(Update, (update_environment, update_ground).after(simulate))
    .run();
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sky_assets: ResMut<Assets<sky::SkyMaterial>>,
    mut water_assets: ResMut<Assets<sky::WaterMaterial>>,
    mut ground_assets: ResMut<Assets<crate::ground::GroundMaterial>>,
    mut track_assets: ResMut<Assets<crate::trackway::TrackMaterial>>,
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    settings: Res<WinitSettings>,
    mut grounds: ResMut<GroundGrids>,
) {
    info!("winit settings: {settings:?}");
    let world = World::new(SEED);
    let s_start = world.track.s_of_z_at(START_Z);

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
    shots::prepare(ride.mode, &world, &mut ride, &mut shot_state);
    let ride = Ride {
        s_front: ride.s_front.clamp(
            world.track.s_of_z_at(crate::config::LAYOUT_BEGIN_Z + 10.0),
            world.track.s_of_z_at(120_000.0),
        ),
        ..ride
    };
    // Bridge and tunnel shots can start kilometres from the lake.
    let s_start = ride.s_front;
    let origin_z = snapped_origin(world.track.z_of_s_at(s_start));
    commands.insert_resource(ride);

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
    let sky_params = tod.params.clone();
    commands.insert_resource(tod);
    commands.insert_resource(SkyState {
        last_t: -1.0,
        timer: 0.0,
    });
    commands.insert_resource(shot_state);
    commands.insert_resource(StationBoard::default());
    commands.insert_resource(Chunks::default());
    commands.insert_resource(RenderOrigin(origin_z));
    commands.insert_resource(WorldRes(world.clone()));
    commands.insert_resource(DirectorClock {
        timer: 7.5,
        rng: Rng::new(0x60_1d_e1),
    });

    // Exact upstream noise, grayscale, gives the ground a fine grain between
    // the vertex-coloured field patches.
    let noise_png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/noise.png"
    ));
    // Tiling, filtered, with a mip chain and 8x anisotropy, as the reference
    // reads its sheet: the ground grain keeps its far levels from shimmering
    // and the sky picks its levels by hand.
    let noise_image = tiling_image(noise_png, "noise sheet");
    let sky_noise = images.add(noise_image.clone());
    let ground_noise = images.add(noise_image.clone());
    let decals = images.add(filtered_image(
        include_bytes!("../../../assets/textures/train-decals.png"),
        "train decals",
        Sheet::Decals,
    ));
    commands.insert_resource(crate::livery::Sheets::new(
        ground_noise.clone(),
        decals.clone(),
    ));
    // The slopes of the ground grain, read the same way as the noise sheet.
    let slopes = images.add(tiling_image(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/textures/noise-normal.png"
        )),
        "slope sheet",
    ));
    // Two layers of the reference's surface sheets, one image each: ballast is its fourth.
    let ballast_albedo = images.add(tiling_image(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/textures/surface-albedo-4.png"
        )),
        "ballast albedo sheet",
    ));
    let ballast_slopes = images.add(tiling_image(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/textures/surface-normal-4.png"
        )),
        "ballast slope sheet",
    ));
    // The ground takes the grey red channel. The sky keeps the three
    // independent channels, or the cumulus loses its octaves into a wash.
    let mut grain = noise_image;
    if let Some(data) = grain.data.as_mut() {
        for pixel in data.chunks_mut(4) {
            pixel[1] = pixel[0];
            pixel[2] = pixel[0];
        }
    }
    let noise_texture = images.add(grain);

    // Static world material: one vertex-coloured material for ground, track,
    // trees and buildings, so a chunk is a single draw call.
    let opaque = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(1.0, 1.0, 1.0),
        base_color_texture: Some(noise_texture.clone()),
        perceptual_roughness: 0.92,
        metallic: 0.0,
        cull_mode: None,
        ..default()
    });
    // The upstream foliage sheet stores R = leaf luminance, G = yellowness,
    // B = twig mask, so it must be decoded into leaf colour, not sampled as one.
    let leaves = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(decode_foliage())),
        alpha_mode: AlphaMode::Mask(0.32),
        perceptual_roughness: 0.9,
        cull_mode: None,
        emissive: LinearRgba::rgb(0.010, 0.017, 0.005),
        ..default()
    });
    // The upstream grass atlas stores R = luminance, G = head mask, B = flower
    // centre. Keep the exact sheet in the asset library; here it is decoded to
    // a neutral luminance sheet and tinted by each field's vertex colour.
    let grass_png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/grass-atlas.png"
    ));
    let mut grass_image = Image::from_buffer(
        grass_png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("grass atlas");
    if let Some(data) = grass_image.data.as_mut() {
        for pixel in data.chunks_mut(4) {
            pixel[1] = pixel[0];
            pixel[2] = pixel[0];
        }
    }
    let grass_texture = images.add(grass_image);
    let grass = materials.add(StandardMaterial {
        base_color_texture: Some(grass_texture),
        alpha_mode: AlphaMode::Mask(0.35),
        perceptual_roughness: 0.95,
        cull_mode: None,
        // Stalks are thin enough to glow a little in their own shadow, as the
        // upstream translucency does; without it the train's shadow erases
        // the whole foreground field.
        emissive: LinearRgba::rgb(0.020, 0.015, 0.005),
        ..default()
    });
    let water = water_assets.add(sky::WaterMaterial::from_params(
        &sky_params,
        sky_noise.clone(),
    ));
    let world_materials = WorldMaterials {
        ground: ground_assets.add(crate::ground::ground_material(
            &sky_params,
            ground_noise.clone(),
            slopes,
        )),
        track: track_assets.add(crate::trackway::track_material(
            &sky_params,
            ground_noise,
            ballast_albedo,
            ballast_slopes,
        )),
        opaque: opaque.clone(),
        leaves: leaves.clone(),
        grass: grass.clone(),
        water: water.clone(),
    };
    commands.insert_resource(world_materials.clone());

    // The train.
    let train_meshes = train::setup_meshes(meshes.as_mut());
    let train_materials = train::setup_materials(materials.as_mut(), decals);
    let mut train = Train::new();
    train.update(&world.track, s_start, 0.0, CRUISE);
    let roots = if std::env::var_os("GOLDEN_LINE_PRIMITIVE_TRAIN").is_some() {
        train::spawn_train(&mut commands, &train_meshes, &train_materials, &train)
    } else {
        train::spawn_gltf(&mut commands, &asset_server, &train)
    };
    if let Some(root) = roots.first().copied() {
        commands.entity(root).with_children(|p| {
            p.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.46, 0.16),
                    intensity: 0.0,
                    range: 8.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                CabinLamp {
                    mode: CameraMode::Cab,
                    flux: 1800.0,
                },
                Visibility::Hidden,
                Transform::from_xyz(0.0, 1.9, -5.0),
            ));
        });
    }
    if let Some(root) = roots.get(crate::consist::CAMERA_COACH).copied() {
        commands.entity(root).with_children(|p| {
            p.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.72, 0.42),
                    intensity: 0.0,
                    range: 9.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                CabinLamp {
                    mode: CameraMode::Interior,
                    flux: 9.0,
                },
                Visibility::Hidden,
                Transform::from_xyz(1.05, 1.65, 0.15),
            ));
            p.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.78, 0.5),
                    intensity: 0.0,
                    range: 7.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                CabinLamp {
                    mode: CameraMode::Interior,
                    flux: 5.0,
                },
                Visibility::Hidden,
                Transform::from_xyz(0.0, 2.7, -4.0),
            ));
        });
    }
    train.roots = roots;
    commands.insert_resource(train);
    commands.insert_resource(train_meshes);
    commands.insert_resource(train_materials.clone());

    let environment = images.add(sky::environment_image(&sky_params, 64));
    commands.insert_resource(Environment(environment.clone()));
    commands.insert_resource(EnvironmentClock::default());

    // Camera. A capture run renders to an offscreen image and never opens a window.
    let capture_target = (std::env::var_os("GOLDEN_LINE_SHOT").is_some()
        && std::env::var_os("GOLDEN_LINE_WINDOW").is_none())
    .then(|| {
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
            environment_map: environment.clone(),
            intensity: 0.55,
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
        commands.insert_resource(CaptureCamera(camera));
        commands.insert_resource(CaptureTarget(target));
    }
    let _ = camera;

    // Sky dome and the one sun.
    let sky_mesh = meshes.add(sky::build_sky_mesh());
    let sky_material = sky_assets.add(sky::SkyMaterial::from_params(
        &sky_params,
        sky_noise.clone(),
    ));
    commands.spawn((
        Mesh3d(sky_mesh.clone()),
        MeshMaterial3d(sky_material.clone()),
        Transform::default(),
        sky::SkyDome,
    ));
    sky::spawn_sun(&mut commands);
    commands.insert_resource(SkyHandles {
        material: sky_material.clone(),
    });
    commands.insert_resource(SkyRefs {
        water: water.clone(),
        lamp: train_materials.lamp.clone(),
        window: train_materials.window.clone(),
    });
    commands.insert_resource(SkyState {
        last_t: -1.0,
        timer: 0.0,
    });

    // The first few chunks synchronously, so the opening frame already has ground.
    let mut chunks = Chunks::default();
    let base = (world.track.z_of_s_at(s_start) / CHUNK_LEN).floor() as i32;
    for index in base - 1..=base + 1 {
        let z0 = index as f32 * CHUNK_LEN;
        let data = chunk::build(&world, z0);
        grounds.insert(index, data.ground.clone());
        let entity = spawn_chunk(
            &mut commands,
            meshes.as_mut(),
            &world_materials,
            data,
            origin_z,
        );
        chunks.loaded.insert(index, entity);
    }
    commands.insert_resource(chunks);
}

fn spawn_chunk(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &WorldMaterials,
    data: ChunkData,
    origin_z: f32,
) -> Entity {
    // Eviction and origin shifts must cover every surface of the same chunk.
    commands
        .spawn((
            ChunkAnchor { z0: data.z0 },
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            Visibility::default(),
        ))
        .with_children(|chunk| {
            chunk.spawn((
                Mesh3d(meshes.add(data.terrain)),
                MeshMaterial3d(materials.ground.clone()),
            ));
            chunk.spawn((
                Mesh3d(meshes.add(data.track)),
                MeshMaterial3d(materials.track.clone()),
                NotShadowCaster,
            ));
            chunk.spawn((
                Mesh3d(meshes.add(data.opaque)),
                MeshMaterial3d(materials.opaque.clone()),
            ));
            if let Some(leaves) = data.leaves {
                chunk.spawn((
                    Mesh3d(meshes.add(leaves)),
                    MeshMaterial3d(materials.leaves.clone()),
                ));
            }
            if let Some(grass) = data.grass {
                chunk.spawn((
                    Mesh3d(meshes.add(grass)),
                    MeshMaterial3d(materials.grass.clone()),
                    NotShadowCaster,
                ));
            }
            if let Some(water) = data.water {
                chunk.spawn((
                    Mesh3d(meshes.add(water)),
                    MeshMaterial3d(materials.water.clone()),
                    NotShadowCaster,
                ));
            }
        })
        .id()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    world: Res<WorldRes>,
    mut ride: ResMut<Ride>,
    mut tod: ResMut<TimeOfDay>,
    mut train: ResMut<Train>,
    mut shot: ResMut<ShotState>,
    mut director: ResMut<DirectorClock>,
    mut camera: Query<(&mut Transform, &mut Projection), With<CameraRig>>,
    mut origin: ResMut<RenderOrigin>,
) {
    let dt = simulation_step(time.delta_secs(), ride.time, *FREEZE);
    // Input.
    if keys.just_pressed(KeyCode::KeyD) {
        ride.director = !ride.director;
        ride.photo = false;
        director.timer = 7.0;
        if !ride.director {
            ride.mode_time = 0.0;
        }
    }
    if !ride.director {
        if keys.just_pressed(KeyCode::KeyH) {
            ride.photo = !ride.photo;
        }
        if keys.just_pressed(KeyCode::Escape) {
            ride.photo = false;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            ride.mode = if ride.mode == CameraMode::Cab {
                CameraMode::Drone
            } else {
                CameraMode::Cab
            };
            enter_mode(&world.0, &mut ride, &mut shot, &mut director);
        }
        for (key, mode) in [
            (KeyCode::Digit1, CameraMode::Drone),
            (KeyCode::Digit2, CameraMode::Trackside),
            (KeyCode::Digit3, CameraMode::Bridge),
            (KeyCode::Digit4, CameraMode::Interior),
            (KeyCode::Digit5, CameraMode::Tunnel),
        ] {
            if keys.just_pressed(key) {
                ride.mode = mode;
                enter_mode(&world.0, &mut ride, &mut shot, &mut director);
            }
        }
        ride.throttle =
            (keys.pressed(KeyCode::KeyW) as i32 - keys.pressed(KeyCode::KeyS) as i32) as f32;
    } else {
        ride.throttle = 0.0;
    }
    if mouse.pressed(MouseButton::Left) && !ride.director && !ride.photo {
        for event in motion.read() {
            ride.look_yaw -= event.delta.x * 0.0023;
            ride.look_pitch = (ride.look_pitch - event.delta.y * 0.0021).clamp(-1.1, 1.1);
        }
    } else {
        for _ in motion.read() {}
    }
    if ride.photo {
        ride.look_yaw = 0.0;
        ride.look_pitch = 0.0;
    }

    ride.speed = (ride.speed + ride.throttle * 7.5 * dt).clamp(0.0, MAX_SPEED);
    ride.time += dt;
    ride.mode_time += dt;
    ride.s_front += ride.speed * dt;
    tod.update(dt, 1.0);

    // Director: cut every seven to ten seconds, preferring a shot that fits.
    if ride.director {
        director.timer -= dt;
        if director.timer <= 0.0 {
            let options = [
                CameraMode::Drone,
                CameraMode::Trackside,
                CameraMode::Bridge,
                CameraMode::Interior,
                CameraMode::Tunnel,
            ];
            let mut pick = ride.mode;
            for _ in 0..5 {
                let index = (director.rng.next_f32() * options.len() as f32).floor() as usize;
                let candidate = options[index.min(options.len() - 1)];
                if candidate != ride.mode && shots::persistent(&world.0, &ride, &mut shot) {
                    pick = candidate;
                    break;
                }
            }
            ride.mode = pick;
            enter_mode(&world.0, &mut ride, &mut shot, &mut director);
            director.timer = director.rng.range(7.0, 10.0);
        }
    }

    train.update(&world.0.track, ride.s_front, ride.time, ride.speed);
    let snapped = snapped_origin(train.vehicles[0].pose.position.z);
    if snapped != origin.0 {
        origin.0 = snapped;
    }

    let shot_pose = shots::pose(&world.0, &train, &ride, &mut shot, dt);
    let (in_bore, dark) = shots::tunnel_light(&world.0, shot_pose.position);
    (ride.dazzle, ride.glare) = shot.exit_light(&ride, tod.params.lamps);
    ride.interior_lamps = tod.params.lamps.max(in_bore * 0.9);
    if tod.wants_new_day() && in_bore > 0.9 {
        tod.new_day();
    }
    // The eye. Out of doors it opens wide in the dark of a bore and closes once
    // the camera is out in the sun; from a seat it settles on the lamp-lit
    // saloon and opens far less.
    let eye_target = if shot_pose.interior {
        (1.0 + in_bore * 2.2) * 1.06
    } else {
        1.0 + dark * (EYE_OPEN - 1.0)
    };
    if ride.eye <= 0.0 {
        ride.eye = eye_target;
    }
    let eye_tau = if eye_target > ride.eye { 1.3 } else { 0.62 };
    ride.eye += (eye_target - ride.eye) * (1.0 - (-dt / eye_tau).exp());

    if let Ok((mut transform, mut projection)) = camera.single_mut() {
        let render_pos = shot_pose.position - Vec3::Z * origin.0;
        let render_target = shot_pose.target - Vec3::Z * origin.0;
        *transform =
            Transform::from_translation(render_pos).looking_at(render_target, shot_pose.up);
        if !ride.director {
            transform.rotate_y(ride.look_yaw);
            transform.rotate_local_x(ride.look_pitch);
        }
        let aspect = match &*projection {
            Projection::Perspective(p) => p.aspect_ratio.max(0.2),
            _ => 16.0 / 9.0,
        };
        let vertical =
            2.0 * ((shot_pose.fov.to_radians() / 2.0).tan() * (16.0 / 9.0) / aspect).atan();
        *projection = Projection::Perspective(PerspectiveProjection {
            fov: vertical,
            near: if shot_pose.interior {
                0.04
            } else if ride.mode == CameraMode::Tunnel {
                0.3
            } else {
                0.4
            },
            far: 16_000.0,
            ..default()
        });
    }
}

fn enter_mode(world: &World, ride: &mut Ride, shot: &mut ShotState, director: &mut DirectorClock) {
    ride.mode_time = 0.0;
    ride.look_yaw = 0.0;
    ride.look_pitch = 0.0;
    *shot = ShotState::default();
    shots::prepare(ride.mode, world, ride, shot);
    if ride.mode == CameraMode::Drone {
        director.timer = director.timer.max(7.0);
    }
}

fn update_train_transforms(
    origin: Res<RenderOrigin>,
    train: Res<Train>,
    mut roots: Query<(&train::VehicleRoot, &mut Transform)>,
) {
    for (root, mut transform) in &mut roots {
        let pose = &train.vehicles[root.index].pose;
        transform.translation = pose.position - Vec3::Z * origin.0;
        transform.rotation = pose.rotation;
    }
}

fn update_chunk_anchors(
    origin: Res<RenderOrigin>,
    mut anchors: Query<(&ChunkAnchor, &mut Transform)>,
) {
    if !origin.is_changed() {
        return;
    }
    for (anchor, mut transform) in &mut anchors {
        transform.translation.z = anchor.z0 - origin.0;
    }
}

fn stream_chunks(
    mut commands: Commands,
    world: Res<WorldRes>,
    ride: Res<Ride>,
    mut chunks: ResMut<Chunks>,
    mut grounds: ResMut<GroundGrids>,
) {
    let z = world.0.track.z_of_s_at(ride.s_front);
    let from = ((z - 900.0) / CHUNK_LEN).floor() as i32;
    let to = ((z + 2000.0) / CHUNK_LEN).floor() as i32;
    let centre = (z / CHUNK_LEN).floor() as i32;
    let mut needed: Vec<_> = (from..=to)
        .filter(|i| !chunks.loaded.contains_key(i) && !chunks.pending.contains_key(i))
        .collect();
    needed.sort_by_key(|i| (i - centre).abs());
    for index in needed {
        let z0 = index as f32 * CHUNK_LEN;
        let world = world.0.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { chunk::build(&world, z0) });
        let entity = commands.spawn(ChunkTask { index, task }).id();
        chunks.pending.insert(index, entity);
    }
    let mut remove = Vec::new();
    for (index, entity) in &chunks.loaded {
        if *index < from - 5 || *index > to + 5 {
            commands.entity(*entity).despawn();
            remove.push(*index);
        }
    }
    for index in remove {
        chunks.loaded.remove(&index);
        grounds.0.retain(|(i, _)| *i != index);
    }
}

#[allow(clippy::too_many_arguments)]
fn poll_chunks(
    mut commands: Commands,
    mut tasks: Query<(Entity, &mut ChunkTask)>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<WorldMaterials>,
    origin: Res<RenderOrigin>,
    mut chunks: ResMut<Chunks>,
    mut grounds: ResMut<GroundGrids>,
) {
    for (entity, mut task) in &mut tasks {
        if let Some(data) = check_ready(&mut task.task) {
            let index = task.index;
            grounds.insert(index, data.ground.clone());
            let chunk_entity =
                spawn_chunk(&mut commands, meshes.as_mut(), &materials, data, origin.0);
            chunks.loaded.insert(index, chunk_entity);
            chunks.pending.remove(&index);
            commands.entity(entity).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_sky(
    time: Res<Time>,
    tod: Res<TimeOfDay>,
    ride: Res<Ride>,
    origin: Res<RenderOrigin>,
    mut state: ResMut<SkyState>,
    handles: Res<SkyHandles>,
    refs: Res<SkyRefs>,
    mut sky_materials: ResMut<Assets<sky::SkyMaterial>>,
    mut water_materials: ResMut<Assets<sky::WaterMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sun: Query<
        (&mut DirectionalLight, &mut Transform),
        (With<SunLight>, Without<sky::SkyDome>),
    >,
    mut dome: Query<&mut Transform, (With<sky::SkyDome>, Without<SunLight>)>,
    camera: Query<
        (&Transform, &Projection),
        (With<CameraRig>, Without<SunLight>, Without<sky::SkyDome>),
    >,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut lens: Query<(&mut Film, &mut Bloom), With<CameraRig>>,
) {
    let p = &tod.params;
    let elapsed = ride.time;
    let pixel = camera
        .single()
        .map(|(_, projection)| {
            let vertical = match projection {
                Projection::Perspective(persp) => persp.fov,
                _ => 33.0f32.to_radians(),
            };
            2.0 * (vertical / 2.0).tan() / 1080.0
        })
        .unwrap_or(0.000_95);
    let camera_transform = camera
        .single()
        .map(|(transform, _)| *transform)
        .unwrap_or(Transform::IDENTITY);
    // The painted ridges ring the camera in true world metres.
    let true_position = camera_transform.translation + Vec3::Z * origin.0;
    let shifts = sky::ridge_shifts(true_position);

    state.timer += time.delta_secs();
    if state.timer > 0.6 && (p.t - state.last_t).abs() > 0.0015 {
        state.timer = 0.0;
        state.last_t = p.t;
        if let Some(mut material) = sky_materials.get_mut(&handles.material) {
            material.update(p);
        }
    }
    if let Some(mut material) = sky_materials.get_mut(&handles.material) {
        let u = &mut material.uniforms;
        u.frame = Vec4::new(elapsed * 0.00042, elapsed * 0.00017, pixel, elapsed);
        u.ridge_a = Vec4::new(shifts[0].x, shifts[0].y, shifts[1].x, shifts[1].y);
        u.ridge_b = Vec4::new(shifts[2].x, shifts[2].y, shifts[3].x, shifts[3].y);
    }
    if let Some(mut material) = water_materials.get_mut(&refs.water) {
        material.update(p, elapsed);
    }
    // The one sun, in the reference's light units; its key never drops below
    // 1.8 degrees even after the true sun has set.
    let light_dir = sky::sun_direction(p.sun_elevation.max(1.8));
    if let Ok((mut light, mut transform)) = sun.single_mut() {
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, -light_dir));
        light.color = Color::linear_rgb(p.sun_color[0], p.sun_color[1], p.sun_color[2]);
        light.illuminance = p.sun_intensity;
        light.shadow_depth_bias = 0.03;
        light.shadow_normal_bias = 2.5;
        light.shadow_maps_enabled = p.sun_elevation > -2.0;
    }
    if let Ok(mut transform) = dome.single_mut() {
        transform.translation = camera_transform.translation;
    }
    // The reference's hemisphere light: sky colour from above, ground colour
    // from below, at its own intensity. The sky environment itself arrives
    // through the view's environment map; the ground and the crop, which
    // shade themselves, thin it by their own account.
    let hemi = p.hemi_intensity * std::f32::consts::FRAC_1_PI;
    ambient.color = Color::linear_rgb(
        (p.hemi_sky[0] + p.hemi_ground[0]) * hemi,
        (p.hemi_sky[1] + p.hemi_ground[1]) * hemi,
        (p.hemi_sky[2] + p.hemi_ground[2]) * hemi,
    );
    ambient.brightness = 1.0;
    let interior = matches!(ride.mode, CameraMode::Interior | CameraMode::Cab);
    // With the eye open, the daylight beyond a tunnel mouth becomes real glare.
    let open = if interior {
        0.0
    } else {
        ((ride.eye - 1.0) / (EYE_OPEN - 1.0)).clamp(0.0, 1.0)
    };
    let Ok((mut film, mut bloom)) = lens.single_mut() else {
        return;
    };
    film.exposure = p.exposure * ride.eye * (1.0 + ride.dazzle);
    bloom.intensity = 0.2 + open * 0.16 + ride.glare * 0.4;
    bloom.prefilter.threshold = (1.35 - open * 0.86 - ride.glare * (1.0 - open) * 0.68).max(0.0);
    bloom.prefilter.threshold_softness = 0.01 + open * 0.3 + ride.glare * 0.25;
    if let Some(mut lamp) = materials.get_mut(&refs.lamp) {
        lamp.emissive = LinearRgba::rgb(1.0, 0.62, 0.24) * (0.1 + p.lamps * 34.0);
    }
    if let Some(mut window) = materials.get_mut(&refs.window) {
        window.emissive = LinearRgba::rgb(1.0, 0.68, 0.32) * (0.02 + p.lamps * 1.8);
    }
}

/// Re-evaluates the environment cubemap when the hour has moved enough to
/// show in its light. A 64-face cube of a few hundred directions is cheap
/// enough to fill on the main thread about twice a second.
/// The ground follows the hour, the clock and the render origin every frame:
/// its grain tiles over the true world, so it must not swim when the origin jumps.
fn update_ground(
    ride: Res<Ride>,
    tod: Res<TimeOfDay>,
    origin: Res<RenderOrigin>,
    materials: Res<WorldMaterials>,
    mut ground_assets: ResMut<Assets<crate::ground::GroundMaterial>>,
    mut track_assets: ResMut<Assets<crate::trackway::TrackMaterial>>,
) {
    let land = crate::ground::uniforms(&tod.params, ride.time, origin.0);
    if let Some(mut material) = track_assets.get_mut(&materials.track) {
        material.extension.uniforms = crate::trackway::TrackUniforms::of(&land, &tod.params);
    }
    if let Some(mut material) = ground_assets.get_mut(&materials.ground) {
        material.extension.uniforms = land;
    }
}

fn update_environment(
    time: Res<Time>,
    tod: Res<TimeOfDay>,
    environment: Res<Environment>,
    mut clock: ResMut<EnvironmentClock>,
    mut images: ResMut<Assets<Image>>,
) {
    clock.timer += time.delta_secs();
    if clock.timer < 0.5 || (tod.params.t - clock.last_t).abs() < 0.001 {
        return;
    }
    clock.timer = 0.0;
    clock.last_t = tod.params.t;
    let Some(mut image) = images.get_mut(&environment.0) else {
        return;
    };
    let fresh = sky::environment_image(&tod.params, image.width());
    image.data = fresh.data;
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sheet {
    Data,
    Cutout,
    Decals,
}

/// RGBA data sheets have four independent channels. Only a cutout uses
/// the fourth channel to weight colours at the edge of a visible texel.
fn mip_chain(data: &mut Vec<u8>, base_w: u32, base_h: u32, max_levels: u32, sheet: Sheet) -> u32 {
    let levels = (base_w.max(base_h).ilog2() + 1).min(max_levels);
    let linear = std::array::from_fn::<_, 256, _>(|i| Srgba::gamma_function(i as f32 / 255.0));
    let (mut w, mut h) = (base_w, base_h);
    for _ in 1..levels {
        let previous = data.len() - (w * h * 4) as usize;
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut mip = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0u32; 4];
                let mut weighted = [0u32; 3];
                let mut radiance = [0.0; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (x * 2 + dx).min(w - 1);
                    let sy = (y * 2 + dy).min(h - 1);
                    let o = previous + ((sy * w + sx) * 4) as usize;
                    let alpha = u32::from(data[o + 3]);
                    for c in 0..3 {
                        sum[c] += u32::from(data[o + c]);
                        weighted[c] += u32::from(data[o + c]) * alpha;
                        if sheet == Sheet::Decals {
                            radiance[c] += linear[data[o + c] as usize];
                        }
                    }
                    sum[3] += alpha;
                }
                let t = ((y * nw + x) * 4) as usize;
                for c in 0..3 {
                    mip[t + c] = match (sheet, weighted[c].checked_div(sum[3])) {
                        (Sheet::Cutout, Some(colour)) => colour as u8,
                        (Sheet::Decals, _) => (255.0
                            * Srgba::gamma_function_inverse(radiance[c] * 0.25))
                        .round() as u8,
                        _ => ((sum[c] + 2) / 4) as u8,
                    };
                }
                mip[t + 3] = ((sum[3] + 2) / 4) as u8;
            }
        }
        data.extend_from_slice(&mip);
        w = nw;
        h = nh;
    }
    levels
}

/// A tiling sheet read the way the reference reads its own: filtered, with a
/// mip chain and 8x anisotropy, so its grain keeps its far levels from shimmering.
fn tiling_image(png: &[u8], sheet: &'static str) -> Image {
    filtered_image(png, sheet, Sheet::Data)
}

fn filtered_image(png: &[u8], label: &'static str, sheet: Sheet) -> Image {
    let addressing = if sheet == Sheet::Decals {
        ImageAddressMode::ClampToEdge
    } else {
        ImageAddressMode::Repeat
    };
    with_mips(
        Image::from_buffer(
            png,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            sheet == Sheet::Decals,
            ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: addressing,
                address_mode_v: addressing,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 8,
                ..default()
            }),
            RenderAssetUsages::RENDER_WORLD,
        )
        .expect(label),
        sheet,
    )
}

pub(crate) fn with_mips(mut image: Image, sheet: Sheet) -> Image {
    let (w, h) = (image.width(), image.height());
    if let Some(data) = image.data.as_mut() {
        image.texture_descriptor.mip_level_count = mip_chain(data, w, h, u32::MAX, sheet);
    }
    image
}

/// The reference's coverage-preserving mip chain for an alpha atlas. A box
/// filter would thin alpha-tested foliage until it vanished with distance, so
/// every level is re-scaled per cell until it keeps the base level's share of
/// texels above `cutoff`; colour is dilated into transparent texels so edges
/// do not darken. `cells` are `[x, y, width, height]` in base texels and the
/// chain stops at `levels`, as the reference's does.
pub(crate) fn with_coverage_mips<const N: usize>(
    mut image: Image,
    cells: [[u32; 4]; N],
    levels: u32,
    cutoff: f32,
) -> Image {
    let (base_w, base_h) = (image.width() as usize, image.height() as usize);
    let Some(data) = image.data.as_mut() else {
        return image;
    };
    let levels = mip_chain(data, base_w as u32, base_h as u32, levels, Sheet::Cutout) as usize;
    let cut = cutoff * 255.0;
    let size = |level: usize| ((base_w >> level).max(1), (base_h >> level).max(1));
    let mut offsets = Vec::with_capacity(levels + 1);
    let mut offset = 0;
    for level in 0..=levels {
        offsets.push(offset);
        offset += size(level).0 * size(level).1 * 4;
    }
    // Colour dilation from the next coarser level into fully transparent texels.
    for level in (0..levels.saturating_sub(1)).rev() {
        let (lw, lh) = size(level);
        let (cw, ch) = size(level + 1);
        let (lo, co) = (offsets[level], offsets[level + 1]);
        for y in 0..lh {
            for x in 0..lw {
                let o = lo + (y * lw + x) * 4;
                if data[o + 3] > 8 {
                    continue;
                }
                let p = co + ((y >> 1).min(ch - 1) * cw + (x >> 1).min(cw - 1)) * 4;
                let colour = [data[p], data[p + 1], data[p + 2]];
                data[o..o + 3].copy_from_slice(&colour);
            }
        }
    }
    // The coverage each cell keeps at the base level is every smaller level's target.
    let mut targets = [0.0f32; N];
    for (ci, &[x, y, cw, ch]) in cells.iter().enumerate() {
        let mut n = 0u32;
        for ty in y as usize..((y + ch) as usize).min(base_h) {
            for tx in x as usize..((x + cw) as usize).min(base_w) {
                if f32::from(data[(ty * base_w + tx) * 4 + 3]) > cut {
                    n += 1;
                }
            }
        }
        targets[ci] = n as f32 / (cw * ch) as f32;
    }
    for (level, pair) in offsets.windows(2).enumerate().skip(1) {
        let (lw, lh) = size(level);
        let lo = pair[0];
        for (ci, &[x, y, cw, ch]) in cells.iter().enumerate() {
            let x0 = (x >> level) as usize;
            let y0 = (y >> level) as usize;
            let x1 = (((x + cw) >> level) as usize).max(x0 + 1).min(lw);
            let y1 = (((y + ch) >> level) as usize).max(y0 + 1).min(lh);
            if targets[ci] <= 0.0 || x0 >= x1 || y0 >= y1 {
                continue;
            }
            let mut alphas = Vec::with_capacity((x1 - x0) * (y1 - y0));
            for ty in y0..y1 {
                for tx in x0..x1 {
                    alphas.push(data[lo + (ty * lw + tx) * 4 + 3]);
                }
            }
            alphas.sort_unstable_by(|a, b| b.cmp(a));
            let keep = ((targets[ci] * alphas.len() as f32).round() as i64 - 1)
                .clamp(0, alphas.len() as i64 - 1) as usize;
            let threshold = u32::from(alphas[keep]).max(1);
            let scale = ((cut + 1.0) / threshold as f32).clamp(1.0, 3.2);
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let o = lo + (ty * lw + tx) * 4 + 3;
                    data[o] = ((f32::from(data[o]) * scale).min(255.0)) as u8;
                }
            }
        }
    }
    image.texture_descriptor.mip_level_count = levels as u32;
    image
}

#[derive(Resource)]
pub struct CaptureCamera(pub Entity);

#[derive(Resource)]
pub struct CaptureTarget(pub Handle<Image>);

#[derive(Resource)]
struct CapturePlan {
    path: Option<String>,
    after: f32,
    target: Option<Handle<Image>>,
    timer: f32,
    ready_frames: u8,
}

/// Decode the upstream foliage data sheet (R luminance, G yellowness, B twig)
/// into leaf and bark albedo, so per-tree vertex tints modulate real colours.
fn decode_foliage() -> Image {
    let png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/foliage-atlas.png"
    ));
    let source = Image::from_buffer(
        png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::linear(),
        RenderAssetUsages::MAIN_WORLD,
    )
    .expect("foliage atlas");
    let width = source.width() as usize;
    let height = source.height() as usize;
    let src = source.data.as_ref().expect("foliage pixels");
    let mut out = vec![0u8; width * height * 4];
    for i in 0..width * height {
        let lum = src[i * 4] as f32 / 255.0;
        let yellow = src[i * 4 + 1] as f32 / 255.0;
        let twig = src[i * 4 + 2] as f32 / 255.0;
        let leaf = crate::core::mix3([0.19, 0.34, 0.12], [0.52, 0.50, 0.16], yellow);
        let scale = 0.35 + 0.95 * lum;
        let bark = [0.30, 0.22, 0.14];
        let t = (twig * 1.4).min(1.0);
        for c in 0..3 {
            let leaf_c = (leaf[c] * scale).min(1.0);
            out[i * 4 + c] = ((leaf_c + (bark[c] - leaf_c) * t) * 255.0) as u8;
        }
        out[i * 4 + 3] = src[i * 4 + 3];
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        out,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The lamps of the cab and of the saloon light their own interior only.
fn cabin_lamps(ride: Res<Ride>, mut lamps: Query<(&CabinLamp, &mut Visibility, &mut PointLight)>) {
    for (lamp, mut visibility, mut light) in &mut lamps {
        // The firebox burns all day. Saloon lamps follow dusk and tunnels.
        light.intensity = lamp.flux
            * if lamp.mode == CameraMode::Cab {
                1.0
            } else {
                ride.interior_lamps
            };
        *visibility = if ride.mode == lamp.mode {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

fn hide_train_proxies(mut commands: Commands, names: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &names {
        if name.as_str().contains("shadow") {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }
}

pub(crate) static FREEZE: std::sync::LazyLock<Option<f32>> = std::sync::LazyLock::new(|| {
    std::env::var("GOLDEN_LINE_FREEZE")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|at: &f32| at.is_finite())
});

fn simulation_step(delta: f32, elapsed: f32, freeze: Option<f32>) -> f32 {
    let dt = delta.min(0.05);
    // A held take is composed at 60 Hz. Group three ticks per render so
    // slow GPU readback cannot change the number of simulation steps.
    freeze.map_or(dt, |at| {
        if dt > 0.0 {
            let next = ((elapsed * 20.0).round() + 1.0) / 20.0;
            (next.min(at) - elapsed).max(0.0)
        } else {
            0.0
        }
    })
}

fn setup_capture(mut commands: Commands, target: Option<Res<CaptureTarget>>) {
    let path = std::env::var("GOLDEN_LINE_SHOT").ok();
    info!("capture path: {path:?}");
    commands.insert_resource(CapturePlan {
        path,
        after: std::env::var("GOLDEN_LINE_CAPTURE_AFTER")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15.0),
        target: target.map(|target| target.0.clone()),
        timer: 0.0,
        ready_frames: 0,
    });
}

fn debug_capture(
    time: Res<Time>,
    ride: Res<Ride>,
    chunks: Res<Chunks>,
    world: Res<WorldRes>,
    mut plan: ResMut<CapturePlan>,
    mut commands: Commands,
) {
    if plan.path.is_none() {
        return;
    }
    plan.timer += time.delta_secs();
    if !chunks.ready_at(world.0.track.z_of_s_at(ride.s_front)) {
        plan.ready_frames = 0;
        return;
    }
    // Mesh extraction, preparation and queueing follow the main-world spawn.
    plan.ready_frames = plan.ready_frames.saturating_add(1);
    if plan.ready_frames < 4 || plan.timer <= plan.after || FREEZE.is_some_and(|at| ride.time < at)
    {
        return;
    }
    let Some(path) = plan.path.take() else { return };
    info!("Capture at {:.3} s, front {:.2} m", ride.time, ride.s_front);
    let screenshot = match plan.target.take() {
        Some(target) => Screenshot::image(target),
        None => Screenshot::primary_window(),
    };
    // GPU readback can outlive an arbitrary delay on a busy adapter.
    let mut save = save_to_disk(path);
    commands.spawn(screenshot).observe(
        move |event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            save(event);
            exit.write(AppExit::Success);
        },
    );
}

// Keep the module's imports and helper functions explicit for the future
// sound and station work; they are part of the ported contract.
#[allow(dead_code)]
fn town_ahead(world: &World, s_front: f32) -> Option<String> {
    let seg = world
        .layout
        .next_of_type(SegmentType::Town, world.track.z_of_s_at(s_front));
    world
        .terrain
        .feature(&seg)
        .town
        .as_ref()
        .map(|p| p.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smallest_mip_covers_the_entire_sheet() {
        let mut pixels = (0..16)
            .flat_map(|i| [if i < 8 { 0 } else { 200 }, 0, 0, 255])
            .collect::<Vec<_>>();
        assert_eq!(mip_chain(&mut pixels, 4, 4, 3, Sheet::Cutout), 3);
        assert_eq!(&pixels[pixels.len() - 4..], &[100, 0, 0, 255]);
    }

    #[test]
    fn lettering_filters_in_linear_light() {
        let mut pixels = vec![255, 255, 255, 255, 0, 0, 0, 0];
        mip_chain(&mut pixels, 2, 1, 7, Sheet::Decals);
        assert_eq!(pixels[8..], [188, 188, 188, 128]);
    }

    #[test]
    fn data_and_cutouts_filter_independent_and_coverage_channels() {
        let mut data = vec![200, 0, 0, 255, 0, 0, 0, 0];
        let mut cutout = data.clone();
        assert_eq!(mip_chain(&mut data, 2, 1, 7, Sheet::Data), 2);
        mip_chain(&mut cutout, 2, 1, 7, Sheet::Cutout);
        assert_eq!(data[8..], [100, 0, 0, 128]);
        assert_eq!(cutout[8..], [200, 0, 0, 128]);
    }

    #[test]
    fn frozen_ride_stops_on_the_requested_frame() {
        let mut elapsed = 0.0;
        for _ in 0..90 {
            elapsed += simulation_step(0.047, elapsed, Some(3.0));
        }
        assert_eq!(elapsed, 3.0);
        assert_eq!(simulation_step(0.25, elapsed, None), 0.05);
    }

    #[test]
    fn a_remote_tunnel_start_waits_for_both_sides_of_the_portal() {
        let mut chunks = Chunks::default();
        let z = 3221.0;
        for i in 13..=23 {
            if i != 16 {
                chunks.loaded.insert(i, Entity::PLACEHOLDER);
            }
        }
        assert!(!chunks.ready_at(z));
        chunks.loaded.insert(16, Entity::PLACEHOLDER);
        assert!(chunks.ready_at(z));
        assert!(!chunks.ready_at(1675.0));
    }

    #[test]
    fn crossing_an_origin_boundary_keeps_loaded_track_with_the_train() {
        let mut app = App::new();
        app.insert_resource(RenderOrigin(snapped_origin(2047.0)))
            .add_systems(Update, update_chunk_anchors);
        let id = app
            .world_mut()
            .spawn((ChunkAnchor { z0: 2000.0 }, Transform::default()))
            .id();
        for z in [2047.0, 2048.0, 3072.0, -0.5] {
            let origin = snapped_origin(z);
            assert!((0.0..ORIGIN_STEP).contains(&(z - origin)));
            app.world_mut().resource_mut::<RenderOrigin>().0 = origin;
            app.update();
            let anchor = app
                .world()
                .get::<Transform>(id)
                .expect("loaded track")
                .translation
                .z;
            assert_eq!(anchor + origin, 2000.0);
        }
    }

    #[test]
    fn evicting_a_chunk_removes_its_track_and_other_surfaces() {
        let mut app = App::new();
        let mut meshes = Assets::<Mesh>::default();
        let materials = WorldMaterials {
            ground: default(),
            track: default(),
            opaque: default(),
            leaves: default(),
            grass: default(),
            water: default(),
        };
        let mesh = || Mesh::from(Cuboid::default());
        let chunk = ChunkData {
            z0: 1600.0,
            terrain: mesh(),
            track: mesh(),
            opaque: mesh(),
            grass: Some(mesh()),
            leaves: Some(mesh()),
            water: Some(mesh()),
            ground: Arc::new(chunk::GroundGrid {
                z0: 1600.0,
                row_x: vec![],
                data: vec![],
            }),
        };
        let world = app.world_mut();
        let anchor = spawn_chunk(
            &mut world.commands(),
            &mut meshes,
            &materials,
            chunk,
            2048.0,
        );
        world.flush();
        let mut surfaces = world.query::<&Mesh3d>();
        assert_eq!(surfaces.iter(world).count(), 6);
        world.despawn(anchor);
        assert_eq!(surfaces.iter(world).count(), 0);
    }

    #[test]
    fn camera_cuts_switch_only_the_corresponding_lamps() {
        use CameraMode::{Cab, Drone, Interior, Trackside};
        let mut app = App::new();
        app.init_resource::<Ride>().add_systems(Update, cabin_lamps);
        let lamps = [Cab, Interior].map(|mode| {
            app.world_mut()
                .spawn((
                    CabinLamp { mode, flux: 9.0 },
                    PointLight::default(),
                    Visibility::Hidden,
                ))
                .id()
        });
        for mode in [Drone, Cab, Interior, Trackside] {
            app.world_mut().resource_mut::<Ride>().mode = mode;
            app.update();
            let lit =
                lamps.map(|lamp| app.world().get::<Visibility>(lamp) == Some(&Visibility::Visible));
            assert_eq!(lit, [mode == Cab, mode == Interior]);
        }
        assert_eq!(
            app.world()
                .get::<PointLight>(lamps[1])
                .expect("saloon")
                .intensity,
            0.0
        );
        app.world_mut().resource_mut::<Ride>().interior_lamps = 0.9;
        app.update();
        assert!(
            (app.world()
                .get::<PointLight>(lamps[1])
                .expect("saloon")
                .intensity
                - 8.1)
                .abs()
                < 1e-5
        );
    }
}
