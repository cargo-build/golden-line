//! The visible train: a Brunswick-green 4-6-0, tender and five crimson
//! coaches, assembled from Bevy primitives in the reference's proportions.
//!
//! The detailed upstream models (lathes, mouldings, true slider-crank motion)
//! become a stylised low-poly interpretation; the consist, colours and
//! silhouettes follow the original.

use bevy::prelude::*;

use crate::consist::{CAMERA_COACH, Train, VehicleKind};
use crate::core::lin;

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

#[derive(Resource, Default)]
pub struct TrainMeshes {
    pub cube: Handle<Mesh>,
    pub cylinder: Handle<Mesh>,
    pub sphere: Handle<Mesh>,
    pub quad: Handle<Mesh>,
}

#[derive(Component)]
pub struct Wheel {
    pub radius: f32,
    pub base: Quat,
}

#[derive(Component)]
pub struct VehicleRoot {
    pub index: usize,
}

pub fn setup_materials(
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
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
    let decals = asset_server.load("textures/train-decals.png");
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

pub fn setup_meshes(meshes: &mut Assets<Mesh>) -> TrainMeshes {
    TrainMeshes {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        cylinder: meshes.add(Cylinder::new(1.0, 1.0)),
        sphere: meshes.add(Sphere::new(1.0)),
        quad: {
            let mut mb = crate::mesh::MeshBuilder::with_capacity(4);
            let a = Vec3::new(-0.5, -0.5, 0.0);
            let b = Vec3::new(0.5, -0.5, 0.0);
            let c = Vec3::new(0.5, 0.5, 0.0);
            let d = Vec3::new(-0.5, 0.5, 0.0);
            mb.quad_uv(
                a,
                b,
                c,
                d,
                Vec3::Z,
                [1.0, 1.0, 1.0],
                [
                    Vec2::new(0.0, 1.0),
                    Vec2::new(1.0, 1.0),
                    Vec2::new(1.0, 0.0),
                    Vec2::new(0.0, 0.0),
                ],
            );
            meshes.add(mb.build())
        },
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

fn part(
    parent: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    scale: Vec3,
    rotation: Quat,
) {
    parent.spawn((
        Mesh3d(meshes.cube.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(position)
            .with_scale(scale)
            .with_rotation(rotation),
    ));
}

fn cyl(
    parent: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    radius: f32,
    height: f32,
    axis: Vec3,
) {
    let rotation = Quat::from_rotation_arc(Vec3::Y, axis.normalize_or_zero());
    parent.spawn((
        Mesh3d(meshes.cylinder.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(position)
            .with_scale(Vec3::new(radius, height, radius))
            .with_rotation(rotation),
    ));
}

#[allow(clippy::too_many_arguments)]
fn decal(
    p: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    material: &Handle<StandardMaterial>,
    pos: Vec3,
    rotation: Quat,
    scale: Vec2,
) {
    p.spawn((
        Mesh3d(meshes.quad.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(pos)
            .with_rotation(rotation)
            .with_scale(Vec3::new(scale.x, scale.y, 1.0)),
    ));
}

fn wheel(
    parent: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    materials: &TrainMaterials,
    position: Vec3,
    radius: f32,
    base: Quat,
) -> Entity {
    let entity = parent
        .spawn((
            Mesh3d(meshes.cylinder.clone()),
            MeshMaterial3d(materials.steel.clone()),
            Transform::from_translation(position)
                .with_scale(Vec3::new(radius, 0.12, radius))
                .with_rotation(base),
            Wheel { radius, base },
        ))
        .id();
    parent.spawn((
        Mesh3d(meshes.cylinder.clone()),
        MeshMaterial3d(materials.brass.clone()),
        Transform::from_translation(position)
            .with_scale(Vec3::new(radius * 0.25, 0.14, radius * 0.25))
            .with_rotation(base),
    ));
    // Spokes make a driver read as a wheel rather than a disc.
    for k in 0..8 {
        let angle = k as f32 * std::f32::consts::FRAC_PI_4;
        part(
            parent,
            meshes,
            &materials.black,
            position,
            Vec3::new(radius * 0.82, 0.055, 0.075),
            base * Quat::from_rotation_y(angle),
        );
    }
    entity
}

fn build_loco(
    commands: &mut Commands,
    meshes: &TrainMeshes,
    m: &TrainMaterials,
    index: usize,
) -> Entity {
    let root = commands
        .spawn((
            Transform::default(),
            Visibility::default(),
            VehicleRoot { index },
        ))
        .id();
    commands.entity(root).with_children(|p| {
        // frames, running plate and valance
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 0.92, -0.3),
            Vec3::new(1.15, 0.45, 11.4),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.green,
            Vec3::new(0.0, 1.61, 0.5),
            Vec3::new(2.75, 0.08, 10.2),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 1.5, 0.5),
            Vec3::new(2.8, 0.16, 10.3),
            Quat::IDENTITY,
        );
        // boiler, smokebox, bands
        let along = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        cyl(
            p,
            meshes,
            &m.green,
            Vec3::new(0.0, 2.62, 0.7),
            0.78,
            6.4,
            Vec3::Z,
        );
        cyl(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 2.62, 5.45),
            0.84,
            1.3,
            Vec3::Z,
        );
        let _ = along;
        for z in [4.6, 3.2, 1.6, -0.2] {
            cyl(
                p,
                meshes,
                &m.brass,
                Vec3::new(0.0, 2.62, z),
                0.795,
                0.06,
                Vec3::Z,
            );
        }
        // chimney, dome, safety valves
        cyl(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 3.72, 4.85),
            0.27,
            1.05,
            Vec3::Y,
        );
        cyl(
            p,
            meshes,
            &m.brass,
            Vec3::new(0.0, 4.28, 4.85),
            0.34,
            0.12,
            Vec3::Y,
        );
        cyl(
            p,
            meshes,
            &m.brass,
            Vec3::new(0.0, 3.28, 1.2),
            0.4,
            0.65,
            Vec3::Y,
        );
        p.spawn((
            Mesh3d(meshes.sphere.clone()),
            MeshMaterial3d(m.brass.clone()),
            Transform::from_translation(Vec3::new(0.0, 3.6, 1.2)).with_scale(Vec3::splat(0.4)),
        ));
        cyl(
            p,
            meshes,
            &m.brass,
            Vec3::new(0.0, 3.7, -0.9),
            0.16,
            0.35,
            Vec3::Y,
        );
        // firebox and cab
        part(
            p,
            meshes,
            &m.green,
            Vec3::new(0.0, 2.5, -2.85),
            Vec3::new(1.75, 2.2, 2.7),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.green,
            Vec3::new(0.0, 2.45, -5.15),
            Vec3::new(2.65, 1.7, 2.8),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 3.38, -5.15),
            Vec3::new(2.9, 0.14, 3.05),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 2.95, -5.12),
            Vec3::new(2.7, 0.08, 2.85),
            Quat::IDENTITY,
        );
        for side in [-1.0f32, 1.0] {
            part(
                p,
                meshes,
                &m.window,
                Vec3::new(side * 1.34, 2.95, -4.3),
                Vec3::new(0.03, 0.55, 0.55),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.window,
                Vec3::new(side * 1.34, 2.95, -5.9),
                Vec3::new(0.03, 0.55, 0.55),
                Quat::IDENTITY,
            );
        }
        // outside cylinders and motion
        for side in [-1.0f32, 1.0] {
            cyl(
                p,
                meshes,
                &m.black,
                Vec3::new(side * 1.16, 0.98, 5.2),
                0.33,
                1.35,
                Vec3::Z,
            );
            cyl(
                p,
                meshes,
                &m.steel,
                Vec3::new(side * 1.16, 1.0, 3.4),
                0.08,
                4.4,
                Vec3::Z,
            );
            part(
                p,
                meshes,
                &m.steel,
                Vec3::new(side * 0.98, 0.98, -0.9),
                Vec3::new(0.06, 0.08, 5.6),
                Quat::IDENTITY,
            );
        }
        // buffer beam, buffers, pilot and lamp
        part(
            p,
            meshes,
            &m.red,
            Vec3::new(0.0, 1.12, 6.45),
            Vec3::new(2.75, 0.35, 0.28),
            Quat::IDENTITY,
        );
        for side in [-1.0f32, 1.0] {
            cyl(
                p,
                meshes,
                &m.steel,
                Vec3::new(side * 0.9, 1.12, 6.72),
                0.13,
                0.28,
                Vec3::Z,
            );
            cyl(
                p,
                meshes,
                &m.brass,
                Vec3::new(side * 1.05, 2.0, 6.2),
                0.05,
                0.9,
                Vec3::Z,
            );
        }
        part(
            p,
            meshes,
            &m.green,
            Vec3::new(0.0, 0.72, std::f32::consts::TAU),
            Vec3::new(2.4, 0.9, 0.18),
            Quat::from_rotation_x(-0.6),
        );
        part(
            p,
            meshes,
            &m.brass,
            Vec3::new(0.0, 2.1, 6.6),
            Vec3::new(0.5, 0.38, 0.3),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.lamp,
            Vec3::new(0.0, 2.1, 6.77),
            Vec3::new(0.34, 0.24, 0.05),
            Quat::IDENTITY,
        );
        // footsteps
        for side in [-1.0f32, 1.0] {
            part(
                p,
                meshes,
                &m.black,
                Vec3::new(side * 1.32, 1.05, -6.2),
                Vec3::new(0.5, 0.06, 0.5),
                Quat::IDENTITY,
            );
        }
        // wheels
        for side in [-1.0f32, 1.0] {
            // outside cylinder, slide bars and the coupling rod along the drivers
            cyl(
                p,
                meshes,
                &m.black,
                Vec3::new(side * 1.02, 0.97, 4.05),
                0.34,
                0.62,
                Vec3::Z,
            );
            part(
                p,
                meshes,
                &m.steel,
                Vec3::new(side * 1.02, 0.97, 0.0),
                Vec3::new(0.045, 0.07, 3.2),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.steel,
                Vec3::new(side * 0.94, 1.18, -0.95),
                Vec3::new(0.06, 0.09, 2.35),
                Quat::IDENTITY,
            );
            for z in [3.6, 2.8] {
                part(
                    p,
                    meshes,
                    &m.black,
                    Vec3::new(side * 1.02, 0.97, z),
                    Vec3::new(0.18, 0.035, 0.5),
                    Quat::IDENTITY,
                );
            }
        }
        let base = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        for side in [-1.0f32, 1.0] {
            for z in [1.25, -0.95, -3.15] {
                wheel(p, meshes, m, Vec3::new(side * 0.78, 0.97, z), 0.97, base);
            }
            for z in [4.92, 2.88] {
                wheel(p, meshes, m, Vec3::new(side * 0.78, 0.48, z), 0.48, base);
            }
        }
        // front number plate and boiler-side nameplate
        decal(
            p,
            meshes,
            &m.plate,
            Vec3::new(0.0, 2.05, 6.52),
            Quat::IDENTITY,
            Vec2::new(0.72, 0.31),
        );
        for side in [-1.0f32, 1.0] {
            decal(
                p,
                meshes,
                &m.plate,
                Vec3::new(side * 1.16, 2.05, 0.0),
                Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_2),
                Vec2::new(0.72, 0.31),
            );
        }
    });
    root
}

