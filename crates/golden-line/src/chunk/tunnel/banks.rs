//! The bank is too steep for meadow clumps. Root the turf and individual
//! dry blades in the drawn grid so they meet the stone coping on curves.
use super::{Portal, SIDES, Surface, wings::coping};
use crate::{
    chunk::{columns, land::ROW_STEP},
    core::{hash_float, lerp, lin},
};
use bevy::prelude::*;
use std::collections::HashMap;

pub(super) struct Growth<'a> {
    pub face: &'a Portal<'a>,
    heights: HashMap<(i32, usize), f32>,
}

impl<'a> Growth<'a> {
    pub fn new(face: &'a Portal<'a>) -> Self {
        Self {
            face,
            heights: default(),
        }
    }

    pub fn rng(&self, salt: i32) -> impl FnMut() -> f32 + use<> {
        let seed = self.face.seed;
        let mut i = 0;
        move || {
            i += 1;
            hash_float(i, salt, seed)
        }
    }

    pub fn height(&mut self, d: f32, w: f32) -> f32 {
        let face = self.face;
        let z = face.z + face.out * w;
        let track = &face.world.track;
        let cols = columns();
        let col = cols[1..cols.len() - 1].partition_point(|c| *c < d);
        let t = ((d - cols[col]) / (cols[col + 1] - cols[col])).clamp(0., 1.);
        let y = z / ROW_STEP;
        let row = y.floor() as i32;
        let [a, b] = [row, row + 1].map(|j| {
            let [p, q] = [col, col + 1].map(|i| {
                *self.heights.entry((j, i)).or_insert_with(|| {
                    let z = j as f32 * ROW_STEP;
                    face.world.terrain.height(track.x_at(z) + cols[i], z, true)
                })
            });
            lerp(p, q, t)
        });
        lerp(a, b, y - y.floor()) - track.y_at(z)
    }

    pub fn turf(&self) -> Surface {
        let face = self.face;
        let mut surface = Surface::default();
        let cols: Vec<_> = columns()
            .iter()
            .copied()
            .filter(|x| (3.05..=14.).contains(x))
            .collect();
        let rows = face.stations(52.);
        for s in SIDES {
            let points: Vec<Vec<Vec3>> = rows
                .iter()
                .map(|&(z, sample)| {
                    cols.iter()
                        .map(|u| {
                            let x = face.world.track.x_at(z) + s * u;
                            Vec3::new(x, face.world.terrain.height(x, sample, true), z)
                        })
                        .collect()
                })
                .collect();
            for (j, row) in points.iter().enumerate() {
                let mut slant = 0.;
                for (i, &p) in row.iter().enumerate() {
                    let a = row[i.saturating_sub(1)];
                    let b = row[(i + 1).min(row.len() - 1)];
                    slant += p.distance(a);
                    let along =
                        points[(j + 1).min(rows.len() - 1)][i] - points[j.saturating_sub(1)][i];
                    let n = (b - a).cross(along).normalize();
                    let slope = (b.y - a.y).abs() / (b.x - a.x).abs().max(0.1);
                    let w = (p.z - face.z).abs();
                    let cover = ((slope - 0.07) / 0.28).clamp(0., if i == 0 { 0.22 } else { 1. })
                        * ((50. - w) / 8.).clamp(0., 1.);
                    let id = surface.vertex(
                        p + Vec3::Y * 0.025,
                        n * n.y.signum(),
                        Vec2::new(p.z - face.z, slant),
                        Vec4::new(cover, face.skyline(w), 0., 1.),
                        Vec4::W,
                    );
                    if j > 0 && i > 0 {
                        let prev = id - cols.len() as u32;
                        if s * face.out > 0. {
                            surface.triangle(prev - 1, id - 1, prev);
                            surface.triangle(prev, id - 1, id);
                        } else {
                            surface.triangle(prev - 1, id - 1, id);
                            surface.triangle(prev - 1, id, prev);
                        }
                    }
                }
            }
        }
        surface
    }

