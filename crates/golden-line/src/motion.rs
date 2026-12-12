//! Running gear and crew from train/index.js. The GLB transforms are poses
//! from the export frame, so all motion is evaluated at absolute distance.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

use crate::app::{Ride, WorldRes, simulate};
use crate::consist::{Train, VehicleKind};
use crate::livery::VehiclePaint;
use crate::train::VehicleRoot;

pub(crate) const DRIVER: f32 = crate::consist::DRIVER_RADIUS as f32;
pub(crate) const LEADING: f32 = 0.48;
pub(crate) const TENDER: f32 = 0.62;
pub(crate) const TENDER_SPACING: f32 = 2.25;
pub(crate) const AXLE_OFFSETS: [f32; 2] = [1.2, -1.2];
const CRANK: f32 = 0.34;
const MAIN_ROD: f32 = 4.0;
pub(crate) const MAIN_AXLE: f32 = -0.95;
pub(crate) const COACH_WHEEL: f32 = 0.5;

pub struct MotionPlugin;

impl Plugin for MotionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (bind_parts, spawn_bogies, animate).chain().after(simulate),
        );
    }
}

#[derive(Component)]
enum Part {
    Wheel { radius: f32, phase: f32 },
    Coupling(f32),
    Connecting(f32),
    Crosshead(f32),
    Fireman,
    Bogie { index: usize, pivot: f32 },
}

fn bind_parts(
    mut commands: Commands,
    nodes: Query<(Entity, &Name, &Transform, &ChildOf), Added<Name>>,
    children: Query<&Children>,
) {
    for (entity, name, pose, parent) in &nodes {
        let part = match name.as_str() {
            "loco-driver" => Part::Wheel {
                radius: DRIVER,
                phase: 0.0,
            },
            "loco-bogie-wheels" => Part::Wheel {
                radius: LEADING,
                phase: 0.0,
            },
            "tender-wheel" => {
                let axle = (1.0 - pose.translation.z / TENDER_SPACING).round();
                Part::Wheel {
                    radius: TENDER,
                    phase: axle * 1.9,
                }
            }
            "loco-fireman" => Part::Fireman,
            "connecting-rod" => {
                let phase = if pose.translation.x > 0.0 {
                    0.0
                } else {
                    FRAC_PI_2
                };
                // Both sides share names. Match the two joints in the exported
                // pose so reordering or inserting nodes cannot swap assemblies.
                let pin = pose.translation.yz() - Vec2::new(DRIVER, MAIN_AXLE);
                let slide = Vec2::new(
                    DRIVER,
                    pose.translation.z + (MAIN_ROD.powi(2) - pin.x.powi(2)).sqrt(),
                );
                let joint = |label: &str, at: Vec2| {
                    children.get(parent.parent()).ok()?.iter().find(|&child| {
                        nodes.get(child).is_ok_and(|(_, child_name, pose, _)| {
                            child_name.as_str() == label
                                && pose.translation.yz().abs_diff_eq(at, 1e-4)
                        })
                    })
                };
                let (Some(coupling), Some(crosshead)) =
                    (joint("coupling-rod", pin), joint("crosshead", slide))
                else {
                    warn!("Incomplete rod assembly at {:?}", pose.translation);
                    continue;
                };
                commands.entity(coupling).insert(Part::Coupling(phase));
                commands.entity(crosshead).insert(Part::Crosshead(phase));
                Part::Connecting(phase)
            }
            _ => continue,
        };
        commands.entity(entity).insert(part);
    }
}

fn coach_wheel(index: usize, bogie: usize, axle: usize) -> Part {
    let k = (index - 2) * 4 + bogie * 2 + axle;
    Part::Wheel {
        radius: COACH_WHEEL,
        phase: k as f32 * 0.83,
    }
}

