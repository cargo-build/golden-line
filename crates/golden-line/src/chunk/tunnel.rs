//! A portal is a cut at constant world z. Its masonry, lining and banks
//! follow the track at each station, with the same origin as the land.
mod arch;
mod banks;
mod bore;
mod facade;
mod ivy;
mod rocks;
mod stone;
#[cfg(test)]
mod tests;
mod wings;

use crate::{
    config::{TUNNEL_HALF_W as R, TUNNEL_SPRING as SPRING},
    core::{hash_float, lerp},
    layout::SegmentType,
    masonry::{Finish, Section, Surface},
    world::World,
};
use bevy::prelude::*;

const FRONT: f32 = 0.55;
const BACK: f32 = -1.05;
const EDGE: f32 = 9.95;
const SIDES: [f32; 2] = [-1.0, 1.0];

/// Exits that can affect the track and planting in this chunk.
pub(super) fn exits(world: &World, z0: f32, z1: f32) -> Vec<f32> {
    world
        .terrain
        .near((z0 + z1) * 0.5)
        .iter()
        .filter(|f| f.segment.kind == SegmentType::Tunnel)
        .map(|f| world.terrain.tunnel_span(f).1)
        .filter(|exit| *exit >= z0 - 320. && *exit <= z1 + 32.)
        .collect()
}

/// Keep the camera lane and the low sun's path to the engine clear.
pub(super) fn in_glade(exits: &[f32], z: f32, d: f32, bush: bool, tint: f32) -> bool {
    let ragged = (tint - 0.5) * 9.;
    let lane = if d > 0. {
        d < (if bush { 16. } else { 31. }) + ragged
    } else {
        bush && d > -14. - ragged
    };
    exits.iter().any(|exit| {
        let ahead = z - exit + ragged;
        let sunward = ahead - super::land::SUN_Z / super::land::SUN_X * d;
        (lane && ahead > 3. && ahead < 200.)
            || (!bush && d > 0. && d < 70. + ragged && sunward > 12. && sunward < 190.)
    })
}

pub(super) fn build(world: &World, z0: f32, z1: f32) -> Vec<Section> {
    let mut parts = Vec::new();
    for feature in world.terrain.near((z0 + z1) * 0.5) {
        if feature.segment.kind != SegmentType::Tunnel {
            continue;
        }
        let (a, b) = world.terrain.tunnel_span(&feature);
        if a >= b || b <= z0 || a > z1 {
            continue;
        }
        for (z, out) in [(a, -1.0), (b, 1.0)] {
            if z > z0 && z <= z1 {
                let face = Portal::new(world, z, out, feature.segment.seed);
                face.build(z0, &mut parts);
            }
        }
        // Every station, including the ribs, shares a single coordinate frame.
        let centre = (a + b) * 0.5;
        if centre > z0 && centre <= z1 {
            bore::build(world, a, b, z0, &mut parts);
        }
    }
    parts
}

struct Portal<'a> {
    world: &'a World,
    z: f32,
    out: f32,
    seed: i32,
    low: f32,
    high: f32,
    sky: [f32; 5],
}

const SKY: [f32; 5] = [14.0, 22.0, 30.0, 39.0, 48.0];

impl Portal<'_> {
    fn new(world: &World, z: f32, out: f32, seed: u32) -> Portal<'_> {
        let skyline = |at: f32, y: f32, d: f32| {
            let x = world.track.x_at(at);
            let h = world.track.y_at(at) + y;
            [10., 24., 44., 72., 110., 170., 260., 380., 560., 740.]
                .into_iter()
                .map(|r| {
                    (world.terrain.natural_raw(
                        x + super::land::SUN_X * r,
                        d + super::land::SUN_Z * r,
                        false,
                    ) - h
                        - 2.2)
                        / r
                })
                .fold(-0.2_f32, f32::max)
        };
        let near = z + out * 2.0;
        Portal {
            world,
            z,
            out,
            seed: (seed & 0xffff) as i32,
            low: skyline(near, 5.0, z + out * 3.0),
            high: skyline(near, 12.5, near),
            sky: SKY.map(|d| skyline(z + out * d, 3.0, z + out * d)),
        }
    }

    fn pos(&self, local: Vec3) -> Vec3 {
        let z = self.z + self.out * local.z;
        Vec3::new(
            self.world.track.x_at(z) + local.x,
            self.world.track.y_at(z) + local.y,
            z,
        )
    }

    fn front(&self) -> Vec3 {
        Vec3::Z * self.out
    }

    fn random(&self, i: i32, k: i32) -> f32 {
        hash_float(i, k + if self.out > 0.0 { 500 } else { 0 }, self.seed)
    }

    fn skyline(&self, w: f32) -> f32 {
        let i = SKY[1..4].partition_point(|p| *p < w);
        lerp(
            self.sky[i],
            self.sky[i + 1],
            ((w - SKY[i]) / (SKY[i + 1] - SKY[i])).clamp(0., 1.),
        )
    }

    fn build(&self, z0: f32, parts: &mut Vec<Section>) {
        let mut stone = stone::Masonry::new(self);
        stone.arch();
        stone.dress();
        let slopes = SIDES.map(|s| wings::Wing::new(self, s));
        for wing in &slopes {
            wing.build(&mut stone);
        }
        let mut growth = banks::Growth::new(self);
        growth.rocks(&mut stone);
        stone.finish(z0, parts);
        growth.ivy(&slopes).emit(z0, Finish::Ivy, parts);
        let face = crate::masonry::Sight::Bank(self.z, self.out);
        for (surface, finish) in [
            (growth.turf(), Finish::Turf),
            (growth.scrub(), Finish::Ivy),
            (growth.grass(), Finish::Straw),
        ] {
            surface.emit_visible(z0, finish, face, parts);
        }
    }
}

fn arc(angle: f32, radius: f32) -> Vec2 {
    Vec2::new(radius * angle.cos(), SPRING + radius * angle.sin())
}
