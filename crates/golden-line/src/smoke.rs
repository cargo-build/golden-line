//! Camera-facing steam lit by the sky, the hills and the surrounding plume.

mod cards;
mod lighting;
mod noise;
mod playback;
mod shadow;

use bevy::asset::{RenderAssetUsages, embedded_asset};

use bevy::image::ImageSampler;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::app::{CameraRig, RenderOrigin, Ride, WorldRes};
use crate::consist::Train;
use crate::haze::Haze;
use crate::plume::{Plume, View, field};
use crate::shots::{self, CameraMode};
use crate::sky;
use crate::tod::TimeOfDay;

/// The key light never drops below this elevation.
const LOW_SUN: f32 = 1.8;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SmokeMaterial {
    #[uniform(0)]
    pub uniforms: SmokeUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub atlas_a: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub atlas_b: Handle<Image>,
    #[storage(5, read_only)]
    pub sprites: Handle<ShaderBuffer>,
    #[texture(6)]
    #[sampler(7)]
    pub field: Handle<Image>,
    #[texture(8, dimension = "3d")]
    #[sampler(9)]
    pub noise: Handle<Image>,
}

#[derive(Clone, ShaderType)]
pub struct SmokeUniforms {
    pub cam_right: Vec4,
    pub cam_up: Vec4,
    /// Toward the key light; `w`: the big chase view's heft.
    pub light: Vec4,
    pub sun: Vec4,
    pub rim: Vec4,
    pub core: Vec4,
    pub belly: Vec4,
    pub sky: Vec4,
    pub side: Vec4,
    pub ground: Vec4,
    pub glow: Vec4,
    /// Daylight from a tunnel mouth ahead, and which way that mouth lies.
    pub portal: Vec4,
    pub ahead: Vec4,
    /// The air between the lens and a card.
    pub air: Haze,
    /// Where the sun is on screen (UV, top left origin) and the aspect.
    pub screen: Vec4,
    pub drift: Vec4,
    pub broad: Vec4,
}

impl Material for SmokeMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/smoke.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/smoke.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn depth_bias(&self) -> f32 {
        // The haze and the projected steam shadow are behind this draw.
        512.0
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![
            layout
                .0
                .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?,
        ];
        // The cards are turned in the shader, so their winding is not fixed.
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            // A card never hides what is behind it, the next card or the land.
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// The steam's one draw: its material and the buffer the cards are read from.
#[derive(Resource)]
pub struct Steam {
    material: Handle<SmokeMaterial>,
    sprites: Handle<ShaderBuffer>,
    field: field::Field,