fn spawn_bogies(
    mut commands: Commands,
    server: Res<AssetServer>,
    train: Res<Train>,
    vehicles: Query<(Entity, &VehicleRoot, &VehiclePaint), Added<VehiclePaint>>,
) {
    for (root, vehicle, paint) in &vehicles {
        let index = vehicle.index;
        let v = &train.vehicles[index];
        if v.kind != VehicleKind::Coach {
            continue;
        }
        let frame = server.load("models/train-coach-gear.glb#Mesh0/Primitive0");
        let axle = server.load("models/train-coach-gear.glb#Mesh1/Primitive0");
        for (i, pivot) in [v.pivot_front, v.pivot_rear].into_iter().enumerate() {
            commands
                .spawn((
                    ChildOf(root),
                    Mesh3d(frame.clone()),
                    MeshMaterial3d(paint.0.clone()),
                    Part::Bogie { index, pivot },
                    NotShadowCaster,
                ))
                .with_children(|bogie| {
                    for (j, z) in AXLE_OFFSETS.into_iter().enumerate() {
                        bogie.spawn((
                            Mesh3d(axle.clone()),
                            MeshMaterial3d(paint.0.clone()),
                            Transform::from_xyz(0.0, COACH_WHEEL, z),
                            coach_wheel(index, i, j),
                            NotShadowCaster,
                        ));
                    }
                });
        }
    }
}

struct Linkage {
    pin: Vec3,
    angle: f32,
    travel: f32,
}

fn linkage(angle: f32) -> Linkage {
    let (sin, cos) = angle.sin_cos();
    let pin = Vec3::new(0.0, -CRANK * sin, CRANK * cos);
    Linkage {
        pin,
        angle: (pin.y / MAIN_ROD).asin(),
        travel: MAIN_AXLE + pin.z + (MAIN_ROD * MAIN_ROD - pin.y * pin.y).sqrt(),
    }
}