fn build_tender(
    commands: &mut Commands,
    meshes: &TrainMeshes,
    m: &TrainMaterials,
    index: usize,
) -> Entity {
    let root = commands
        .spawn((
            Transform::default(),
            Visibility::default(),
            VehicleRoot { index },
        ))
        .id();
    commands.entity(root).with_children(|p| {
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 0.95, 0.0),
            Vec3::new(2.4, 0.5, 7.2),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.crimson,
            Vec3::new(0.0, 1.95, 0.0),
            Vec3::new(2.65, 2.0, 7.0),
            Quat::IDENTITY,
        );
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 3.0, 0.0),
            Vec3::new(2.7, 0.12, 7.1),
            Quat::IDENTITY,
        );
        p.spawn((
            Mesh3d(meshes.sphere.clone()),
            MeshMaterial3d(m.coal.clone()),
            Transform::from_translation(Vec3::new(0.0, 3.15, -0.4))
                .with_scale(Vec3::new(1.15, 0.55, 2.8)),
        ));
        for side in [-1.0f32, 1.0] {
            part(
                p,
                meshes,
                &m.brass,
                Vec3::new(side * 1.34, 2.0, 0.0),
                Vec3::new(0.03, 0.06, 6.8),
                Quat::IDENTITY,
            );
        }
        part(
            p,
            meshes,
            &m.red,
            Vec3::new(0.0, 1.05, 3.75),
            Vec3::new(2.55, 0.3, 0.2),
            Quat::IDENTITY,
        );
        let base = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        for side in [-1.0f32, 1.0] {
            for z in [-2.2, 0.0, 2.2] {
                wheel(p, meshes, m, Vec3::new(side * 0.76, 0.62, z), 0.62, base);
            }
        }
        for side in [-1.0f32, 1.0] {
            decal(
                p,
                meshes,
                &m.crest,
                Vec3::new(side * 1.365, 1.95, 0.0),
                Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_2),
                Vec2::new(0.9, 0.9),
            );
        }
    });
    root
}

