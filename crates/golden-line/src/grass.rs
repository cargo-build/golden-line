//! Wheat, grass and wildflowers around the camera, a port of the reference's
//! grass system. Two rings of world-fixed candidate cells are walked every
//! frame; the survivors stand as instanced clumps of camera-facing ribbons
//! (`grass.wesl`). Placement depends only on world cell coordinates, so
//! nothing swims as the train moves and a cut is correct on its first frame.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{
    CompressedImageFormats, Image, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::app::CameraRig;
use crate::app::{GroundGrids, RenderOrigin, Ride, WorldRes};
use crate::consist::Train;
use crate::core::{Rng, lerp, smoothstep};
use crate::tod::TimeOfDay;

/// A candidate lattice around the camera: spacing in metres, cells per side,
/// and the distances between which a cell fades in and out. Spacings divide
/// 1024 m, so cell identities survive floating-origin shifts.
#[derive(Clone, Copy)]
struct Ring {
    spacing: f32,
    grid: i32,
    inner: (f32, f32),
    outer: (f32, f32),
    /// Metres the bounding sphere reaches beyond the clump's centre.
    reach: f32,
}

const RINGS: [Ring; 3] = [
    Ring {
        spacing: 0.32,
        grid: 116,
        inner: (0.0, 0.0),
        outer: (13.0, 17.5),
        reach: 0.55,
    },
    Ring {
        spacing: 0.64,
        grid: 168,
        inner: (13.0, 17.5),
        outer: (43.0, 52.0),
        reach: 0.75,
    },
    Ring {
        spacing: 1.28,
        grid: 220,
        inner: (43.0, 52.0),
        outer: (108.0, 138.0),
        reach: 1.35,
    },
];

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
    /// rgb: hemisphere sky, w: ground fill.
    pub hemi: Vec4,
    /// rgb: hemisphere ground, w: lamps.
    pub ground: Vec4,
    /// rgb: horizon toward the sun, w: glow strength.
    pub horizon: Vec4,
    /// rgb: warm bounce of the sunlit country.
    pub bounce: Vec4,
    /// The train, for its shadow on the crop: per vehicle its centre and
    /// heading in the plane, then rail level, half length, half width, height.
    pub columns: [Vec4; 14],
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
}

#[derive(Component)]
struct Slot;

#[derive(Resource)]
pub struct GrassMaterials(pub [Handle<GrassMaterial>; 8]);

/// The noise sheet on the CPU, for the patches and drifts that shape the crop.
#[derive(Resource)]
pub struct NoiseSheet(Vec<u8>);

impl NoiseSheet {
    fn sample(&self, p: f32, q: f32, channel: usize) -> f32 {
        const N: f32 = 512.0;
        let x = (p.rem_euclid(1.0)) * N - 0.5;
        let y = (q.rem_euclid(1.0)) * N - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let at = |cx: f32, cy: f32| {
            let i = (((cy as i32 & 511) * 512) + (cx as i32 & 511)) as usize;
            f32::from(self.0[i * 4 + channel]) / 255.0
        };
        at(x0, y0) * (1.0 - fx) * (1.0 - fy)
            + at(x0 + 1.0, y0) * fx * (1.0 - fy)
            + at(x0, y0 + 1.0) * (1.0 - fx) * fy
            + at(x0 + 1.0, y0 + 1.0) * fx * fy
    }
}