fn animate(
    ride: Res<Ride>,
    train: Res<Train>,
    world: Res<WorldRes>,
    mut parts: Query<(&Part, &mut Transform)>,
) {
    let distance = ride.s_front;
    let angle = distance / DRIVER;
    for (part, mut pose) in &mut parts {
        match *part {
            Part::Wheel { radius, phase } => {
                pose.rotation = Quat::from_rotation_x(distance / radius + phase)
            }
            Part::Coupling(phase) => pose.translation = linkage(angle + phase).pin,
            Part::Connecting(phase) => {
                let rod = linkage(angle + phase);
                pose.translation.y = DRIVER + rod.pin.y;
                pose.translation.z = MAIN_AXLE + rod.pin.z;
                pose.rotation = Quat::from_rotation_x(rod.angle);
            }
            Part::Crosshead(phase) => {
                pose.translation = Vec3::new(0.0, DRIVER, linkage(angle + phase).travel);
            }
            Part::Fireman => {
                let t = ride.time;
                let stroke = (t % 4.6 / 1.7).min(1.0);
                let swing = (stroke * PI).sin().powi(2);
                let hips = Vec3::new(0.43, 2.3, -5.76);
                pose.rotation = Quat::from_euler(
                    EulerRot::XYZ,
                    0.11 * swing + 0.008 * (t * 1.9).sin(),
                    -0.09 * swing,
                    0.0,
                );
                pose.translation = hips - pose.rotation * hips;
            }
            Part::Bogie { index, pivot } => {
                // The body rolls on the suspension. The axles stay on the rails.
                let car = &train.vehicles[index];
                let rail = world.0.track.frame_at(distance - car.front - pivot);
                let x = Vec3::new(rail.sx, 0.0, rail.sz);
                let z = Vec3::new(rail.tx, rail.ty, rail.tz);
                let basis = Mat3::from_cols(x, z.cross(x).normalize(), z);
                let inverse = car.pose.rotation.inverse();
                pose.rotation = inverse * Quat::from_mat3(&basis);
                pose.translation =
                    inverse * (Vec3::new(rail.x, rail.y, rail.z) - car.pose.position);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labelled_joints_match_their_rod_even_after_reordering() {
        let mut app = App::new();
        app.add_systems(Update, bind_parts);
        let root = app.world_mut().spawn_empty().id();
        let mut node = |name: &'static str, at: Vec3| {
            app.world_mut()
                .spawn((
                    Name::new(name),
                    Transform::from_translation(at),
                    ChildOf(root),
                ))
                .id()
        };
        let left = node("connecting-rod", Vec3::new(1.025, 1.270283, -0.79053175));
        let orphan = node("connecting-rod", Vec3::new(-1.025, DRIVER, MAIN_AXLE));
        let coupling = node("coupling-rod", Vec3::new(0.0, 0.300283, 0.15946825));
        let right = node("connecting-rod", Vec3::new(-1.025, 0.81053174, -0.649717));
        let crosshead = node("crosshead", Vec3::new(0.0, 0.97, 3.347103));
        node("crosshead", Vec3::new(0.0, 0.97, 3.198181));
        node("coupling-rod", Vec3::new(0.0, -0.15946825, 0.300283));
        app.update();
        let part = |e| app.world().get::<Part>(e);
        assert!(matches!(part(left), Some(Part::Connecting(0.0))));
        assert!(matches!(part(coupling), Some(Part::Coupling(0.0))));
        assert!(matches!(part(right), Some(Part::Connecting(FRAC_PI_2))));
        assert!(matches!(part(crosshead), Some(Part::Crosshead(FRAC_PI_2))));
        assert!(part(orphan).is_none());
    }

    #[test]
    fn rolling_axles_keep_phase_and_bogies_follow_curved_track() {
        let world = crate::world::World::new(crate::config::SEED);
        let mut train = Train::new();
        let ride = Ride {
            s_front: world.track.s_of_z_at(1675.0),
            ..default()
        };
        let s = ride.s_front;
        train.update(&world.track, s, 1.6, ride.speed);
        let mut app = App::new();
        app.insert_resource(WorldRes(world.clone()))
            .insert_resource(train)
            .insert_resource(ride)
            .add_systems(Update, (bind_parts, animate).chain());
        let root = app.world_mut().spawn_empty().id();
        let tender = [2.25, 0.0, -2.25].map(|z| {
            app.world_mut()
                .spawn((
                    Name::new("tender-wheel"),
                    Transform::from_xyz(0.0, 0.62, z),
                    ChildOf(root),
                ))
                .id()
        });
        let mut bogies = Vec::new();
        let mut wheels = Vec::new();
        for index in 2..7 {
            for (i, pivot) in [3.4, 16.6].into_iter().enumerate() {
                let id = app
                    .world_mut()
                    .spawn((Part::Bogie { index, pivot }, Transform::default()))
                    .id();
                bogies.push((index, pivot, id));
                for j in 0..2 {
                    wheels.push(
                        app.world_mut()
                            .spawn((coach_wheel(index, i, j), Transform::default()))
                            .id(),
                    );
                }
            }
        }
        app.update();
        let pose = |id| *app.world().get::<Transform>(id).expect("animated pose");
        for (i, id) in tender.into_iter().enumerate() {
            let expected = Quat::from_rotation_x(s / 0.62 + i as f32 * 1.9);
            assert!(pose(id).rotation.abs_diff_eq(expected, 1e-6));
        }
        for (i, id) in wheels.into_iter().enumerate() {
            let expected = Quat::from_rotation_x(s / 0.5 + i as f32 * 0.83);
            assert!(pose(id).rotation.abs_diff_eq(expected, 1e-6));
        }
        let train = app.world().resource::<Train>();
        let mut curved = false;
        for (index, pivot, id) in bogies {
            let body = &train.vehicles[index];
            let frame = world.track.frame_at(s - body.front - pivot);
            let gear = pose(id);
            let centre = body.pose.transform_point(gear.translation);
            assert!(centre.abs_diff_eq(Vec3::new(frame.x, frame.y, frame.z), 0.0002));
            let forward = body.pose.rotation * gear.rotation * Vec3::Z;
            assert!(forward.abs_diff_eq(Vec3::new(frame.tx, frame.ty, frame.tz), 1e-5));
            curved |= forward.distance(body.pose.rotation * Vec3::Z) > 0.001;
        }
        assert!(curved, "the fixture must exercise a curve");
    }

    #[test]
    fn connecting_rod_reaches_crosshead_at_every_phase() {
        for deg in 0..360 {
            let rod = linkage((deg as f32).to_radians());
            let start = Vec3::new(0.0, DRIVER, MAIN_AXLE) + rod.pin;
            let end = start + Quat::from_rotation_x(rod.angle) * Vec3::Z * MAIN_ROD;
            assert!(end.abs_diff_eq(Vec3::new(0.0, DRIVER, rod.travel), 1e-5));
        }
    }

    #[test]
    fn cranks_are_a_quarter_turn_apart() {
        let left = linkage(0.0);
        let right = linkage(FRAC_PI_2);
        assert!(left.pin.abs_diff_eq(Vec3::Z * CRANK, 1e-6));
        assert!(right.pin.abs_diff_eq(Vec3::NEG_Y * CRANK, 1e-6));
        assert!((left.travel - linkage(PI).travel - 2.0 * CRANK).abs() < 1e-6);
    }
}
