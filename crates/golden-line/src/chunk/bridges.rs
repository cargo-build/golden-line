//! Bridge decks for river crossings and viaducts.
use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::{core::lin, layout::SegmentType};
pub(super) fn build(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let stone = lin(0x8a7a63);
    let iron = lin(0x3a3d3c);
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if !matches!(
            feature.segment.kind,
            SegmentType::Viaduct | SegmentType::River
        ) {
            continue;
        }
        let (a, b) = terrain.bridge_span(&feature);
        if b < z0 || a > z1 {
            continue;
        }
        let viaduct = feature.segment.kind == SegmentType::Viaduct;
        let from = a.max(z0);
        let to = b.min(z1);
        let mut z = from;
        while z < to {
            let zb = (z + 4.0).min(to);
            let fa = world.track.frame_at(world.track.s_of_z_at(z));
            let fb = world.track.frame_at(world.track.s_of_z_at(zb));
            let color = if viaduct { stone } else { iron };
            let half = if viaduct { 2.15 } else { 2.6 };
            let pa = |d: f32, dy: f32| Vec3::new(fa.x + fa.sx * d, fa.y + dy, fa.z + fa.sz * d);
            let pb = |d: f32, dy: f32| Vec3::new(fb.x + fb.sx * d, fb.y + dy, fb.z + fb.sz * d);
            mb.quad(
                pa(-half, -0.3),
                pb(-half, -0.3),
                pb(half, -0.3),
                pa(half, -0.3),
                color,
            );
            mb.quad(
                pa(-half, -1.4),
                pa(-half, -0.3),
                pb(-half, -0.3),
                pb(-half, -1.4),
                color,
            );
            mb.quad(
                pa(half, -0.3),
                pa(half, -1.4),
                pb(half, -1.4),
                pb(half, -0.3),
                color,
            );
            for side in [-1.0f32, 1.0] {
                let d = side * (half - 0.25);
                mb.quad(
                    pa(d - 0.2, -0.3),
                    pa(d + 0.2, -0.3),
                    pb(d + 0.2, -0.3),
                    pb(d - 0.2, -0.3),
                    stone,
                );
                mb.quad(
                    pa(d - 0.2, 0.65),
                    pa(d + 0.2, 0.65),
                    pb(d + 0.2, 0.65),
                    pb(d - 0.2, 0.65),
                    stone,
                );
                mb.quad(
                    pa(d - 0.2, -0.3),
                    pa(d - 0.2, 0.65),
                    pb(d - 0.2, 0.65),
                    pb(d - 0.2, -0.3),
                    stone,
                );
                mb.quad(
                    pa(d + 0.2, 0.65),
                    pa(d + 0.2, -0.3),
                    pb(d + 0.2, -0.3),
                    pb(d + 0.2, 0.65),
                    stone,
                );
            }
            z = zb;
        }
        if viaduct {
            let level = feature.valley.as_ref().map(|v| v.level).unwrap_or(-1.0e9);
            super::viaduct::build(mb, world, a, b, z0, z1, level);
        }
    }
}
