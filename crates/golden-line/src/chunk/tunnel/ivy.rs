//! Leaf sprays on the parapet and wings, with denser bushes in the cut.
use super::{
    BACK, FRONT, Portal, SIDES, Surface,
    banks::Growth,
    wings::{Wing, coping},
};
use bevy::prelude::*;

struct Leaves<'a> {
    face: &'a Portal<'a>,
    mesh: Surface,
    horizon: f32,
}

fn gauss(r: &mut impl FnMut() -> f32) -> f32 {
    r() + r() + r() - 1.5
}

impl Growth<'_> {
    pub fn ivy(&self, wings: &[Wing; 2]) -> Surface {
        let mut r = self.rng(if self.face.out > 0. { 7 } else { 3 });
        let mut foliage = Leaves {
            face: self.face,
            mesh: default(),
            horizon: self.face.high,
        };
        foliage.parapet(&mut r);
        foliage.ferns(&mut r);
        for wing in wings {
            foliage.curtains(wing, &mut r);
        }
        foliage.mesh
    }

    pub fn scrub(&mut self) -> Surface {
        let exit = self.face.out > 0.;
        let mut r = self.rng(if exit { 61 } else { 53 });
        let mut foliage = Leaves {
            face: self.face,
            mesh: default(),
            horizon: 0.,
        };
        for _ in 0..if exit { 110 } else { 30 } {
            let s = if r() < 0.5 { -1. } else { 1. };
            let w = 9. + r() * 40.;
            let u = 4.4 + r() * 7.;
            if exit && s > 0. && w > 31. && u < 9. {
                continue;
            }
            let base = self.height(s * u, w);
            if base < -0.4 || base < coping(w) + 0.25 {
                continue;
            }
            let slope = self.height(s * (u + 0.5), w) - self.height(s * (u - 0.5), w);
            let radius = 0.3 + r() * r() * 0.8;
            let turn = (w * 0.43 + s * 1.7).sin() + (r() - 0.5) * 1.1;
            let tone = if turn > 0.95 {
                1.25 + r() * 0.5
            } else if turn > 0.35 {
                0.75 + r() * 0.3
            } else {
                0.05 + r() * 0.4
            };
            foliage.horizon = self.face.skyline(w);
            let lobes = 3 + (r() * 3.) as i32;
            for _ in 0..lobes {
                let x = s * u + (r() - 0.5) * radius * 1.7;
                let z = w + (r() - 0.5) * radius * 2.2;
                let size = radius * (0.45 + r() * 0.45);
                let y = base + (x - s * u) * s * slope + size * (0.35 + r() * 0.55);
                foliage.bush(Vec3::new(x, y, z), size, tone, &mut r);
            }
        }
        foliage.mesh
    }
}

