//! Furnished coach surfaces. The GLB carries baked transport and material parameters.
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

use crate::glazing::NearInterior;
use crate::livery::{Paint, PaintLight, Sheets, VehiclePaint, illuminate};
use crate::tod::TimeOfDay;

pub(crate) const BAKE: MeshVertexAttribute =
    MeshVertexAttribute::new("SaloonBake", 0x42414b45, VertexFormat::Float32x4);
pub(crate) const SURFACE: MeshVertexAttribute =
    MeshVertexAttribute::new("SaloonSurface", 0x53524632, VertexFormat::Float32x2);

pub(crate) struct SaloonPlugin;

impl Plugin for SaloonPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "saloon.wesl");
        app.add_plugins(MaterialPlugin::<Saloon>::default())
            .add_systems(Update, (bind, illuminate_saloon).chain().after(illuminate));
    }
}

// Order is the shader's surface selector.
const FINISHES: [&str; 9] = [
    "wood", "inlay", "carpet", "velvet", "metal", "matte", "art", "shade", "crystal",
];

fn finish(name: &str) -> Option<usize> {
    let name = name.strip_prefix("saloon-")?;
    FINISHES.iter().position(|&kind| name == kind)
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Saloon {
    #[uniform(0)]
    light: PaintLight,
    #[uniform(1)]
    glow_kind: Vec4,
    #[texture(2)]
    #[sampler(3)]
    noise: Handle<Image>,
    #[texture(4)]
    #[sampler(5)]
    atlas: Handle<Image>,
}

impl Material for Saloon {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/saloon.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }
    fn alpha_mode(&self) -> AlphaMode {
        match FINISHES[self.glow_kind.w as usize] {
            "crystal" => AlphaMode::Blend,
            "art" => AlphaMode::Mask(0.5),
            _ => AlphaMode::Opaque,
        }
    }
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let extra = layout
            .0
            .get_layout(&[BAKE.at_shader_location(8), SURFACE.at_shader_location(9)])?;
        descriptor.vertex.buffers[0]
            .attributes
            .extend(extra.attributes);
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Component)]
struct Coach(Entity);

fn bind(
    mut commands: Commands,
    sheets: Res<Sheets>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<Saloon>>,
    meshes: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    roots: Query<&crate::train::VehicleRoot>,
) {
    for (entity, name) in &meshes {
        let Some(kind) = finish(&name.0) else {
            continue;
        };
        let Some(root) = parents.iter_ancestors(entity).find(|e| roots.contains(*e)) else {
            continue;
        };
        let atlas = match FINISHES[kind] {
            name @ ("wood" | "inlay" | "carpet" | "art") => {
                server.load(format!("textures/train-{name}.png"))
            }
            _ => sheets.noise.clone(),
        };
        let handle = materials.add(Saloon {
            light: default(),
            glow_kind: Vec3::ZERO.extend(kind as f32),
            noise: sheets.noise.clone(),
            atlas,
        });
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((
                MeshMaterial3d(handle),
                Coach(root),
                NearInterior(true),
                NotShadowCaster,
            ));
    }
}

fn illuminate_saloon(
    tod: Res<TimeOfDay>,
    paints: Res<Assets<Paint>>,
    mut materials: ResMut<Assets<Saloon>>,
    vehicles: Query<&VehiclePaint>,
    surfaces: Query<(&Coach, &MeshMaterial3d<Saloon>)>,
) {
    let glow = Vec3::from_array(tod.params.sky_glow) * tod.params.glow;
    for (coach, handle) in &surfaces {
        if let Ok(paint) = vehicles.get(coach.0)
            && let Some(car) = paints.get(&paint.0)
            && let Some(mut surface) = materials.get_mut(&handle.0)
        {
            surface.light = car.extension.light.clone();
            surface.glow_kind = glow.extend(surface.glow_kind.w);
        }
    }
}

#[test]
fn only_furnished_surfaces_select_the_saloon_shader() {
    assert_eq!(finish("train-mapped-glass"), None);
    assert_eq!(finish("train-clear-glass"), None);
    assert_eq!(finish("saloon-art"), Some(6));
    assert_eq!(finish("saloon-crystal"), Some(8));
}
