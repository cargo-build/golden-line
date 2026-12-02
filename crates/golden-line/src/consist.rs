//! The train as motion only, ported from `src/train/consist.js`.
//!
//! Vehicle local frame: origin at rail-head level at the middle of the body,
//! +Z forward, +Y up, +X to the left when facing forward (the sun side).

use bevy::prelude::*;

use crate::track::Track;
use crate::world::World;

pub const GAP: f32 = 0.5;
pub const CAMERA_COACH: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleKind {
    Loco,
    Tender,
    Coach,
}

#[derive(Clone, Copy, Debug)]
pub struct VehicleSpec {
    pub length: f32,
    pub pivot_front: f32,
    pub pivot_rear: f32,
}

pub fn spec(kind: VehicleKind) -> VehicleSpec {
    match kind {
        VehicleKind::Loco => VehicleSpec {
            length: 13.6,
            pivot_front: 2.9,
            pivot_rear: 10.2,
        },
        VehicleKind::Tender => VehicleSpec {
            length: 7.4,
            pivot_front: 1.6,
            pivot_rear: 5.8,
        },
        VehicleKind::Coach => VehicleSpec {
            length: 20.0,
            pivot_front: 3.4,
            pivot_rear: 16.6,
        },
    }
}

pub const CONSIST: [VehicleKind; 7] = [
    VehicleKind::Loco,
    VehicleKind::Tender,
    VehicleKind::Coach,
    VehicleKind::Coach,
    VehicleKind::Coach,
    VehicleKind::Coach,
    VehicleKind::Coach,
];

pub const TRAIN_LENGTH: f32 = 13.6 + 7.4 + 5.0 * 20.0 + 6.0 * GAP;

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

impl Pose {
    pub fn transform_point(&self, local: Vec3) -> Vec3 {
        self.position + self.rotation * local
    }
}

#[derive(Clone, Debug)]
pub struct Vehicle {
    pub index: usize,
    pub kind: VehicleKind,
    pub front: f32,
    pub length: f32,
    pub pivot_front: f32,
    pub pivot_rear: f32,
    pub pose: Pose,
}

#[derive(Resource)]
pub struct Train {
    pub vehicles: Vec<Vehicle>,
    pub roots: Vec<Entity>,
}

impl Train {
    pub fn new() -> Self {
        let mut offset = 0.0;
        let mut vehicles = Vec::new();
        for (index, kind) in CONSIST.iter().enumerate() {
            let s = spec(*kind);
            vehicles.push(Vehicle {
                index,
                kind: *kind,
                front: offset,
                length: s.length,
                pivot_front: s.pivot_front,
                pivot_rear: s.pivot_rear,
                pose: Pose::default(),
            });
            offset += s.length + GAP;
        }
        Self {
            vehicles,
            roots: Vec::new(),
        }
    }

    pub fn update(&mut self, track: &Track, s_front: f32, time: f32, speed: f32) {
        let life = (speed / 14.0).min(1.0);
        for v in &mut self.vehicles {
            let a = track.frame_at(s_front - v.front - v.pivot_front);
            let b = track.frame_at(s_front - v.front - v.pivot_rear);
            let t = (v.length / 2.0 - v.pivot_front) / (v.pivot_rear - v.pivot_front);
            let position = Vec3::new(
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * t,
                a.z + (b.z - a.z) * t,
            );
            let forward = Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z).normalize_or_zero();
            let right = Vec3::Y.cross(forward).normalize_or_zero();
            let up = forward.cross(right);
            let basis = Mat3::from_cols(right, up, forward);
            let mut rotation = Quat::from_mat3(&basis);
            let curvature = (a.curvature + b.curvature) / 2.0;
            let phase = v.index as f32 * 2.37;
            let roll = life
                * (0.0042 * (time * 2.1 + phase).sin() + 0.0017 * (time * 7.3 + phase * 3.0).sin())
                - curvature * (speed * speed).min(600.0) * 0.012;
            rotation *= Quat::from_rotation_z(roll);
            let bounce = life
                * (0.007 * (time * 9.4 + phase).sin() + 0.004 * (time * 15.7 + phase * 5.0).sin());
            v.pose = Pose {
                position: position + Vec3::Y * bounce,
                rotation,
            };
        }
    }

    pub fn point_along(
        &self,
        world: &World,
        s_front: f32,
        back: f32,
        lateral: f32,
        height: f32,
    ) -> Vec3 {
        let f = world.track.frame_at(s_front - back);
        Vec3::new(f.x + f.sx * lateral, f.y + height, f.z + f.sz * lateral)
    }
}