/// The same integer hash in the shader, so a clump's random stream is the
/// same on both sides of the bus.
#[inline]
fn hash(seed: u32) -> u32 {
    let state = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = (state >> ((state >> 28).wrapping_add(4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

#[inline]
fn hash01(seed: u32) -> f32 {
    hash(seed) as f32 / 4_294_967_295.0
}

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
        CELLS,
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
    );
    let sheet = NoiseSheet(noise_image.data.clone().unwrap_or_default());
    let noise = images.add(noise_image);
    commands.insert_resource(sheet);

    let clumps = [
        (wheat_near(), WHEAT, 0),
        (grass_near(), GRASS, 0),
        (flowers(53, 9, 0.22, 0.027, 8), FLOWER, 0),
        (wheat_mid(), WHEAT, 1),
        (grass_mid(), GRASS, 1),
        (flowers(59, 8, 0.34, 0.038, 4), FLOWER, 1),
        (wheat_far(), WHEAT, 2),
        (grass_far(), GRASS, 2),
    ];
    let mut handles = Vec::with_capacity(8);
    for (clump, kind, ring) in clumps {
        let mesh = meshes.add(clump.mesh());
        let material = materials.add(GrassMaterial {
            uniforms: GrassUniforms {
                frame: Vec4::new(0.0, 0.0, kind as f32, ring as f32),
                columns: [Vec4::ZERO; 14],
                ..default()
            },
            noise: noise.clone(),
            atlas: atlas.clone(),
        });
        handles.push(material.clone());
        let count = POOL[(ring * 3 + kind) as usize];
        commands.queue(move |world: &mut World| {
            world.spawn_batch((0..count).map(|_| {
                (
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_scale(Vec3::ZERO),
                    Visibility::Hidden,
                    NotShadowCaster,
                    Slot,
                )
            }));
        });
    }
    commands.insert_resource(GrassMaterials([
        handles[0].clone(),
        handles[1].clone(),
        handles[2].clone(),
        handles[3].clone(),
        handles[4].clone(),
        handles[5].clone(),
        handles[6].clone(),
        handles[7].clone(),
    ]));
}

struct Place {
    x: f32,
    y: f32,
    z: f32,
    height: f32,
    kind: u8,
    tint: f32,
    verge: f32,
    rnd: f32,
    /// The terrain's albedo under the clump, eight bits a channel.
    albedo: [u8; 3],
}

/// A clump's record rides on its transform: the lengths of the scale columns
/// carry the field (kind and tint), the clump's random stream and its height,
/// and its two rotations carry the ground's albedo and the verge share.
impl Place {
    fn pose(&self) -> (Vec3, Quat) {
        let [r, g, b] = self.albedo.map(u32::from);
        let verge = (self.verge * 63.0).round() as u32;
        let yaw =
            ((r << 8) | (verge << 2) | (b >> 7) << 1) as f32 / 65_536.0 * std::f32::consts::TAU;
        let roll = ((g << 7) | (b & 0x7f)) as f32 / 32_768.0 * 0.06 - 0.03;
        (
            Vec3::new(
                1.0 + (f32::from(self.kind) * 4096.0 + (self.tint * 4095.0).round()) / 524_288.0,
                1.0 + self.rnd,
                self.height,
            ),
            Quat::from_rotation_y(yaw) * Quat::from_rotation_z(roll),
        )
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    time: Res<Time>,
    world: Res<WorldRes>,
    _ride: Res<Ride>,
    origin: Res<RenderOrigin>,
    tod: Res<TimeOfDay>,
    train: Res<Train>,
    grids: Res<GroundGrids>,
    noise: Res<NoiseSheet>,
    camera: Query<(&Transform, &Projection, &Camera), (With<CameraRig>, Without<Slot>)>,
    mut slots: Query<(&mut Transform, &mut Visibility), With<Slot>>,
    mut last: Local<[usize; 8]>,
    materials: Res<GrassMaterials>,
    mut assets: ResMut<Assets<GrassMaterial>>,
) {
    let Ok((camera_transform, projection, camera)) = camera.single() else {
        return;
    };
    let terrain = &world.0.terrain;
    let eye = camera_transform.translation + Vec3::Z * origin.0;
    let cam_ground = terrain.height(eye.x, eye.z, false);
    // Keep blades out of the lens when the camera sits down in the grass.
    let low_camera = smoothstep(2.6, 1.0, eye.y - cam_ground);
    // The four side planes of the lens, as half-angles: a clump survives when
    // its centre lies within them, give or take the clump's reach.
    let (vertical, aspect, height) = match projection {
        Projection::Perspective(persp) => {
            let (aspect, height) =
                camera
                    .computed
                    .target_info
                    .as_ref()
                    .map_or((16.0 / 9.0, 1080.0), |target| {
                        let (w, h) = (target.physical_size.x, target.physical_size.y.max(1));
                        (w as f32 / h as f32, h as f32)
                    });
            (persp.fov, aspect, height)
        }
        _ => ((33.0f32).to_radians(), 16.0 / 9.0, 1080.0),
    };
    let tan_v = (vertical * 0.5).tan();
    let (tan_h, tan_v) = (tan_v * aspect, tan_v);
    let (forward, right, up) = (
        camera_transform.forward(),
        camera_transform.right(),
        camera_transform.up(),
    );
    let inside = |offset: Vec3, reach: f32| {
        let depth = forward.dot(offset);
        depth > -reach
            && right.dot(offset).abs() < depth * tan_h + reach
            && up.dot(offset).abs() < depth * tan_v + reach
    };

    let mut survivors: [Vec<Place>; 8] = Default::default();
    for (ring_index, ring) in RINGS.iter().enumerate() {
        let spacing = ring.spacing;
        let half = ring.grid / 2;
        let snap_x = (eye.x / spacing).floor() as i32 - half;
        let snap_z = (eye.z / spacing).floor() as i32 - half;
        let origin_cells = (origin.0 / spacing).round() as i32;
        for row in 0..ring.grid {
            for col in 0..ring.grid {
                let gx = snap_x + col;
                let gz = snap_z + row;
                let seed = ((gx + 1_048_576) as u32)
                    .wrapping_mul(7919)
                    .wrapping_add(((gz + origin_cells + 4_194_304) as u32).wrapping_mul(104_729))
                    .wrapping_add(ring_index as u32 * 15_485_863);
                let h1 = hash01(seed);
                let h2 = hash01(seed.wrapping_add(1));
                let px = (gx as f32 + h1 * 0.92 + 0.04) * spacing;
                let pz = (gz as f32 + h2 * 0.92 + 0.04) * spacing;
                let dx = px - eye.x;
                let dz = pz - eye.z;
                let flat = (dx * dx + dz * dz).sqrt();
                let rise = (eye.y - cam_ground - 2.5).max(0.0);
                let dist = (flat * flat + rise * rise).sqrt();
                // Rings hand over to each other by thinning stochastically
                // across the overlap; the nearest has no fade and starts at the lens.
                let fade_in = if ring.inner.1 > 0.0 {
                    smoothstep(ring.inner.0, ring.inner.1, dist)
                } else {
                    1.0
                };
                let fade = fade_in * (1.0 - smoothstep(ring.outer.0, ring.outer.1, dist));
                if hash01(seed.wrapping_add(2)) >= fade {
                    continue;
                }
                // A cheap test against the lens first, on the camera's own
                // ground and with slack for the ground's rise and fall.
                if !inside(Vec3::new(dx, cam_ground - eye.y, dz), ring.reach + 7.0) {
                    continue;
                }
                let Some(grid) = grids.at(pz) else {
                    continue;
                };
                let Some(cell) = grid.lookup(px, pz) else {
                    continue;
                };
                let lateral = cell.lateral.abs();
                // Never on the track: clumps keep their whole footprint clear of the ballast shoulder.
                if lateral <= 3.55 || lateral >= GROUND_HALF_D - 1.0 {
                    continue;
                }
                let h4 = hash01(seed.wrapping_add(3));
                let h5 = hash01(seed.wrapping_add(4));
                let h6 = hash01(seed.wrapping_add(5));
                // Stubble is a dense short pile, not a scatter of lone stalks.
                let stubble = cell.kind == 2;
                // A few short, tough tufts creep out into the cinders, so the strip has no ruled edge.
                let creeping = smoothstep(3.55, 3.8, lateral)
                    * (1.0 - smoothstep(4.4, 5.1, lateral))
                    * smoothstep(0.42, 0.7, noise.sample(px / 8.0 + 0.29, pz / 8.0 + 0.41, 1));
                let wheat_share = (cell.wheat * if stubble { 2.65 } else { 1.0 }).min(1.0);
                let is_wheat = h4 < wheat_share;
                let is_grass = !is_wheat && h4 < wheat_share + cell.grass.max(creeping * 0.5);
                // Bare rock stays bare.
                if !(is_wheat || is_grass) || hash01(seed.wrapping_add(7)) < cell.bare {
                    continue;
                }
                let verge = smoothstep(15.0, 8.0, lateral);
                // Heights: standing wheat is even, stubble short, meadow tall, pasture grazed with rank tufts.
                let wheat_height = if stubble {
                    0.17
                } else {
                    0.84 + (noise.sample(px / 64.0 + 0.19, pz / 64.0 + 0.53, 1) - 0.5) * 0.22
                        + (cell.tint - 0.5) * 0.12
                };
                let patchy = (
                    noise.sample(px / 16.0, pz / 16.0, 0),
                    noise.sample(px / 16.0, pz / 16.0, 1),
                );
                // (kind 5, a green leaf crop, stands knee-high and even)
                let mut meadow = match cell.kind {
                    4 => 0.52,
                    1 => 0.19,
                    5 => 0.36,
                    _ => 0.27,
                };
                // No rank tufts in cut stubble or a leaf crop.
                let rank = smoothstep(0.52, 0.74, patchy.1)
                    * if stubble || cell.kind == 5 { 0.0 } else { 1.0 };
                meadow += rank * if cell.kind == 1 { 0.12 } else { 0.24 };
                meadow = lerp(meadow, 0.4 + smoothstep(0.35, 0.75, patchy.0) * 0.4, verge);
                // A trimmed shoulder right beside the ballast.
                meadow *= smoothstep(3.4, 5.4, lateral) * 0.46 + 0.54;
                // Turf grows in thick patches and thin ones, and no two tufts stand the same height.
                let thick = noise.sample(px / 8.0 + 0.13, pz / 8.0 + 0.67, 1);
                meadow *= smoothstep(0.3, 0.72, thick) * 0.42 + 0.81;
                let mut height = if is_wheat {
                    wheat_height * (h5 * 0.18 + 0.91)
                } else {
                    meadow * (h5 * h5 * 0.8 + 0.77)
                };
                // Keep blades out of the lens when the camera sits down in the grass.
                height *= lerp(1.0, smoothstep(0.8, 4.4, flat) * 0.56 + 0.44, low_camera);
                if ring_index == 2 {
                    height *= 1.0 - smoothstep(104.0, 140.0, dist) * 0.45;
                }
                let reach = ring.reach + height * 0.5;
                let mut visible = flat > lerp(0.0, 0.42, low_camera);
                // Seen from far off, stubble and grazed turf are flat: the terrain carries them better than cards.
                if ring_index == 2 {
                    visible &= height
                        > if is_wheat {
                            0.3
                        } else {
                            hash01(seed.wrapping_add(8)) * 0.34 + 0.2
                        };
                }
                // The stubble's own pile ends well short of the horizon; the ground's drill rows carry on.
                if ring_index > 0 {
                    visible &= cell.kind != 2
                        || dist < h5 * 16.0 + 24.0
                        || (verge > 0.35 && dist < h6 * 34.0 + 28.0);
                }
                if ring_index == 2 {
                    let looking_down = (eye.y - cell.ground) / flat.max(1.0);
                    visible &= is_wheat || looking_down < h6 * 0.1 + 0.15;
                }
                if !visible || !inside(Vec3::new(px, cell.ground + height * 0.5, pz) - eye, reach) {
                    continue;
                }
                // Wildflowers gather in drifts, thickest on the verge and in hay meadows.
                let drift = noise.sample(px / 32.0 + 0.71, pz / 32.0 + 0.11, 1);
                let bloom = smoothstep(0.56, 0.74, drift)
                    * (verge * 0.7 + if cell.kind == 4 { 0.75 } else { 0.12 });
                // A flower head close to a low lens reads as a flat paper shape, so none grow within a few metres.
                let under_lens = lerp(1.0, smoothstep(4.5, 9.0, flat), low_camera);
                let is_flower = is_grass
                    && ring_index < 2
                    && h6 < bloom * if ring_index == 0 { 0.5 } else { 0.7 } * under_lens;
                let bucket = if ring_index == 2 {
                    6 + usize::from(!is_wheat)
                } else {
                    ring_index * 3
                        + match (is_wheat, is_flower) {
                            (true, _) => WHEAT,
                            (false, true) => FLOWER,
                            (false, false) => GRASS,
                        } as usize
                };
                // Heads ride down among the blades rather than standing clear on top of them.
                let tall = if is_flower {
                    height * 0.82 + 0.05
                } else {
                    height
                };
                let list = &mut survivors[bucket];
                if list.len() < POOL[bucket] {
                    list.push(Place {
                        x: px,
                        y: cell.ground,
                        z: pz,
                        height: tall,
                        kind: cell.kind,
                        tint: cell.tint,
                        verge,
                        rnd: h6,
                        albedo: cell
                            .albedo
                            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8),
                    });
                }
            }
        }
    }

    // Slots are written in spawn order, which is bucket order.
    let mut it = slots.iter_mut();
    for (bucket, list) in survivors.iter().enumerate() {
        for place in list {
            let Some((mut transform, mut visibility)) = it.next() else {
                break;
            };
            let (scale, rotation) = place.pose();
            transform.translation = Vec3::new(place.x, place.y, place.z) - Vec3::Z * origin.0;
            transform.rotation = rotation;
            transform.scale = scale;
            *visibility = Visibility::Visible;
        }
        // What this bucket showed last frame and shows no longer.
        for _ in list.len()..last[bucket] {
            let Some((_, mut visibility)) = it.next() else {
                break;
            };
            *visibility = Visibility::Hidden;
        }
    }
    for (_, mut visibility) in it {
        *visibility = Visibility::Hidden;
    }
    *last = survivors.each_ref().map(Vec::len);

    let p = &tod.params;
    let sun_visible = ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0);
    let sun_dir = crate::sky::sun_direction(p.sun_elevation);
    let mut columns = [Vec4::ZERO; 14];
    for (i, vehicle) in train.vehicles.iter().enumerate() {
        let forward = vehicle.pose.rotation * Vec3::Z;
        let flat = Vec2::new(forward.x, forward.z).normalize_or(Vec2::Y);
        columns[i * 2] = Vec4::new(
            vehicle.pose.position.x,
            vehicle.pose.position.z,
            flat.x,
            flat.y,
        );
        columns[i * 2 + 1] = Vec4::new(
            vehicle.pose.position.y,
            vehicle.length / 2.0,
            1.45,
            if i == 0 { 4.1 } else { 3.9 },
        );
    }
    let (wind_x, wind_y) = {
        let length = (0.86f32 * 0.86 + 0.51 * 0.51).sqrt();
        (0.86 / length, 0.51 / length)
    };
    for handle in &materials.0 {
        let Some(mut material) = assets.get_mut(handle) else {
            continue;
        };
        let u = &mut material.uniforms;
        u.wind = Vec4::new(wind_x, wind_y, tan_v * 2.0 * 0.52 / height, 1.0);
        u.frame.y = origin.0;
        u.frame.x = time.elapsed_secs();
        u.sun_dir = sun_dir.extend(sun_visible);
        u.sun = Vec4::new(
            p.sun_color[0],
            p.sun_color[1],
            p.sun_color[2],
            p.sun_intensity,
        );
        u.sky = Vec4::new(p.sky_mid[0], p.sky_mid[1], p.sky_mid[2], p.hemi_intensity);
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
            p.glow,
        );
        let bounce = p.sun_intensity * 0.036 * sun_visible;
        u.bounce = Vec4::new(
            p.sun_color[0] * bounce,
            p.sun_color[1] * bounce,
            p.sun_color[2] * bounce,
            0.0,
        );
        u.columns = columns;
    }
}