    pub fn grass(&mut self) -> Surface {
        let mut mesh = Surface::default();
        let exit = self.face.out > 0.;
        let (bank, toe) = if exit { (1550, 500) } else { (450, 150) };
        for s in SIDES {
            let mut r = self.rng(if exit { 17 } else { 13 } + if s > 0. { 40 } else { 0 });
            for i in 0..bank + toe {
                let toe = i >= bank;
                let w = if toe { 15. + r() * 33. } else { 8. + r() * 39. };
                let u = if toe {
                    3.35 + r() * r() * 2.8
                } else {
                    3.7 + r() * r() * 3. + r() * 4.6
                };
                let ground = self.height(s * u, w);
                if ground < coping(w) + 0.12 || ground < if toe { -0.8 } else { -0.55 } {
                    continue;
                }
                let slope = (self.height(s * (u + 0.4), w) - self.height(s * (u - 0.4), w)) / 0.8;
                if slope < if toe { 0.04 } else { 0.16 } {
                    continue;
                }
                let drift =
                    (w * 0.71 + s * 2.).sin() + (u * 1.9 + w * 0.23).sin() + (r() - 0.5) * 0.9;
                let colours = colours(drift, &mut r);
                let big = if r() < 0.14 { 1.55 } else { 1. };
                let long = if toe {
                    0.14 + r() * 0.2
                } else {
                    (0.24 + r() * 0.34)
                        * if s > 0. && w > 32. && u < 7. {
                            0.75
                        } else {
                            big
                        }
                };
                let blades = 7 + (r() * 4.) as i32;
                let shade = 0.74 + r() * 0.5;
                let [a, b] = colours.map(|c| Vec3::from_array(lin(c)) * shade);
                let tones = [a * 0.7, a.lerp(b, 0.55), b].map(|c| c.extend(self.face.skyline(w)));
                for _ in 0..blades {
                    let du = (r() - 0.5) * 0.3;
                    let root = Vec3::new(
                        s * (u + du),
                        ground + du * slope - 0.03,
                        w + (r() - 0.5) * 0.4,
                    );
                    self.blade(&mut mesh, root, s, long, &mut r, tones);
                }
            }
        }
        mesh
    }

    fn blade(
        &self,
        mesh: &mut Surface,
        base: Vec3,
        s: f32,
        long: f32,
        r: &mut impl FnMut() -> f32,
        tones: [Vec4; 3],
    ) {
        let len = long * (0.6 + r() * 0.75);
        let spread = (r() - 0.5) * 1.3;
        let fall = 0.1 + r() * 0.7;
        let mid = base + Vec3::new(-s * 0.24 * fall, 0.58, spread * 0.42) * len;
        let tip = base + Vec3::new(-s * 0.6 * fall, 1. - fall * 0.72, spread * 0.9) * len;
        let width = Vec3::Z * (0.022 + r() * 0.024);
        let n = Vec3::new(-s * 0.45, 0.85, spread.signum() * 0.28);
        let mut add =
            |p, x, y, t| mesh.vertex(self.face.pos(p), n, Vec2::new(x, y), tones[t], Vec4::W * 2.);
        let a = add(base - width, 0., 0., 0);
        let b = add(base + width, 1., 0., 0);
        let c = add(mid + width * 0.62, 1., 0.55, 1);
        let d = add(mid - width * 0.62, 0., 0.55, 1);
        let e = add(tip, 0.5, 1., 2);
        mesh.triangle(a, b, c);
        mesh.triangle(a, c, d);
        mesh.triangle(d, c, e);
    }
}

fn colours(drift: f32, r: &mut impl FnMut() -> f32) -> [u32; 2] {
    let choices: &[[u32; 2]] = if drift > 0.95 {
        &[[0x33230d, 0x9c6a2c], [0x2e200c, 0x835523]]
    } else if drift < -0.6 {
        if r() < 0.5 {
            &[[0x222a0c, 0x7d7e30], [0x1d240b, 0x66702a]]
        } else {
            &[[0x152008, 0x4f6a22], [0x101a07, 0x3f5a1e]]
        }
    } else {
        &[
            [0x4a3b16, 0xd9b766],
            [0x55461a, 0xc9a04a],
            [0x453513, 0xe4c880],
        ]
    };
    choices[((r() * choices.len() as f32) as usize).min(choices.len() - 1)]
}
