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

const INSULATORS: [(f32, f32); 6] = [
    (-0.74, -0.2),
    (-0.38, -0.2),
    (0.38, -0.2),
    (0.74, -0.2),
    (-0.58, -0.72),
    (0.58, -0.72),
];

#[derive(Component, Clone, Copy)]
pub(crate) struct Span(f32, f32);

impl Span {
    pub fn is_wire(&self) -> bool {
        self.0 != self.1
    }
    pub fn cleared(&self, window: Option<(f32, f32)>) -> bool {
        window.is_some_and(|(lo, hi)| self.0 < hi && self.1 > lo)
    }
}

pub(crate) struct LineMesh {
    pub span: Span,
    pub mesh: Mesh,
}

struct Pole {
    top: Vec3,
    rot: Quat,
}

impl Pole {
    fn new(world: &World, k: i32) -> Option<Self> {
        let z = k as f32 * POLE_SPACING + (hash_float(k, 301, 0) - 0.5) * 4.;
        if [-16., 0., 16.].into_iter().any(|offset| {
            let span = world.terrain.line_state_at(z + offset);
            span.tunnel || span.bridge
        }) {
            return None;
        }
        if world
            .terrain
            .near(z)
            .iter()
            .filter_map(|f| f.town.as_ref())
            .any(|plan| {
                let st = &plan.station;
                (st.side > 0. && (z - st.zc).abs() < 62.) || (st.crossing_z - z).abs() < 5.
            })
        {
            return None;
        }
        let f = world.track.frame_at(world.track.s_of_z_at(z));
        let x = f.x + 6.75 * f.sx;
        let z = z + 6.75 * f.sz;
        let base = world.terrain.height(x, z, true);
        if world
            .terrain
            .water_level_at(x, z)
            .is_some_and(|level| base < level + 0.2)
        {
            return None;
        }
        let top = Vec3::new(
            x,
            (base + 7.3 + hash_float(k, 302, 0) * 0.45).max(f.y + 5.3),
            z,
        );
        let rot = Quat::from_rotation_y(f.heading)
            * Quat::from_rotation_z((hash_float(k, 303, 0) - 0.5) * 0.035);
        Some(Self { top, rot })
    }

    fn at(&self, x: f32, y: f32) -> Vec3 {
        self.top + self.rot * Vec3::new(x, y, 0.1)
    }

    fn timber(&self, anchor: f32) -> LineMesh {
        let mut mesh = MeshBuilder::with_capacity(640);
        let up = self.rot * Vec3::Y;
        let iron = lin(0x2a2a28);
        mesh.add_cylinder(self.top - up * 6.25, 0.124, 6.25, up, 7, lin(0x55463a));
        mesh.add_cylinder(self.top + up * 0.045, 0.095, 0.045, up, 7, lin(0x33312c));
        for (height, half) in [(-0.34, 0.92), (-0.86, 0.74)] {
            mesh.add_box_rot(
                self.at(0., height),
                Vec3::new(half, 0.05, 0.0425),
                self.rot,
                lin(0x4a3d31),
            );
            for s in [-1., 1.] {
                let a = self.at(s * half * 0.55, height - 0.04);
                let b = self.at(s * 0.06, height - 0.42);
                mesh.add_cylinder(
                    (a + b) * 0.5,
                    0.016,
                    a.distance(b) * 0.5,
                    (a - b).normalize(),
                    4,
                    iron,
                );
            }
        }
        for (x, y) in INSULATORS {
            mesh.add_box_rot(
                self.at(x, y - 0.075),
                Vec3::new(0.012, 0.045, 0.012),
                self.rot,
                iron,
            );
            mesh.add_cylinder(self.at(x, y - 0.0125), 0.042, 0.0375, up, 6, lin(0xd8ddd6));
            mesh.add_cylinder(self.at(x, y + 0.04), 0.024, 0.015, up, 6, lin(0xd8ddd6));
        }
        mesh.translate(-Vec3::Z * anchor);
        LineMesh {
            mesh: mesh.build(),
            span: Span(self.top.z, self.top.z),
        }
    }

    fn wires(&self, next: &Self, k: i32, anchor: f32) -> LineMesh {
        let mut mesh = MeshBuilder::with_capacity(900);
        for (i, (x, y)) in INSULATORS.into_iter().enumerate() {
            let a = self.at(x, y + 0.02);
            let b = next.at(x, y + 0.02);
            let sag = 0.72 + hash_float(k, 310 + i as i32, 0) * 0.34;
            let mut start = a;
            for step in 1..=12 {
                let t = step as f32 / 12.;
                let end = a.lerp(b, t) - Vec3::Y * (4. * sag * t * (1. - t));
                mesh.add_cylinder(
                    (start + end) * 0.5,
                    0.008,
                    start.distance(end) * 0.5,
                    (end - start).normalize(),
                    3,
                    lin(0x272326),
                );
                start = end;
            }
        }
        mesh.translate(-Vec3::Z * anchor);
        LineMesh {
            mesh: mesh.build(),
            span: Span(self.top.z, next.top.z),
        }
    }
}

pub(super) fn telegraph(world: &World, z0: f32, z1: f32) -> Vec<LineMesh> {
    let mut parts = Vec::new();
    let first = (z0 / POLE_SPACING).floor() as i32 - 1;
    let last = (z1 / POLE_SPACING).ceil() as i32 + 1;
    for k in first..=last {
        let Some(pole) = Pole::new(world, k) else {
            continue;
        };
        if !(z0..z1).contains(&pole.top.z) {
            continue;
        }
        parts.push(pole.timber(z0));
        if let Some(next) = Pole::new(world, k + 1)
            && next.top.z - pole.top.z < 60.
        {
            parts.push(pole.wires(&next, k, z0));
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Ride,
        config::SEED,
        shots::{self, CameraMode, ShotState},
    };

    #[test]
    fn only_a_composed_exit_clears_the_approach_and_raises_glare() {
        let world = World::new(SEED);
        let mut ride = Ride {
            mode: CameraMode::Tunnel,
            s_front: world.track.s_of_z_at(1675.),
            ..default()
        };
        let mut shot = ShotState::default();
        shots::prepare(ride.mode, &world, &mut ride, &mut shot);
        let gap = shot.clear_poles(&world, &ride);
        let (from, to) = gap.expect("exit clearing");
        let exit = from + 8.;
        assert!((world.track.s_of_z_at(to) - world.track.s_of_z_at(exit) - 440.).abs() < 0.01);
        assert!(Span(from - 2., from + 1.).cleared(gap));
        assert!(Span(exit + 32., exit + 32.).cleared(gap));
        assert!(!Span(to + 10., to + 11.).cleared(gap));
        ride.s_front = world.track.s_of_z_at(exit) + 22.;
        let (dazzle, glare) = shot.exit_light(&ride, 0.);
        assert!((dazzle - 1.85).abs() < 0.001 && (glare - 1.).abs() < 0.001);
        let (dusk, _) = shot.exit_light(&ride, 1.);
        assert!((dusk - dazzle * 0.2).abs() < 0.001);
        ride.mode = CameraMode::Cab;
        assert_eq!(shot.clear_poles(&world, &ride), None);
        assert_eq!(shot.exit_light(&ride, 0.), (0., 0.));
    }
}
