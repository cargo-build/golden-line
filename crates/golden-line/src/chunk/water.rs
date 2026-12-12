//! Lake, river and valley water planes.
use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::config::CHUNK_LEN;
pub(super) fn build(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let white = [1.0, 1.0, 1.0];
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if let Some(lake) = &feature.lake {
            if lake.cz < z0 || lake.cz > z1 {
                continue;
            }
            let center = Vec3::new(lake.cx, lake.level, lake.cz);
            let segments = 48;
            for i in 0..segments {
                let a0 = i as f32 / segments as f32 * std::f32::consts::TAU;
                let a1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
                let p0 = center + Vec3::new(a0.cos() * lake.rx, 0.0, a0.sin() * lake.rz);
                let p1 = center + Vec3::new(a1.cos() * lake.rx, 0.0, a1.sin() * lake.rz);
                mb.triangle_n(center, p1, p0, Vec3::Y, white);
            }
        } else if let Some(river) = &feature.river {
            if (river.zr - z0).abs() > CHUNK_LEN * 3.0 {
                continue;
            }
            let cx = world.track.x_at(river.zr);
            let mut prev: Option<(Vec3, Vec3)> = None;
            let mut x = cx - 760.0;
            while x <= cx + 760.0 {
                let zc = terrain.river_z(river, x, feature.segment.index);
                let w = terrain.river_width(river, x, feature.segment.index);
                let a = Vec3::new(x, river.level, zc - w);
                let b = Vec3::new(x, river.level, zc + w);
                if let Some((pa, pb)) = prev {
                    mb.quad_n(pa, pb, b, a, Vec3::Y, white);
                }
                prev = Some((a, b));
                x += 25.0;
            }
        } else if let Some(v) = &feature.valley {
            if (v.zv - z0).abs() > CHUNK_LEN * 3.0 {
                continue;
            }
            let mut prev: Option<(Vec3, Vec3)> = None;
            let mut x = v.xv - 760.0;
            while x <= v.xv + 760.0 {
                let zc = terrain.valley_river_z(v, x, feature.segment.index);
                let a = Vec3::new(x, v.level, zc - 15.0);
                let b = Vec3::new(x, v.level, zc + 15.0);
                if let Some((pa, pb)) = prev {
                    mb.quad_n(pa, pb, b, a, Vec3::Y, white);
                }
                prev = Some((a, b));
                x += 25.0;
            }
        }
    }
}