    playback: playback::Playback,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let sprites = buffers.add(cards::sprite_buffer());
    let [atlas_a, atlas_b] = cards::atlases(&mut images);
    let mut field = Image::new_fill(
        Extent3d {
            width: field::WIDTH as u32,
            height: field::HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 178, 200, 255],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    field.sampler = ImageSampler::linear();
    let material = materials.add(SmokeMaterial {
        uniforms: SmokeUniforms {
            cam_right: Vec4::X,
            cam_up: Vec4::Y,
            light: Vec4::W,
            sun: Vec4::W,
            rim: Vec4::W,
            core: Vec4::W,
            belly: Vec4::W,
            sky: Vec4::W,
            side: Vec4::W,
            ground: Vec4::W,
            glow: Vec4::W,
            portal: Vec4::W,
            ahead: Vec4::W,
            air: Haze::default(),
            screen: Vec4::new(0.5, -4.0, 16.0 / 9.0, 0.0),
            drift: Vec4::ZERO,
            broad: Vec4::ZERO,
        },
        atlas_a,
        atlas_b,
        sprites: sprites.clone(),
        field: images.add(field),
        noise: images.add(noise::volume()),
    });
    commands.spawn((
        Mesh3d(meshes.add(cards::cards())),
        MeshMaterial3d(material.clone()),
        // The cards stand wherever their puffs are, not at the mesh's origin.
        bevy::camera::visibility::NoFrustumCulling,
        bevy::light::NotShadowCaster,
        bevy::camera::primitives::Aabb::default(),
        Visibility::default(),
    ));
    commands.insert_resource(Plume::new());
    commands.insert_resource(Steam {
        material,
        sprites,
        field: field::Field::default(),

        playback: default(),
    });
}

#[allow(clippy::too_many_arguments)]
fn update(
    ride: Res<Ride>,
    world: Res<WorldRes>,
    train: Res<Train>,
    tod: Res<TimeOfDay>,
    origin: Res<RenderOrigin>,
    mut steam: ResMut<Steam>,
    mut plume: ResMut<Plume>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    camera: Query<(&GlobalTransform, &Projection, &Haze), With<CameraRig>>,
) {
    let frame = steam.playback.advance(&mut plume, &world.0, &ride);
    let Ok((transform, projection, haze)) = camera.single() else {
        return;
    };
    let (right, up, back) = (transform.right(), transform.up(), transform.back());
    let (tan_v, aspect) = match projection {
        Projection::Perspective(lens) => ((lens.fov * 0.5).tan(), lens.aspect_ratio.max(0.2)),
        _ => (0.296, 16.0 / 9.0),
    };
    let eye = transform.translation() + Vec3::Z * origin.0;
    let view = View {
        at: [f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)],
        right: [f64::from(right.x), f64::from(right.y), f64::from(right.z)],
        up: [f64::from(up.x), f64::from(up.y), f64::from(up.z)],
        back: [f64::from(back.x), f64::from(back.y), f64::from(back.z)],
        drone: ride.mode == CameraMode::Drone,
        interior: matches!(ride.mode, CameraMode::Interior | CameraMode::Cab),
        tunnel: f64::from(shots::inside_tunnel(&world.0, eye)),
        cut: steam.playback.cut,
    };
    let lamps = f64::from(tod.params.lamps);
    plume.evaluate(
        &world.0,
        &frame,
        &view,
        &crate::plume::Consist::of(&train),
        lamps,
    );
    plume.shade();
    plume.write(&view);
    let p = &tod.params;
    let key = sky::sun_direction(p.sun_elevation.max(LOW_SUN));
    plume.illuminate(&world.0, key, &frame);
    if let Some(mut buffer) = buffers.get_mut(&steam.sprites) {
        cards::upload(&mut buffer, &plume, origin.0);
    }
    let forward = train.vehicles[0].pose.rotation * Vec3::Z;
    if let Some(mut material) = materials.get_mut(&steam.material) {
        if let Some(mut image) = images.get_mut(&material.field) {
            steam.field.project(
                &plume,
                &view,
                tan_v,
                aspect,
                image.data.as_deref_mut().expect("steam field"),
            );
        }
        let u = &mut material.uniforms;
        u.cam_right = Vec4::new(right.x, right.y, right.z, 0.0);
        u.cam_up = Vec4::new(up.x, up.y, up.z, 0.0);
        u.light = Vec4::new(key.x, key.y, key.z, plume.aerial() as f32);

        u.set_lighting(p, view.tunnel as f32, ride.dazzle);
        u.ahead = forward.extend(0.0);
        u.screen = sun_screen(key, transform, tan_v, aspect);
        u.air = *haze;
        let drift = |v: Vec4| {
            let offset = v * frame.time as f32;
            offset - offset.floor()
        };
        u.drift = drift(Vec4::new(-0.045, -0.062, 0.036, 0.0));
        u.broad = drift(Vec4::new(-0.0255, -0.034, 0.021, 0.0));
    }
}

fn sun_screen(key: Vec3, transform: &GlobalTransform, tan_v: f32, aspect: f32) -> Vec4 {
    let (right, up, back) = (transform.right(), transform.up(), transform.back());
    // Where the key light points on screen; behind the lens, straight up, where no march goes.
    let far = key * 1000.0;
    let ahead = far.dot(*(-back));
    if ahead > 150.0 {
        Vec4::new(
            0.5 + 0.5 * far.dot(*right) / (ahead * tan_v * aspect),
            0.5 - 0.5 * far.dot(*up) / (ahead * tan_v),
            aspect,
            0.0,
        )
    } else {
        Vec4::new(0.5, -4.0, aspect, 0.0)
    }
}

pub struct SmokePlugin;

impl Plugin for SmokePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "smoke.wesl");
        app.add_plugins((
            MaterialPlugin::<SmokeMaterial>::default(),
            shadow::ShadowPlugin,
        ))
        .add_systems(Startup, setup)
        // After the lens has settled for this frame and the air it looks through is known.
        .add_systems(PostUpdate, update.after(bevy::camera::CameraUpdateSystems));
    }
}