// ---------------------------------------------------------------- clump geometry

/// `[x, y, width, height]` of every cell in the grass atlas, in level-0 texels.
const CELLS: [[u32; 4]; 16] = [
    [0, 0, 128, 512],
    [128, 0, 128, 512],
    [256, 0, 128, 512],
    [384, 0, 128, 512],
    [512, 0, 128, 256],
    [640, 0, 128, 256],
    [768, 0, 128, 256],
    [896, 0, 128, 256],
    [512, 256, 128, 128],
    [640, 256, 128, 128],
    [768, 256, 128, 128],
    [896, 256, 128, 128],
    [512, 384, 128, 128],
    [640, 384, 128, 128],
    [0, 512, 1024, 256],
    [0, 768, 1024, 256],
];

/// A rectangle of the atlas, `[u0, v0, u1, v1]`, from `rect` in the reference.
const fn rect(x: i32, y: i32, w: i32, h: i32, pad: i32) -> Cell {
    Cell::Rect([
        (x + pad) as f32 / 1024.0,
        (y + pad) as f32 / 1024.0,
        (x + w - pad) as f32 / 1024.0,
        (y + h - pad) as f32 / 1024.0,
    ])
}

#[derive(Clone, Copy)]
enum Cell {
    Rect([f32; 4]),
}

