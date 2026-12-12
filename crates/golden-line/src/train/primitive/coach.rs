//! Primitive carriage body and furniture in the camera coach.
use super::{TrainMaterials, TrainMeshes, cyl, decal, part, wheel};
use crate::consist::CAMERA_COACH;
use bevy::prelude::*;

const WINDOWS: [f32; 7] = [-6.3, -4.2, -2.1, 0.0, 2.1, 4.2, 6.3];

pub(super) fn build(
    p: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    m: &TrainMaterials,
    index: usize,
) {
    body(p, meshes, m);
    roof_and_ends(p, meshes, m, index);
    bogies(p, meshes, m);
    if index == CAMERA_COACH {
        saloon(p, meshes, m);
    }
}

fn body(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
        for z in WINDOWS {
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
}

fn roof_and_ends(
    p: &mut ChildSpawnerCommands,
    meshes: &TrainMeshes,
    m: &TrainMaterials,
    index: usize,
) {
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
}

fn bogies(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
                wheel(p, meshes, m, Vec3::new(side * 0.78, 0.5, zc + dz), 0.5);
            }
        }
    }
}

fn saloon(p: &mut ChildSpawnerCommands, meshes: &TrainMeshes, m: &TrainMaterials) {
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
    for z in WINDOWS {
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
            Transform::from_translation(Vec3::new(0.0, 3.38, z)).with_scale(Vec3::splat(0.10)),
        ));
    }
}
