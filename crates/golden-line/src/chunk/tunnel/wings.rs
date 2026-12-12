//! Retaining walls follow the piecewise-linear cutting, right up to the
//! coping. Relief and creepers sample the same surface by arc length.
mod relief;
use super::{
    Portal,
    stone::{Course, Masonry},
};
use crate::chunk::land::ROW_STEP;
use bevy::prelude::*;

pub(super) fn coping(w: f32) -> f32 {
    if w < 19.6 {
        11.3 - 10.2 * (w / 18.5).clamp(0., 1.).powf(0.9)
    } else {
        -9.
    }
}

impl Portal<'_> {
    pub fn stations(&self, limit: f32) -> Vec<(f32, f32)> {
        let mut rows = vec![(self.z + self.out * 0.02, self.z + self.out * 0.3)];
        let mut z = ((self.z * self.out + 0.45) / ROW_STEP).ceil() * ROW_STEP * self.out;
        while (z - self.z).abs() < limit {
            rows.push((z, z));
            z += self.out * ROW_STEP;
        }
        rows
    }
}

struct Row {
    w: f32,
    pts: [Vec2; 8],
}

fn lift(w: f32) -> f32 {
    0.24 * ((19.5 - w) / 4.).min(1.)
}

impl Row {
    fn new(face: &Portal, s: f32, z: f32, sample: f32) -> Self {
        let track = &face.world.track;
        let w = (z - face.z) * face.out;
        let height = |x| {
            face.world
                .terrain
                .height(track.x_at(z) + s * x, sample, true)
                - track.y_at(z)
        };
        let mut prev = Vec2::new(3.38, height(3.1) * 0.6 + height(3.8) * 0.4);
        let mut pts = [prev; 8];
        let limit = coping(w);
        for (i, c) in [3.8, 4.6, 5.5, 6.6, 7.8, 9., 10.15].into_iter().enumerate() {
            let v = if i < 6 {
                height(c)
            } else {
                height(9.) + (height(10.4) - height(9.)) * (c - 9.) / 1.4
            };
            let next = Vec2::new(c, v);
            if v > limit {
                let t = ((limit - prev.y) / (v - prev.y).max(0.01)).clamp(0., 1.);
                pts[i + 1..].fill(prev.lerp(next, t));
                break;
            }
            pts[i + 1] = next;
            prev = next;
        }
        Self { w, pts }
    }

    fn point(&self, i: usize, s: f32) -> Vec3 {
        Vec3::new(s * self.pts[i].x, self.pts[i].y + lift(self.w), self.w)
    }
}

pub(super) struct Wing {
    pub s: f32,
    rows: Vec<Row>,
}

impl Wing {
    pub fn new(face: &Portal, s: f32) -> Self {
        let rows = face
            .stations(19.5)
            .into_iter()
            .map(|(z, sample)| Row::new(face, s, z, sample))
            .collect();
        Self { s, rows }
    }

    pub fn end(&self) -> f32 {
        self.rows.last().expect("portal row").w
    }

    fn profile(&self, w: f32) -> [Vec2; 8] {
        let idx = self.rows[1..self.rows.len() - 1].partition_point(|row| row.w < w);
        let a = &self.rows[idx];
        let b = &self.rows[idx + 1];
        let frac = ((w - a.w) / (b.w - a.w)).clamp(0., 1.);
        std::array::from_fn(|i| a.pts[i].lerp(b.pts[i], frac) + Vec2::Y * lift(w))
    }

    pub fn length(&self, w: f32) -> f32 {
        length(&self.profile(w))
    }

    pub fn at(&self, w: f32, fraction: f32) -> (Vec3, Vec3) {
        let pts = self.profile(w);
        let mut left = length(&pts) * fraction.clamp(0., 1.);
        for (i, segment) in pts.windows(2).enumerate() {
            let d = segment[1] - segment[0];
            let l = d.length();
            if left <= l + 1e-5 || i == 6 {
                let t = (left / l.max(1e-6)).min(1.);
                let p = segment[0] + d * t;
                let n = Vec3::new(-self.s * d.y, d.x.max(1e-6), 0.).normalize();
                return (Vec3::new(p.x * self.s, p.y, w), n);
            }
            left -= l;
        }
        unreachable!("fixed profile");
    }

