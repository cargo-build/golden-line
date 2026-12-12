//! Project the plume's existing sun map onto the visible ground.

use crate::app::{RenderOrigin, Ride, WorldRes};
use crate::consist::Train;
use crate::plume::{Plume, light::GRID, smoothstep};
use crate::shots::{self, CameraMode};
use crate::tod::TimeOfDay;
use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::ImageSampler;
use bevy::light::NotShadowCaster;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Extent3d, Face, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

#[derive(Clone, Copy, Default, ShaderType)]
struct ProjectionData {
    reference: Vec4,
    u: Vec4,
    v: Vec4,
    window: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SteamShadow {
    #[uniform(0)]
    projection: ProjectionData,
    #[texture(1)]
    #[sampler(2)]
    cover: Handle<Image>,
}

impl Material for SteamShadow {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/smoke/shadow.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Multiply
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = Some(Face::Front);
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(false);
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SteamShadow>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut image = Image::new_fill(
        Extent3d {
            width: GRID as u32,
            height: GRID as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0],
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::default())),
        MeshMaterial3d(materials.add(SteamShadow {
            projection: default(),
            cover: images.add(image),
        })),
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

#[allow(clippy::too_many_arguments)]
fn update(
    ride: Res<Ride>,
    world: Res<WorldRes>,
    train: Res<Train>,
    tod: Res<TimeOfDay>,
    origin: Res<RenderOrigin>,
    plume: Res<Plume>,
    camera: Query<&GlobalTransform, With<crate::app::CameraRig>>,
    mut materials: ResMut<Assets<SteamShadow>>,
    mut images: ResMut<Assets<Image>>,
    mut shadow: Query<
        (
            &MeshMaterial3d<SteamShadow>,
            &mut Visibility,
            &mut Transform,
            &mut GlobalTransform,
        ),
        Without<crate::app::CameraRig>,
    >,
) {
    let Ok((handle, mut visibility, mut transform, mut global)) = shadow.single_mut() else {
        return;
    };
    let Ok(eye) = camera.single() else {
        return;
    };
    let tunnel = shots::inside_tunnel(&world.0, eye.translation() + Vec3::Z * origin.0);
    let strength =
        smoothstep(2.2, 7.5, f64::from(tod.params.sun_elevation)) as f32 * (1.0 - tunnel);
    let Some(map) = plume.shadow_map().filter(|_| {
        strength > 0.01
            && !world
                .0
                .terrain
                .line_state_at(train.vehicles[0].pose.position.z)
                .tunnel
    }) else {
        *visibility = Visibility::Hidden;
        return;
    };
    let Some(mut mat) = materials.get_mut(&handle.0) else {
        return;
    };
    let Some(mut image) = images.get_mut(&mat.cover) else {
        return;
    };
    map.pack(
        image
            .data
            .as_deref_mut()
            .expect("sun-facing opacity texture"),
    );
    let key = crate::sky::sun_direction(tod.params.sun_elevation.max(super::LOW_SUN));
    let (centre, extent) = plume.shadow_bounds(&world.0, key, origin.0);
    transform.translation = centre;
    transform.scale = extent;
    // The smoke uses the final lens in PostUpdate, after transform propagation.
    *global = GlobalTransform::from(*transform);
    *visibility = Visibility::Visible;
    let near = if ride.mode == CameraMode::Interior {
        6.0
    } else {
        -8.0
    };
    mat.projection = ProjectionData {
        reference: (map.reference.as_vec3() - Vec3::Z * origin.0).extend(0.92 * strength),
        u: map.u.as_vec3().extend(0.0),
        v: map.v.as_vec3().extend(0.0),
        window: Vec4::new(
            map.min.x as f32,
            map.min.y as f32,
            map.cell.recip() as f32,
            near,
        ),
    };
}

pub(super) struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "shadow.wesl");
        app.add_plugins(MaterialPlugin::<SteamShadow>::default())
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, update.after(super::update));
    }
}
