//! The lining and floor meet at every station, including the two open
//! bays at each end where the raised walk stops.
mod fittings;
use super::{Finish, R, SIDES, SPRING, Section, Surface, World, arc};
use bevy::prelude::*;
use std::f32::consts::PI;

const RADIUS: f32 = R + 0.035;
const FLOOR: f32 = -0.97;
const LEDGE: f32 = -0.6;
const KERB: f32 = 2.84;
const BAYS: usize = 2;
const CHAMFER: f32 = 0.17;

struct Bore<'a> {
    world: &'a World,
    a: f32,
    b: f32,
    surface: Surface,
}

pub(super) fn build(world: &World, a: f32, b: f32, z0: f32, parts: &mut Vec<Section>) {
    let mut bore = Bore {
        world,
        a,
        b,
        surface: default(),
    };
    let steps = (((b - a - 1.2) / 2.5).ceil() as usize).max(2 * BAYS + 1);
    let at = |i: usize| a + 0.6 + (b - a - 1.2) * i as f32 / steps as f32;
    for i in 0..steps {
        let z = [at(i), at(i + 1)];
        bore.sweep([RADIUS; 2], z, 0.);
        bore.invert(z, !(BAYS..steps - BAYS).contains(&i));
    }
    bore.invert([a - 0.06, at(0)], true);
    bore.invert([at(steps), b + 0.06], true);
    bore.close_walk(at(BAYS), -1.);
    bore.close_walk(at(steps - BAYS), 1.);
    bore.flags(at(BAYS), at(steps - BAYS));
    let mut z = a + 7.;
    while z < b - 34. {
        let rib = RADIUS - 0.15;
        let (start, end) = (z - 0.36, z + 0.36);
        bore.sweep([RADIUS, rib], [start, start + CHAMFER], 1.);
        bore.sweep([rib; 2], [start + CHAMFER, end - CHAMFER], 1.);
        bore.sweep([rib, RADIUS], [end - CHAMFER, end], 1.);
        z += 12.;
    }
    bore.fittings();
    bore.surface.emit(z0, Finish::Brick, parts);
    end_wall(world, a, b, z0, parts);
}

fn profile(radius: f32) -> [Vec2; 31] {
    std::array::from_fn(|i| match i {
        0..=2 => Vec2::new(radius, [LEDGE, 0.6, 1.8][i]),
        28.. => Vec2::new(-radius, [1.8, 0.6, LEDGE][i - 28]),
        _ => arc((i - 3) as f32 * PI / 24., radius),
    })
}

fn inward(p: Vec2) -> Vec2 {
    if p.y <= SPRING + 1e-3 {
        -Vec2::X * p.x.signum()
    } else {
        (Vec2::Y * SPRING - p).normalize()
    }
}

fn end_wall(world: &World, a: f32, b: f32, z0: f32, parts: &mut Vec<Section>) {
    let z = a + 9.;
    let offset = Vec3::new(world.track.x_at(z), world.track.y_at(z), z);
    let mut cap = Surface::default();
    let arch = profile(RADIUS);
    let pts = std::iter::once(Vec2::new(RADIUS, FLOOR))
        .chain(arch[3..28].iter().copied())
        .chain([Vec2::new(-RADIUS, FLOOR)]);
    for p in pts {
        let i = cap.vertex(
            offset + p.extend(0.),
            Vec3::Z,
            p,
            Vec4::new(120., 120., p.x, p.y),
            Vec4::X * 2.,
        );
        if i >= 2 {
            cap.triangle(0, i - 1, i);
        }
    }
    cap.emit_visible(z0, Finish::Brick, crate::masonry::Sight::FarEnd(b), parts);
}

impl Bore<'_> {
    fn quad(&mut self, pts: [Vec3; 4], normals: [Vec3; 4], part: f32, uv: [Vec2; 4]) {
        let track = &self.world.track;
        let positions = pts.map(|p| p + Vec3::new(track.x_at(p.z), track.y_at(p.z), 0.));
        let info = pts.map(|p| Vec4::new(p.z - self.a, self.b - p.z, p.x, p.y));
        self.surface
            .quad(positions, normals, uv, info, [Vec4::X * part; 4]);
    }

    fn sweep(&mut self, r: [f32; 2], z: [f32; 2], part: f32) {
        let tilt = (r[1] - r[0]) / CHAMFER;
        let [near, far] = r.map(profile);
        let mut length = 0.;
        for i in 0..near.len() - 1 {
            let at = |j| inward(near[j]).extend(tilt).normalize();
            let [u, v] = [at(i), at(i + 1)];
            let end = length + near[i].distance(near[i + 1]);
            self.quad(
                [
                    near[i].extend(z[0]),
                    near[i + 1].extend(z[0]),
                    far[i + 1].extend(z[1]),
                    far[i].extend(z[1]),
                ],
                [u, v, v, u],
                part,
                self.coords(z, [length, end]),
            );
            length = end;
        }
    }

    fn coords(&self, [z, q]: [f32; 2], [a, b]: [f32; 2]) -> [Vec2; 4] {
        [
            Vec2::new(z - self.a, a),
            Vec2::new(z - self.a, b),
            Vec2::new(q - self.a, b),
            Vec2::new(q - self.a, a),
        ]
    }

    fn invert(&mut self, z: [f32; 2], open: bool) {
        let mut strip = |a: Vec2, b: Vec2, normal: Vec3, part: f32, uv: [f32; 2]| {
            self.quad(
                [
                    a.extend(z[0]),
                    b.extend(z[0]),
                    b.extend(z[1]),
                    a.extend(z[1]),
                ],
                [normal; 4],
                part,
                self.coords(z, uv),
            );
        };
        let w = if open { RADIUS } else { KERB };
        strip(
            Vec2::new(-w, FLOOR),
            Vec2::new(w, FLOOR),
            Vec3::Y,
            2.,
            [-w, w],
        );
        for s in SIDES {
            let at = |x, y| Vec2::new(s * x, y);
            if open {
                strip(
                    at(w, FLOOR),
                    at(w, LEDGE),
                    -Vec3::X * s,
                    0.,
                    [0., LEDGE - FLOOR],
                );
                continue;
            }
            strip(
                at(w, FLOOR),
                at(w, LEDGE - 0.07),
                -Vec3::X * s,
                7.,
                [0., 0.3],
            );
            strip(
                at(w, LEDGE - 0.07),
                at(w + 0.07, LEDGE),
                Vec3::new(-s, 1., 0.).normalize(),
                7.,
                [0.3, 0.4],
            );
            strip(
                at(w + 0.07, LEDGE),
                at(RADIUS, LEDGE),
                Vec3::Y,
                2.,
                [0.4, 0.4 + RADIUS - w - 0.07],
            );
        }
    }

    fn close_walk(&mut self, z: f32, dir: f32) {
        for s in SIDES {
            for (lo, hi, d) in [(FLOOR, LEDGE - 0.07, 0.), (LEDGE - 0.07, LEDGE, 0.07)] {
                let p = |x, y| Vec3::new(s * x, y, z);
                let face = [p(KERB, lo), p(RADIUS, lo), p(RADIUS, hi), p(KERB + d, hi)];
                self.quad(face, [Vec3::Z * dir; 4], 4., face.map(|p| p.xy()));
            }
        }
    }
}