const SOLID: Cell = rect(512 + 16, 400, 96, 96, 8);
const EAR: [Cell; 4] = [
    rect(0, 0, 128, 512, 3),
    rect(128, 0, 128, 512, 3),
    rect(256, 0, 128, 512, 3),
    rect(384, 0, 128, 512, 3),
];
const SEED: [Cell; 4] = [
    rect(512, 0, 128, 256, 3),
    rect(640, 0, 128, 256, 3),
    rect(768, 0, 128, 256, 3),
    rect(896, 0, 128, 256, 3),
];
const FLOWER_CELL: Cell = rect(512, 256, 128, 128, 4);
const WHEAT_CARD: Cell = rect(0, 512, 1024, 256, 2);
const GRASS_CARD: Cell = rect(0, 768, 1024, 256, 2);

#[derive(Default)]
struct Clump {
    positions: Vec<[f32; 3]>,
    tangents: Vec<[f32; 3]>,
    blades: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Clump {
    #[allow(clippy::too_many_arguments)]
    fn vert(
        &mut self,
        p: [f32; 3],
        t: [f32; 3],
        w: f32,
        h: f32,
        part: f32,
        rnd: f32,
        u: f32,
        v: f32,
    ) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(p);
        self.tangents.push(t);
        self.blades.push([w, h, part, rnd]);
        self.uvs.push([u, v]);
        index
    }

