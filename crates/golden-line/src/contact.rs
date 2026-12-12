//! Contact shadow from train/ground.js. A profile in train space slides
//! along a strip sampled in track space, without swimming over the sleepers.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::ImageSampler;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

use crate::app::{RenderOrigin, Ride, WorldRes, simulate};
use crate::config::RAIL_CENTRE;
use crate::consist::{TRAIN_LENGTH, Train, VehicleKind};
use crate::core::smoothstep;
use crate::livery::Sheets;
use crate::motion::{
    AXLE_OFFSETS, COACH_WHEEL, DRIVER, LEADING, MAIN_AXLE, TENDER, TENDER_SPACING,
};
use crate::shots::CameraMode;
use crate::track::Track;

const LEAD: f32 = 3.5;
const SPAN: f32 = TRAIN_LENGTH + 2.0 * LEAD;
const STEP: f32 = 0.8;
const TEXELS: usize = 2048;

// The centre clears the sleeper tops. The skirt rides just above the
// random offsets of the ballast stones.
const SECTION: [(f32, f32); 22] = [
    (-2.9, -0.69),
    (-2.74, -0.625),
    (-2.45, -0.5),
    (-2.24, -0.385),
    (-2.02, -0.262),
    (-1.82, -0.176),
    (-1.55, -0.15),
    (-1.36, -0.128),
    (-1.24, -0.136),
    (-0.76, -0.136),
    (-0.3, -0.146),
    (0.3, -0.146),
    (0.76, -0.136),
    (1.24, -0.136),
    (1.36, -0.128),
    (1.55, -0.15),
    (1.82, -0.176),
    (2.02, -0.262),
    (2.24, -0.385),
    (2.45, -0.5),
    (2.74, -0.625),
    (2.9, -0.69),
];

fn axles(train: &Train) -> Vec<(f32, f32)> {
    let mut result = Vec::new();
    for car in &train.vehicles {
        let middle = car.front + car.length * 0.5;
        match car.kind {
            VehicleKind::Loco => {
                result.extend([1.25, MAIN_AXLE, -3.15].map(|z| (middle - z, DRIVER)));
                result.extend([4.92, 2.88].map(|z| (middle - z, LEADING)));
            }
            VehicleKind::Tender => {
                result.extend([TENDER_SPACING, 0.0, -TENDER_SPACING].map(|z| (middle - z, TENDER)))
            }
            VehicleKind::Coach => {
                for pivot in [car.pivot_front, car.pivot_rear] {
                    result.extend(AXLE_OFFSETS.map(|z| (car.front + pivot - z, COACH_WHEEL)));
                }
            }
        }
    }
    result
}

fn profile(train: &Train) -> Vec<u8> {
    let axles = axles(train);
    let mut data = Vec::with_capacity(TEXELS * 2);
    for i in 0..TEXELS {
        let u = i as f32 * SPAN / (TEXELS - 1) as f32 - LEAD;
        let cover =
            |a: f32, b: f32, s: f32| smoothstep(a - s, a + s, u) * smoothstep(b + s, b - s, u);
        let mut body = 0.0_f32;
        for car in &train.vehicles {
            let from = car.front;
            let to = from + car.length;
            let pivot = |p: f32| cover(from + p - 2.2, from + p + 2.2, 0.9);
            let low = match car.kind {
                VehicleKind::Loco => cover(from + 0.9, to - 0.9, 0.9),
                VehicleKind::Tender => cover(from + 0.6, to - 0.6, 0.7),
                VehicleKind::Coach => pivot(car.pivot_front).max(pivot(car.pivot_rear)),
            };
            body = body.max(cover(from + 0.25, to - 0.25, 0.75) * (0.74 + 0.26 * low));
            if car.index > 0 {
                body = body.max(0.7 * cover(from - 1.1, from + 0.6, 0.5));
            }
        }
        let wheels: f32 = axles
            .iter()
            .map(|(at, r)| (-((u - at) / (0.2 + r * 0.34)).powi(2)).exp())
            .sum();
        data.extend([body, wheels].map(|v| (v.min(1.0) * 255.0).round() as u8));
    }
    data
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct Contact {
    #[uniform(0)]
    along: Vec4,
    #[texture(1)]
    #[sampler(2)]
    profile: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    noise: Handle<Image>,
}

impl Material for Contact {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/contact.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Multiply
    }
}

