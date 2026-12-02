//! Application shell: resources, streaming, input, the camera and the frame loop.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::MouseMotion;
use bevy::light::NotShadowCaster;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::DebandDither;
use bevy::render::view::screenshot::Screenshot;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};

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
            photo: false,
            mode: CameraMode::Drone,
            mode_time: 0.0,
            look_yaw: 0.0,
            look_pitch: 0.0,
        }
    }
}

#[derive(Resource)]
pub struct WorldMaterials {
    pub opaque: Handle<StandardMaterial>,
    pub water: Handle<StandardMaterial>,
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
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.04, 0.03, 0.03)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.55, 0.62, 0.75),
            brightness: 120.0,
            ..default()
        })
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                name: Some("golden-line".into()),
                title: "The Golden Line".into(),
                focused: false,
                ..default()
            }),
            ..default()
        }))
        .add_systems(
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
                debug_capture,
            )
                .chain(),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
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

    let mut tod = TimeOfDay::new(0.1);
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

    // Static world material: one vertex-coloured material for ground, track,
    // trees and buildings, so a chunk is a single draw call.
    let opaque = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        metallic: 0.0,
        cull_mode: None,
        ..default()
    });
    let water = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.09, 0.12, 0.15),
        perceptual_roughness: 0.07,
        metallic: 0.45,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(WorldMaterials {
        opaque: opaque.clone(),
        water: water.clone(),
    });

    // The train.
    let train_meshes = train::setup_meshes(meshes.as_mut());
    let train_materials = train::setup_materials(materials.as_mut());
    let mut train = Train::new();
    train.update(&world.track, s_start, 0.0, CRUISE);
    let roots = train::spawn_train(&mut commands, &train_meshes, &train_materials, &train);
    train.roots = roots;
    commands.insert_resource(train);
    commands.insert_resource(train_meshes);
    commands.insert_resource(train_materials.clone());

    // Camera.
    let camera = commands
        .spawn((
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
            DebandDither::Enabled,
            Msaa::Sample4,
            Exposure { ev100: 9.7 },
            DistanceFog {
                color: Color::linear_rgb(0.82, 0.66, 0.52),
                falloff: FogFalloff::Exponential { density: 0.0002 },
                directional_light_color: Color::linear_rgb(0.8, 0.55, 0.35),
                directional_light_exponent: 8.0,
            },
            Bloom {
                intensity: 0.10,
                ..Bloom::NATURAL
            },
            CameraRig,
        ))
        .id();
    let _ = camera;

    // Sky dome and the one sun.
    let sky_mesh = meshes.add(sky::build_sky_mesh(&sky_params));
    let sky_material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    });
    commands.spawn((
        Mesh3d(sky_mesh.clone()),
        MeshMaterial3d(sky_material.clone()),
        Transform::default(),
        sky::SkyDome,
    ));
    sky::spawn_sun(&mut commands);
    sky::spawn_fill(&mut commands);
    commands.insert_resource(SkyHandles {
        dome: sky_mesh.clone(),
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
            &opaque,
            &water,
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
    opaque: &Handle<StandardMaterial>,
    water: &Handle<StandardMaterial>,
    data: ChunkData,
    origin_z: f32,
) -> Entity {
    let entity = commands
        .spawn((
            Mesh3d(meshes.add(data.opaque)),
            MeshMaterial3d(opaque.clone()),
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            ChunkAnchor { z0: data.z0 },
        ))
        .id();
    if let Some(water_mesh) = data.water {
        commands.spawn((
            Mesh3d(meshes.add(water_mesh)),
            MeshMaterial3d(water.clone()),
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
            let chunk_entity = spawn_chunk(
                &mut commands,
                meshes.as_mut(),
                &materials.opaque,
                &materials.water,
                data,
                origin.0,
            );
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
    handles: Res<SkyHandles>,
    refs: Res<SkyRefs>,
    mut meshes: ResMut<Assets<Mesh>>,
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
    mut fog: Query<&mut DistanceFog>,
) {
    state.timer += time.delta_secs();
    let p = &tod.params;
    if state.timer > 0.6 && (p.t - state.last_t).abs() > 0.0015 {
        state.timer = 0.0;
        state.last_t = p.t;
        if let Some(mut mesh) = meshes.get_mut(&handles.dome) {
            *mesh = sky::build_sky_mesh(p);
        }
    }
    let light_dir = sky::sun_direction(p.sun_elevation.max(1.8));
    if let Ok((mut light, mut transform)) = sun.single_mut() {
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, -light_dir));
        light.color = Color::linear_rgb(p.sun_color[0], p.sun_color[1], p.sun_color[2]);
        light.illuminance = p.sun_intensity * 2800.0;
        light.shadow_depth_bias = 0.03;
        light.shadow_normal_bias = 1.5;
        light.shadow_maps_enabled = p.sun_elevation > -2.0;
    }
    if let Ok((mut light, mut transform)) = fill.single_mut() {
        let fill_dir = Vec3::new(-light_dir.x * 0.8, -0.35, -light_dir.z * 0.8).normalize_or_zero();
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, fill_dir));
        light.color = Color::linear_rgb(
            p.sun_color[0] * 0.55 + p.hemi_ground[0] * 0.45,
            p.sun_color[1] * 0.55 + p.hemi_ground[1] * 0.45,
            p.sun_color[2] * 0.55 + p.hemi_ground[2] * 0.45,
        );
        light.illuminance = p.sun_intensity * 800.0;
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
    ambient.brightness = 2300.0 * p.hemi_intensity;
    if let Ok(mut fog) = fog.single_mut() {
        let forward = camera
            .single()
            .map(|c| c.forward().as_vec3())
            .unwrap_or(Vec3::NEG_Z);
        let haze = sky::haze_color(forward, p);
        fog.color = Color::linear_rgb(haze[0], haze[1], haze[2]);
        fog.falloff = FogFalloff::Exponential {
            density: p.fog_density,
        };
        fog.directional_light_color =
            Color::linear_rgb(p.fog_sun[0] * 0.8, p.fog_sun[1] * 0.8, p.fog_sun[2] * 0.8);
        fog.directional_light_exponent = 8.0;
    }
    if let Some(mut water) = materials.get_mut(&refs.water) {
        let sky = sky::haze_color(Vec3::new(0.0, 0.4, -1.0), p);
        water.base_color = Color::linear_rgb(sky[0] * 0.28, sky[1] * 0.34, sky[2] * 0.4);
        water.emissive = LinearRgba::rgb(sky[0] * 0.10, sky[1] * 0.13, sky[2] * 0.18);
    }
    if let Some(mut lamp) = materials.get_mut(&refs.lamp) {
        lamp.emissive = LinearRgba::rgb(1.0, 0.62, 0.24) * (0.1 + p.lamps * 34.0);
    }
    if let Some(mut window) = materials.get_mut(&refs.window) {
        window.emissive = LinearRgba::rgb(1.0, 0.68, 0.32) * (0.02 + p.lamps * 1.8);
    }
}

#[derive(Resource)]
struct CapturePlan {
    path: Option<String>,
    timer: f32,
    taken: bool,
    exiting: bool,
}

fn setup_capture(mut commands: Commands) {
    commands.insert_resource(CapturePlan {
        path: std::env::var("GOLDEN_LINE_SHOT").ok(),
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
    if !plan.taken && plan.timer > 9.0 {
        plan.taken = true;
        plan.timer = 0.0;
        commands
            .spawn(Screenshot::primary_window())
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