    /// A ribbon along points with half widths; a zero width at the tip closes
    /// it to a point. Heights are fractions of the clump's height.
    fn ribbon(&mut self, pts: &[[f32; 3]], widths: &[f32], part: f32, rnd: f32, cell: Cell) {
        let Cell::Rect([u0, v0, u1, v1]) = cell;
        let (ua, va, ub, vb) = (u0, v1, u1, v0);
        let mut rows: Vec<(u32, u32, bool)> = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(pts.len() - 1)];
            let t = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let f = i as f32 / (pts.len() - 1) as f32;
            let (u, v) = (ua + (ub - ua) * f, va + (vb - va) * f);
            let h = pts[i][1].max(0.0);
            if widths[i] == 0.0 && i == pts.len() - 1 {
                let c = self.vert(pts[i], t, 0.0, h, part, rnd, u, v);
                rows.push((c, c, true));
            } else {
                let l = self.vert(pts[i], t, -widths[i], h, part, rnd, ua, v);
                let r = self.vert(pts[i], t, widths[i], h, part, rnd, ub, v);
                rows.push((l, r, false));
            }
        }
        for pair in rows.windows(2) {
            let (a0, a1, _) = pair[0];
            let (b0, b1, single) = pair[1];
            if single {
                self.indices.extend_from_slice(&[a0, a1, b0]);
            } else {
                self.indices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
            }
        }
    }

    /// A small card that turns toward the camera and tips up toward the sky.
    fn head(&mut self, centre: [f32; 3], radius: f32, rnd: f32, cell: Cell) {
        let Cell::Rect([u0, v0, u1, v1]) = cell;
        let mut ids = [0u32; 4];
        for (k, (cx, cy)) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            let u = u0 + (u1 - u0) * (cx * 0.5 + 0.5);
            let v = v0 + (v1 - v0) * (cy * 0.5 + 0.5);
            ids[k] = self.vert(
                centre,
                [cx * radius, cy * radius, 0.0],
                0.0,
                centre[1],
                2.0,
                rnd,
                u,
                v,
            );
        }
        self.indices
            .extend_from_slice(&[ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
    }

    fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            VertexAttributeValues::Float32x3(self.positions),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            VertexAttributeValues::Float32x3(self.tangents),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            VertexAttributeValues::Float32x2(self.uvs),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            VertexAttributeValues::Float32x4(self.blades),
        );
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

