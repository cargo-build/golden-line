//! Distant saloons are traced inside the glass. The camera coach has
//! a second set of clear panes for the furnished interior.

use bevy::asset::embedded_asset;
use bevy::gltf::GltfMaterialName;
use bevy::light::NotShadowCaster;
use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, VertexFormat,
};
use bevy::shader::ShaderRef;

use crate::app::{CameraRig, RenderOrigin, Ride};
use crate::consist::{CAMERA_COACH, Train};
use crate::livery::{Paint, PaintLight, Sheets, VehiclePaint, illuminate};
use crate::shots::CameraMode;
use crate::train::VehicleRoot;

pub const PANE: MeshVertexAttribute =
    MeshVertexAttribute::new("Pane", 0x474c4153, VertexFormat::Float32x4);

pub struct GlazingPlugin;

impl Plugin for GlazingPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "glazing.wesl");
        app.add_plugins(MaterialPlugin::<Glass>::default())
            .add_systems(
                Update,
                (bind, light_panes, light_lenses, detail)
                    .chain()
                    .after(illuminate),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Glass {
    #[uniform(0)]
    light: PaintLight,
    #[texture(1)]
    #[sampler(2)]
    noise: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    wood: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    inlay: Handle<Image>,
}

impl Material for Glass {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/glazing.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let extra = layout.0.get_layout(&[PANE.at_shader_location(8)])?;
        descriptor.vertex.buffers[0]
            .attributes
            .extend(extra.attributes);
        Ok(())
    }
}

#[derive(Component)]
struct PaneLight(Entity);

#[derive(Component)]
struct NearInterior(bool);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn bind(
    mut commands: Commands,
    sheets: Res<Sheets>,
    server: Res<AssetServer>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut glass: ResMut<Assets<Glass>>,
    panes: Query<
        (
            Entity,
            &GltfMaterialName,
            &ChildOf,
            &MeshMaterial3d<StandardMaterial>,
        ),
        Added<GltfMaterialName>,
    >,
    parents: Query<&ChildOf>,
    roots: Query<&VehicleRoot>,
    names: Query<&Name>,
) {
    for (entity, name, parent, base) in &panes {
        match name.0.as_str() {
            "train-mapped-glass" => {
                let Some(root) = parents.iter_ancestors(entity).find(|e| roots.contains(*e)) else {
                    continue;
                };
                let handle = glass.add(Glass {
                    light: default(),
                    noise: sheets.noise.clone(),
                    wood: server.load("textures/train-wood.png"),
                    inlay: server.load("textures/train-inlay.png"),
                });
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert((MeshMaterial3d(handle), PaneLight(root), NotShadowCaster));
                if names
                    .get(parent.parent())
                    .is_ok_and(|n| n.as_str() == "coach-far-glass")
                {
                    commands.entity(entity).insert(NearInterior(false));
                }
            }
            "train-clear-glass" => {
                if let Some(mut pane) = standard.get_mut(&base.0) {
                    pane.base_color = Color::linear_rgba(0.75, 0.82, 0.9, 0.1);
                    pane.perceptual_roughness = 0.05;
                }
                commands
                    .entity(entity)
                    .insert((NearInterior(true), NotShadowCaster));
            }
            "train-lens" => {
                if let Some(root) = parents.iter_ancestors(entity).find(|e| roots.contains(*e)) {
                    commands
                        .entity(entity)
                        .insert((PaneLight(root), NotShadowCaster));
                }
            }
            n if n.starts_with("saloon-") => {
                commands.entity(entity).insert(NearInterior(true));
            }
            _ => {}
        }
    }
}

fn light_panes(
    paint: Res<Assets<Paint>>,
    mut glass: ResMut<Assets<Glass>>,
    vehicles: Query<&VehiclePaint>,
    panes: Query<(&PaneLight, &MeshMaterial3d<Glass>)>,
) {
    for (root, pane) in &panes {
        if let Ok(handle) = vehicles.get(root.0)
            && let Some(car) = paint.get(&handle.0)
            && let Some(mut material) = glass.get_mut(&pane.0)
        {
            material.light = car.extension.light.clone();
        }
    }
}

fn light_lenses(
    paint: Res<Assets<Paint>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    vehicles: Query<(&VehicleRoot, &VehiclePaint)>,
    lenses: Query<(&PaneLight, &MeshMaterial3d<StandardMaterial>)>,
) {
    for (root, lens) in &lenses {
        if let Ok((car, handle)) = vehicles.get(root.0)
            && let Some(paint) = paint.get(&handle.0)
            && let Some(mut material) = standard.get_mut(&lens.0)
        {
            let level = paint.extension.light.lens_level(car.index);
            // The unlit GLB stores each lamp's HDR tint in vertex colours.
            material.base_color = Color::linear_rgb(level, level, level);
        }
    }
}

fn furnished(was_near: bool, distance: f32, interior: bool) -> bool {
    interior || distance < if was_near { 37.0 } else { 31.0 }
}

fn detail(
    camera: Single<&Transform, With<CameraRig>>,
    origin: Res<RenderOrigin>,
    train: Res<Train>,
    ride: Res<Ride>,
    mut near: Local<Option<bool>>,
    mut surfaces: Query<(&NearInterior, &mut Visibility)>,
) {
    let eye = camera.translation + Vec3::Z * origin.0;
    let distance = eye.distance(train.vehicles[CAMERA_COACH].pose.position);
    let show = furnished(
        near.unwrap_or(true),
        distance,
        ride.mode == CameraMode::Interior,
    );
    *near = Some(show);
    for (surface, mut visibility) in &mut surfaces {
        *visibility = if surface.0 == show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn furnished_coach_uses_hysteresis_and_always_opens_at_the_seat() {
        assert!(furnished(true, 36.0, false));
        assert!(!furnished(true, 38.0, false));
        assert!(!furnished(false, 32.0, false));
        assert!(furnished(false, 30.0, false));
        assert!(furnished(false, 40.0, true));
    }
}
