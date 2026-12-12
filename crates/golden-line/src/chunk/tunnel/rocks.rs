//! Exposed rock on the steep cutting and fallen stone in the drain.
use super::{SIDES, banks::Growth, stone::Masonry};
use bevy::prelude::*;
use std::sync::LazyLock;

static FACES: LazyLock<Vec<[Vec3; 3]>> = LazyLock::new(|| {
    let t = (1. + 5.0_f32.sqrt()) / 2.;
    let corners = [
        [-1., t, 0.],
        [1., t, 0.],
        [-1., -t, 0.],
        [1., -t, 0.],
        [0., -1., t],
        [0., 1., t],
        [0., -1., -t],
        [0., 1., -t],
        [t, 0., -1.],
        [t, 0., 1.],
        [-t, 0., -1.],
        [-t, 0., 1.],
    ]
    .map(Vec3::from_array);
    let faces = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    faces
        .into_iter()
        .flat_map(|f| {
            let [a, b, c] = f.map(|i| corners[i]);
            let (x, y, z) = (a + b, b + c, c + a);
            [[a, x, z], [x, b, y], [z, y, c], [x, y, z]].map(|tri| tri.map(Vec3::normalize))
        })
        .collect()
});

impl Growth<'_> {
    pub fn rocks(&mut self, stone: &mut Masonry) {
        let face = self.face;
        let exit = face.out > 0.;
        let r = |k, n| face.random(k, n);
        for s in SIDES {
            if !exit || s < 0. {
                for i in (0..if exit { 22 } else { 9 }).step_by(if exit { 2 } else { 1 }) {
                    let k = i + if s > 0. { 300 } else { 0 };
                    let w = 18.4 + r(k, 71).powf(1.2) * 22.;
                    let x = s * (3.75 + r(k, 72) * 4.2);
                    let radius = (0.28 + r(k, 73).powi(2) * 0.85) * if exit { 0.7 } else { 1. };
                    let y = self.height(x, w);
                    if y >= 0.25 {
                        stone.rock(Vec3::new(x, y - radius * 0.56, w), radius, |n| {
                            r(k * 97 + n, 74)
                        });
                    }
                }
            }
            for i in 0..17 {
                let k = i + if s > 0. { 800 } else { 700 };
                let w = 0.62 + r(k, 95).powf(1.6) * 1.9;
                let x = s * (2.95 + r(k, 96) * 1.75);
                let radius = 0.06 + r(k, 97).powi(2) * 0.17;
                let y = self.height(x, w);
                if w >= 0.95 && y > -0.25 {
                    continue;
                }
                let rest = if w < 0.95 { -0.6 } else { y.max(-0.78) };
                stone.rock(Vec3::new(x, rest + radius * 0.14, w), radius, |n| {
                    r(k * 83 + n, 98)
                });
            }
            let count = if exit { 66 } else { 30 };
            for i in 0..count {
                let k = i + if s > 0. { 1800 } else { 1600 };
                let w = 1.1 + (i as f32 + r(k, 121)) / count as f32 * 17.5;
                let x = s * (314.0 + r(k, 122) * 30.0) / 100.0;
                let radius = 0.06 + r(k, 123).powi(2) * 0.14;
                let p = Vec3::new(x, self.height(x, w) + radius * 0.12, w);
                stone.rock(p, radius, |n| r(k * 91 + n, 124));
            }
            for i in 0..if exit { 64 } else { 22 } {
                let k = i + if s > 0. { 1400 } else { 1200 };
                let w = 17.5 + r(k, 111) * 29.;
                let x = s * (3.4 + r(k, 112).powf(1.7) * 1.5);
                let radius = 0.05 + r(k, 113).powi(3) * 0.2;
                let y = self.height(x, w);
                if y >= -0.85 {
                    stone.rock(Vec3::new(x, y + radius * 0.1, w), radius, |n| {
                        r(k * 89 + n, 114)
                    });
                }
            }
        }
    }
}

impl Masonry<'_> {
    fn rock(&mut self, centre: Vec3, radius: f32, r: impl Fn(i32) -> f32) {
        let size = Vec3::new(0.8 + r(1) * 0.55, 0.55 + r(2) * 0.4, 0.9 + r(3) * 0.9);
        let lean = (r(4) - 0.5) * 0.28;
        let phase = Vec3::new(r(5), r(6), r(7)) * std::f32::consts::TAU;
        let warp = |p: Vec3| {
            let key = ((p.x * 31. + 53.) * 7.).round() as i32 * 131
                + ((p.y * 29. + 47.) * 5.).round() as i32 * 17
                + ((p.z * 37. + 41.) * 3.).round() as i32;
            let q = p * Vec3::new(3.1, 2.7, 3.5) + phase;
            let k = 0.86 + q.x.sin() * q.y.sin() * q.z.sin() * 0.34 + r(10 + key % 977) * 0.24;
            centre + (p * size + Vec3::Y * (p.x * lean)) * radius * k
        };
        let mid = self.face.pos(centre);
        let detail = Vec4::new(0.5, self.face.skyline(centre.z), 7., 0.);
        for face in FACES.iter() {
            let points = face.map(warp);
            let world = points.map(|p| self.face.pos(p));
            let [a, b, c] = world;
            let mut n = (b - a).cross(c - a).normalize_or_zero();
            if n.dot(a - mid) < 0. {
                n = -n;
            }
            let [i, j, k] = [0, 1, 2].map(|i| {
                let p = points[i];
                let uv = if n.y.abs() > 0.72 {
                    p.zx()
                } else if n.x.abs() > 0.6 {
                    p.zy()
                } else {
                    p.xy()
                };
                let info = Vec4::new(90. - p.y, (p.y + 0.9).max(0.), 0.82, 0.);
                self.rubble.vertex(world[i], n, uv, info, detail)
            });
            self.rubble.triangle(i, j, k);
        }
    }
}