impl Leaves<'_> {
    fn card(&mut self, p: Vec3, size: f32, tint: f32, normal: Vec3, roll: f32, shrub: bool) {
        let n = normal.normalize_or_zero();
        let right = if shrub {
            Vec3::Y.cross(n)
        } else {
            Vec3::X - n * n.x
        }
        .try_normalize()
        .unwrap_or(Vec3::X);
        let up = n.cross(right);
        let (s, c) = roll.sin_cos();
        let a = (right * c + up * s) * (size * 0.5);
        let b = (up * c - right * s) * (size * 0.5);
        self.mesh.quad(
            [p - a - b, p + a - b, p + a + b, p - a + b].map(|p| self.face.pos(p)),
            [n.with_z(n.z * self.face.out); 4],
            [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO],
            [Vec4::new(tint, self.horizon, 0., 1.); 4],
            [Vec4::W * 3.; 4],
        );
    }

    fn bush(&mut self, centre: Vec3, size: f32, tone: f32, r: &mut impl FnMut() -> f32) {
        let count = (14. + size * 34.).round() as usize;
        for _ in 0..count {
            let a = r() * std::f32::consts::TAU;
            let y = r() * 1.7 - 0.7;
            let ring = (1. - y * y).max(0.).sqrt();
            let (du, dw) = (a.cos() * ring, a.sin() * ring);
            let shell = 0.62 + r() * 0.55;
            let tint = tone + (r() - 0.5) * 0.3 + y.max(0.) * 0.12;
            let p = centre + Vec3::new(du, y * 0.85, dw) * size * shell;
            let width = 0.17 + r() * 0.17;
            let n = Vec3::new(
                du + (r() - 0.5) * 0.9,
                y * 0.7 + 0.45 + (r() - 0.5) * 0.7,
                dw + (r() - 0.5) * 0.9,
            );
            self.card(p, width, tint, n, (r() - 0.5) * 3., true);
        }
    }

    fn clump(
        &mut self,
        p: Vec3,
        extent: Vec2,
        count: usize,
        tint: f32,
        r: &mut impl FnMut() -> f32,
    ) {
        for _ in 0..count {
            let d = Vec2::new(gauss(r), gauss(r));
            let depth = (1. - d.length() / 1.4).max(0.);
            let point = p + (d * extent).extend(depth * 0.34 + r() * 0.14);
            self.card(
                point,
                0.36 + r() * 0.42,
                tint + (r() - 0.5) * 0.5,
                Vec3::new((r() - 0.5) * 1.3, (r() - 0.28) * 1.1, 1.),
                (r() - 0.5) * 1.8,
                false,
            );
        }
    }

    fn parapet(&mut self, r: &mut impl FnMut() -> f32) {
        let h = if r() < 0.5 { -1. } else { 1. };
        for i in 0..16 {
            let k = i as f32;
            let x = h * (8.5 + gauss(r) * 0.5 + (k * 0.9).sin() * 0.35);
            self.clump(
                Vec3::new(x, 5.5 + k * 0.55, FRONT + 0.66),
                Vec2::new(0.5 + 0.25 * (k * 1.7).sin(), 0.4),
                24,
                0.35 + r() * 0.3,
                r,
            );
        }
        for (u, v, w, x, y, n, t) in [
            (7.5, 13.7, 0.8, 0.8, 0.35, 50, 0.55),
            (9.3, 12.8, 0.3, 0.7, 0.9, 60, 0.4),
            (-9.2, 10.6, 0.35, 0.65, 1., 55, 0.3),
        ] {
            self.clump(Vec3::new(h * u, v, FRONT + w), Vec2::new(x, y), n, t, r);
        }
        for t in 0..11 {
            let u = (r() - 0.5) * 19.;
            if u.abs() < 2.4 {
                continue;
            }
            let length = 0.7 + r() * 2.1;
            let mut y = 13.28_f32;
            while y > 13.28 - length {
                let w = if y > 12.9 {
                    0.24
                } else if y > 11. {
                    0.04
                } else {
                    0.62
                };
                let x = u + gauss(r) * 0.14 + (y * 2.1 + t as f32).sin() * 0.12;
                self.clump(Vec3::new(x, y, FRONT + w), Vec2::new(0.17, 0.1), 4, 0.5, r);
                y -= 0.24;
            }
        }
        for i in 0..31 {
            let u = -11.5 + i as f32 * 0.75;
            let size = 0.45 + r() * 0.75;
            if u.abs() < 2.2 {
                continue;
            }
            let p = Vec3::new(
                u + gauss(r) * 0.2,
                12.7 + r() * 0.55 + size * 0.3,
                BACK - 0.55 - r() * 0.5,
            );
            self.clump(
                p,
                Vec2::new(0.62, 0.42) * size,
                (12. + size * 12.).round() as usize,
                0.15 + r() * 0.6,
                r,
            );
        }
    }

    fn ferns(&mut self, r: &mut impl FnMut() -> f32) {
        let world = self.face.world;
        for s in SIDES {
            for _ in 0..20 {
                let w = 0.8 + r() * 14.;
                let u = 3.8 + r() * 5.4;
                let z = self.face.z + self.face.out * w;
                let h = |d| {
                    world.terrain.height(world.track.x_at(z) + s * d, z, true) - world.track.y_at(z)
                };
                let v = h(u) + 0.25;
                if v > coping(w) - 0.4 {
                    continue;
                }
                let slope = (h(u + 0.4) - h(u - 0.4)) / 0.8;
                for _ in 0..3 + (r() * 6.) as i32 {
                    let du = gauss(r) * 0.22;
                    let p = Vec3::new(
                        s * (u + du),
                        v + du * slope + 0.05 + r() * 0.08,
                        w + gauss(r) * 0.3,
                    );
                    self.card(
                        p,
                        0.16 + r() * 0.2,
                        0.45 + r() * 0.6,
                        Vec3::new(-s * (0.8 + r() * 0.8), 0.9 + r() * 0.6, 1.),
                        (r() - 0.5) * 3.,
                        false,
                    );
                }
            }
        }
    }

    fn curtains(&mut self, wing: &Wing, r: &mut impl FnMut() -> f32) {
        let mut w = 1.1 + r();
        while w < (wing.end() - 1.).min(17.) {
            let slope = wing.length(w);
            if slope >= 1.4 {
                let drop = (slope * 0.72).min(0.9 + r() * r() * 4.6);
                let tint = 0.2 + r() * 0.65;
                let mut down = 0.;
                while down < drop {
                    let t = down / drop;
                    let (p, n) = wing.at(
                        w + (down * 2.3 + w).sin() * 0.22 + gauss(r) * 0.1,
                        1. - down / slope,
                    );
                    let spread = (1. - t * 0.75) * (0.46 + 0.26 * (down * 3.1 + w * 2.).sin());
                    let count = (8. * (1. - t * 0.55) * (0.25 + down * 0.7).min(1.)).round() as i32;
                    for _ in 0..count {
                        let offset = gauss(r) * spread;
                        let pos =
                            p + n * (0.08 + r() * 0.14) + Vec3::new(0., gauss(r) * 0.1, offset);
                        self.card(
                            pos,
                            0.15 + r() * 0.22 * (1. - t * 0.4),
                            tint + (r() - 0.5) * 0.4,
                            Vec3::new(n.x * (1.6 + r()), n.y * (1.2 + r()), 1.),
                            (r() - 0.5) * 2.4,
                            false,
                        );
                    }
                    down += 0.26;
                }
            }
            w += 1.5 + r() * 2.1;
        }
    }
}