fn build_coach(
    commands: &mut Commands,
    meshes: &TrainMeshes,
    m: &TrainMaterials,
    index: usize,
) -> Entity {
    let root = commands
        .spawn((
            Transform::default(),
            Visibility::default(),
            VehicleRoot { index },
        ))
        .id();
    let windows = [-6.3f32, -4.2, -2.1, 0.0, 2.1, 4.2, 6.3];
    commands.entity(root).with_children(|p| {
        part(
            p,
            meshes,
            &m.black,
            Vec3::new(0.0, 0.98, 0.0),
            Vec3::new(2.4, 0.28, 19.0),
            Quat::IDENTITY,
        );
        // lower body and cant rail, leaving a real window band open
        for side in [-1.0f32, 1.0] {
            part(
                p,
                meshes,
                &m.crimson,
                Vec3::new(side * 1.36, 1.62, 0.0),
                Vec3::new(0.09, 0.86, 19.4),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.crimson,
                Vec3::new(side * 1.36, 3.18, 0.0),
                Vec3::new(0.09, 0.42, 19.4),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.brass,
                Vec3::new(side * 1.41, 2.02, 0.0),
                Vec3::new(0.02, 0.035, 19.2),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.brass,
                Vec3::new(side * 1.41, 3.0, 0.0),
                Vec3::new(0.02, 0.035, 19.2),
                Quat::IDENTITY,
            );
            // window pillars
            for z in [-7.2f32, -5.25, -3.15, -1.05, 1.05, 3.15, 5.25, 7.2] {
                part(
                    p,
                    meshes,
                    &m.crimson,
                    Vec3::new(side * 1.36, 2.5, z),
                    Vec3::new(0.1, 0.95, 0.26),
                    Quat::IDENTITY,
                );
            }
            for z in windows {
                part(
                    p,
                    meshes,
                    &m.glass,
                    Vec3::new(side * 1.4, 2.5, z),
                    Vec3::new(0.015, 0.9, 1.5),
                    Quat::IDENTITY,
                );
            }
            // doors
            part(
                p,
                meshes,
                &m.crimson_dark,
                Vec3::new(side * 1.38, 2.0, 8.56),
                Vec3::new(0.05, 1.7, 0.78),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.crimson_dark,
                Vec3::new(side * 1.38, 2.0, -8.56),
                Vec3::new(0.05, 1.7, 0.78),
                Quat::IDENTITY,
            );
        }
        // exact gilded name on both letterboards
        let name = &m.names[(index - 2).min(4)];
        for side in [-1.0f32, 1.0] {
            decal(
                p,
                meshes,
                name,
                Vec3::new(side * 1.425, 3.02, 0.0),
                Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_2),
                Vec2::new(2.5, 0.32),
            );
        }
        // end walls
        for z in [-9.7f32, 9.7] {
            part(
                p,
                meshes,
                &m.crimson_dark,
                Vec3::new(0.0, 2.2, z),
                Vec3::new(2.7, 2.9, 0.12),
                Quat::IDENTITY,
            );
        }
        // roof: an elliptical half cylinder along the coach
        let roof = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        p.spawn((
            Mesh3d(meshes.cylinder.clone()),
            MeshMaterial3d(m.roof.clone()),
            Transform::from_translation(Vec3::new(0.0, 3.02, 0.0))
                .with_scale(Vec3::new(1.46, 19.8, 0.62))
                .with_rotation(roof),
        ));
        // bogies and wheels
        let base = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        for zc in [-6.6f32, 6.6] {
            part(
                p,
                meshes,
                &m.black,
                Vec3::new(0.0, 0.72, zc),
                Vec3::new(2.0, 0.35, 2.6),
                Quat::IDENTITY,
            );
            for side in [-1.0f32, 1.0] {
                for dz in [-0.95f32, 0.95] {
                    wheel(
                        p,
                        meshes,
                        m,
                        Vec3::new(side * 0.78, 0.5, zc + dz),
                        0.5,
                        base,
                    );
                }
            }
        }
        // the furnished saloon: floor, ceiling, seats, tables and lamps
        if index == CAMERA_COACH {
            part(
                p,
                meshes,
                &m.wood,
                Vec3::new(0.0, 1.34, 0.0),
                Vec3::new(2.55, 0.08, 15.0),
                Quat::IDENTITY,
            );
            part(
                p,
                meshes,
                &m.cream,
                Vec3::new(0.0, 3.46, 0.0),
                Vec3::new(2.55, 0.06, 15.0),
                Quat::IDENTITY,
            );
            for z in windows {
                for side in [-1.0f32, 1.0] {
                    part(
                        p,
                        meshes,
                        &m.crimson_dark,
                        Vec3::new(side * 0.88, 1.72, z + side * 0.76),
                        Vec3::new(0.62, 0.55, 0.52),
                        Quat::IDENTITY,
                    );
                    part(
                        p,
                        meshes,
                        &m.crimson_dark,
                        Vec3::new(side * 0.9, 2.02, z + side * 0.95),
                        Vec3::new(0.6, 0.5, 0.08),
                        Quat::IDENTITY,
                    );
                }
                part(
                    p,
                    meshes,
                    &m.wood,
                    Vec3::new(0.0, 1.78, z),
                    Vec3::new(0.75, 0.06, 0.55),
                    Quat::IDENTITY,
                );
                cyl(
                    p,
                    meshes,
                    &m.brass,
                    Vec3::new(0.0, 1.62, z),
                    0.03,
                    0.3,
                    Vec3::Y,
                );
                p.spawn((
                    Mesh3d(meshes.sphere.clone()),
                    MeshMaterial3d(m.lamp.clone()),
                    Transform::from_translation(Vec3::new(0.0, 3.38, z))
                        .with_scale(Vec3::splat(0.10)),
                ));
            }
        }
    });
    root
}