fn disc(r: &mut Rng, radius: f32, i: usize, n: usize) -> [f32; 2] {
    let a = i as f32 * 2.399_96 + r.next_f32() * 0.9;
    let q = radius * ((i as f32 + r.range(0.1, 0.9)) / n as f32).sqrt();
    [a.cos() * q, a.sin() * q]
}

fn curve(
    base: [f32; 2],
    height: f32,
    dir: [f32; 2],
    lean: f32,
    segments: usize,
    power: f32,
) -> Vec<[f32; 3]> {
    (0..=segments)
        .map(|i| {
            let t = i as f32 / segments as f32;
            [
                base[0] + dir[0] * lean * t.powf(power),
                height * (t - 0.12 * lean * t * t),
                base[1] + dir[1] * lean * t.powf(power),
            ]
        })
        .collect()
}

struct Stalk {
    base: [f32; 2],
    dir: [f32; 2],
    height: f32,
    lean: f32,
    droop: f32,
    variant: usize,
    rnd: f32,
    ear_len: f32,
}

fn wheat_stalks(r: &mut Rng, count: usize, radius: f32) -> Vec<Stalk> {
    (0..count)
        .map(|i| {
            let base = disc(r, radius, i, count);
            let a = r.range(0.0, std::f32::consts::TAU);
            let dir = [a.cos(), a.sin()];
            let height = r.range(0.68, 0.98) * if r.next_f32() < 0.12 { 1.12 } else { 1.0 };
            let lean = r.range(0.02, 0.16);
            let droop = 0.15 + 1.75 * r.next_f32().powf(1.7);
            let variant = (r.range(0.0, 3.999)).floor() as usize;
            let rnd = r.next_f32();
            let ear_len = r.range(0.19, 0.26);
            Stalk {
                base,
                dir,
                height,
                lean,
                droop,
                variant,
                rnd,
                ear_len,
            }
        })
        .collect()
}

/// The nodding axis of an ear: it starts along the stalk and curls over toward dir.
fn ear_axis(
    tip: [f32; 3],
    dir: [f32; 2],
    length: f32,
    droop: f32,
    segments: usize,
    start: f32,
) -> Vec<[f32; 3]> {
    let mut pts = vec![tip];
    let mut p = tip;
    for i in 1..=segments {
        let a = start + droop * (i as f32 / segments as f32);
        let step = length / segments as f32;
        p = [
            p[0] + dir[0] * a.sin() * step,
            p[1] + a.cos() * step * 1.08,
            p[2] + dir[1] * a.sin() * step,
        ];
        pts.push(p);
    }
    pts
}

/// The awns: fine pale bristles rising past the ear, as stem ribbons.
fn awns(c: &mut Clump, r: &mut Rng, axis: &[[f32; 3]], rnd: f32, count: usize, width: f32) {
    let tip = axis[axis.len() - 1];
    for i in 0..count {
        let from = axis[axis.len() - 2 - (i % 2)];
        let a = r.range(0.0, std::f32::consts::TAU);
        let spread = r.range(0.025, 0.06);
        let reach = r.range(0.07, 0.13);
        let end = [
            tip[0] + a.cos() * spread,
            tip[1] + reach,
            tip[2] + a.sin() * spread,
        ];
        c.ribbon(&[from, end], &[width, 0.0], 0.0, rnd, SOLID);
    }
}

