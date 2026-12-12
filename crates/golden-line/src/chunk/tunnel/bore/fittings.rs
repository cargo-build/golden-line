use super::{Bore, KERB, LEDGE, RADIUS, SIDES};
use crate::core::hash_float;
use bevy::prelude::*;

impl Bore<'_> {
    pub(super) fn fittings(&mut self) {
        let mut side = -1.;
        let mut z = self.a + 13.;
        while z < self.b - 9. {
            self.refuge(side, z);
            side = -side;
            z += 18.;
        }
        for (s, y, r) in [
            (-1., 1.02, 0.05),
            (-1., 1.26, 0.035),
            (1., 0.86, 0.06),
            (1., 3.85, 0.03),
        ] {
            self.cable(s, y, r);
        }
        let mut z = self.a + 18.;
        let mut s = -1.;
        while z <= self.b - 5. {
            if s > 0. || self.b - z >= 100. {
                self.lamp(s, z);
            }
            z += 36.;
            s = -s;
        }
    }

    fn panel(&mut self, p: [Vec3; 4], n: Vec3, part: f32) {
        self.quad(p, [n; 4], part, p.map(|v| Vec2::new(v.z - self.a, v.y)));
    }

    fn cable(&mut self, s: f32, y: f32, r: f32) {
        let x = s * (RADIUS - 0.22);
        let mut z = self.a + 1.2;
        while z < self.b - 1.2 {
            let end = (z + 3.).min(self.b - 1.2);
            let section = |dx, dy, w| Vec3::new(x + s * dx, y + dy, w);
            for (dx, dy, next, n) in [
                (-r, -r, r, -Vec3::X * s),
                (r, r, r, Vec3::Y),
                (r, -r, -r, Vec3::NEG_Y),
            ] {
                self.panel(
                    [
                        section(-r, dy, z),
                        section(dx, next, z),
                        section(dx, next, end),
                        section(-r, dy, end),
                    ],
                    n,
                    3.,
                );
            }
            self.panel(
                [
                    section(0.22, -0.03, z),
                    section(-r, -0.03, z),
                    section(-r, 0.03, z),
                    section(0.22, 0.03, z),
                ],
                Vec3::Z,
                3.,
            );
            z = end;
        }
    }

    fn lamp(&mut self, s: f32, z: f32) {
        let x = s * 4.72;
        let mut block = |u: f32, w: f32, y0: f32, y1: f32, dx: f32, dz: f32, part: f32| {
            let centre = Vec3::new(u, (y0 + y1) * 0.5, w);
            let half = Vec3::new(dx, (y1 - y0) * 0.5, dz);
            for face in crate::mesh::box_faces(centre, half, Quat::IDENTITY) {
                let n = (face[1] - face[0]).cross(face[3] - face[0]).normalize();
                self.panel(face, n, if n.y.abs() > 0.5 { 3. } else { part });
            }
        };
        block(x, z, 2.47, 2.65, 0.052, 0.052, 5.);
        block(x, z, 2.65, 2.72, 0.1, 0.1, 3.);
        block(x, z, 2.41, 2.47, 0.075, 0.075, 3.);
        for a in SIDES {
            for b in SIDES {
                block(x + a * 0.062, z + b * 0.062, 2.47, 2.65, 0.007, 0.007, 3.);
            }
        }
        block(x, z, 2.555, 2.568, 0.064, 0.064, 3.);
        block(
            (x + s * RADIUS) * 0.5,
            z,
            2.74,
            2.79,
            (RADIUS - 4.72) * 0.5,
            0.02,
            3.,
        );
    }

    fn refuge(&mut self, s: f32, z: f32) {
        let edge = [
            (-0.8, LEDGE),
            (-0.8, 1.35),
            (-0.62, 1.75),
            (-0.32, 2.),
            (0., 2.1),
            (0.32, 2.),
            (0.62, 1.75),
            (0.8, 1.35),
            (0.8, LEDGE),
        ];
        let recess = |w, y| Vec3::new(s * (RADIUS - 0.012), y, z + w);
        let trim = |(w, y)| Vec3::new(s * (RADIUS - 0.07), y, z + w);
        let lip = |(w, y)| trim((w * 1.22, y + if y > 1.2 { 0.2 } else { 0. }));
        let n = -s * Vec3::X;
        let centre = recess(0., 0.7);
        for pair in edge.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (p, q) = (recess(a.0, a.1), recess(b.0, b.1));
            self.panel([centre, p, q, q], n, 4.);
            self.panel([trim(a), trim(b), lip(b), lip(a)], n, 6.);
            self.panel([trim(a), trim(b), q, p], -Vec3::Y, 6.);
        }
        self.panel(
            [centre, recess(0.8, LEDGE), recess(-0.8, LEDGE), centre],
            n,
            4.,
        );
    }

    pub(super) fn flags(&mut self, from: f32, to: f32) {
        let seed = ((self.a + self.b) * 0.5).round() as i32 & 0xffff;
        let mut order = 0;
        let mut rand = || {
            order += 1;
            hash_float(order, 29, seed)
        };
        for s in SIDES {
            let mut z = from + 0.05;
            let mut id = if s > 0. { 11. } else { 1. };
            while z < to - 0.4 {
                let end = (z + 0.55 + rand() * 0.75).min(to - 0.03);
                let inner = KERB + 0.09 + rand() * 0.07;
                let outer = RADIUS - 0.12 - rand() * rand() * 0.5;
                let rise = 0.018 + rand() * 0.045;
                let tip = (rand() - 0.5) * 0.024;
                let at = |x, y, d| Vec3::new(x * s, LEDGE + rise + y, d);
                let top = [
                    at(inner, tip, z + 0.016),
                    at(outer, -tip, z + 0.016),
                    at(outer, -tip * 0.4, end - 0.016),
                    at(inner, tip * 0.6, end - 0.016),
                ];
                self.quad(
                    top,
                    [Vec3::Y; 4],
                    7.,
                    self.coords([z + 0.016, end - 0.016], [id, id + 1.6]),
                );
                for (i, n) in [-Vec3::Z, Vec3::X * s, Vec3::Z, -Vec3::X * s]
                    .into_iter()
                    .enumerate()
                {
                    let [p, q] = [top[i], top[(i + 1) % 4]];
                    let face = [p.with_y(LEDGE), q.with_y(LEDGE), q, p];
                    self.quad(
                        face,
                        [(n + 0.4 * Vec3::Y).normalize(); 4],
                        7.,
                        face.map(|v| Vec2::new(v.z - self.a, id + v.y - LEDGE)),
                    );
                }
                id += 20.;
                z = end;
            }
        }
    }
}