pub fn spawn_gltf(
    commands: &mut Commands,
    asset_server: &AssetServer,
    train: &Train,
) -> Vec<Entity> {
    train
        .vehicles
        .iter()
        .map(|v| {
            let root = commands
                .spawn((
                    Transform::default(),
                    Visibility::default(),
                    VehicleRoot { index: v.index },
                ))
                .id();
            let name = match v.kind {
                VehicleKind::Loco => format!("models/train-loco-{}.glb#Scene0", v.index),
                VehicleKind::Tender => format!("models/train-tender-{}.glb#Scene0", v.index),
                VehicleKind::Coach => format!("models/train-coach-{}.glb#Scene0", v.index),
            };
            commands.entity(root).with_children(|p| {
                p.spawn(WorldAssetRoot(asset_server.load(name)));
            });
            root
        })
        .collect()
}

pub fn spawn_train(
    commands: &mut Commands,
    meshes: &TrainMeshes,
    materials: &TrainMaterials,
    train: &Train,
) -> Vec<Entity> {
    train
        .vehicles
        .iter()
        .map(|v| match v.kind {
            VehicleKind::Loco => build_loco(commands, meshes, materials, v.index),
            VehicleKind::Tender => build_tender(commands, meshes, materials, v.index),
            VehicleKind::Coach => build_coach(commands, meshes, materials, v.index),
        })
        .collect()
}

pub fn update_wheels(
    time: Res<Time>,
    ride: Res<crate::app::Ride>,
    mut wheels: Query<(&Wheel, &mut Transform)>,
) {
    let _ = time;
    for (wheel, mut transform) in &mut wheels {
        let angle = ride.s_front / wheel.radius.max(0.1);
        transform.rotation = wheel.base * Quat::from_rotation_y(angle);
    }
}
