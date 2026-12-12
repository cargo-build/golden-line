//! Shared ribbon, seed head and billboard geometry for the three crop rings.
mod meadow;
mod wheat;

use super::{FLOWER, GRASS, WHEAT};
use crate::core::Rng;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

pub(super) fn clumps() -> [(Clump, u32, u32); 8] {
    use meadow::{flowers, grass_mid, grass_near};
    use wheat::{wheat_mid, wheat_near};
    [
        (wheat_near(), WHEAT, 0),
        (grass_near(), GRASS, 0),
        (flowers(53, 9, 0.22, 0.027, 8), FLOWER, 0),
        (wheat_mid(), WHEAT, 1),
        (grass_mid(), GRASS, 1),
        (flowers(59, 8, 0.34, 0.038, 4), FLOWER, 1),
        (wheat_far(), WHEAT, 2),
        (grass_far(), GRASS, 2),
    ]
}

/// `[x, y, width, height]` of every cell in the grass atlas, in level-0 texels.
pub(super) const CELLS: [[u32; 4]; 16] = [
    [0, 0, 128, 512],
    [128, 0, 128, 512],
    [256, 0, 128, 512],
    [384, 0, 128, 512],
    [512, 0, 128, 256],
    [640, 0, 128, 256],
    [768, 0, 128, 256],
    [896, 0, 128, 256],
    [512, 256, 128, 128],
    [640, 256, 128, 128],
    [768, 256, 128, 128],
    [896, 256, 128, 128],
    [512, 384, 128, 128],
    [640, 384, 128, 128],
    [0, 512, 1024, 256],
    [0, 768, 1024, 256],
];

/// A rectangle of the atlas, `[u0, v0, u1, v1]`, from `rect` in the reference.
const fn rect(x: i32, y: i32, w: i32, h: i32, pad: i32) -> Cell {
    Cell([
        (x + pad) as f32 / 1024.0,
        (y + pad) as f32 / 1024.0,
        (x + w - pad) as f32 / 1024.0,
        (y + h - pad) as f32 / 1024.0,
    ])
}

#[derive(Clone, Copy)]
struct Cell([f32; 4]);

// Stems sample the solid cell centre even at the coarsest mip.
const SOLID: Cell = rect(576, 448, 0, 0, 0);
const EAR: [Cell; 4] = [
    rect(0, 0, 128, 512, 3),
    rect(128, 0, 128, 512, 3),
    rect(256, 0, 128, 512, 3),
    rect(384, 0, 128, 512, 3),
];
const SEED: [Cell; 4] = [
    rect(512, 0, 128, 256, 3),
    rect(640, 0, 128, 256, 3),
    rect(768, 0, 128, 256, 3),
    rect(896, 0, 128, 256, 3),
];
const FLOWER_CELL: Cell = rect(512, 256, 128, 128, 4);
const WHEAT_CARD: Cell = rect(0, 512, 1024, 256, 2);
const GRASS_CARD: Cell = rect(0, 768, 1024, 256, 2);

#[derive(Default)]
pub(super) struct Clump {
    positions: Vec<[f32; 3]>,
    tangents: Vec<[f32; 3]>,
    blades: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Clump {
    #[allow(clippy::too_many_arguments)]
    fn vert(
        &mut self,
        p: [f32; 3],
        t: [f32; 3],
        w: f32,
        h: f32,
        part: f32,
        rnd: f32,
        u: f32,
        v: f32,
    ) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(p);
        self.tangents.push(t);
        self.blades.push([w, h, part, rnd]);
        self.uvs.push([u, v]);
        index
    }

    /// A ribbon along points with half widths; a zero width at the tip closes
    /// it to a point. Heights are fractions of the clump's height.
    fn ribbon(&mut self, pts: &[[f32; 3]], widths: &[f32], part: f32, rnd: f32, cell: Cell) {
        let Cell([u0, v0, u1, v1]) = cell;
        let (ua, va, ub, vb) = (u0, v1, u1, v0);
        let mut rows: Vec<(u32, u32, bool)> = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(pts.len() - 1)];
            let t = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let f = i as f32 / (pts.len() - 1) as f32;
            let v = va + (vb - va) * f;
            let h = pts[i][1].max(0.0);
            if widths[i] == 0.0 && i == pts.len() - 1 {
                let c = self.vert(pts[i], t, 0.0, h, part, rnd, (ua + ub) * 0.5, v);
                rows.push((c, c, true));
            } else {
                let l = self.vert(pts[i], t, -widths[i], h, part, rnd, ua, v);
                let r = self.vert(pts[i], t, widths[i], h, part, rnd, ub, v);
                rows.push((l, r, false));
            }
        }
        for pair in rows.windows(2) {
            let (a0, a1, _) = pair[0];
            let (b0, b1, single) = pair[1];
            if single {
                self.indices.extend_from_slice(&[a0, a1, b0]);
            } else {
                self.indices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
            }
        }
    }

    /// A small card that turns toward the camera and tips up toward the sky.
    fn head(&mut self, centre: [f32; 3], radius: f32, rnd: f32, cell: Cell) {
        let Cell([u0, v0, u1, v1]) = cell;
        let mut ids = [0u32; 4];
        for (k, (cx, cy)) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            let u = u0 + (u1 - u0) * (cx * 0.5 + 0.5);
            let v = v0 + (v1 - v0) * (cy * 0.5 + 0.5);
            ids[k] = self.vert(
                centre,
                [cx * radius, cy * radius, 0.0],
                0.0,
                centre[1],
                2.0,
                rnd,
                u,
                v,
            );
        }
        self.indices
            .extend_from_slice(&[ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
    }

    pub(super) fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            VertexAttributeValues::Float32x3(self.positions),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            VertexAttributeValues::Float32x3(self.tangents),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            VertexAttributeValues::Float32x2(self.uvs),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            VertexAttributeValues::Float32x4(self.blades),
        );
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

