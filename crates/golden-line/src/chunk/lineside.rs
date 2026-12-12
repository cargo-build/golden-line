//! Timber sleepers and telegraph poles along the track.
use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::config::POLE_SPACING;
use crate::core::{hash_float, lerp, lin, smoothstep};
/// Timber sleepers under the rails, spaced as the reference's are. Some are
/// fresh and black with creosote, others bleached silver-grey by years of weather.
pub(super) fn add_sleepers(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    const SPACING: f32 = 0.65;
    /// Top of the sleepers under the rail head, as the reference sets it.
    const SLEEPER_TOP: f32 = -0.17;
    const HALF_HEIGHT: f32 = 0.0675;
    let track = &world.track;
    let s0 = track.s_of_z_at(z0);
    let s1 = track.s_of_z_at(z1);
    let fresh = lin(0x3d3027);
    let bleached = lin(0x7a6f62);
    let mut k = (s0 / SPACING).ceil() as i32;
    while k as f32 * SPACING < s1 {
        let z = track.z_of_s_at(k as f32 * SPACING);
        let f = track.frame_at(track.s_of_z_at(z));
        let seed = hash_float(k, 84, 0);
        let weathered = smoothstep(0.25, 0.92, (seed * 7.7).fract());
        let tint = 1.0 + ((seed * 13.7).fract() - 0.5) * 0.2;
        let colour = std::array::from_fn(|c| lerp(fresh[c], bleached[c], weathered) * tint);
        let yaw = f.heading + (hash_float(k, 81, 0) - 0.5) * 0.034;
        let centre = Vec3::new(f.x, f.y + SLEEPER_TOP - HALF_HEIGHT, z);
        mb.add_box_rot(
            centre,
            Vec3::new(1.28, HALF_HEIGHT, 0.128),
            Quat::from_rotation_y(yaw),
            colour,
        );
        k += 1;
    }
}

pub(super) fn add_poles(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let wood = lin(0x3b2a1d);
    let first = (z0 / POLE_SPACING).floor() as i32 - 1;
    let last = (z1 / POLE_SPACING).ceil() as i32 + 1;
    for k in first..=last {
        let z = k as f32 * POLE_SPACING + (hash_float(k, 301, 0) - 0.5) * 4.0;
        if z < z0 - 4.0 || z > z1 + 4.0 {
            continue;
        }
        // The reference clears the telegraph line from the composed opening.
        if z > 1640.0 && z < 2160.0 {
            continue;
        }
        let x = world.track.x_at(z) - 5.0;
        let ground = world.terrain.height(x, z, false);
        let top = ground + 6.4;
        mb.add_cylinder(
            Vec3::new(x, (ground + top) / 2.0, z),
            0.11,
            (top - ground) / 2.0,
            Vec3::Y,
            6,
            wood,
        );
        mb.add_box(
            Vec3::new(x, top - 0.35, z),
            Vec3::new(0.55, 0.05, 0.05),
            wood,
        );
        mb.add_box(
            Vec3::new(x - 0.45, top - 0.55, z),
            Vec3::new(0.05, 0.14, 0.05),
            wood,
        );
        mb.add_box(
            Vec3::new(x + 0.45, top - 0.55, z),
            Vec3::new(0.05, 0.14, 0.05),
            wood,
        );
    }
}
