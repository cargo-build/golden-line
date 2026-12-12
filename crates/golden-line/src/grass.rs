//! Persistent Bevy instance pools for wheat, grass and wildflowers.
mod geometry;
mod placement;
mod view;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{
    CompressedImageFormats, Image, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::light::NotShadowCaster;
use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::render_resource::{RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use crate::app::CameraRig;
use crate::app::{GroundGrids, RenderOrigin, Ride, WorldRes};
use crate::tod::TimeOfDay;

use placement::{NoiseSheet, Place};
use view::Lens;

const WHEAT: u32 = 0;
const GRASS: u32 = 1;
const FLOWER: u32 = 2;

/// Clumps that may stand at once per bucket: each ring's wheat and grass,
/// flowers in the two rings that grow them.
const POOL: [usize; 8] = [7000, 7000, 1200, 9000, 9000, 2400, 9000, 9000];

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct GrassMaterial {
    #[uniform(0)]
    pub uniforms: GrassUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub noise: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub atlas: Handle<Image>,
}

#[derive(Clone, Default, ShaderType)]
pub struct GrassUniforms {
    /// xy: wind direction, z: half a pixel at one metre, w: wind strength.
    pub wind: Vec4,
    /// Time, render origin, kind (wheat, grass, flower) and ring.
    pub frame: Vec4,
    /// xyz: toward the sun, w: sun visible.
    pub sun_dir: Vec4,
    /// rgb: sun colour, w: intensity.
    pub sun: Vec4,
    /// rgb: mid sky, w: hemisphere intensity.
    pub sky: Vec4,
    pub zenith: Vec4,
    /// rgb: hemisphere sky, w: ground fill.
    pub hemi: Vec4,
    /// rgb: hemisphere ground, w: lamps.
    pub ground: Vec4,
    /// rgb: horizon toward the sun, w: sun elevation tangent.
    pub horizon: Vec4,
    /// rgb: warm bounce of the sunlit country.
    pub bounce: Vec4,
}

impl Material for GrassMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/grass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/grass.wesl".into()
    }

    /// The cut-out's coverage goes to the samples when there are any, as the
    /// reference's `alphaToCoverage`.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::AlphaToCoverage
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Component)]
struct Slot {
    bucket: usize,
    index: usize,
}

type Slots<'w, 's> = Query<
    'w,
    's,
    (
        &'static Slot,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut MeshTag,
    ),
>;

#[derive(Resource)]
pub struct GrassMaterials(pub [Handle<GrassMaterial>; 8]);

/// Lateral half-width of the ground strip each chunk publishes for the crop.
pub const GROUND_HALF_D: f32 = 128.0;
pub const GROUND_COLS: usize = 2 * GROUND_HALF_D as usize + 1;
pub const GROUND_ROW_STEP: f32 = 2.0;

pub struct GrassPlugin;

impl Plugin for GrassPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "grass.wesl");
        app.add_plugins(MaterialPlugin::<GrassMaterial>::default())
            .insert_resource(GroundGrids::default())
            .add_systems(Startup, setup)
            .add_systems(Update, update.after(crate::app::simulate));
    }
}

fn atlas_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 4,
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        ..default()
    })
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GrassMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let grass_png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/grass-atlas.png"
    ));
    let atlas_image = crate::app::with_coverage_mips(
        Image::from_buffer(
            grass_png,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            false,
            atlas_sampler(),
            RenderAssetUsages::RENDER_WORLD,
        )
        .expect("grass atlas"),
        geometry::CELLS,
        7,
        0.4,
    );
    let atlas = images.add(atlas_image);
    let noise_png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/noise.png"
    ));
    let noise_image = crate::app::with_mips(
        Image::from_buffer(
            noise_png,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            false,
            ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 4,
                ..default()
            }),
            RenderAssetUsages::RENDER_WORLD,
        )
        .expect("grass noise"),
        crate::app::Sheet::Data,
    );

    let pixels = noise_image
        .data
        .as_ref()
        .expect("embedded crop noise pixels");
    let sheet = NoiseSheet(pixels.clone());
    let noise = images.add(noise_image);
    commands.insert_resource(sheet);

    let handles = geometry::clumps().map(|(clump, kind, ring)| {
        let mesh = meshes.add(clump.mesh());
        let material = materials.add(GrassMaterial {
            uniforms: GrassUniforms {
                frame: Vec4::new(0.0, 0.0, kind as f32, ring as f32),
                ..default()
            },
            noise: noise.clone(),
            atlas: atlas.clone(),
        });
        let handle = material.clone();
        let bucket = (ring * 3 + kind) as usize;
        commands.queue(move |world: &mut World| {
            world.spawn_batch((0..POOL[bucket]).map(|index| {
                (
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_scale(Vec3::ZERO),
                    Visibility::Hidden,
                    NotShadowCaster,
                    MeshTag::default(),
                    Slot { bucket, index },
                )
            }));
        });

        handle
    });
    commands.insert_resource(GrassMaterials(handles));
}