fn disc(r: &mut Rng, radius: f32, i: usize, n: usize) -> [f32; 2] {
    let a = i as f32 * 2.399_96 + r.next_f32() * 0.9;
    let q = radius * ((i as f32 + r.range(0.1, 0.9)) / n as f32).sqrt();
    [a.cos() * q, a.sin() * q]
}

fn curve(
    base: [f32; 2],
    height: f32,
    dir: [f32; 2],
    lean: f32,
    segments: usize,
    power: f32,
) -> Vec<[f32; 3]> {
    (0..=segments)
        .map(|i| {
            let t = i as f32 / segments as f32;
            [
                base[0] + dir[0] * lean * t.powf(power),
                height * (t - 0.12 * lean * t * t),
                base[1] + dir[1] * lean * t.powf(power),
            ]
        })
        .collect()
}

/// The nodding axis of an ear: it starts along the stalk and curls over toward dir.
fn ear_axis(
    tip: [f32; 3],
    dir: [f32; 2],
    length: f32,
    droop: f32,
    segments: usize,
    start: f32,
) -> Vec<[f32; 3]> {
    let mut pts = vec![tip];
    let mut p = tip;
    for i in 1..=segments {
        let a = start + droop * (i as f32 / segments as f32);
        let step = length / segments as f32;
        p = [
            p[0] + dir[0] * a.sin() * step,
            p[1] + a.cos() * step * 1.08,
            p[2] + dir[1] * a.sin() * step,
        ];
        pts.push(p);
    }
    pts
}

/// Broad cards cut from one of the atlas's field strips for the far ring.
fn cards(
    seed: u32,
    cell: Cell,
    count: usize,
    radius: f32,
    width: f32,
    height: f32,
    span: f32,
) -> Clump {
    let mut r = Rng::new(seed);
    let mut c = Clump::default();
    let Cell([u0, v0, u1, v1]) = cell;
    for i in 0..count {
        let [x, z] = disc(&mut r, radius, i, count);
        let h = height * r.range(0.86, 1.14);
        let at = r.range(0.0, 1.0 - span);
        let du = u1 - u0;
        c.ribbon(
            &[[x, -0.04, z], [x, h, z]],
            &[width / 2.0, width / 2.0],
            3.0,
            r.next_f32(),
            Cell([u0 + du * at, v0, u0 + du * (at + span), v1]),
        );
    }
    c
}

fn wheat_far() -> Clump {
    cards(31, WHEAT_CARD, 4, 0.72, 1.05, 1.04, 0.27)
}

fn grass_far() -> Clump {
    cards(37, GRASS_CARD, 5, 0.76, 0.92, 1.02, 0.22)
}

#[test]
fn near_and_mid_stems_use_the_solid_texel_and_heads_keep_their_atlas_cells() {
    let head_vertices = [12 * 8, 4 * 6, 9 * 4, 9 * 6, 3 * 6, 8 * 4];
    for ((clump, kind, _), expected) in clumps().into_iter().zip(head_vertices) {
        let mut heads = 0;
        for (blade, &[u, v]) in clump.blades.iter().zip(&clump.uvs) {
            if blade[2] == 0.0 {
                assert_eq!([u, v], [0.5625, 0.4375]);
                continue;
            }
            heads += 1;
            let cells: &[Cell] = match kind {
                WHEAT => &EAR,
                GRASS => &SEED,
                FLOWER => &[FLOWER_CELL],
                _ => unreachable!(),
            };
            assert!(cells.iter().any(|&Cell([left, top, right, bottom])| {
                (left..=right).contains(&u) && (top..=bottom).contains(&v)
            }));
        }
        assert_eq!(heads, expected);
    }
}
