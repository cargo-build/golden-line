//! Exterior finish carried by the train GLBs. The atlas and noise are shared,
//! but the light at a tunnel mouth and the letterboard vary per vehicle.

use bevy::asset::embedded_asset;
use bevy::gltf::{GltfMaterialName, GltfPlugin};
use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, VertexFormat,
};
use bevy::shader::ShaderRef;

use crate::app::{GroundGrids, Ride, WorldRes, simulate};
use crate::consist::{Train, Vehicle};
use crate::core::smoothstep;
use crate::tod::{Params, TimeOfDay};
use crate::train::VehicleRoot;

const SURFACE: MeshVertexAttribute =
    MeshVertexAttribute::new("TrainSurface", 0x53555246, VertexFormat::Float32x4);
const PANEL: MeshVertexAttribute =
    MeshVertexAttribute::new("TrainPanel", 0x50414e4c, VertexFormat::Float32x4);

pub fn gltf_plugin() -> GltfPlugin {
    // gltf-json removes the leading underscore from custom semantics.
    GltfPlugin::default()
        .add_custom_vertex_attribute("BAKE", crate::saloon::BAKE)
        .add_custom_vertex_attribute("SR", crate::saloon::SURFACE)
        .add_custom_vertex_attribute("SURF", SURFACE)
        .add_custom_vertex_attribute("PANEL", PANEL)
        .add_custom_vertex_attribute("GL", crate::glazing::PANE)
}

pub struct LiveryPlugin;

impl Plugin for LiveryPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "livery.wesl");
        embedded_asset!(app, "src/", "livery_vertex.wesl");
        app.add_plugins(MaterialPlugin::<Paint>::default())
            .add_systems(Update, (bind, illuminate).chain().after(simulate));
    }
}

#[derive(Resource)]
pub struct Sheets {
    pub(crate) noise: Handle<Image>,
    decals: Handle<Image>,
}

impl Sheets {
    pub fn new(noise: Handle<Image>, decals: Handle<Image>) -> Self {
        Self { noise, decals }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn train_lights_follow_the_tunnel_and_coach_name() {
        let train = Train::new();
        let p = TimeOfDay::new(0.1).params;
        let outside = vehicle_light(&p, &train.vehicles[0], 0.0, 0.0, -1.0);
        let tunnel = vehicle_light(&p, &train.vehicles[0], 0.0, 1.0, -1.0);
        assert!(tunnel.lens_level(0) > outside.lens_level(0));
        assert!(outside.lens_level(6) > outside.lens_level(0));
        assert!(tunnel.sun.x < outside.sun.x * 0.08);
        let rows: Vec<_> = train.vehicles[2..]
            .iter()
            .map(|car| vehicle_light(&p, car, 0.0, 0.0, -1.0).vehicle.z * 1024.0)
            .collect();
        assert_eq!(rows, [0.0, 104.0, 208.0, 312.0, 416.0]);
    }
}

pub(crate) type Paint = ExtendedMaterial<StandardMaterial, Finish>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct Finish {
    #[uniform(100)]
    pub(crate) light: PaintLight,
    #[texture(101)]
    #[sampler(102)]
    noise: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    decals: Handle<Image>,
}

impl MaterialExtension for Finish {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/livery_vertex.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/livery.wesl".into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let extra = layout
            .0
            .get_layout(&[SURFACE.at_shader_location(8), PANEL.at_shader_location(9)])?;
        descriptor.vertex.buffers[0]
            .attributes
            .extend(extra.attributes);
        Ok(())
    }
}

#[derive(Component)]
pub(crate) struct VehiclePaint(pub Handle<Paint>);

