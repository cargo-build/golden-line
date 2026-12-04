//! The display transform: one fullscreen pass after bloom and before the
//! camera's (disabled) tonemapper, holding the reference renderer's filmic
//! curve so the port's light values can stay in the reference's own units.

use bevy::app::App;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::Core3dSystems;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping;
use bevy::ecs::component::Component;
use bevy::post_process::bloom;
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(bevy::render::RenderApp)]
pub struct Film {
    /// Multiplier on the scene-linear frame, as the reference's
    /// `toneMappingExposure`: its time-of-day exposure times the eye's state.
    pub exposure: f32,
}

impl FullscreenMaterial for Film {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/film.wesl".into()
    }

    fn schedule_configs(
        system: bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem>,
    ) -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem> {
        system
            .in_set(Core3dSystems::PostProcess)
            .after(bloom::bloom)
            .before(tonemapping::tonemapping)
    }
}

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "film.wesl");
        app.add_plugins(FullscreenMaterialPlugin::<Film>::default());
    }
}