/// Twelve bearded stalks with their dry flag leaves: the clump nearest the lens.
fn wheat_near() -> Clump {
    let mut r = Rng::new(11);
    let mut c = Clump::default();
    for s in wheat_stalks(&mut r, 12, 0.2) {
        let pts = curve(s.base, s.height, s.dir, s.lean, 3, 2.0);
        c.ribbon(&pts, &[0.0032, 0.0028, 0.0024, 0.0019], 0.0, s.rnd, SOLID);
        if r.next_f32() < 0.8 {
            let t = r.range(0.22, 0.62);
            let from = [
                s.base[0] + s.dir[0] * s.lean * t * t,
                s.height * t,
                s.base[1] + s.dir[1] * s.lean * t * t,
            ];
            let a = r.range(0.0, std::f32::consts::TAU);
            let reach = r.range(0.09, 0.22);
            let mid = [
                from[0] + a.cos() * reach * 0.55,
                from[1] + r.range(0.04, 0.13),
                from[2] + a.sin() * reach * 0.55,
            ];
            let end = [
                from[0] + a.cos() * reach,
                from[1] + r.range(-0.1, 0.05),
                from[2] + a.sin() * reach,
            ];
            c.ribbon(
                &[from, mid, end],
                &[0.0052, 0.004, 0.0],
                0.0,
                r.next_f32(),
                SOLID,
            );
        }
        // Withered lower leaves close the dark foot of the crop.
        let a = r.range(0.0, std::f32::consts::TAU);
        let reach = r.range(0.05, 0.16);
        let from = [
            s.base[0] + r.range(-0.05, 0.05),
            0.0,
            s.base[1] + r.range(-0.05, 0.05),
        ];
        c.ribbon(
            &[
                from,
                [
                    from[0] + a.cos() * reach * 0.5,
                    r.range(0.14, 0.3),
                    from[2] + a.sin() * reach * 0.5,
                ],
                [
                    from[0] + a.cos() * reach,
                    r.range(0.1, 0.34),
                    from[2] + a.sin() * reach,
                ],
            ],
            &[0.009, 0.007, 0.0],
            0.0,
            r.next_f32(),
            SOLID,
        );
        let start = (s.lean * 2.0 / s.height.max(0.3)).atan();
        let axis = ear_axis(pts[3], s.dir, s.ear_len, s.droop, 3, start);
        c.ribbon(
            &axis,
            &[0.027, 0.032, 0.033, 0.03],
            1.0,
            s.rnd,
            EAR[s.variant],
        );
        awns(&mut c, &mut r, &axis, s.rnd, 3, 0.0011);
    }
    c
}

/// A leaner clump for the middle ring.
fn wheat_mid() -> Clump {
    let mut r = Rng::new(23);
    let mut c = Clump::default();
    for s in wheat_stalks(&mut r, 9, 0.36) {
        let pts = curve(s.base, s.height, s.dir, s.lean, 2, 2.0);
        c.ribbon(&pts, &[0.0055, 0.0045, 0.0038], 0.0, s.rnd, SOLID);
        let axis = ear_axis(pts[2], s.dir, s.ear_len * 1.08, s.droop, 2, 0.1);
        c.ribbon(&axis, &[0.035, 0.043, 0.039], 1.0, s.rnd, EAR[s.variant]);
        awns(&mut c, &mut r, &axis, s.rnd, 2, 0.0014);
        if r.next_f32() < 0.5 {
            let a = r.range(0.0, std::f32::consts::TAU);
            let from = [s.base[0], s.height * 0.35, s.base[1]];
            c.ribbon(
                &[
                    from,
                    [
                        from[0] + a.cos() * 0.1,
                        from[1] + 0.12,
                        from[2] + a.sin() * 0.1,
                    ],
                    [
                        from[0] + a.cos() * 0.2,
                        from[1] + 0.08,
                        from[2] + a.sin() * 0.2,
                    ],
                ],
                &[0.008, 0.006, 0.0],
                0.0,
                r.next_f32(),
                SOLID,
            );
        }
    }
    c
}