fn bind(
    mut commands: Commands,
    sheets: Res<Sheets>,
    mut materials: ResMut<Assets<Paint>>,
    new_meshes: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    roots: Query<&VehicleRoot>,
    mut by_vehicle: Local<std::collections::HashMap<Entity, Handle<Paint>>>,
) {
    for (entity, name) in &new_meshes {
        if name.0 != "train-paint" {
            continue;
        }
        let Some(root) = parents.iter_ancestors(entity).find(|e| roots.contains(*e)) else {
            continue;
        };
        let handle = by_vehicle.entry(root).or_insert_with(|| {
            let paint = materials.add(Paint {
                base: StandardMaterial {
                    clearcoat: 1.0,
                    ..default()
                },
                extension: Finish {
                    light: default(),
                    noise: sheets.noise.clone(),
                    decals: sheets.decals.clone(),
                },
            });
            commands.entity(root).insert(VehiclePaint(paint.clone()));
            paint
        });
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle.clone()));
    }
}

#[derive(Clone, Default, ShaderType)]
pub(crate) struct PaintLight {
    direction: Vec4,
    sun: Vec4,
    horizon_sun: Vec4,
    horizon_away: Vec4,
    mid: Vec4,
    zenith: Vec4,
    ground: Vec4,
    vehicle: Vec4,
    fog_seed: Vec4,
}

impl PaintLight {
    pub(crate) fn lens_level(&self, index: usize) -> f32 {
        let lamps = if index == crate::consist::CONSIST.len() - 1 {
            self.vehicle.y.max(0.35)
        } else {
            self.vehicle.y
        };
        0.001 + 0.999 * lamps
    }
}

fn vehicle_light(p: &Params, vehicle: &Vehicle, time: f32, depth: f32, horizon: f32) -> PaintLight {
    let v = |c: [f32; 3]| Vec3::from_array(c);
    let lamp = p.lamps.max(0.9 * depth);
    let open = 1.0 - 0.93 * depth;
    let sun = crate::sky::sun_direction(p.sun_elevation);
    let visible = ((p.sun_elevation + 1.0) * 0.5).clamp(0.0, 1.0);
    let ridge = smoothstep(
        horizon - 0.014,
        horizon + 0.03,
        p.sun_elevation.to_radians().tan(),
    );
    let row = vehicle.index.saturating_sub(2) as f32 * (104.0 / 1024.0);
    let fire = 0.82
        + 0.11 * (time * 7.3).sin() * (time * 3.1 + 1.7).sin()
        + 0.07 * (time * 17.9 + 0.6).sin() * (time * 11.3).sin();
    PaintLight {
        direction: sun.extend(ridge),
        sun: (v(p.sun_color) * p.sun_intensity * visible * ridge * open).extend(p.sun_intensity),
        horizon_sun: (v(p.sky_horizon_sun) * 1.12).extend(0.0),
        horizon_away: v(p.sky_horizon_away).extend(0.0),
        mid: v(p.sky_mid).extend(0.0),
        zenith: v(p.sky_zenith).extend(0.0),
        ground: (v(p.hemi_ground) * 0.8).extend(fire * (0.55 + 0.45 * lamp)),
        vehicle: Vec4::new(open, lamp, row, time),
        fog_seed: v(p.fog_away).extend(vehicle.index as f32 * 1.37),
    }
}

pub(crate) fn illuminate(
    tod: Res<TimeOfDay>,
    train: Res<Train>,
    ride: Res<Ride>,
    world: Res<WorldRes>,
    grids: Res<GroundGrids>,
    roots: Query<(&VehicleRoot, &VehiclePaint)>,
    mut materials: ResMut<Assets<Paint>>,
) {
    for (root, handle) in &roots {
        let vehicle = &train.vehicles[root.index];
        let pos = vehicle.pose.position;
        let line = world.0.terrain.line_state_at(pos.z);
        let depth = match line.span {
            Some((a, b)) if line.tunnel => smoothstep(-4.0, 16.0, (pos.z - a).min(b - pos.z)),
            _ => 0.0,
        };
        let horizon = if line.bridge {
            -1.0
        } else {
            grids
                .at(pos.z)
                .and_then(|grid| grid.lookup(pos.x, pos.z))
                .map_or(-1.0, |cell| cell.horizon)
        };
        if let Some(mut paint) = materials.get_mut(&handle.0) {
            paint.extension.light = vehicle_light(&tod.params, vehicle, ride.time, depth, horizon);
        }
    }
}