#[derive(Default)]
struct Visible {
    by_bucket: [Vec<Place>; 8],
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    world: Res<WorldRes>,
    ride: Res<Ride>,
    origin: Res<RenderOrigin>,
    tod: Res<TimeOfDay>,
    grids: Res<GroundGrids>,
    noise: Res<NoiseSheet>,
    camera: Query<(&Transform, &Projection, &Camera), (With<CameraRig>, Without<Slot>)>,
    mut slots: Slots,
    mut visible: Local<Visible>,
    materials: Res<GrassMaterials>,
    mut assets: ResMut<Assets<GrassMaterial>>,
) {
    let Ok((camera_transform, projection, camera)) = camera.single() else {
        return;
    };

    let eye = camera_transform.translation + Vec3::Z * origin.0;
    let ground = world.0.terrain.height(eye.x, eye.z, false);
    let lens = Lens::new(camera_transform, projection, camera, eye, ground);
    placement::select(&lens, &grids, &noise, &mut visible.by_bucket);
    visible.apply(&mut slots, origin.0);
    lighting(
        &tod.params,
        &materials,
        &mut assets,
        ride.time,
        origin.0,
        lens.pixel_size(),
    );
}

impl Visible {
    fn apply(&self, slots: &mut Slots, origin: f32) {
        for (slot, mut transform, mut visibility, mut tag) in slots {
            let Some(place) = self.by_bucket[slot.bucket].get(slot.index) else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            transform.set_if_neq(
                Transform::from_translation(place.position - Vec3::Z * origin)
                    .with_scale(place.scale()),
            );
            tag.set_if_neq(place.tag());
            visibility.set_if_neq(Visibility::Visible);
        }
    }
}

fn lighting(
    p: &crate::tod::Params,
    materials: &GrassMaterials,
    assets: &mut Assets<GrassMaterial>,
    time: f32,
    origin: f32,
    pixel: f32,
) {
    let sun_visible = ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0);
    let sun_dir = crate::sky::sun_direction(p.sun_elevation);
    let (wind_x, wind_y) = {
        let length = (0.86f32 * 0.86 + 0.51 * 0.51).sqrt();
        (0.86 / length, 0.51 / length)
    };
    for handle in &materials.0 {
        let Some(mut material) = assets.get_mut(handle) else {
            continue;
        };
        let u = &mut material.uniforms;
        u.wind = Vec4::new(wind_x, wind_y, pixel, 1.0);
        u.frame.y = origin;
        u.frame.x = time;
        u.sun_dir = sun_dir.extend(sun_visible);
        u.sun = Vec4::new(
            p.sun_color[0],
            p.sun_color[1],
            p.sun_color[2],
            p.sun_intensity,
        );
        u.sky = Vec4::new(p.sky_mid[0], p.sky_mid[1], p.sky_mid[2], p.hemi_intensity);
        u.zenith = Vec3::from_array(p.sky_zenith).extend(0.0);
        u.hemi = Vec4::new(p.hemi_sky[0], p.hemi_sky[1], p.hemi_sky[2], p.ground_fill);
        u.ground = Vec4::new(
            p.hemi_ground[0],
            p.hemi_ground[1],
            p.hemi_ground[2],
            p.lamps,
        );
        u.horizon = Vec4::new(
            p.sky_horizon_sun[0] * 1.12,
            p.sky_horizon_sun[1] * 1.12,
            p.sky_horizon_sun[2] * 1.12,
            p.sun_elevation.to_radians().tan(),
        );
        let bounce = p.sun_intensity * 0.036 * sun_visible;
        u.bounce = Vec4::new(
            p.sun_color[0] * bounce,
            p.sun_color[1] * bounce,
            p.sun_color[2] * bounce,
            0.0,
        );
    }
}
