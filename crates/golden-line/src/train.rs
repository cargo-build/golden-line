//! Both vehicle representations attach to identical roots. The consist owns
//! the poses and the running gear systems own wheel and rod animation.
mod primitive;

use crate::{
    consist::{Train, Vehicle, VehicleKind},
    core::lin,
};
use bevy::prelude::*;
pub use primitive::{setup_meshes, spawn_train, update_wheels};

#[derive(Resource, Clone)]
pub struct TrainMaterials {
    pub green: Handle<StandardMaterial>,
    pub black: Handle<StandardMaterial>,
    pub brass: Handle<StandardMaterial>,
    pub crimson: Handle<StandardMaterial>,
    pub crimson_dark: Handle<StandardMaterial>,
    pub cream: Handle<StandardMaterial>,
    pub roof: Handle<StandardMaterial>,
    pub steel: Handle<StandardMaterial>,
    pub wood: Handle<StandardMaterial>,
    pub glass: Handle<StandardMaterial>,
    pub lamp: Handle<StandardMaterial>,
    pub coal: Handle<StandardMaterial>,
    pub red: Handle<StandardMaterial>,
    pub window: Handle<StandardMaterial>,
    pub names: [Handle<StandardMaterial>; 5],
    pub plate: Handle<StandardMaterial>,
    pub crest: Handle<StandardMaterial>,
}

#[derive(Component)]
pub struct VehicleRoot {
    pub index: usize,
}

pub fn setup_materials(
    materials: &mut Assets<StandardMaterial>,
    decals: Handle<Image>,
) -> TrainMaterials {
    let green = simple(materials, lin(0x2c4d3b), 0.1, 0.55);
    let black = simple(materials, lin(0x1b1a19), 0.2, 0.6);
    let brass = simple(materials, lin(0xb98a3e), 0.9, 0.32);
    let crimson = simple(materials, lin(0x7c2526), 0.05, 0.5);
    let crimson_dark = simple(materials, lin(0x431416), 0.05, 0.55);
    let cream = simple(materials, lin(0xd8c7a2), 0.0, 0.7);
    let roof = simple(materials, lin(0x3b3a3c), 0.1, 0.75);
    let steel = simple(materials, lin(0x8b8a86), 0.8, 0.35);
    let wood = simple(materials, lin(0x5a3a22), 0.0, 0.5);
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.08, 0.10, 0.12, 0.35),
        metallic: 0.4,
        perceptual_roughness: 0.08,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.9, 0.55, 0.2),
        emissive: LinearRgba::rgb(3.0, 1.8, 0.7),
        ..default()
    });
    let window = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.9, 0.62, 0.28),
        emissive: LinearRgba::rgb(0.4, 0.25, 0.1),
        ..default()
    });
    let coal = simple(materials, lin(0x171514), 0.0, 0.9);
    let red = simple(materials, lin(0x7a2018), 0.0, 0.6);
    let mut decal = |rect: (f32, f32, f32, f32)| {
        materials.add(StandardMaterial {
            base_color_texture: Some(decals.clone()),
            base_color: Color::WHITE,
            metallic: 0.55,
            perceptual_roughness: 0.38,
            alpha_mode: AlphaMode::Mask(0.35),
            cull_mode: None,
            uv_transform: bevy::math::Affine2::from_scale_angle_translation(
                Vec2::new(rect.2 / 2048.0, rect.3 / 1024.0),
                0.0,
                Vec2::new(rect.0 / 2048.0, rect.1 / 1024.0),
            ),
            ..default()
        })
    };
    // The five name rows (760 x 96 px, 104 px apart) and the loco plate.
    let names = std::array::from_fn(|k| decal((0.0, 112.0 + k as f32 * 104.0, 760.0, 96.0)));
    let plate = decal((1696.0, 0.0, 256.0, 112.0));
    let crest = decal((1296.0, 0.0, 384.0, 384.0));
    TrainMaterials {
        green,
        black,
        brass,
        crimson,
        crimson_dark,
        cream,
        roof,
        steel,
        wood,
        glass,
        lamp,
        coal,
        red,
        window,
        names,
        plate,
        crest,
    }
}

fn simple(
    materials: &mut Assets<StandardMaterial>,
    color: [f32; 3],
    metallic: f32,
    roughness: f32,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::linear_rgb(color[0], color[1], color[2]),
        metallic,
        perceptual_roughness: roughness,
        ..default()
    })
}

fn attach(
    commands: &mut Commands,
    train: &Train,
    mut build: impl FnMut(&mut ChildSpawnerCommands, &Vehicle),
) -> Vec<Entity> {
    train
        .vehicles
        .iter()
        .map(|vehicle| {
            let root = commands
                .spawn((
                    Transform::default(),
                    Visibility::default(),
                    VehicleRoot {
                        index: vehicle.index,
                    },
                ))
                .id();
            commands
                .entity(root)
                .with_children(|parts| build(parts, vehicle));
            root
        })
        .collect()
}

pub fn spawn_gltf(
    commands: &mut Commands,
    asset_server: &AssetServer,
    train: &Train,
) -> Vec<Entity> {
    attach(commands, train, |parts, v| {
        let kind = match v.kind {
            VehicleKind::Loco => "loco",
            VehicleKind::Tender => "tender",
            VehicleKind::Coach => "coach",
        };
        let name = format!("models/train-{kind}-{}.glb#Scene0", v.index);
        parts.spawn(WorldAssetRoot(asset_server.load(name)));
    })
}
