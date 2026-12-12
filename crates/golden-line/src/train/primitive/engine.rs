//! Primitive locomotive assemblies in draw order.
use super::{TrainMaterials, TrainMeshes, cyl, decal, part, wheel};
use bevy::prelude::*;

pub(super) fn build(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
    frame(p, meshes, m);
    boiler(p, meshes, m);
    cab(p, meshes, m);
    cylinders(p, meshes, m);
    buffers(p, meshes, m);
    running_gear(p, meshes, m);
    plates(p, meshes, m);
}

fn frame(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
}

fn boiler(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
    // boiler, smokebox, bands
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
}

fn cab(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
}

fn cylinders(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
}

fn buffers(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
}

fn running_gear(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
    for side in [-1.0f32, 1.0] {
        for z in [1.25, -0.95, -3.15] {
            wheel(p, meshes, m, Vec3::new(side * 0.78, 0.97, z), 0.97);
        }
        for z in [4.92, 2.88] {
            wheel(p, meshes, m, Vec3::new(side * 0.78, 0.48, z), 0.48);
        }
    }
}

fn plates(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
}
