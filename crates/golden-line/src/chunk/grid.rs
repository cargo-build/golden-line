//! A narrow strip of sampled terrain used for planting and light probes.
use super::{Horizon, columns};
use crate::config::CHUNK_LEN;
use crate::core::{clamp, lerp, lin, smoothstep};
use crate::grass::{GROUND_COLS, GROUND_HALF_D, GROUND_ROW_STEP};
use crate::terrain::Biome;
use crate::world::World;

/// Height, crop masks, field and albedo on a regular strip along the line,
/// read by the crop's placement: 1 m across, one row every 2.5 m.
pub struct GroundGrid {
    pub z0: f32,
    /// Line centre at each row.
    pub row_x: Vec<f32>,
    /// Per texel: height, wheat share, grass share, field kind + tint, then
    /// the terrain's own albedo, so a clump melts into the ground under it.
    pub data: Vec<[f32; 8]>,
}

pub struct GroundCell {
    pub horizon: f32,
    pub lateral: f32,
    pub ground: f32,
    pub wheat: f32,
    pub grass: f32,
    pub kind: u8,
    pub tint: f32,
    /// How bare the rock is here.
    pub bare: f32,
    pub albedo: [f32; 3],
}

/// The ground material at a point: colour, cover and field, darkened under
/// dense woods so a distant hillside reads as forest, not as the field
/// colour showing between tree cards.
pub(super) fn ground_material(
    world: &World,
    x: f32,
    z: f32,
    h: f32,
    ny: f32,
    d: f32,
    biome: Biome,
) -> crate::terrain::GroundColor {
    let terrain = &world.terrain;
    let ny = ny.max(0.05);
    let mut ground = terrain.material_at(x, z, h, ny, d, biome);
    if d.abs() > 14.0 {
        let slope = (1.0 - ny * ny).max(0.0).sqrt() / ny;
        let f = terrain.forest_at(x, z, h, slope, d, biome);
        let k = (f * 0.5).min(0.55);
        let dark = lin(0x26351a);
        for c in 0..3 {
            ground.color[c] = ground.color[c] * (1.0 - k) + dark[c] * k;
        }
    }
    ground
}

impl GroundGrid {
    pub fn lookup(&self, x: f32, z: f32) -> Option<GroundCell> {
        let rows = self.row_x.len() - 1;
        let row = clamp((z - self.z0) / GROUND_ROW_STEP, 0.0, rows as f32 - 1e-3);
        let r0 = row.floor() as usize;
        let fr = row - r0 as f32;
        let line_x = lerp(self.row_x[r0], self.row_x[r0 + 1], fr);
        let lateral = x - line_x;
        let col = clamp(
            lateral + GROUND_HALF_D,
            0.0,
            GROUND_COLS as f32 - 1.0 - 1e-3,
        );
        let c0 = col.floor() as usize;
        let fc = col - c0 as f32;
        let at = |r: usize, c: usize| self.data[r * GROUND_COLS + c];
        let (a, b, c, d) = (
            at(r0, c0),
            at(r0, c0 + 1),
            at(r0 + 1, c0),
            at(r0 + 1, c0 + 1),
        );
        let bilinear = |k: usize| lerp(lerp(a[k], b[k], fc), lerp(c[k], d[k], fc), fr);
        let kind_tint = if fr > 0.5 { c[3] } else { a[3] };
        // The masks ignore steepness, so read it from the heights: bare rock stays bare.
        let slope = ((b[0] - a[0] + d[0] - c[0]) * 0.5).hypot((c[0] - a[0] + d[0] - b[0]) * 0.2);
        Some(GroundCell {
            horizon: bilinear(7),
            lateral,
            ground: bilinear(0),
            wheat: bilinear(1),
            grass: bilinear(2),
            kind: kind_tint as u8,
            tint: kind_tint - kind_tint.floor(),
            bare: smoothstep(0.52, 0.8, slope),
            albedo: [bilinear(4), bilinear(5), bilinear(6)],
        })
    }
}

pub(super) fn build(world: &World, z0: f32, horizon: &Horizon) -> GroundGrid {
    let terrain = &world.terrain;
    let track = &world.track;
    let rows = (CHUNK_LEN / GROUND_ROW_STEP) as usize + 1;
    let cols = GROUND_COLS;
    // Heights first, with one ghost row each side, so every sample gets its slope.
    let mut heights = vec![0.0f32; cols * (rows + 2)];
    for j in -1..=rows as i32 {
        let z = z0 + j as f32 * GROUND_ROW_STEP;
        let cx = track.x_at(z);
        for (i, slot) in heights[((j + 1) as usize) * cols..((j + 2) as usize) * cols]
            .iter_mut()
            .enumerate()
        {
            *slot = terrain.height(cx - GROUND_HALF_D + i as f32, z, true);
        }
    }
    let columns = columns();
    let mut data = Vec::with_capacity(rows * cols);
    let mut row_x = Vec::with_capacity(rows);
    for j in 0..rows {
        let z = z0 + j as f32 * GROUND_ROW_STEP;
        let cx = track.x_at(z);
        row_x.push(cx);
        // Rows follow the curving line, so take the sideways drift back out.
        let drift = track.x_at(z + 0.5) - track.x_at(z - 0.5);
        let biome = terrain.biome_at(z);
        let state = terrain.line_state_at(z);
        for i in 0..cols {
            let d = -GROUND_HALF_D + i as f32;
            let x = cx + d;
            let row = (j + 1) * cols;
            let h = heights[row + i];
            let il = i.saturating_sub(1);
            let ir = (i + 1).min(cols - 1);
            let gx = (heights[row + ir] - heights[row + il]) / (ir - il) as f32;
            let gz = (heights[row + cols + i] - heights[row - cols + i]) / (2.0 * GROUND_ROW_STEP)
                - gx * drift;
            let slope = (gx * gx + gz * gz).sqrt();
            let ny = 1.0 / (1.0 + slope * slope).sqrt();
            let ground = ground_material(world, x, z, h, ny, d, biome);
            let forest = terrain.forest_at(x, z, h, slope, d, biome);
            let fld = terrain.field_at(x, z);
            let (mut wheat, mut grass) = (ground.weights[1], ground.weights[0]);
            if terrain
                .water_level_at(x, z)
                .map(|level| h < level + 0.3)
                .unwrap_or(false)
            {
                wheat = 0.0;
                grass = 0.0;
            }
            if d.abs() < 3.4 && !state.tunnel && !state.bridge {
                wheat = 0.0;
                grass = 0.0;
            }
            // Thin ground cover survives under trees and on roads; tall crops do not.
            let road = ground.extra[2];
            grass = grass.max(forest * 0.22) * (1.0 - road);
            wheat *= (1.0 - road) * (1.0 - smoothstep(0.1, 0.45, forest));
            data.push([
                h,
                wheat,
                grass,
                fld.kind as f32 + fld.tint.min(0.99),
                ground.color[0],
                ground.color[1],
                ground.color[2],
                horizon.at(columns, d, z),
            ]);
        }
    }
    GroundGrid { z0, row_x, data }
}
