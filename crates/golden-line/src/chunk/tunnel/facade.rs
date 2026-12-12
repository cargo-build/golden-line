//! Jambs, pilasters, mouldings and parapet of a tunnel portal.
use super::{
    BACK, EDGE, FRONT, R, SIDES, SPRING,
    stone::{Course, Masonry, soot},
};
use bevy::prelude::*;

fn span(s: f32, a: f32, b: f32) -> [f32; 2] {
    if s > 0. { [a, b] } else { [-b, -a] }
}

fn ledge(height: f32) -> Course {
    Course {
        ledge: height,
        ..Course::new(2.)
    }
}

impl Masonry<'_> {
    pub fn dress(&mut self) {
        for s in SIDES {
            self.jamb(s);
            self.pilaster(s);
            let u = s * EDGE;
            self.quad(
                [
                    Vec3::new(u, -1.6, BACK),
                    Vec3::new(u, -1.6, FRONT),
                    Vec3::new(u, 12.9, FRONT),
                    Vec3::new(u, 12.9, BACK),
                ],
                Vec3::X * s,
                Course {
                    ledge: 12.9,
                    soot: Some(0.),
                    ..Course::new(0.)
                },
            );
        }
        self.cornice();
        self.parapet();
    }

    fn jamb(&mut self, s: f32) {
        let mut v = -1.6;
        for k in 0.. {
            if v >= SPRING - 0.4 {
                break;
            }
            let end = (v + 0.56).min(SPRING - 0.36);
            self.block(
                span(s, R + 0.004, R + if k % 2 == 1 { 0.86 } else { 1.28 }),
                [v, end - 0.016],
                [FRONT - 0.03, FRONT + 0.24 + self.face.random(k, 21) * 0.04],
                0.035,
                Course::new(1.),
            );
            v = end;
        }
        self.block(
            span(s, R + 0.03, R + 1.46),
            [SPRING - 0.36, SPRING + 0.04],
            [FRONT - 0.03, FRONT + 0.34],
            0.07,
            Course {
                ao: 0.72,
                ..ledge(SPRING)
            },
        );
    }

    fn pilaster(&mut self, s: f32) {
        let (p, q) = (6.62, 8.42);
        let mut v = -1.6;
        for k in 0.. {
            let h = (10.22_f32 - v).min(0.62);
            if h < 0.15 {
                break;
            }
            let grow = if k % 2 == 0 { 0.09 } else { 0. };
            self.block(
                span(s, p - grow, q + grow),
                [v, v + h - 0.03],
                [FRONT - 0.03, FRONT + 0.62 + grow],
                0.05,
                Course {
                    ledge: 10.2,
                    ..Course::new(1.)
                },
            );
            v += h;
            let [a, b] = span(s, p + 0.05, q - 0.05);
            let at = |x, y| Vec3::new(x, y, FRONT + 0.52);
            self.quad(
                [at(a, v - 0.03), at(b, v - 0.03), at(b, v), at(a, v)],
                self.face.front(),
                Course {
                    ao: 0.62,
                    ..Course::new(1.)
                },
            );
        }
        self.block(
            span(s, p - 0.2, q + 0.2),
            [10.2, 10.5],
            [BACK, FRONT + 0.86],
            0.035,
            ledge(10.5),
        );
        self.block(
            span(s, p - 0.05, q + 0.05),
            [11., 13.62],
            [BACK - 0.1, FRONT + 0.58],
            0.04,
            Course {
                ledge: 13.6,
                ..Course::new(0.)
            },
        );
        self.block(
            span(s, p + 0.3, q - 0.3),
            [11.35, 13.2],
            [FRONT + 0.5, FRONT + 0.66],
            0.035,
            Course {
                ledge: 13.6,
                ..Course::new(1.)
            },
        );
        let cap = span(s, p - 0.24, q + 0.24);
        self.block(
            cap,
            [13.62, 13.9],
            [BACK - 0.28, FRONT + 0.84],
            0.035,
            ledge(13.9),
        );
        let m = Vec3::new((cap[0] + cap[1]) * 0.5, 13.9, (BACK + FRONT + 0.56) * 0.5);
        let tip = m + Vec3::Y * 0.65;
        let x = Vec3::X * ((cap[1] - cap[0]) * 0.5 - 0.2);
        let z = Vec3::Z * ((FRONT + 1.12 - BACK) * 0.5 - 0.2);
        let corners = [m - x - z, m + x - z, m + x + z, m - x + z];
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let n = (a + b) * 0.5 - m;
            self.textured(
                [a, b, tip, tip],
                Vec3::new(n.x, 0.8, n.z * self.face.out),
                Course {
                    soot: Some(0.15),
                    ..Course::new(2.)
                },
                [
                    Vec2::ZERO,
                    Vec2::new(1.4, 0.),
                    Vec2::new(0.7, 0.9),
                    Vec2::new(0.7, 0.9),
                ],
            );
        }
    }

    fn cornice(&mut self) {
        for i in 0..30 {
            let u = -6.2 + 0.42 * i as f32;
            self.block(
                [u - 0.11, u + 0.11],
                [10.22, 10.46],
                [FRONT - 0.02, FRONT + 0.3],
                0.02,
                Course {
                    soot: Some(soot(u, 10.3)),
                    ..Course::new(1.)
                },
            );
        }
        for (v0, v1, proud) in [
            (10.46, 10.62, 0.3),
            (10.62, 10.84, 0.56),
            (10.84, 11., 0.74),
        ] {
            let width = (EDGE * 2. + 0.2) / 11.;
            for k in 0..11 {
                let x = -EDGE - 0.1 + k as f32 * width;
                self.block(
                    [x, x + width - 0.018],
                    [v0, v1],
                    [BACK + 0.3, FRONT + proud],
                    0.025,
                    Course {
                        soot: Some(soot(x + width * 0.5, v0) * 0.8),
                        ..ledge(v1)
                    },
                );
            }
        }
        self.quad(
            [
                Vec3::new(-EDGE, 10.4, BACK),
                Vec3::new(EDGE, 10.4, BACK),
                Vec3::new(EDGE, 10.4, FRONT),
                Vec3::new(-EDGE, 10.4, FRONT),
            ],
            Vec3::Y,
            Course::new(2.),
        );
    }

    fn parapet(&mut self) {
        for k in 0..8 {
            let x = -EDGE + k as f32 * EDGE / 4.;
            let y = x + EDGE / 4.;
            for (w, v, dir) in [(FRONT - 0.04, 11., 1.), (BACK, 9.8, -1.)] {
                self.quad(
                    [
                        Vec3::new(x, v, w),
                        Vec3::new(y, v, w),
                        Vec3::new(y, 12.9, w),
                        Vec3::new(x, 12.9, w),
                    ],
                    self.face.front() * dir,
                    Course {
                        ledge: 12.9,
                        soot: (dir < 0.).then_some(0.),
                        ..Course::new(0.)
                    },
                );
            }
            self.block(
                [x + 0.01, y - 0.01],
                [12.9, 13.2],
                [BACK - 0.24, FRONT + 0.2],
                0.04,
                Course {
                    soot: Some(0.1),
                    ..ledge(13.2)
                },
            );
        }
        self.block(
            [-2.5, 2.5],
            [13.2, 13.56],
            [BACK - 0.1, FRONT + 0.14],
            0.035,
            ledge(13.56),
        );
        self.block(
            [-1.3, 1.3],
            [13.56, 13.92],
            [BACK + 0.1, FRONT + 0.08],
            0.035,
            ledge(13.92),
        );
        self.block(
            [-1.9, 1.9],
            [11.28, 12.62],
            [FRONT - 0.05, FRONT + 0.16],
            0.09,
            Course {
                ledge: 12.9,
                ..Course::new(1.)
            },
        );
        self.block(
            [-1.58, 1.58],
            [11.46, 12.44],
            [FRONT + 0.1, FRONT + 0.2],
            0.03,
            Course {
                ao: 0.82,
                ..Course::new(1.)
            },
        );
    }
}