/// Broad cards cut from one of the atlas's field strips: the far ring.
fn cards(
    seed: u32,
    cell: Cell,
    count: usize,
    radius: f32,
    width: f32,
    height: f32,
    span: f32,
) -> Clump {
    let mut r = Rng::new(seed);
    let mut c = Clump::default();
    let Cell::Rect([u0, v0, u1, v1]) = cell;
    for i in 0..count {
        let [x, z] = disc(&mut r, radius, i, count);
        let h = height * r.range(0.86, 1.14);
        let at = r.range(0.0, 1.0 - span);
        let du = u1 - u0;
        c.ribbon(
            &[[x, -0.04, z], [x, h, z]],
            &[width / 2.0, width / 2.0],
            3.0,
            r.next_f32(),
            Cell::Rect([u0 + du * at, v0, u0 + du * (at + span), v1]),
        );
    }
    c
}

fn wheat_far() -> Clump {
    cards(31, WHEAT_CARD, 4, 0.72, 1.05, 1.04, 0.27)
}

fn grass_far() -> Clump {
    cards(37, GRASS_CARD, 5, 0.76, 0.92, 1.02, 0.22)
}

fn blades(c: &mut Clump, r: &mut Rng, count: usize, radius: f32, segments: usize, width: f32) {
    for i in 0..count {
        let base = disc(r, radius, i, count);
        let out = (base[1]).atan2(base[0]) + r.range(-1.2, 1.2);
        let dir = [out.cos(), out.sin()];
        let height = 0.26 + r.next_f32().powf(0.9) * 0.74;
        let lean = r.range(0.05, 0.42) * (1.2 - height * 0.4);
        let pts = curve(base, height, dir, lean, segments, 2.2);
        let w = width * r.range(0.7, 1.3);
        let widths: Vec<f32> = (0..=segments)
            .map(|k| {
                if k == segments {
                    0.0
                } else {
                    w * (1.0 - 0.45 * (k as f32 / segments as f32))
                }
            })
            .collect();
        c.ribbon(&pts, &widths, 0.0, r.next_f32(), SOLID);
    }
}

fn seed_stems(
    c: &mut Clump,
    r: &mut Rng,
    count: usize,
    radius: f32,
    head_width: f32,
    head_length: f32,
    stem_width: f32,
) {
    for i in 0..count {
        let base = disc(r, radius, i, count);
        let a = r.range(0.0, std::f32::consts::TAU);
        let dir = [a.cos(), a.sin()];
        let height = r.range(0.72, 1.12);
        let lean = r.range(0.04, 0.24);
        let pts = curve(base, height, dir, lean, 2, 2.0);
        let rnd = r.next_f32();
        c.ribbon(
            &pts,
            &[stem_width, stem_width * 0.85, stem_width * 0.7],
            0.0,
            rnd,
            SOLID,
        );
        let kind = (r.range(0.0, 3.999).floor() as usize) % 3;
        let axis = ear_axis(
            pts[2],
            dir,
            head_length * r.range(0.8, 1.2),
            r.range(0.15, 1.1),
            2,
            0.15,
        );
        c.ribbon(
            &axis,
            &[head_width * 0.9, head_width, head_width * 0.9],
            1.0,
            rnd,
            SEED[kind],
        );
    }
}

fn grass_near() -> Clump {
    let mut r = Rng::new(41);
    let mut c = Clump::default();
    blades(&mut c, &mut r, 30, 0.2, 3, 0.0055);
    seed_stems(&mut c, &mut r, 4, 0.15, 0.03, 0.17, 0.0022);
    c
}

fn grass_mid() -> Clump {
    let mut r = Rng::new(47);
    let mut c = Clump::default();
    blades(&mut c, &mut r, 17, 0.38, 2, 0.0105);
    seed_stems(&mut c, &mut r, 3, 0.3, 0.045, 0.2, 0.0042);
    c
}

fn flowers(seed: u32, count: usize, radius: f32, head: f32, leaves: usize) -> Clump {
    let mut r = Rng::new(seed);
    let mut c = Clump::default();
    for i in 0..count {
        let base = disc(&mut r, radius, i, count);
        let a = r.range(0.0, std::f32::consts::TAU);
        let dir = [a.cos(), a.sin()];
        let height = r.range(0.55, 1.0);
        let pts = curve(base, height, dir, r.range(0.02, 0.14), 2, 2.0);
        let rnd = r.next_f32();
        c.ribbon(&pts, &[0.0032, 0.0028, 0.0022], 0.0, rnd, SOLID);
        c.head(pts[2], head * r.range(0.72, 1.25), rnd, FLOWER_CELL);
    }
    blades(&mut c, &mut r, leaves, radius, 2, 0.008);
    c
}

/// Lateral half-width of the ground strip each chunk publishes for the crop.
pub const GROUND_HALF_D: f32 = 64.0;
pub const GROUND_COLS: usize = 129;
pub const GROUND_ROW_STEP: f32 = 2.5;
