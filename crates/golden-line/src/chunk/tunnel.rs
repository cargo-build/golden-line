//! The curved tunnel lining and the two portal faces.
use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::{
    config::{TUNNEL_HALF_W, TUNNEL_SPRING},
    core::lin,
    layout::SegmentType,
};
pub(super) fn build(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let brick = lin(0x3b2b24);
    let stone = lin(0x877763);
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if feature.segment.kind != SegmentType::Tunnel {
            continue;
        }
        let (a, b) = terrain.tunnel_span(&feature);
        if b < z0 || a > z1 {
            continue;
        }
        let from = a.max(z0);
        let to = b.min(z1);
        let section = |z: f32| -> Vec<Vec3> {
            let f = world.track.frame_at(world.track.s_of_z_at(z));
            let mut points = Vec::with_capacity(24);
            points.push(Vec3::new(
                f.x - f.sx * TUNNEL_HALF_W,
                f.y - 0.3,
                f.z - f.sz * TUNNEL_HALF_W,
            ));
            points.push(Vec3::new(
                f.x - f.sx * TUNNEL_HALF_W,
                f.y + TUNNEL_SPRING,
                f.z - f.sz * TUNNEL_HALF_W,
            ));
            for i in 0..=20 {
                let theta = std::f32::consts::PI * (1.0 - i as f32 / 20.0);
                let d = theta.cos() * TUNNEL_HALF_W;
                let dy = TUNNEL_SPRING + theta.sin() * TUNNEL_HALF_W;
                points.push(Vec3::new(f.x + f.sx * d, f.y + dy, f.z + f.sz * d));
            }
            points.push(Vec3::new(
                f.x + f.sx * TUNNEL_HALF_W,
                f.y - 0.3,
                f.z + f.sz * TUNNEL_HALF_W,
            ));
            points
        };
        let mut z = from;
        let mut previous = section(z);
        while z < to {
            let zb = (z + 4.0).min(to);
            let current = section(zb);
            for i in 0..previous.len() - 1 {
                let normal = (previous[i] - Vec3::new(world.track.x_at(z), world.track.y_at(z), z))
                    .normalize_or_zero();
                mb.quad_n(
                    previous[i],
                    previous[i + 1],
                    current[i + 1],
                    current[i],
                    normal,
                    brick,
                );
            }
            previous = current;
            z = zb;
        }
        // Stone portal facades at both mouths.
        for pz in [a, b] {
            if pz < z0 - 2.0 || pz > z1 + 2.0 {
                continue;
            }
            let f = world.track.frame_at(world.track.s_of_z_at(pz));
            let side = Vec3::new(f.sx, 0.0, f.sz);
            let rot = Quat::from_rotation_y(f.heading);
            let center = |d: f32, y: f32| Vec3::new(f.x + side.x * d, f.y + y, f.z + side.z * d);
            mb.add_box_rot(center(-7.2, 4.0), Vec3::new(2.2, 4.0, 0.7), rot, stone);
            mb.add_box_rot(center(7.2, 4.0), Vec3::new(2.2, 4.0, 0.7), rot, stone);
            mb.add_box_rot(center(0.0, 8.4), Vec3::new(9.2, 0.9, 0.7), rot, stone);
            for i in 0..12 {
                let theta = std::f32::consts::PI * i as f32 / 11.0;
                let d = theta.cos() * 5.1;
                let y = TUNNEL_SPRING + theta.sin() * 5.1;
                mb.add_box_rot(
                    center(d, y),
                    Vec3::new(0.75, 0.5, 0.72),
                    rot * Quat::from_rotation_z(theta),
                    stone,
                );
            }
        }
    }
}
