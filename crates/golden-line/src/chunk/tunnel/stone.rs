//! Cut stone in portal-local coordinates. Only the final positions follow
//! the track curvature. UVs stay in metres on the original dressed face.
use super::{Finish, Portal, Section, Surface};
use bevy::prelude::*;

#[derive(Clone, Copy)]
pub(super) struct Course {
    pub part: f32,
    pub ao: f32,
    pub ledge: f32,
    pub warm: f32,
    pub soot: Option<f32>,
}
impl Course {
    pub fn new(part: f32) -> Self {
        Self {
            part,
            ao: 1.,
            ledge: 10.4,
            warm: 0.78,
            soot: None,
        }
    }

    pub fn rock(ao: f32) -> Self {
        Self {
            ledge: 90.,
            ao,
            warm: 0.45,
            soot: Some(0.),
            ..Self::new(7.)
        }
    }
}

pub(super) fn soot(u: f32, v: f32) -> f32 {
    (1.25 * (-(u / 3.4).powi(2) - ((v - 9.1) / 2.6).powi(2)).exp()).min(1.)
}

pub(super) struct Masonry<'a> {
    pub face: &'a Portal<'a>,
    wall: Surface,
    dressed: Surface,
    pub(super) rubble: Surface,
}

impl<'a> Masonry<'a> {
    pub fn new(face: &'a Portal<'a>) -> Self {
        Self {
            face,
            wall: default(),
            dressed: default(),
            rubble: default(),
        }
    }

    pub fn finish(self, z0: f32, parts: &mut Vec<Section>) {
        self.wall.emit(z0, Finish::Wall, parts);
        self.dressed.emit(z0, Finish::Dressed, parts);
        self.rubble.emit(z0, Finish::Rock, parts);
    }

    pub fn quad(&mut self, pts: [Vec3; 4], normal: Vec3, o: Course) {
        let uv = pts.map(|p| {
            if normal.y.abs() > 0.72 {
                p.xz()
            } else if normal.z.abs() > 0.7 {
                p.xy()
            } else {
                p.zy()
            }
        });
        self.textured(pts, normal, o, uv);
    }

    pub fn textured(&mut self, pts: [Vec3; 4], normal: Vec3, o: Course, uv: [Vec2; 4]) {
        let f = self.face;
        let info = pts.map(|p| {
            Vec4::new(
                (o.ledge - p.y).max(0.),
                (p.y + 0.9).max(0.),
                o.ao,
                o.soot.unwrap_or_else(|| soot(p.x, p.y)),
            )
        });
        let detail = pts.map(|p| {
            Vec4::new(
                o.warm,
                f.low + (f.high - f.low) * ((p.y - 5.) / 7.5).clamp(0., 1.),
                o.part,
                0.,
            )
        });
        let target = match o.part as i32 {
            1 | 2 | 5 => &mut self.dressed,
            3 | 4 | 7 => &mut self.rubble,
            _ => &mut self.wall,
        };
        target.quad(
            pts.map(|p| f.pos(p)),
            [normal.normalize_or_zero(); 4],
            uv,
            info,
            detail,
        );
    }

    pub fn block(&mut self, x: [f32; 2], y: [f32; 2], depth: [f32; 2], bevel: f32, course: Course) {
        let [u0, u1] = x;
        let [v0, v1] = y;
        let [back, front] = depth;
        let k = (self.face.random(
            (u0 * 91. + v0 * 7.).round() as i32,
            (front * 13.).round() as i32,
        ) * 997.)
            .floor() as i32;
        let shift = Vec2::new((k % 31) as f32 * 1.37, (k % 17) as f32 * 0.91);
        let ao = if course.ao == 1. {
            0.9 + (k % 11) as f32 / 11. * 0.18
        } else {
            course.ao
        };
        let course = Course { ao, ..course };
        let ring = [
            Vec2::new(u0, v0),
            Vec2::new(u1, v0),
            Vec2::new(u1, v1),
            Vec2::new(u0, v1),
        ];
        let face = std::array::from_fn(|i| {
            ring[i]
                + [
                    Vec2::ONE,
                    Vec2::new(-1., 1.),
                    -Vec2::ONE,
                    Vec2::new(1., -1.),
                ][i] * bevel
        });
        self.bevelled(ring, face, [back, front, bevel], shift, course, false);
    }

    pub fn bevelled(
        &mut self,
        rim: [Vec2; 4],
        face: [Vec2; 4],
        depth: [f32; 3],
        shift: Vec2,
        course: Course,
        radial: bool,
    ) {
        let [back, front, bevel] = depth;
        let mid = rim.iter().sum::<Vec2>() * 0.25;
        let normal = self.face.front();
        self.textured(
            face.map(|p| p.extend(front)),
            normal,
            course,
            face.map(|p| p + shift),
        );
        let shoulder = front - bevel;
        for i in 0..4 {
            let j = (i + 1) % 4;
            let (p, q) = (rim[i], rim[j]);
            let (a, b) = (face[i], face[j]);
            let side = ((p + q) * 0.5 - mid).normalize_or_zero().extend(0.);
            self.textured(
                [
                    p.extend(shoulder),
                    q.extend(shoulder),
                    b.extend(front),
                    a.extend(front),
                ],
                side + normal,
                course,
                [p, q, b, a].map(|pt| pt + shift),
            );
            if shoulder - back > 0.005 {
                let pts = [
                    p.extend(back),
                    q.extend(back),
                    q.extend(shoulder),
                    p.extend(shoulder),
                ];
                if radial {
                    self.textured(pts, side, course, [p, q, q, p].map(|pt| pt + shift));
                } else {
                    let part = if i == 2 && course.part == 1. {
                        2.
                    } else {
                        course.part
                    };
                    self.quad(pts, side, Course { part, ..course });
                }
            }
        }
    }
}
