//! Continuous reveal under the 29 voussoirs, including the keystone.
use super::{
    BACK, EDGE, FRONT, R, arc,
    stone::{Course, Masonry, soot},
};
use bevy::prelude::*;
use std::f32::consts::PI;

impl Masonry<'_> {
    pub fn arch(&mut self) {
        let jamb = |x| Vec2::new(x, -1.6);
        for (x, y) in [(-EDGE, -7.4), (-7.4, -R), (R, 7.4), (7.4, EDGE)] {
            self.wall(jamb(x), jamb(y));
        }
        let ring: [Vec2; 31] = std::array::from_fn(|i| arc(PI - i as f32 / 30. * PI, R));
        for pair in ring.windows(2) {
            self.wall(pair[0], pair[1]);
        }
        let mut last = jamb(-R);
        let mut length = 0.;
        for next in ring.into_iter().chain([jamb(R)]) {
            let span = last.distance(next);
            let d = next - last;
            let n = Vec3::new(d.y, -d.x, 0.).normalize();
            for (wa, wb, ao, soot) in [(BACK, -0.3, 0.45, 0.75), (-0.3, FRONT, 0.8, 0.32)] {
                self.textured(
                    [
                        last.extend(wa),
                        next.extend(wa),
                        next.extend(wb),
                        last.extend(wb),
                    ],
                    n,
                    Course {
                        ao,
                        soot: Some(soot),
                        ..Course::new(5.)
                    },
                    [
                        Vec2::new(wa, length),
                        Vec2::new(wa, length + span),
                        Vec2::new(wb, length + span),
                        Vec2::new(wb, length),
                    ],
                );
            }
            length += span;
            last = next;
        }
        for i in 0..29 {
            self.voussoir(i);
        }
        for i in 0..36 {
            self.hood(i);
        }
    }

    fn wall(&mut self, a: Vec2, b: Vec2) {
        let at = |point: Vec2, t: f32| Vec3::new(point.x, point.y + (10.5 - point.y) * t, FRONT);
        for row in [0., 0.34, 0.68, 1.].windows(2) {
            self.quad(
                [at(a, row[0]), at(b, row[0]), at(b, row[1]), at(a, row[1])],
                self.face.front(),
                Course::new(0.3),
            );
        }
    }

    fn voussoir(&mut self, i: i32) {
        let f = self.face;
        let key = i == 14;
        let t0 = PI - i as f32 / 29. * PI - 0.0035;
        let t1 = PI - (i + 1) as f32 / 29. * PI + 0.0035;
        let r = R + if key {
            1.5
        } else if i % 2 == 1 {
            0.98
        } else {
            1.14
        };
        let proud = FRONT
            + if key {
                0.33
            } else {
                0.26 + f.random(i, 3) * 0.05
            };
        let ring = [
            arc(t0, R - 0.005),
            arc(t1, R - 0.005),
            arc(t1, r),
            arc(t0, r),
        ];
        let centre = ring.iter().sum::<Vec2>() * 0.25;
        let face = ring.map(|p| p + (centre - p).normalize() * 0.065);
        let s = ((t0 + t1) * 0.5).sin();
        let course = Course {
            ao: 0.9 + f.random(i, 5) * 0.2,
            soot: Some(soot(0., 7.5 + s * 1.4) * 0.7 * s),
            ..Course::new(1.)
        };
        let shift = Vec2::new(1., 0.31) * f.random(i, 9) * 30.;
        self.bevelled(ring, face, [FRONT - 0.03, proud, 0.05], shift, course, true);
    }

    fn hood(&mut self, i: i32) {
        let t0 = PI - i as f32 / 36. * PI;
        let t1 = PI - (i + 1) as f32 / 36. * PI;
        let [a, b, c, d] = [
            arc(t0, R + 1.22),
            arc(t1, R + 1.22),
            arc(t1, R + 1.44),
            arc(t0, R + 1.44),
        ];
        let proud = FRONT + 0.3;
        let inner = Vec2::from_angle((t0 + t1) * 0.5).extend(0.);
        let course = Course {
            soot: Some(soot(0., 8.5) * t0.sin().max(0.) * 0.5),
            ..Course::new(2.)
        };
        self.quad(
            [
                a.extend(proud),
                b.extend(proud),
                c.extend(proud - 0.04),
                d.extend(proud - 0.04),
            ],
            self.face.front(),
            course,
        );
        self.quad(
            [
                d.extend(proud - 0.04),
                c.extend(proud - 0.04),
                c.extend(FRONT),
                d.extend(FRONT),
            ],
            inner,
            course,
        );
        self.quad(
            [
                a.extend(FRONT),
                b.extend(FRONT),
                b.extend(proud),
                a.extend(proud),
            ],
            -inner,
            Course { ao: 0.7, ..course },
        );
    }
}
