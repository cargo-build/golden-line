//! Irregular stone courses and raking buttresses on the sloping wing walls.
use super::{Course, Masonry, Wing};
use bevy::prelude::*;

impl Wing {
    pub(super) fn relief(&self, m: &mut Masonry) {
        let face = m.face;
        for (j, pair) in self.rows.windows(2).enumerate() {
            let (start, end) = (pair[0].w, pair[1].w);
            let slope = self.length((start + end) * 0.5);
            if slope < 0.5 {
                continue;
            }
            let count = (slope / 0.36).round().max(1.);
            for k in 0..count as i32 {
                let mut from = start;
                for i in 0.. {
                    if from >= end - 0.02 {
                        break;
                    }
                    let key = j as i32 * 977 + k * 31 + i + if self.s > 0. { 5000 } else { 0 };
                    let r = |index| face.random(key, index);
                    let mut to = (from + 0.3 + r(41) * r(45) * 1.05).min(end);
                    if end - to < 0.22 {
                        to = end;
                    }
                    let rise = (r(46) - 0.5) * 0.28;
                    let bottom = (k as f32 + 0.04 + rise) / count;
                    let top = (k as f32 + 0.96 + rise * 0.6) / count;
                    let o = Course {
                        warm: 0.28 + r(44) * 0.5,
                        ..Course::rock(0.66 + r(43) * 0.5)
                    };
                    self.stone(
                        m,
                        [from + 0.012, to - 0.012],
                        [bottom, top],
                        0.02 + r(42).powi(3) * 0.095,
                        |n| r(50 + n),
                        o,
                    );
                    from = to;
                }
            }
        }
        for (at, half) in [(6.4, 0.46), (13.2, 0.38)] {
            let slope = self.length(at);
            if slope < 0.9 {
                continue;
            }
            let count = (slope / 0.46).round().max(2.);
            for k in 0..count as i32 {
                let key = (at * 10.).round() as i32 * 100 + k + if self.s > 0. { 7000 } else { 0 };
                let r = |index| face.random(key, index);
                let wide = half * if k % 2 == 1 { 0.62 } else { 0.9 } * (0.75 + r(62) * 0.6);
                let x = at + (r(63) - 0.5) * 0.3;
                let range = [(k as f32 + 0.04) / count, (k as f32 + 0.96) / count];
                self.stone(
                    m,
                    [x - wide, x + wide],
                    range,
                    0.16 - 0.08 * k as f32 / count,
                    |n| 0.5 + (r(60 + n) - 0.5) * 0.8,
                    Course::rock(0.72 + r(61) * 0.5),
                );
            }
        }
    }

    fn stone(
        &self,
        m: &mut Masonry,
        [a, b]: [f32; 2],
        [bottom, top]: [f32; 2],
        depth: f32,
        r: impl Fn(i32) -> f32,
        o: Course,
    ) {
        let base = [
            self.at(a, bottom),
            self.at(b, bottom),
            self.at(b, top),
            self.at(a, top),
        ];
        let foot = base.map(|p| p.0);
        let mid = foot.iter().sum::<Vec3>() * 0.25;
        let tilt = [(r(0) - 0.5) * 0.028, (r(1) - 0.5) * 0.028];
        let top = [tilt[0], -tilt[1], -tilt[0], tilt[1]].map(|t| (t + depth).max(0.015));
        let crown: [Vec3; 4] = std::array::from_fn(|i| {
            let pull = 0.08 + r(2 + i as i32) * 0.16;
            foot[i] + base[i].1 * top[i] + (mid - foot[i]) * Vec3::new(1., 1., 0.6) * pull
        });
        let shift = Vec2::new(r(8) * 17., r(9) * 11.);
        let centre = m.face.pos(mid - base[0].1 * 0.25);
        let mut emit = |p: [Vec3; 4]| {
            let world = p.map(|v| m.face.pos(v));
            let [a, b, c, d] = world;
            let mut n = (c - a).cross(d - b).normalize_or_zero();
            if n == Vec3::ZERO {
                return;
            }
            if n.dot((a + b + c + d) * 0.25 - centre) < 0. {
                n = -n;
            }
            let t = (b - a).normalize_or_zero();
            let uv = world.map(|v| Vec2::new((v - a).dot(t), (v - a).dot(n.cross(t))) + shift);
            m.textured(p, n, o, uv);
        };
        emit(crown);
        for i in 0..4 {
            let j = (i + 1) % 4;
            emit([foot[i], foot[j], crown[j], crown[i]]);
        }
    }
}