    pub fn build(&self, m: &mut Masonry) {
        for (j, pair) in self.rows.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            for i in 0..7 {
                let pts = [
                    a.point(i, self.s),
                    a.point(i + 1, self.s),
                    b.point(i + 1, self.s),
                    b.point(i, self.s),
                ];
                let d = a.pts[i + 1] - a.pts[i];
                if d.x.abs() < 0.01 && (pts[2].x - pts[3].x).abs() < 0.01 {
                    continue;
                }
                let normal = Vec3::new(-self.s * d.y, if d.x == 0. { 1. } else { d.x }, 0.);
                let uv = pts.map(|p| Vec2::new(p.z, (p.x.abs() - 3.38).hypot(p.y + 0.7)));
                m.textured(
                    pts,
                    normal,
                    Course {
                        part: 4.,
                        warm: 0.42,
                        ..Course::rock(0.92)
                    },
                    uv,
                );
            }
            let p = a.point(0, self.s);
            let q = b.point(0, self.s);
            m.quad(
                [p - Vec3::Y * 0.9, q - Vec3::Y * 0.9, q, p],
                -self.s * Vec3::X,
                Course {
                    warm: 0.3,
                    soot: Some(0.25),
                    ..Course::rock(0.42)
                },
            );
            self.cap(m, a.point(7, self.s), b.point(7, self.s), j as i32);
        }
        self.relief(m);
        self.threshold(m);
    }

    fn cap(&self, m: &mut Masonry, p: Vec3, q: Vec3, j: i32) {
        let count = ((q.z - p.z) / 0.72).round().max(1.) as i32;
        let s = self.s;
        for i in 0..count {
            let key = j * 53 + i + if s > 0. { 900 } else { 0 };
            let sit = (m.face.random(key, 81) - 0.5) * 0.09;
            let proud = (m.face.random(key, 82) - 0.5) * 0.08;
            let o = Course::rock(0.75 + m.face.random(key, 83) * 0.45);
            let ends = [
                i as f32 / count as f32 + 0.012,
                (i + 1) as f32 / count as f32 - 0.012,
            ];
            let slice = |t| {
                let v = p.lerp(q, t);
                let foot = v + Vec3::new(-s * (0.58 * 0.32 + proud), -0.1, 0.);
                let top = foot + Vec3::new(s * 0.06, 0.4 + sit, 0.);
                let back = v + Vec3::new(s * 0.58, 0.25 + sit, 0.);
                [foot, top, back]
            };
            let [[a, b, c], [d, e, f]] = ends.map(slice);
            m.quad([a, d, e, b], Vec3::new(-s, 0.25, 0.), o);
            m.quad([b, e, f, c], Vec3::Y, o);
            m.quad([c, f, f - Vec3::Y * 1.3, c - Vec3::Y * 1.3], Vec3::X * s, o);
            m.quad([a, b, c, c.with_y(a.y)], -m.face.front(), o);
            m.quad([d, e, f, f.with_y(d.y)], m.face.front(), o);
        }
    }

    fn threshold(&self, m: &mut Masonry) {
        let face = m.face;
        let z = face.z + face.out * 0.3;
        let h = |u| {
            face.world
                .terrain
                .height(face.world.track.x_at(z) + self.s * u, z, true)
                - face.world.track.y_at(z)
                + 0.2
        };
        for edge in [3.1, 3.8, 4.6, 5.5].windows(2) {
            let (u, v) = (edge[0], edge[1]);
            let (y, t) = (h(u).max(-1.6), h(v));
            let at = |x, y| Vec3::new(self.s * x, y, 0.015);
            m.quad(
                [at(u, -1.7), at(v, -1.7), at(v, t), at(u, y)],
                -face.front(),
                Course {
                    ledge: y.max(t),
                    soot: Some(0.55),
                    ao: 0.4,
                    ..Course::new(0.)
                },
            );
            let n = Vec3::new(-self.s * (t - y), v - u, 0.).normalize();
            let [a, b] = [at(u, y), at(v, t)];
            let count = (a.distance(b) / 0.42).round().max(1.) as i32;
            for k in 0..count {
                let p = a.lerp(b, k as f32 / count as f32 + 0.02);
                let q = a.lerp(b, (k + 1) as f32 / count as f32 - 0.02);
                let up = Vec3::Y * (0.07 + face.random(k, 99) * 0.1);
                let o = Course::rock(0.62 + face.random(k, 101) * 0.5);
                let [r, l] = [p - Vec3::Z * 0.43, q - Vec3::Z * 0.43];
                m.quad(
                    [
                        r + up,
                        l + up,
                        q + up + Vec3::Z * 0.1,
                        p + up + Vec3::Z * 0.1,
                    ],
                    n,
                    o,
                );
                m.quad(
                    [r - Vec3::Y * 0.12, l - Vec3::Y * 0.12, l + up, r + up],
                    -face.front(),
                    o,
                );
            }
        }
    }
}

fn length(pts: &[Vec2]) -> f32 {
    pts.windows(2).map(|p| p[0].distance(p[1])).sum()
}
