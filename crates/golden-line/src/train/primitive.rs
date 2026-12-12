//! Primitive fallback. The generated parts use the same parent indices as the GLBs.
mod coach;
mod engine;
use super::TrainMaterials;
use crate::consist::{Train, VehicleKind};
use bevy::prelude::*;

#[derive(Resource, Default)]
pub struct TrainMeshes {
    pub cube: Handle<Mesh>,
    pub cylinder: Handle<Mesh>,
    pub sphere: Handle<Mesh>,
    pub quad: Handle<Mesh>,
}

#[derive(Component)]
pub(crate) struct Wheel {
    pub radius: f32,
    pub base: Quat,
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
) {
    let base = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    parent.spawn((
        Mesh3d(meshes.cylinder.clone()),
        MeshMaterial3d(materials.steel.clone()),
        Transform::from_translation(position)
            .with_scale(Vec3::new(radius, 0.12, radius))
            .with_rotation(base),
        Wheel { radius, base },
    ));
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
}

fn tender(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
    for side in [-1.0f32, 1.0] {
        for z in [-2.2, 0.0, 2.2] {
            wheel(p, meshes, m, Vec3::new(side * 0.76, 0.62, z), 0.62);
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
}

pub fn spawn_train(
    commands: &mut Commands,
    meshes: &TrainMeshes,
    materials: &TrainMaterials,
    train: &Train,
) -> Vec<Entity> {
    super::attach(commands, train, |parts, vehicle| match vehicle.kind {
        VehicleKind::Loco => engine::build(parts, meshes, materials),
        VehicleKind::Tender => tender(parts, meshes, materials),
        VehicleKind::Coach => coach::build(parts, meshes, materials, vehicle.index),
    })
}

pub fn update_wheels(ride: Res<crate::app::Ride>, mut wheels: Query<(&Wheel, &mut Transform)>) {
    for (wheel, mut transform) in &mut wheels {
        let angle = ride.s_front / wheel.radius.max(0.1);
        transform.rotation = wheel.base * Quat::from_rotation_y(angle);
    }
}
