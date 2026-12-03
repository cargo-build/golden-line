//! Application shell: resources, streaming, input, the camera and the frame loop.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::anti_alias::smaa::Smaa;
use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::{AssetPlugin, RenderAssetUsages, embedded_asset};
use bevy::camera::{Exposure, Hdr, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy::input::mouse::MouseMotion;
use bevy::light::{DirectionalLightShadowMap, NotShadowCaster};
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::Screenshot;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, DebandDither};
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use bevy::window::{ExitCondition, WindowResolution};
use bevy::winit::{UpdateMode, WinitPlugin, WinitSettings};

use crate::chunk::{self, ChunkData};
use crate::config::{CHUNK_LEN, CRUISE, MAX_SPEED, ORIGIN_STEP, SEED, START_Z};
use crate::consist::Train;
use crate::core::Rng;
use crate::hud::StationBoard;
use crate::layout::SegmentType;
use crate::shots::{self, CameraMode, ShotState};
use crate::sky::{self, FillLight, SkyHandles, SkyRefs, SkyState, SunLight};
use crate::tod::TimeOfDay;
use crate::train;
use crate::world::World;

#[derive(Resource)]
pub struct WorldRes(pub Arc<World>);

#[derive(Resource)]
pub struct RenderOrigin(pub f32);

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
}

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
        }
    }
}

#[derive(Resource, Clone)]
pub struct WorldMaterials {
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
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.55, 0.62, 0.75),
            brightness: 120.0,
            ..default()
        })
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
        MaterialPlugin::<sky::SkyMaterial>::default(),
        MaterialPlugin::<sky::WaterMaterial>::default(),
    ));
    app.add_systems(
        Startup,
        (
            setup,
            crate::hud::setup_hud,
            crate::effects::setup,
            crate::audio::setup,
            setup_capture,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (
            simulate,
            update_train_transforms,
            train::update_wheels,
            update_chunk_anchors,
            stream_chunks,
            poll_chunks,
            update_sky,
            crate::effects::update,
            crate::audio::handle,
            crate::hud::update_hud,
            hide_train_proxies,
            debug_capture,
        )
            .chain(),
    )
    .run();
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sky_assets: ResMut<Assets<sky::SkyMaterial>>,
    mut water_assets: ResMut<Assets<sky::WaterMaterial>>,
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    settings: Res<WinitSettings>,
) {
    info!("winit settings: {settings:?}");
    let world = World::new(SEED);
    let s_start = world.track.s_of_z_at(START_Z);
    let origin_z = (world.track.z_of_s_at(s_start) / ORIGIN_STEP).round() * ORIGIN_STEP;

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
    commands.insert_resource(ride);

    let start_t = std::env::var("GOLDEN_LINE_TOD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.1);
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
    let mut noise_image = Image::from_buffer(
        noise_png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("noise texture");
    if let Some(data) = noise_image.data.as_mut() {
        for pixel in data.chunks_mut(4) {
            pixel[1] = pixel[0];
            pixel[2] = pixel[0];
        }
    }
    let noise_texture = images.add(noise_image);
    // The sky needs the three independent noise channels, not the grey ground
    // grain, or the cumulus loses its octaves and turns into a flat wash.
    let sky_noise_image = Image::from_buffer(
        noise_png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
            address_mode_u: bevy::image::ImageAddressMode::Repeat,
            address_mode_v: bevy::image::ImageAddressMode::Repeat,
            ..default()
        }),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("sky noise texture");
    let sky_noise = images.add(sky_noise_image);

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
        opaque: opaque.clone(),
        leaves: leaves.clone(),
        grass: grass.clone(),
        water: water.clone(),
    };
    commands.insert_resource(world_materials.clone());

    // The train.
    let train_meshes = train::setup_meshes(meshes.as_mut());
    let train_materials = train::setup_materials(materials.as_mut(), &asset_server);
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
                    intensity: 1800.0,
                    range: 8.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 1.9, -5.0),
            ));
        });
    }
    if let Some(root) = roots.get(crate::consist::CAMERA_COACH).copied() {
        commands.entity(root).with_children(|p| {
            p.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.72, 0.42),
                    intensity: 900.0,
                    range: 9.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(1.05, 1.65, 0.15),
            ));
            p.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.78, 0.5),
                    intensity: 500.0,
                    range: 7.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 2.7, -4.0),
            ));
        });
    }
    train.roots = roots;
    commands.insert_resource(train);
    commands.insert_resource(train_meshes);
    commands.insert_resource(train_materials.clone());

    // Camera. A capture run renders to an offscreen image and never opens a window.
    let capture_target = (std::env::var_os("GOLDEN_LINE_SHOT").is_some()
        && std::env::var_os("GOLDEN_LINE_WINDOW").is_none())
    .then(|| {
        let mut image = Image::new_target_texture(1920, 1080, TextureFormat::Rgba8UnormSrgb, None);
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        images.add(image)
    });
    let mut camera_entity = commands.spawn((
        Camera3d::default(),
        Hdr,
        Projection::Perspective(PerspectiveProjection {
            fov: 33.0f32.to_radians(),
            near: 0.4,
            far: 16_000.0,
            ..default()
        }),
        Transform::from_translation(Vec3::new(0.0, 6.0, -20.0)),
        Tonemapping::AcesFitted,
        ColorGrading {
            global: ColorGradingGlobal {
                post_saturation: 1.06,
                ..default()
            },
            ..default()
        },
        DebandDither::Enabled,
        ContactShadows {
            length: 3.5,
            thickness: 0.55,
            ..default()
        },
        ScreenSpaceAmbientOcclusion::default(),
        Smaa::default(),
        Msaa::Off,
        Exposure { ev100: 9.6 },
        DistanceFog {
            color: Color::linear_rgb(0.82, 0.66, 0.52),
            falloff: FogFalloff::Exponential { density: 0.0002 },
            directional_light_color: Color::linear_rgb(0.8, 0.55, 0.35),
            directional_light_exponent: 8.0,
        },
        Bloom {
            intensity: 0.05,
            ..Bloom::NATURAL
        },
        CameraRig,
    ));
    if let Some(target) = &capture_target {
        camera_entity.insert(RenderTarget::Image(target.clone().into()));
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
        0.0,
    ));
    commands.spawn((
        Mesh3d(sky_mesh.clone()),
        MeshMaterial3d(sky_material.clone()),
        Transform::default(),
        sky::SkyDome,
    ));
    sky::spawn_sun(&mut commands);
    sky::spawn_fill(&mut commands);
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
    let entity = commands
        .spawn((
            Mesh3d(meshes.add(data.opaque)),
            MeshMaterial3d(materials.opaque.clone()),
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            ChunkAnchor { z0: data.z0 },
        ))
        .id();
    if let Some(leaves) = data.leaves {
        commands.spawn((
            Mesh3d(meshes.add(leaves)),
            MeshMaterial3d(materials.leaves.clone()),
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            ChunkAnchor { z0: data.z0 },
        ));
    }
    if let Some(grass) = data.grass {
        commands.spawn((
            Mesh3d(meshes.add(grass)),
            MeshMaterial3d(materials.grass.clone()),
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            ChunkAnchor { z0: data.z0 },
            NotShadowCaster,
        ));
    }
    if let Some(water_mesh) = data.water {
        commands.spawn((
            Mesh3d(meshes.add(water_mesh)),
            MeshMaterial3d(materials.water.clone()),
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            ChunkAnchor { z0: data.z0 },
            NotShadowCaster,
        ));
    }
    entity
}

