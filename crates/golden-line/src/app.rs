//! Application entry point and the order of the ride's systems.

mod capture;
mod lighting;
mod materials;
mod ride;
mod scene;
mod streaming;
mod textures;
mod vehicles;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::{AssetPlugin, embedded_asset};
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use bevy::window::{ExitCondition, WindowResolution};
use bevy::winit::{UpdateMode, WinitPlugin, WinitSettings};
use std::sync::Arc;
use std::time::Duration;

use crate::config::ORIGIN_STEP;
use crate::film::FilmPlugin;
use crate::world::World;
use crate::{sky, train};

pub(crate) use capture::{CaptureCamera, FREEZE};
pub(crate) use ride::{Ride, simulate};
pub(crate) use streaming::GroundGrids;
pub(crate) use textures::{Sheet, with_coverage_mips, with_mips};

#[derive(Resource)]
pub struct WorldRes(pub Arc<World>);

#[derive(Resource)]
pub struct RenderOrigin(pub f32);

fn snapped_origin(z: f32) -> f32 {
    (z / ORIGIN_STEP).floor() * ORIGIN_STEP
}

#[derive(Component)]
pub struct CameraRig;

pub fn run() {
    let capture = capture::offscreen();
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

    platform(&mut app, capture);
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
        crate::masonry::MasonryPlugin,
        crate::livery::LiveryPlugin,
        crate::glazing::GlazingPlugin,
        crate::motion::MotionPlugin,
        crate::contact::ContactPlugin,
    ));

    app.add_systems(
        Startup,
        (
            scene::setup,
            crate::contact::setup,
            crate::hud::setup_hud,
            crate::audio::setup,
            capture::setup_capture,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (
            simulate,
            vehicles::cabin_lamps,
            vehicles::update_train_transforms,
            train::update_wheels,
            streaming::update_chunk_anchors,
            streaming::stream_chunks,
            streaming::poll_chunks,
            streaming::frame_telegraph,
            lighting::update_sky,
            crate::audio::handle,
            crate::hud::update_hud,
            vehicles::hide_train_proxies,
            capture::debug_capture,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (lighting::update_environment, lighting::update_ground).after(simulate),
    )
    .run();
}

fn platform(app: &mut App, capture: bool) {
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

    let plugins = DefaultPlugins
        .set(crate::livery::gltf_plugin())
        .set(AssetPlugin {
            file_path: asset_root,
            ..default()
        });
    if capture {
        app.add_plugins(
            plugins
                .set(bevy::render::RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::from_millis(16)));
    } else {
        app.add_plugins(plugins.set(WindowPlugin {
            primary_window: Some(Window {
                name: Some("golden-line".into()),
                title: "The Golden Line".into(),
                resolution: WindowResolution::new(1600, 900),
                focused: false,
                ..default()
            }),
            ..default()
        }));
    }
}
