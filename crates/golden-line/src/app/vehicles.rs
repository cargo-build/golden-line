//! Attach the train and interior lamps, and keep the vehicle roots on the rails.
use super::{RenderOrigin, Ride};
use crate::{config::CRUISE, consist::Train, shots::CameraMode, train, world::World};
use bevy::prelude::*;
/// A lamp inside one vehicle of the train. The reference has no lamp that
/// lights the world: its interiors carry their own light in their materials,
/// and from outside the firebox glow is paint alone. A lamp is therefore shown
/// only to the camera that sits in its vehicle.
#[derive(Component)]
pub(super) struct CabinLamp {
    mode: CameraMode,
    flux: f32,
}

pub(super) fn setup(
    commands: &mut Commands,
    world: &World,
    s_start: f32,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
    decals: Handle<Image>,
) -> train::TrainMaterials {
    let train_meshes = train::setup_meshes(meshes);
    let train_materials = train::setup_materials(materials, decals);
    let mut train = Train::new();
    train.update(&world.track, s_start, 0.0, CRUISE);
    let roots = if std::env::var_os("GOLDEN_LINE_PRIMITIVE_TRAIN").is_some() {
        train::spawn_train(commands, &train_meshes, &train_materials, &train)
    } else {
        train::spawn_gltf(commands, asset_server, &train)
    };

    install_lamps(commands, &roots);
    train.roots = roots;
    commands.insert_resource(train);
    commands.insert_resource(train_meshes);
    commands.insert_resource(train_materials.clone());

    train_materials
}

fn install_lamps(commands: &mut Commands, roots: &[Entity]) {
    let lamp = |mode, flux, color, range, at| {
        (
            PointLight {
                color,
                intensity: 0.0,
                range,
                shadow_maps_enabled: false,
                ..default()
            },
            CabinLamp { mode, flux },
            Visibility::Hidden,
            at,
        )
    };
    if let Some(&root) = roots.first() {
        commands.entity(root).with_children(|p| {
            p.spawn(lamp(
                CameraMode::Cab,
                1800.0,
                Color::srgb(1.0, 0.46, 0.16),
                8.0,
                Transform::from_xyz(0.0, 1.9, -5.0),
            ));
        });
    }
    if let Some(&root) = roots.get(crate::consist::CAMERA_COACH) {
        commands.entity(root).with_children(|p| {
            p.spawn(lamp(
                CameraMode::Interior,
                9.0,
                Color::srgb(1.0, 0.72, 0.42),
                9.0,
                Transform::from_xyz(1.05, 1.65, 0.15),
            ));
            p.spawn(lamp(
                CameraMode::Interior,
                5.0,
                Color::srgb(1.0, 0.78, 0.5),
                7.0,
                Transform::from_xyz(0.0, 2.7, -4.0),
            ));
        });
    }
}

pub(super) fn update_train_transforms(
    origin: Res<RenderOrigin>,
    train: Res<Train>,
    mut roots: Query<(&train::VehicleRoot, &mut Transform)>,
) {
    for (root, mut transform) in &mut roots {
        let pose = &train.vehicles[root.index].pose;
        transform.translation = pose.position - Vec3::Z * origin.0;
        transform.rotation = pose.rotation;
    }
}

/// The lamps of the cab and of the saloon light their own interior only.
pub(super) fn cabin_lamps(
    ride: Res<Ride>,
    mut lamps: Query<(&CabinLamp, &mut Visibility, &mut PointLight)>,
) {
    for (lamp, mut visibility, mut light) in &mut lamps {
        // The firebox burns all day. Saloon lamps follow dusk and tunnels.
        light.intensity = lamp.flux
            * if lamp.mode == CameraMode::Cab {
                1.0
            } else {
                ride.interior_lamps
            };
        *visibility = if ride.mode == lamp.mode {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

pub(super) fn hide_train_proxies(
    mut commands: Commands,
    names: Query<(Entity, &Name), Added<Name>>,
) {
    for (entity, name) in &names {
        if name.as_str().contains("shadow") {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_cuts_switch_only_the_corresponding_lamps() {
        use CameraMode::{Cab, Drone, Interior, Trackside};
        let mut app = App::new();
        app.init_resource::<Ride>().add_systems(Update, cabin_lamps);
        let lamps = [Cab, Interior].map(|mode| {
            app.world_mut()
                .spawn((
                    CabinLamp { mode, flux: 9.0 },
                    PointLight::default(),
                    Visibility::Hidden,
                ))
                .id()
        });
        for mode in [Drone, Cab, Interior, Trackside] {
            app.world_mut().resource_mut::<Ride>().mode = mode;
            app.update();
            let lit =
                lamps.map(|lamp| app.world().get::<Visibility>(lamp) == Some(&Visibility::Visible));
            assert_eq!(lit, [mode == Cab, mode == Interior]);
        }
        assert_eq!(
            app.world()
                .get::<PointLight>(lamps[1])
                .expect("saloon")
                .intensity,
            0.0
        );
        app.world_mut().resource_mut::<Ride>().interior_lamps = 0.9;
        app.update();
        assert!(
            (app.world()
                .get::<PointLight>(lamps[1])
                .expect("saloon")
                .intensity
                - 8.1)
                .abs()
                < 1e-5
        );
    }
}