#[allow(clippy::too_many_arguments)]
fn simulate(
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
    origin: Res<RenderOrigin>,
) {
    let dt = time.delta_secs().min(0.05);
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

    let shot_pose = shots::pose(&world.0, &train, &ride, &mut shot, dt);
    if tod.wants_new_day() && shots::inside_tunnel(&world.0, shot_pose.position) > 0.9 {
        tod.new_day();
    }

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
            near: if shot_pose.interior { 0.04 } else { 0.4 },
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
    mut anchors: Query<(&ChunkAnchor, &mut Transform), Changed<RenderOrigin>>,
) {
    for (anchor, mut transform) in &mut anchors {
        transform.translation.z = anchor.z0 - origin.0;
    }
}

fn stream_chunks(
    mut commands: Commands,
    world: Res<WorldRes>,
    ride: Res<Ride>,
    mut chunks: ResMut<Chunks>,
) {
    let z = world.0.track.z_of_s_at(ride.s_front);
    let from = ((z - 900.0) / CHUNK_LEN).floor() as i32;
    let to = ((z + 2000.0) / CHUNK_LEN).floor() as i32;
    for index in from..=to {
        if chunks.loaded.contains_key(&index) || chunks.pending.contains_key(&index) {
            continue;
        }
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
) {
    for (entity, mut task) in &mut tasks {
        if let Some(data) = check_ready(&mut task.task) {
            let index = task.index;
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
    mut state: ResMut<SkyState>,
    ride: Res<Ride>,
    handles: Res<SkyHandles>,
    refs: Res<SkyRefs>,
    mut sky_materials: ResMut<Assets<sky::SkyMaterial>>,
    mut water_materials: ResMut<Assets<sky::WaterMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sun: Query<
        (&mut DirectionalLight, &mut Transform),
        (With<SunLight>, Without<sky::SkyDome>, Without<FillLight>),
    >,
    mut fill: Query<
        (&mut DirectionalLight, &mut Transform),
        (With<FillLight>, Without<SunLight>, Without<sky::SkyDome>),
    >,
    mut dome: Query<&mut Transform, (With<sky::SkyDome>, Without<SunLight>, Without<FillLight>)>,
    camera: Query<&GlobalTransform, With<CameraRig>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut exposure: Query<&mut Exposure, With<CameraRig>>,
    mut fog: Query<&mut DistanceFog>,
) {
    state.timer += time.delta_secs();
    let p = &tod.params;
    if state.timer > 0.6 && (p.t - state.last_t).abs() > 0.0015 {
        state.timer = 0.0;
        state.last_t = p.t;
        if let Some(mut material) = sky_materials.get_mut(&handles.material) {
            material.update(p);
        }
    }
    if let Some(mut material) = sky_materials.get_mut(&handles.material) {
        material.uniforms.cloud_shift.x = time.elapsed_secs() * 0.0006;
        material.uniforms.cloud_shift.y = time.elapsed_secs() * 0.0002;
    }
    if let Some(mut material) = water_materials.get_mut(&refs.water) {
        material.update(p, time.elapsed_secs());
    }
    let light_dir = sky::sun_direction(p.sun_elevation.max(1.8));
    if let Ok((mut light, mut transform)) = sun.single_mut() {
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, -light_dir));
        light.color = Color::linear_rgb(p.sun_color[0], p.sun_color[1], p.sun_color[2]);
        light.illuminance = p.sun_intensity * 3200.0;
        light.shadow_depth_bias = 0.03;
        light.shadow_normal_bias = 1.5;
        light.shadow_maps_enabled = p.sun_elevation > -2.0;
    }
    if let Ok((mut light, mut transform)) = fill.single_mut() {
        let fill_dir = Vec3::new(-light_dir.x, 0.35, -light_dir.z).normalize_or_zero();
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, fill_dir));
        light.color = Color::linear_rgb(
            p.sun_color[0] * 0.55 + p.hemi_ground[0] * 0.45,
            p.sun_color[1] * 0.55 + p.hemi_ground[1] * 0.45,
            p.sun_color[2] * 0.55 + p.hemi_ground[2] * 0.45,
        );
        light.illuminance = p.sun_intensity * 1400.0;
        light.shadow_maps_enabled = false;
    }
    if let Ok(mut transform) = dome.single_mut()
        && let Ok(camera) = camera.single()
    {
        transform.translation = camera.translation();
    }
    ambient.color = Color::linear_rgb(
        p.hemi_sky[0] * 0.55 + p.hemi_ground[0] * 0.45,
        p.hemi_sky[1] * 0.55 + p.hemi_ground[1] * 0.45,
        p.hemi_sky[2] * 0.55 + p.hemi_ground[2] * 0.45,
    );
    ambient.brightness = 3900.0 * p.hemi_intensity;
    if let Ok(mut exposure) = exposure.single_mut() {
        exposure.ev100 = match ride.mode {
            CameraMode::Interior => 10.8,
            CameraMode::Cab => 10.8,
            CameraMode::Tunnel => 10.4,
            _ => 9.6,
        };
    }
    if let Ok(mut fog) = fog.single_mut() {
        let forward = camera
            .single()
            .map(|c| c.forward().as_vec3())
            .unwrap_or(Vec3::NEG_Z);
        let haze = sky::haze_color(forward, p);
        fog.color = Color::linear_rgb(haze[0], haze[1], haze[2]);
        fog.falloff = FogFalloff::Exponential {
            density: p.fog_density * 1.35,
        };
        fog.directional_light_color =
            Color::linear_rgb(p.fog_sun[0] * 0.8, p.fog_sun[1] * 0.8, p.fog_sun[2] * 0.8);
        fog.directional_light_exponent = 8.0;
    }
    if let Some(mut lamp) = materials.get_mut(&refs.lamp) {
        lamp.emissive = LinearRgba::rgb(1.0, 0.62, 0.24) * (0.1 + p.lamps * 34.0);
    }
    if let Some(mut window) = materials.get_mut(&refs.window) {
        window.emissive = LinearRgba::rgb(1.0, 0.68, 0.32) * (0.02 + p.lamps * 1.8);
    }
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
    taken: bool,
    exiting: bool,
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

fn hide_train_proxies(mut commands: Commands, names: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &names {
        if name.as_str().contains("shadow") {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }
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
        taken: false,
        exiting: false,
    });
}

fn debug_capture(
    time: Res<Time>,
    mut plan: ResMut<CapturePlan>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(path) = plan.path.clone() else {
        return;
    };
    plan.timer += time.delta_secs();
    let after = plan.after;
    if !plan.taken && plan.timer > after {
        info!("taking screenshot after {:.1}s", plan.timer);
        plan.taken = true;
        plan.timer = 0.0;
        let screenshot = match &plan.target {
            Some(target) => Screenshot::image(target.clone()),
            None => Screenshot::primary_window(),
        };
        commands
            .spawn(screenshot)
            .observe(bevy::render::view::screenshot::save_to_disk(path));
    }
    if plan.taken && !plan.exiting && plan.timer > 4.0 {
        plan.exiting = true;
        exit.write(AppExit::Success);
    }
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