pub struct ContactPlugin;

impl Plugin for ContactPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "contact.wesl");
        app.add_plugins(MaterialPlugin::<Contact>::default())
            .add_systems(Update, update.after(simulate));
    }
}

fn first_row(front: f32) -> i32 {
    ((front - TRAIN_LENGTH - LEAD) / STEP).floor() as i32
}

fn strip(track: &Track, first: i32) -> (Mesh, f32) {
    let rows = (SPAN / STEP).ceil() as usize + 2;
    let cols = SECTION.len();
    let mut positions = Vec::with_capacity(rows * cols);
    let mut uvs = Vec::with_capacity(rows * cols);
    let mut indices = Vec::with_capacity((rows - 1) * (cols - 1) * 6);
    let anchor = track.frame_at(first as f32 * STEP).z;
    for row in 0..rows {
        let frame = track.frame_at((first + row as i32) as f32 * STEP);
        for (i, (side, y)) in SECTION.into_iter().enumerate() {
            positions.push([
                frame.x + frame.sx * side,
                frame.y + y,
                frame.z - anchor + frame.sz * side,
            ]);
            uvs.push([row as f32 * STEP, side]);
            if row + 1 < rows && i + 1 < cols {
                let a = (row * cols + i) as u32;
                let b = a + cols as u32;
                indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0, 1.0, 0.0]; positions.len()],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    (mesh, anchor)
}

#[derive(Component)]
struct Strip {
    first: i32,
    anchor: f32,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Contact>>,
    sheets: Res<Sheets>,
    train: Res<Train>,
    world: Res<WorldRes>,
    ride: Res<Ride>,
) {
    let mut image = Image::new(
        Extent3d {
            width: TEXELS as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        profile(&train),
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    let first = first_row(ride.s_front);
    let (mesh, anchor) = strip(&world.0.track, first);
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(Contact {
            along: Vec4::ZERO,
            profile: images.add(image),
            noise: sheets.noise.clone(),
        })),
        Strip { first, anchor },
        NotShadowCaster,
    ));
}

#[allow(clippy::type_complexity)]
fn update(
    ride: Res<Ride>,
    world: Res<WorldRes>,
    origin: Res<RenderOrigin>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Contact>>,
    strip_entity: Single<(
        &mut Strip,
        &Mesh3d,
        &MeshMaterial3d<Contact>,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    let (mut state, mesh, material, mut pose, mut visibility) = strip_entity.into_inner();
    if ride.mode == CameraMode::Interior {
        *visibility = Visibility::Hidden;
        return;
    }
    *visibility = Visibility::Visible;
    let first = first_row(ride.s_front);
    if state.first != first {
        let (geometry, anchor) = strip(&world.0.track, first);
        *meshes.get_mut(&mesh.0).expect("live contact strip") = geometry;
        *state = Strip { first, anchor };
    }
    pose.translation.z = state.anchor - origin.0;
    let mut contact = materials
        .get_mut(&material.0)
        .expect("live contact material");
    contact.along = Vec4::new(ride.s_front - first as f32 * STEP, LEAD, SPAN, RAIL_CENTRE);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shadow_profile_follows_all_twenty_eight_axles() {
        let train = Train::new();
        let data = profile(&train);
        let axles = axles(&train);
        assert_eq!(axles.len(), 28);
        for (at, _) in axles {
            let i = ((at + LEAD) / SPAN * (TEXELS - 1) as f32).round() as usize;
            assert!(data[i * 2 + 1] >= 252, "wheel at {at}");
        }
        assert_eq!(&data[0..2], &[0, 0]);
        assert_eq!(&data[data.len() - 2..], &[0, 0]);
    }
}
