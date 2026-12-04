//! Builds one streamed chunk: the ground, the permanent way, trees, bridges,
//! tunnels, towns and water, merged into two meshes (opaque and water).
//!
//! The geometry is generated on a worker thread. Heights and colours come from
//! the shared deterministic world, so every rebuild is identical.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};

use crate::config::{
    CHUNK_LEN, OPENING_STRETCH, POLE_SPACING, PORTAL_HALF_W, RAIL_CENTRE, RAIL_HEAD_W,
    TERRAIN_HALF_W, TUNNEL_HALF_W, TUNNEL_SPRING,
};
use crate::core::{clamp, hash_float, lerp, lin, smoothstep};
use crate::grass::{GROUND_COLS, GROUND_HALF_D, GROUND_ROW_STEP};
use crate::layout::SegmentType;
use crate::mesh::MeshBuilder;
use crate::terrain::{Biome, Terrain};
use crate::world::World;

const ROW_STEP: f32 = 2.5;
fn columns() -> &'static [f32] {
    use std::sync::OnceLock;
    static COLUMNS: OnceLock<Vec<f32>> = OnceLock::new();
    COLUMNS.get_or_init(|| {
        let mut values = Vec::with_capacity(520);
        values.push(0.0f32);
        for d in [
            1.6f32, 2.6, 3.1, 3.8, 4.6, 5.5, 6.6, 7.8, 9.0, 10.4, 12.0, 13.8, 15.8, 18.0, 20.4,
            23.0, 26.0, 29.0, 32.5, 36.0, 40.0, 44.0, 48.5, 53.0, 58.0, 63.5, 69.0, 75.0, 81.0,
            87.5, 94.0, 101.0, 108.0, 115.5, 123.0, 131.0,
        ] {
            values.push(d);
            values.push(-d);
        }
        let mut d = 139.0f32;
        while d < 600.0 {
            values.push(d);
            values.push(-d);
            d += 6.0;
        }
        while d < TERRAIN_HALF_W {
            values.push(d);
            values.push(-d);
            d += 8.0;
        }
        values.push(TERRAIN_HALF_W);
        values.push(-TERRAIN_HALF_W);
        values.sort_by(|a, b| a.total_cmp(b));
        values.dedup();
        values
    })
}

pub struct ChunkData {
    pub z0: f32,
    /// The land, under the ground material; everything else static is `opaque`.
    pub terrain: Mesh,
    pub opaque: Mesh,
    pub leaves: Option<Mesh>,
    pub grass: Option<Mesh>,
    pub water: Option<Mesh>,
    pub ground: std::sync::Arc<GroundGrid>,
}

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
fn ground_material(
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

fn build_ground(world: &World, z0: f32, horizon: &Horizon) -> GroundGrid {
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

#[derive(Clone, Copy)]
struct Row {
    z: f32,
    sample: f32,
    portal_pair: bool,
}

pub fn build(world: &World, z0: f32) -> ChunkData {
    let z1 = z0 + CHUNK_LEN;
    let mut opaque = MeshBuilder::with_capacity(12_000);
    let mut leaves = MeshBuilder::with_capacity(6_000);
    let mut grass = MeshBuilder::with_capacity(24_000);
    let mut water = MeshBuilder::with_capacity(600);

    let (terrain, horizon) = build_terrain(world, z0, z1);
    add_track(&mut opaque, world, z0, z1);
    add_lineside(&mut opaque, world, z0, z1);
    add_trees(&mut opaque, &mut leaves, world, z0, z1);
    add_cover(&mut grass, world, z0, z1);
    let ground = std::sync::Arc::new(build_ground(world, z0, &horizon));
    add_bridges(&mut opaque, world, z0, z1);
    add_tunnels(&mut opaque, world, z0, z1);
    add_towns(&mut opaque, world, z0, z1);
    add_water(&mut water, world, z0, z1);
    opaque.translate(Vec3::new(0.0, 0.0, -z0));
    leaves.translate(Vec3::new(0.0, 0.0, -z0));
    grass.translate(Vec3::new(0.0, 0.0, -z0));
    water.translate(Vec3::new(0.0, 0.0, -z0));

    ChunkData {
        z0,
        terrain,
        opaque: opaque.build(),
        leaves: if leaves.is_empty() {
            None
        } else {
            Some(leaves.build())
        },
        grass: if grass.is_empty() {
            None
        } else {
            Some(grass.build())
        },
        water: if water.is_empty() {
            None
        } else {
            Some(water.build())
        },
        ground,
    }
}

fn rows_for(terrain: &Terrain, layout: &crate::layout::Layout, z0: f32, z1: f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut z = z0;
    while z <= z1 + 1e-4 {
        rows.push(Row {
            z,
            sample: z,
            portal_pair: false,
        });
        z += ROW_STEP;
    }
    for seg in layout.in_range(z0 - 400.0, z1 + 400.0) {
        if seg.kind != SegmentType::Tunnel {
            continue;
        }
        let feature = terrain.feature(&seg);
        let (a, b) = terrain.tunnel_span(&feature);
        for pz in [a, b] {
            if pz > z0 && pz <= z1 {
                rows.push(Row {
                    z: pz - 0.02,
                    sample: pz - 0.3,
                    portal_pair: false,
                });
                rows.push(Row {
                    z: pz + 0.02,
                    sample: pz + 0.3,
                    portal_pair: true,
                });
            }
        }
    }
    rows.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));
    let portal_rows: Vec<f32> = rows
        .iter()
        .filter(|r| r.portal_pair || r.sample != r.z)
        .map(|r| r.z)
        .collect();
    rows.retain(|r| {
        r.portal_pair
            || !portal_rows
                .iter()
                .any(|p| (*p - r.z).abs() < 0.4 && *p != r.z)
    });
    rows
}

#[allow(clippy::needless_range_loop)]
/// Distances in metres at which the skyline toward the sun is sampled.
const HORIZON_STEPS: [f32; 15] = [
    7.0, 14.0, 24.0, 36.0, 52.0, 72.0, 98.0, 130.0, 170.0, 220.0, 285.0, 365.0, 465.0, 590.0, 740.0,
];
const SUN_X: f32 = 0.615_661_5;
const SUN_Z: f32 = 0.788_010_8;

/// The tangent of the skyline toward the sun at each terrain vertex, baked
/// from the bare land. The shaders compare it with the sun's own tangent, so
/// a distant ridge throws a shadow kilometres long that grows as the sun sets.
#[derive(Default)]
struct Horizon {
    /// Row positions.
    rows: Vec<f32>,
    /// One value per row and column.
    values: Vec<f32>,
}

impl Horizon {
    fn at(&self, columns: &[f32], d: f32, z: f32) -> f32 {
        let nc = columns.len();
        if self.rows.len() < 2 {
            return -0.2;
        }
        let last = |list: &[f32], v: f32| {
            let (mut lo, mut hi) = (0usize, list.len() - 1);
            while hi - lo > 1 {
                let m = (lo + hi) >> 1;
                if list[m] <= v {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            lo
        };
        let j = last(&self.rows, z).min(self.rows.len() - 2);
        let i = last(columns, d).min(nc - 2);
        let u = ((d - columns[i]) / (columns[i + 1] - columns[i])).clamp(0.0, 1.0);
        let v = ((z - self.rows[j]) / (self.rows[j + 1] - self.rows[j])).clamp(0.0, 1.0);
        let at = |r: usize, c: usize| self.values[r * nc + c];
        lerp(
            lerp(at(j, i), at(j, i + 1), u),
            lerp(at(j + 1, i), at(j + 1, i + 1), u),
            v,
        )
    }
}

/// The land of one chunk under the ground material. Each vertex carries its
/// albedo, cover, field and baked horizon through the mesh's fixed attribute
/// slots: `color` is the albedo and the cinders, `tangent` the cover, `uv`
/// the drill rows and the horizon, `uv_b` the shore and the road.
fn build_terrain(world: &World, z0: f32, z1: f32) -> (Mesh, Horizon) {
    let terrain = &world.terrain;
    let rows = rows_for(terrain, &world.layout, z0, z1);
    let columns = columns();
    let nc = columns.len();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    if rows.len() < 2 {
        return (mesh, Horizon::default());
    }
    // Ghost rows keep normals continuous across chunk borders.
    let mut all = vec![Row {
        z: z0 - ROW_STEP,
        sample: z0 - ROW_STEP,
        portal_pair: false,
    }];
    all.extend_from_slice(&rows);
    all.push(Row {
        z: z1 + ROW_STEP,
        sample: z1 + ROW_STEP,
        portal_pair: false,
    });

    let mut positions = vec![Vec3::ZERO; all.len() * nc];
    for (j, row) in all.iter().enumerate() {
        let cx = world.track.x_at(row.z);
        for (i, d) in columns.iter().enumerate() {
            let x = cx + d;
            positions[j * nc + i] = Vec3::new(x, terrain.height(x, row.sample, true), row.z);
        }
    }
    let mut normals = vec![Vec3::Y; all.len() * nc];
    for j in 1..all.len() - 1 {
        let jm = if all[j].portal_pair { j } else { j - 1 };
        let jp = if all[j + 1].portal_pair { j } else { j + 1 };
        for i in 0..nc {
            let il = i.saturating_sub(1);
            let ir = (i + 1).min(nc - 1);
            let a = positions[jp * nc + i] - positions[jm * nc + i];
            let b = positions[j * nc + ir] - positions[j * nc + il];
            let n = a.cross(b).normalize_or_zero();
            normals[j * nc + i] = if n.y < 0.0 { -n } else { n };
        }
    }

    // The skyline, sampled on every fourth row and second column, then spread
    // between: it changes slowly, and each sample is a walk over the bare land.
    const LAT: usize = 4;
    const LON: usize = 2;
    let nr = rows.len();
    let mut lat_rows: Vec<usize> = (0..nr).step_by(LAT).collect();
    if lat_rows.last() != Some(&(nr - 1)) {
        lat_rows.push(nr - 1);
    }
    let mut lines: Vec<(usize, Vec<f32>)> = Vec::with_capacity(lat_rows.len());
    for &j in &lat_rows {
        let p = &positions[(j + 1) * nc..];
        let mut line = vec![0.0f32; nc];
        let mut lattice: Vec<usize> = (0..nc).step_by(LON).collect();
        if lattice.last() != Some(&(nc - 1)) {
            lattice.push(nc - 1);
        }
        for (k, &ci) in lattice.iter().enumerate() {
            let mut best = -0.2f32;
            for step in HORIZON_STEPS {
                let far =
                    terrain.natural_raw(p[ci].x + SUN_X * step, p[ci].z + SUN_Z * step, false);
                best = best.max((far - p[ci].y - 2.2) / step);
            }
            line[ci] = best;
            if let Some(&previous) = lattice.get(k.wrapping_sub(1)).filter(|_| k > 0) {
                for between in previous + 1..ci {
                    line[between] = lerp(
                        line[previous],
                        best,
                        (between - previous) as f32 / (ci - previous) as f32,
                    );
                }
            }
        }
        lines.push((j, line));
    }
    let mut horizon_values = vec![0.0f32; nr * nc];
    for window in lines.windows(2) {
        let (j0, l0) = &window[0];
        let (j1, l1) = &window[1];
        for j in *j0..=*j1 {
            let t = (j - j0) as f32 / (j1 - j0).max(1) as f32;
            for i in 0..nc {
                horizon_values[j * nc + i] = lerp(l0[i], l1[i], t);
            }
        }
    }

    let count = nr * nc;
    let mut colors = Vec::with_capacity(count);
    let mut tangents = Vec::with_capacity(count);
    let mut uvs = Vec::with_capacity(count);
    let mut uv_bs = Vec::with_capacity(count);
    let mut out_positions = Vec::with_capacity(count);
    let mut out_normals = Vec::with_capacity(count);
    for (j, row) in rows.iter().enumerate() {
        let biome = terrain.biome_at(row.z);
        for i in 0..nc {
            let v = (j + 1) * nc + i;
            let p = positions[v];
            let ny = normals[v].y;
            out_positions.push(Vec3::new(p.x, p.y, p.z - z0));
            out_normals.push(normals[v]);
            let ground = ground_material(world, p.x, row.z, p.y, ny, columns[i], biome);
            colors.push([
                ground.color[0],
                ground.color[1],
                ground.color[2],
                ground.extra[0],
            ]);
            tangents.push(ground.weights);
            uvs.push([
                ground.field[0] + 2.0 * ground.field[1],
                horizon_values[j * nc + i],
            ]);
            uv_bs.push([ground.extra[1], ground.extra[2]]);
        }
    }

    let mut indices = Vec::with_capacity((nr - 1) * (nc - 1) * 6);
    for j in 0..nr - 1 {
        let face = rows[j + 1].portal_pair;
        for i in 0..nc - 1 {
            if face && columns[i] > -PORTAL_HALF_W - 0.01 && columns[i + 1] < PORTAL_HALF_W + 0.01 {
                continue;
            }
            let a = (j * nc + i) as u32;
            let (near, far, next) = (a, a + nc as u32, a + 1);
            indices.extend_from_slice(&[near, far, far + 1, near, far + 1, next]);
        }
    }
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        VertexAttributeValues::Float32x3(out_positions.iter().map(Vec3::to_array).collect()),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        VertexAttributeValues::Float32x3(out_normals.iter().map(Vec3::to_array).collect()),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, VertexAttributeValues::Float32x2(uvs));
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_1,
        VertexAttributeValues::Float32x2(uv_bs),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_TANGENT,
        VertexAttributeValues::Float32x4(tangents),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        VertexAttributeValues::Float32x4(colors),
    );
    mesh.insert_indices(Indices::U32(indices));
    let horizon = Horizon {
        rows: rows.iter().map(|row| row.z).collect(),
        values: horizon_values,
    };
    (mesh, horizon)
}

fn add_track(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let ballast = lin(0x4a4038);
    let sleeper = lin(0x3a2a1c);
    let rail = lin(0x8d8b84);
    let step = 4.0;
    let mut z = z0;
    while z < z1 {
        let za = z;
        let zb = (z + step).min(z1);
        let fa = world.track.frame_at(world.track.s_of_z_at(za));
        let fb = world.track.frame_at(world.track.s_of_z_at(zb));
        let pa = |d: f32, dy: f32| Vec3::new(fa.x + fa.sx * d, fa.y + dy, fa.z + fa.sz * d);
        let pb = |d: f32, dy: f32| Vec3::new(fb.x + fb.sx * d, fb.y + dy, fb.z + fb.sz * d);
        let c = ballast;
        mb.quad(
            pa(-3.4, -0.55),
            pb(-3.4, -0.55),
            pb(-2.1, -0.22),
            pa(-2.1, -0.22),
            c,
        );
        mb.quad(
            pa(-2.1, -0.22),
            pb(-2.1, -0.22),
            pb(2.1, -0.22),
            pa(2.1, -0.22),
            c,
        );
        mb.quad(
            pa(2.1, -0.22),
            pb(2.1, -0.22),
            pb(3.4, -0.55),
            pa(3.4, -0.55),
            c,
        );
        for side in [-1.0f32, 1.0] {
            let d = side * RAIL_CENTRE;
            let hw = RAIL_HEAD_W / 2.0;
            mb.quad(
                pa(d - hw, 0.0),
                pb(d - hw, 0.0),
                pb(d + hw, 0.0),
                pa(d + hw, 0.0),
                rail,
            );
            mb.quad(
                pa(d - hw, -0.17),
                pa(d - hw, 0.0),
                pb(d - hw, 0.0),
                pb(d - hw, -0.17),
                rail,
            );
            mb.quad(
                pa(d + hw, 0.0),
                pa(d + hw, -0.17),
                pb(d + hw, -0.17),
                pb(d + hw, 0.0),
                rail,
            );
        }
        z = zb;
    }

    let mut z = z0;
    while z < z1 {
        let f = world.track.frame_at(world.track.s_of_z_at(z));
        let rot = Quat::from_rotation_y(f.heading);
        let center = Vec3::new(f.x, f.y - 0.23, f.z);
        mb.add_box_rot(center, Vec3::new(1.32, 0.06, 0.12), rot, sleeper);
        z += 0.68;
    }
}

fn add_lineside(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let wood = lin(0x3b2a1d);
    let first = (z0 / POLE_SPACING).floor() as i32 - 1;
    let last = (z1 / POLE_SPACING).ceil() as i32 + 1;
    for k in first..=last {
        let z = k as f32 * POLE_SPACING + (hash_float(k, 301, 0) - 0.5) * 4.0;
        if z < z0 - 4.0 || z > z1 + 4.0 {
            continue;
        }
        // The reference clears the telegraph line from the composed opening.
        if z > 1640.0 && z < 2160.0 {
            continue;
        }
        let x = world.track.x_at(z) - 5.0;
        let ground = world.terrain.height(x, z, false);
        let top = ground + 6.4;
        mb.add_cylinder(
            Vec3::new(x, (ground + top) / 2.0, z),
            0.11,
            (top - ground) / 2.0,
            Vec3::Y,
            6,
            wood,
        );
        mb.add_box(
            Vec3::new(x, top - 0.35, z),
            Vec3::new(0.55, 0.05, 0.05),
            wood,
        );
        mb.add_box(
            Vec3::new(x - 0.45, top - 0.55, z),
            Vec3::new(0.05, 0.14, 0.05),
            wood,
        );
        mb.add_box(
            Vec3::new(x + 0.45, top - 0.55, z),
            Vec3::new(0.05, 0.14, 0.05),
            wood,
        );
    }
}

fn cell_uv(cell: usize, cols: usize, rows: usize) -> [Vec2; 4] {
    let col = cell % cols;
    let row = cell / cols;
    let u0 = col as f32 / cols as f32;
    let u1 = (col + 1) as f32 / cols as f32;
    let v0 = row as f32 / rows as f32;
    let v1 = (row + 1) as f32 / rows as f32;
    // The atlas is stored top-left; the quad is built bottom-left first.
    [
        Vec2::new(u0, v1),
        Vec2::new(u1, v1),
        Vec2::new(u1, v0),
        Vec2::new(u0, v0),
    ]
}

fn add_tree(
    opaque: &mut MeshBuilder,
    leaves: &mut MeshBuilder,
    kind: u8,
    base: Vec3,
    scale: f32,
    tint: f32,
    near: bool,
) {
    if near {
        add_tree_near(opaque, leaves, kind, base, scale, tint);
    } else {
        add_tree_far(opaque, leaves, kind, base, scale, tint);
    }
}

/// A clustered crown for trees close enough to the line to show their shape:
/// several overlapping leaf cards on a short trunk instead of one flat cutout.
fn add_tree_near(
    opaque: &mut MeshBuilder,
    leaves: &mut MeshBuilder,
    kind: u8,
    base: Vec3,
    scale: f32,
    tint: f32,
) {
    let trunk = lin(0x4a3522);
    let autumn = kind == 2 && tint > 0.84;
    let c = if autumn {
        [2.1, 0.86, 0.30]
    } else {
        let v = 0.82 + 0.3 * tint;
        [v * (0.82 + 0.32 * tint), v, v * (0.78 + 0.2 * (1.0 - tint))]
    };
    let cell = match kind {
        0 => {
            if tint < 0.5 {
                3
            } else {
                4
            }
        }
        1 => {
            if tint < 0.5 {
                5
            } else {
                6
            }
        }
        2 => {
            if tint < 0.34 {
                0
            } else if tint < 0.67 {
                1
            } else {
                2
            }
        }
        3 => {
            if tint < 0.5 {
                9
            } else {
                8
            }
        }
        _ => 11,
    };
    let trunk_h = match kind {
        0 | 1 => 2.2,
        2 => 3.2,
        3 => 4.2,
        _ => 0.6,
    } * scale;
    opaque.add_cylinder(
        base + Vec3::Y * trunk_h * 0.5,
        0.17 * scale,
        trunk_h * 0.5,
        Vec3::Y,
        6,
        trunk,
    );

    // (height above base, card width, card height), in metres before scale.
    let tiers: &[(f32, f32, f32)] = match kind {
        0 | 1 => &[
            (2.2, 5.4, 3.2),
            (4.0, 4.8, 3.0),
            (5.8, 3.9, 2.7),
            (7.4, 3.0, 2.4),
            (8.9, 2.2, 2.0),
        ],
        2 => &[
            (5.0, 4.8, 3.8),
            (4.3, 4.0, 3.2),
            (4.1, 3.8, 3.0),
            (6.2, 3.4, 2.8),
        ],
        3 => &[(4.2, 3.2, 4.2), (6.6, 2.8, 3.8), (9.0, 2.2, 3.2)],
        _ => &[(1.2, 3.4, 2.4), (2.0, 2.8, 2.0)],
    };
    let clusters: &[(f32, f32)] = match kind {
        2 => &[(0.0, 0.0), (2.1, 0.7), (-1.8, -1.0), (0.5, 1.0)],
        3 => &[(0.0, 0.0), (0.7, 0.4), (-0.6, -0.5)],
        _ => &[(0.0, 0.0)],
    };
    let uv = cell_uv(cell, 4, 4);
    for (i, &(y, w, h)) in tiers.iter().enumerate() {
        let (ox, oz) = clusters
            .get(i.min(clusters.len() - 1))
            .copied()
            .unwrap_or((0.0, 0.0));
        let centre = base + Vec3::new(ox * scale, y * scale, oz * scale);
        let width = w * scale;
        let height = h * scale;
        let shade = [1.0f32, 0.93, 1.06, 0.88][i % 4];
        let card = [c[0] * shade, c[1] * shade, c[2] * shade];
        let angles: &[f32] = if kind <= 1 || kind == 3 {
            &[0.0f32, std::f32::consts::FRAC_PI_2]
        } else {
            &[
                0.0f32,
                std::f32::consts::FRAC_PI_3,
                2.0 * std::f32::consts::FRAC_PI_3,
            ]
        };
        for &angle in angles {
            let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
            let a = centre - dir * (width * 0.5) - Vec3::Y * (height * 0.5);
            let b = centre + dir * (width * 0.5) - Vec3::Y * (height * 0.5);
            let cc = centre + dir * (width * 0.5) + Vec3::Y * (height * 0.5);
            let d = centre - dir * (width * 0.5) + Vec3::Y * (height * 0.5);
            let normal = Vec3::new(-dir.z, 0.12, dir.x).normalize();
            leaves.quad_uv(a, b, cc, d, normal, card, uv);
        }
    }
}

/// The distant cutout: trunk plus three crossed crown cards, cheap to stream.
fn add_tree_far(
    opaque: &mut MeshBuilder,
    leaves: &mut MeshBuilder,
    kind: u8,
    base: Vec3,
    scale: f32,
    tint: f32,
) {
    let trunk = lin(0x4a3522);
    let trunk_h = if kind <= 1 { 2.4 } else { 2.0 } * scale;
    opaque.add_cylinder(
        base + Vec3::Y * trunk_h * 0.5,
        0.16 * scale,
        trunk_h * 0.5,
        Vec3::Y,
        6,
        trunk,
    );
    let (cell, width, height, centre) = match kind {
        0 => (if tint < 0.5 { 3 } else { 4 }, 6.0, 9.6, 5.0),
        1 => (if tint < 0.5 { 5 } else { 6 }, 5.6, 10.2, 5.3),
        2 => (
            if tint < 0.34 {
                0
            } else if tint < 0.67 {
                1
            } else {
                2
            },
            8.2,
            7.8,
            6.0,
        ),
        3 => (if tint < 0.5 { 9 } else { 8 }, 4.8, 10.0, 6.5),
        _ => (11, 4.2, 3.2, 1.6),
    };
    let width = width * (0.9 + 0.22 * tint);
    let height = height * (0.92 + 0.18 * (1.0 - tint));
    let uv = cell_uv(cell, 4, 4);
    let autumn = kind == 2 && tint > 0.84;
    let c = if autumn {
        [2.1, 0.86, 0.30]
    } else {
        let v = 0.82 + 0.3 * tint;
        [v * (0.82 + 0.32 * tint), v, v * (0.78 + 0.2 * (1.0 - tint))]
    };
    for (i, angle) in [
        0.0f32,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::FRAC_PI_4,
    ]
    .into_iter()
    .enumerate()
    {
        let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
        let a = base + dir * (-width * 0.5) + Vec3::Y * (centre - height * 0.5);
        let b = base + dir * (width * 0.5) + Vec3::Y * (centre - height * 0.5);
        let cc = base + dir * (width * 0.5) + Vec3::Y * (centre + height * 0.5);
        let d = base + dir * (-width * 0.5) + Vec3::Y * (centre + height * 0.5);
        let shade = if i == 2 { 0.82 } else { 1.0 };
        let card = [c[0] * shade, c[1] * shade, c[2] * shade];
        let normal = Vec3::new(-dir.z, 0.12, dir.x).normalize();
        leaves.quad_uv(a, b, cc, d, normal, card, uv);
    }
}

/// Where the instanced rings end, crossed strips of standing crop take over:
/// quarter cells of the atlas's wheat and grass cards, to the horizon of the
/// ground strip.
const FAR_COVER_FROM: f32 = 150.0;

fn add_cover(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let mut z = z0;
    while z < z1 {
        let mut d = -190.0f32;
        while d < 190.0 {
            if d.abs() >= FAR_COVER_FROM {
                let x = world.track.x_at(z) + d;
                let field = world.terrain.field_at(x, z);
                let level = world.terrain.water_level_at(x, z);
                let h = world.terrain.height(x, z, true);
                if level.map(|l| h < l + 0.3).unwrap_or(false) {
                    d += 3.2;
                    continue;
                }
                let jitter = hash_float((x * 11.0) as i32, (z * 11.0) as i32, 41);
                if jitter < 0.08 {
                    d += 3.2;
                    continue;
                }
                let bj = hash_float((x * 13.0) as i32, (z * 13.0) as i32, 43);
                let angle =
                    hash_float((x * 5.0) as i32, (z * 5.0) as i32, 42) * std::f32::consts::PI;
                // The wheat strip is the atlas's third row, the grass strip its fourth.
                let cell = (hash_float((x * 7.0) as i32, (z * 7.0) as i32, 47) * 4.0) as usize;
                let cell = cell.min(3) as f32;
                let inset = 0.004;
                let (v0, v1, width, height) = match field.kind {
                    0 => (0.5 + inset, 0.75 - inset, 2.8, 1.2),
                    2 => (0.5 + inset, 0.75 - inset, 2.4, 0.5),
                    _ => (0.75 + inset, 1.0 - inset, 2.2, 0.7),
                };
                let height = height * (0.8 + 0.4 * bj);
                let wheat_a = lin(0xc49a44);
                let wheat_b = lin(0xe0c070);
                let grass_a = lin(0x566a26);
                let grass_b = lin(0x758032);
                let color = match field.kind {
                    0 => crate::core::mix3(wheat_a, wheat_b, field.tint),
                    2 => crate::core::mix3(wheat_a, grass_b, field.tint * 0.7),
                    1 | 4 | 5 => crate::core::mix3(grass_a, grass_b, field.tint),
                    _ => grass_a,
                };
                let color = [color[0] * 1.1, color[1] * 1.1, color[2] * 1.1];
                let base = Vec3::new(x, h, z);
                let uv = [
                    Vec2::new(cell * 0.25 + inset, v1),
                    Vec2::new((cell + 1.0) * 0.25 - inset, v1),
                    Vec2::new((cell + 1.0) * 0.25 - inset, v0),
                    Vec2::new(cell * 0.25 + inset, v0),
                ];
                for cross in [0.0f32, std::f32::consts::FRAC_PI_2] {
                    let dir = Vec3::new((angle + cross).cos(), 0.0, (angle + cross).sin());
                    let a = base - dir * (width * 0.5);
                    let b = base + dir * (width * 0.5);
                    let c = base + Vec3::Y * height + dir * (width * 0.5);
                    let d = base + Vec3::Y * height - dir * (width * 0.5);
                    mb.quad_uv(a, b, c, d, Vec3::Y, color, uv);
                }
            }
            d += if d.abs() > 96.0 { 5.5 } else { 3.2 };
        }
        z += 2.6;
    }
}

fn add_trees(opaque: &mut MeshBuilder, leaves: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    // Jittered bands, coarser away from the line, as in the upstream world: the
    // sparse 50 m grid left the country almost bare next to its dense woods.
    const BANDS: &[(f32, f32, f32)] =
        &[(7.0, 240.0, 1.0), (14.0, 640.0, 1.25), (24.0, 1500.0, 1.5)];
    for (bi, &(step, max_d, boost)) in BANDS.iter().enumerate() {
        let min_d = if bi == 0 { 0.0 } else { BANDS[bi - 1].1 };
        for sign in [-1.0f32, 1.0] {
            let mut z = z0 - step;
            let mut iz = 0i32;
            while z < z1 + step {
                let zj = z + (0.1 + 0.8 * hash_float(iz, bi as i32, 31 + sign as i32)) * step;
                let mut d = min_d;
                let mut id = 0i32;
                while d < max_d {
                    let dj = (d + (0.1 + 0.8 * hash_float(id, bi as i32, 37 + sign as i32)) * step)
                        * sign;
                    let x = world.track.x_at(zj) + dj;
                    let h = terrain.height(x, zj, false);
                    let slope = (terrain.height(x + step * 0.5, zj, false)
                        - terrain.height(x - step * 0.5, zj, false))
                        / step;
                    let biome = terrain.biome_at(zj);
                    let f = terrain.forest_at(x, zj, h, slope, dj, biome);
                    let roll = hash_float(iz, id, 23 + bi as i32 + sign as i32);
                    if roll < f * boost && dj.abs() > 14.0 {
                        let kind = if biome.pine > 0.55 || biome.tunnel > 0.45 {
                            if hash_float(iz, id, 24) < 0.55 { 0 } else { 1 }
                        } else if hash_float(iz, id, 25) < 0.32 {
                            2
                        } else if hash_float(iz, id, 26) < 0.24 {
                            3
                        } else if hash_float(iz, id, 27) < 0.28 {
                            4
                        } else {
                            2
                        };
                        let scale = 0.7 + hash_float(iz, id, 28) * 1.3;
                        add_tree(
                            opaque,
                            leaves,
                            kind,
                            Vec3::new(x, h, zj),
                            scale,
                            hash_float(iz, id, 29),
                            dj.abs() > 60.0 && dj.abs() < 340.0,
                        );
                    }
                    d += step;
                    id += 1;
                }
                z += step;
                iz += 1;
            }
        }
    }

    // The opening's composed tree line along the lane, from the reference.
    const OPENING: &[(f32, f32, u8, f32)] = &[
        (1649.0, 25.8, 3, 0.5),
        (1652.5, 27.4, 3, 0.38),
        (1681.0, 25.0, 2, 0.62),
        (1706.0, 24.4, 3, 0.7),
        (1709.5, 26.8, 3, 0.46),
        (1724.0, 15.5, 3, 0.42),
        (1731.0, 24.6, 3, 0.97),
        (1736.0, 26.4, 3, 0.56),
        (1740.0, 23.6, 3, 0.55),
        (1749.0, 24.4, 3, 0.9),
        (1759.0, 25.8, 3, 0.5),
        (1774.0, 24.6, 3, 0.9),
        (1789.0, 24.6, 3, 0.62),
        (1798.0, 26.0, 3, 0.9),
        (1815.0, 24.2, 3, 0.95),
        (1837.0, 26.4, 2, 0.55),
        (1850.0, 24.4, 3, 0.86),
        (1856.0, 26.2, 3, 0.58),
        (1866.0, 24.6, 3, 0.94),
        (1886.0, 25.6, 2, 0.66),
        (1907.0, 24.5, 3, 0.88),
        (1924.0, 26.3, 3, 0.52),
        (1928.0, 24.7, 3, 0.72),
        (1957.0, 26.8, 2, 0.72),
        (1975.0, 24.4, 3, 0.78),
        (1979.0, 26.1, 3, 0.56),
        (2006.0, 25.0, 3, 0.64),
        (2031.0, 26.5, 2, 0.6),
        (2050.0, 24.6, 3, 0.74),
        (2054.0, 25.9, 3, 0.5),
        (1668.0, 61.5, 2, 0.6),
        (1717.0, 62.0, 2, 0.5),
        (1760.0, 60.9, 2, 0.72),
        (1842.0, 62.4, 2, 0.52),
        (1926.0, 61.2, 2, 0.66),
        (2014.0, 61.8, 2, 0.58),
    ];
    for (z, d, kind, scale) in OPENING {
        if *z < z0 || *z > z1 {
            continue;
        }
        let x = world.track.x_at(*z) + d;
        let h = world.terrain.height(x, *z, true);
        add_tree(
            opaque,
            leaves,
            *kind,
            Vec3::new(x, h, *z),
            *scale,
            0.4,
            true,
        );
    }

    // Keep the opening's crop clear of stray saplings.
    if z1 > OPENING_STRETCH.z0 && z0 < OPENING_STRETCH.z1 {
        let _ = smoothstep(OPENING_STRETCH.z0, OPENING_STRETCH.z1, z0);
    }
}

fn add_bridges(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let stone = lin(0x8a7a63);
    let iron = lin(0x3a3d3c);
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if !matches!(
            feature.segment.kind,
            SegmentType::Viaduct | SegmentType::River
        ) {
            continue;
        }
        let (a, b) = terrain.bridge_span(&feature);
        if b < z0 || a > z1 {
            continue;
        }
        let viaduct = feature.segment.kind == SegmentType::Viaduct;
        let from = a.max(z0);
        let to = b.min(z1);
        let mut z = from;
        while z < to {
            let zb = (z + 4.0).min(to);
            let fa = world.track.frame_at(world.track.s_of_z_at(z));
            let fb = world.track.frame_at(world.track.s_of_z_at(zb));
            let color = if viaduct { stone } else { iron };
            let half = if viaduct { 2.15 } else { 2.6 };
            let pa = |d: f32, dy: f32| Vec3::new(fa.x + fa.sx * d, fa.y + dy, fa.z + fa.sz * d);
            let pb = |d: f32, dy: f32| Vec3::new(fb.x + fb.sx * d, fb.y + dy, fb.z + fb.sz * d);
            mb.quad(
                pa(-half, -0.3),
                pb(-half, -0.3),
                pb(half, -0.3),
                pa(half, -0.3),
                color,
            );
            mb.quad(
                pa(-half, -1.4),
                pa(-half, -0.3),
                pb(-half, -0.3),
                pb(-half, -1.4),
                color,
            );
            mb.quad(
                pa(half, -0.3),
                pa(half, -1.4),
                pb(half, -1.4),
                pb(half, -0.3),
                color,
            );
            for side in [-1.0f32, 1.0] {
                let d = side * (half - 0.25);
                mb.quad(
                    pa(d - 0.2, -0.3),
                    pa(d + 0.2, -0.3),
                    pb(d + 0.2, -0.3),
                    pb(d - 0.2, -0.3),
                    stone,
                );
                mb.quad(
                    pa(d - 0.2, 0.65),
                    pa(d + 0.2, 0.65),
                    pb(d + 0.2, 0.65),
                    pb(d - 0.2, 0.65),
                    stone,
                );
                mb.quad(
                    pa(d - 0.2, -0.3),
                    pa(d - 0.2, 0.65),
                    pb(d - 0.2, 0.65),
                    pb(d - 0.2, -0.3),
                    stone,
                );
                mb.quad(
                    pa(d + 0.2, 0.65),
                    pa(d + 0.2, -0.3),
                    pb(d + 0.2, -0.3),
                    pb(d + 0.2, 0.65),
                    stone,
                );
            }
            z = zb;
        }
        if viaduct {
            let level = feature.valley.as_ref().map(|v| v.level).unwrap_or(-1.0e9);
            add_viaduct(mb, world, a, b, z0, z1, level);
        }
    }
}

/// The masonry viaduct: a continuous deck on tapered piers with semicircular
/// arches, spandrel walls and a soffit, following the curve of the line.
fn add_viaduct(
    mb: &mut MeshBuilder,
    world: &World,
    a: f32,
    b: f32,
    z0: f32,
    z1: f32,
    valley_level: f32,
) {
    let terrain = &world.terrain;
    let track = &world.track;
    let stone = lin(0xd8c6a8);
    let stone_dark = lin(0xa08d74);
    let stone_soot = lin(0x746452);
    let s_a = track.s_of_z_at(a);
    let s_b = track.s_of_z_at(b);
    let length = s_b - s_a;
    let bays = ((length / 21.4).round() as usize).max(3);
    let bay = length / bays as f32;
    let half = 3.55f32;
    let pier_t = 3.5f32;
    let radius = (bay - pier_t) * 0.5;
    let deck_bottom = -1.35f32;
    let parapet = 0.85f32;

    let deck_y_at = |s: f32| {
        let f = track.frame_at(s);
        f.y
    };
    let bay_frame = |s: f32| track.frame_at(s);

    // Piers first, then the arch walls that spring from them.
    for i in 0..=bays {
        let s = s_a + i as f32 * bay;
        let f = bay_frame(s);
        let z = f.z;
        if z < z0 - 30.0 || z > z1 + 30.0 {
            continue;
        }
        let deck = deck_y_at(s);
        let spring = deck - 2.55 - radius;
        let ground = terrain
            .height(f.x - f.sx * half, z, false)
            .min(terrain.height(f.x + f.sx * half, z, false))
            .min(terrain.height(f.x, z, false));
        let bottom = (ground - 2.2).min(spring - 2.5);
        if spring <= bottom {
            continue;
        }
        let batter = (spring - bottom) / 25.0;
        // Every fifth pier is a buttress pier, broader and stepped, carried
        // up past the parapet into a refuge.
        let king = i % 5 == 2;
        let broad = if king { 1.42 } else { 1.0 };
        let half_s = (pier_t * 0.5 + batter) * broad;
        let half_d = half + batter * 1.1 + if king { 0.35 } else { 0.0 };
        let top_half_s = pier_t * 0.5 * broad;
        let top_half_d = half + 0.1 + if king { 0.3 } else { 0.0 };
        let top = spring;
        let tone = 0.88 + hash_float(i as i32, 3, 71) * 0.22;
        let color = [
            stone_dark[0] * tone,
            stone_dark[1] * tone,
            stone_dark[2] * tone,
        ];
        // Four tapered corner posts make a battered shaft without a new mesh primitive.
        let p = |sgn_s: f32, sgn_d: f32, y: f32, half_s: f32, half_d: f32| {
            let g = bay_frame(s + sgn_s * half_s);
            Vec3::new(g.x + g.sx * sgn_d * half_d, y, g.z + g.sz * sgn_d * half_d)
        };
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        for k in 0..4 {
            let (s0, d0) = corners[k];
            let (s1, d1) = corners[(k + 1) % 4];
            let a0 = p(s0, d0, bottom, half_s, half_d);
            let a1 = p(s1, d1, bottom, half_s, half_d);
            let b0 = p(s0, d0, top, top_half_s, top_half_d);
            let b1 = p(s1, d1, top, top_half_s, top_half_d);
            mb.quad(a0, a1, b1, b0, color);
        }

        let point = |ss: f32, dd: f32, y: f32| {
            let g = bay_frame(ss);
            Vec3::new(g.x + g.sx * dd, y, g.z + g.sz * dd)
        };
        // Pilaster strips up both river faces give the shaft its vertical grain.
        for side in [-1.0f32, 1.0] {
            let strip = if king { 0.95 } else { 0.55 };
            let proud = if king { 0.34 } else { 0.17 };
            let db = side * (half_d + proud);
            let dt = side * (top_half_d + proud * 0.7);
            let fb = side * half_d;
            let ft = side * top_half_d;
            let sb = s - strip * 0.5;
            let se = s + strip * 0.5;
            let stb = s - strip * 0.4;
            let ste = s + strip * 0.4;
            mb.quad(
                point(sb, db, bottom),
                point(se, db, bottom),
                point(ste, dt, top),
                point(stb, dt, top),
                color,
            );
            mb.quad(
                point(sb, fb, bottom),
                point(sb, db, bottom),
                point(stb, dt, top),
                point(stb, ft, top),
                color,
            );
            mb.quad(
                point(se, db, bottom),
                point(se, fb, bottom),
                point(ste, ft, top),
                point(ste, dt, top),
                color,
            );
            mb.quad(
                point(stb, dt, top),
                point(ste, dt, top),
                point(ste, ft, top),
                point(stb, ft, top),
                stone_dark,
            );
        }

        // Cutwaters on piers that stand near the valley floor: a pointed nose
        // on each end, from the footing to just under the arch springing.
        if ground < valley_level + 6.0 {
            let y_top = spring - 0.45;
            if y_top > bottom {
                for side in [-1.0f32, 1.0] {
                    let face = side * top_half_d;
                    let nose = side * (top_half_d + 1.65);
                    let left = s - top_half_s;
                    let right = s + top_half_s;
                    mb.quad(
                        point(left, face, bottom),
                        point(s, nose, bottom),
                        point(s, nose, y_top),
                        point(left, face, y_top),
                        stone,
                    );
                    mb.quad(
                        point(s, nose, bottom),
                        point(right, face, bottom),
                        point(right, face, y_top),
                        point(s, nose, y_top),
                        stone,
                    );
                    mb.triangle(
                        point(left, face, y_top),
                        point(right, face, y_top),
                        point(s, nose, y_top),
                        stone,
                    );
                }
            }
        }

        // Impost course where the arch springs from the pier.
        mb.add_box_rot(
            point(s, 0.0, spring - 0.18),
            Vec3::new(top_half_d + 0.22, 0.20, top_half_s + 0.22),
            Quat::from_rotation_y(f.heading),
            stone_dark,
        );

        // The king pier carries a refuge bay through the parapet.
        if king {
            let heading = f.heading;
            for side in [-1.0f32, 1.0] {
                let centre = point(s, side * (half + 0.92), parapet + 0.20);
                mb.add_box_rot(
                    centre,
                    Vec3::new(0.45, 0.60, 1.10),
                    Quat::from_rotation_y(heading),
                    stone,
                );
                let inset = [
                    point(s - 0.68, side * (half + 1.38), parapet - 0.22),
                    point(s + 0.68, side * (half + 1.38), parapet - 0.22),
                    point(s + 0.68, side * (half + 1.38), parapet + 0.58),
                    point(s - 0.68, side * (half + 1.38), parapet + 0.58),
                ];
                mb.quad(inset[0], inset[1], inset[2], inset[3], stone_soot);
            }
        }
    }

    // Arch spandrels, rings and soffits, one bay at a time.
    for i in 0..bays {
        let s0 = s_a + i as f32 * bay;
        let s1 = s0 + bay;
        let mid_s = (s0 + s1) * 0.5;
        let mid = bay_frame(mid_s);
        if mid.z < z0 - 60.0 || mid.z > z1 + 60.0 {
            continue;
        }
        let deck = deck_y_at(mid_s);
        let crown = deck - 2.55;
        let spring = crown - radius;
        let steps = 26;
        let mut prev: Option<[(Vec3, Vec3, Vec3, Vec3); 4]> = None;
        for k in 0..=steps {
            let u = k as f32 / steps as f32;
            let s = s0 + (s1 - s0) * u;
            let f = bay_frame(s);
            let ds = s - mid_s;
            let arch = spring + (radius * radius - ds * ds).max(0.0).sqrt();
            let top = f.y + deck_bottom + 0.05;
            let arch = arch.min(top);
            let side = |d: f32, y: f32| Vec3::new(f.x + f.sx * d, y, f.z + f.sz * d);
            let entry = [
                (
                    side(-half, arch),
                    side(-half, top),
                    side(half, top),
                    side(half, arch),
                ),
                (
                    side(-half - 0.12, arch),
                    side(-half - 0.12, arch + 0.42),
                    side(-half, arch + 0.42),
                    side(-half, arch),
                ),
                (
                    side(half, arch),
                    side(half, arch + 0.42),
                    side(half + 0.12, arch + 0.42),
                    side(half + 0.12, arch),
                ),
                (
                    side(-half, arch - 0.06),
                    side(half, arch - 0.06),
                    side(half, arch),
                    side(-half, arch),
                ),
            ];
            if let Some(q) = prev {
                // Outer spandrel faces (the wall above the arch opening).
                mb.quad(q[0].0, q[0].1, entry[0].1, entry[0].0, stone);
                mb.quad(q[0].3, entry[0].3, entry[0].2, q[0].2, stone);
                // Voussoir rings: a proud band around the opening on each face.
                mb.quad(q[1].0, q[1].1, entry[1].1, entry[1].0, stone_dark);
                mb.quad(q[1].3, entry[1].3, entry[1].2, q[1].2, stone_dark);
                mb.quad(q[2].0, q[2].1, entry[2].1, entry[2].0, stone_dark);
                mb.quad(q[2].3, entry[2].3, entry[2].2, q[2].2, stone_dark);
                // Soffit under the arch.
                mb.quad(q[3].0, q[3].1, entry[3].1, entry[3].0, stone_soot);
            }
            prev = Some(entry);
        }
    }

    // Continuous deck, parapets and coping, sampled along the line.
    let step = 6.0;
    let from = a.max(z0 - 20.0);
    let to = b.min(z1 + 20.0);
    let mut z = from;
    while z < to {
        let zb = (z + step).min(to);
        let fa = bay_frame(track.s_of_z_at(z));
        let fb = bay_frame(track.s_of_z_at(zb));
        let pa = |d: f32, y: f32| Vec3::new(fa.x + fa.sx * d, fa.y + y, fa.z + fa.sz * d);
        let pb = |d: f32, y: f32| Vec3::new(fb.x + fb.sx * d, fb.y + y, fb.z + fb.sz * d);
        let top = deck_bottom + 0.05;
        // deck underside and outer faces
        mb.quad(
            pa(-half, top),
            pa(half, top),
            pb(half, top),
            pb(-half, top),
            stone_dark,
        );
        for side in [-1.0f32, 1.0] {
            mb.quad(
                pa(side * half, top),
                pa(side * half, top - 0.55),
                pb(side * half, top - 0.55),
                pb(side * half, top),
                stone,
            );
            mb.quad(
                pa(side * (half + 0.35), -0.25),
                pa(side * (half + 0.35), parapet),
                pb(side * (half + 0.35), parapet),
                pb(side * (half + 0.35), -0.25),
                stone,
            );
            mb.quad(
                pa(side * half, parapet),
                pa(side * (half + 0.35), parapet),
                pb(side * (half + 0.35), parapet),
                pb(side * half, parapet),
                stone_dark,
            );
            // Corbelled course under the parapet, then its individual blocks.
            let course_out = side * (half + 0.58);
            mb.quad(
                pa(side * half, parapet - 0.34),
                pa(course_out, parapet - 0.34),
                pb(course_out, parapet - 0.34),
                pb(side * half, parapet - 0.34),
                stone_dark,
            );
            mb.quad(
                pa(course_out, parapet - 0.34),
                pa(course_out, parapet - 0.04),
                pb(course_out, parapet - 0.04),
                pb(course_out, parapet - 0.34),
                stone,
            );
            mb.quad(
                pa(side * half, parapet - 0.04),
                pa(course_out, parapet - 0.04),
                pb(course_out, parapet - 0.04),
                pb(side * half, parapet - 0.04),
                stone_dark,
            );
            let corbels = 4;
            for k in 0..corbels {
                let zc = z + (k as f32 + 0.5) * (zb - z) / corbels as f32;
                let fc = bay_frame(track.s_of_z_at(zc));
                let centre = Vec3::new(
                    fc.x + fc.sx * side * (half + 0.42),
                    fc.y + parapet - 0.42,
                    fc.z + fc.sz * side * (half + 0.42),
                );
                mb.add_box_rot(
                    centre,
                    Vec3::new(0.26, 0.28, 0.22),
                    Quat::from_rotation_y(fc.heading),
                    stone_dark,
                );
            }
        }
        z = zb;
    }

    // Abutments where the masonry meets the hillsides.
    for (end_s, dir) in [(s_a, -1.0f32), (s_b, 1.0)] {
        let f = bay_frame(end_s + dir * 2.0);
        if f.z < z0 - 30.0 || f.z > z1 + 30.0 {
            continue;
        }
        let ground = terrain.height(f.x, f.z, false) - 1.5;
        let top = f.y - 0.35;
        if top > ground {
            mb.add_box_rot(
                Vec3::new(f.x, (ground + top) * 0.5, f.z),
                Vec3::new(half + 0.9, (top - ground) * 0.5, 3.0),
                Quat::from_rotation_y(f.heading),
                stone,
            );
        }
    }
}

fn add_tunnels(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let brick = lin(0x3b2b24);
    let stone = lin(0x877763);
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if feature.segment.kind != SegmentType::Tunnel {
            continue;
        }
        let (a, b) = terrain.tunnel_span(&feature);
        if b < z0 || a > z1 {
            continue;
        }
        let from = a.max(z0);
        let to = b.min(z1);
        let section = |z: f32| -> Vec<Vec3> {
            let f = world.track.frame_at(world.track.s_of_z_at(z));
            let mut points = Vec::with_capacity(24);
            points.push(Vec3::new(
                f.x - f.sx * TUNNEL_HALF_W,
                f.y - 0.3,
                f.z - f.sz * TUNNEL_HALF_W,
            ));
            points.push(Vec3::new(
                f.x - f.sx * TUNNEL_HALF_W,
                f.y + TUNNEL_SPRING,
                f.z - f.sz * TUNNEL_HALF_W,
            ));
            for i in 0..=20 {
                let theta = std::f32::consts::PI * (1.0 - i as f32 / 20.0);
                let d = theta.cos() * TUNNEL_HALF_W;
                let dy = TUNNEL_SPRING + theta.sin() * TUNNEL_HALF_W;
                points.push(Vec3::new(f.x + f.sx * d, f.y + dy, f.z + f.sz * d));
            }
            points.push(Vec3::new(
                f.x + f.sx * TUNNEL_HALF_W,
                f.y - 0.3,
                f.z + f.sz * TUNNEL_HALF_W,
            ));
            points
        };
        let mut z = from;
        let mut previous = section(z);
        while z < to {
            let zb = (z + 4.0).min(to);
            let current = section(zb);
            for i in 0..previous.len() - 1 {
                let normal = (previous[i] - Vec3::new(world.track.x_at(z), world.track.y_at(z), z))
                    .normalize_or_zero();
                mb.quad_n(
                    previous[i],
                    previous[i + 1],
                    current[i + 1],
                    current[i],
                    normal,
                    brick,
                );
            }
            previous = current;
            z = zb;
        }
        // Stone portal facades at both mouths.
        for pz in [a, b] {
            if pz < z0 - 2.0 || pz > z1 + 2.0 {
                continue;
            }
            let f = world.track.frame_at(world.track.s_of_z_at(pz));
            let side = Vec3::new(f.sx, 0.0, f.sz);
            let rot = Quat::from_rotation_y(f.heading);
            let center = |d: f32, y: f32| Vec3::new(f.x + side.x * d, f.y + y, f.z + side.z * d);
            mb.add_box_rot(center(-7.2, 4.0), Vec3::new(2.2, 4.0, 0.7), rot, stone);
            mb.add_box_rot(center(7.2, 4.0), Vec3::new(2.2, 4.0, 0.7), rot, stone);
            mb.add_box_rot(center(0.0, 8.4), Vec3::new(9.2, 0.9, 0.7), rot, stone);
            for i in 0..12 {
                let theta = std::f32::consts::PI * i as f32 / 11.0;
                let d = theta.cos() * 5.1;
                let y = TUNNEL_SPRING + theta.sin() * 5.1;
                mb.add_box_rot(
                    center(d, y),
                    Vec3::new(0.75, 0.5, 0.72),
                    rot * Quat::from_rotation_z(theta),
                    stone,
                );
            }
        }
    }
}

fn add_towns(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let cream = lin(0xb8a98c);
    let brick = lin(0x8d5545);
    let roof = lin(0x3c3436);
    let timber = lin(0x4a3a2a);
    let stone = lin(0x8c806f);
    let dark = lin(0x2b2622);
    for feature in terrain.near((z0 + z1) / 2.0) {
        let Some(plan) = feature.town.as_ref() else {
            continue;
        };
        if plan.zc < z0 - 260.0 || plan.zc > z1 + 260.0 {
            continue;
        }
        let station = &plan.station;
        let platform_from = (station.zc - station.platform_len / 2.0).max(z0);
        let platform_to = (station.zc + station.platform_len / 2.0).min(z1);
        if platform_to > platform_from {
            let d = station.side * (station.platform_inner + station.platform_outer) / 2.0;
            let zc = (platform_from + platform_to) / 2.0;
            let f = world.track.frame_at(world.track.s_of_z_at(zc));
            let length = (platform_to - platform_from) / 2.0;
            mb.add_box_rot(
                Vec3::new(f.x + f.sx * d, f.y + 0.55, f.z + f.sz * d),
                Vec3::new(
                    (station.platform_outer - station.platform_inner) / 2.0,
                    0.55,
                    length,
                ),
                Quat::from_rotation_y(f.heading),
                stone,
            );
            // canopy posts along the platform
            let mut z = platform_from + 4.0;
            while z < platform_to {
                let f = world.track.frame_at(world.track.s_of_z_at(z));
                let p = Vec3::new(f.x + f.sx * d, f.y + 1.1, f.z + f.sz * d);
                mb.add_cylinder(p + Vec3::Y * 1.5, 0.07, 1.5, Vec3::Y, 5, dark);
                z += 15.5;
            }
        }
        let building_z = station.building_z;
        if building_z > z0 && building_z < z1 {
            let x = world.track.x_at(building_z) + station.building_d;
            let ground = terrain.height(x, building_z, false);
            mb.add_box(
                Vec3::new(x, ground + 3.2, building_z),
                Vec3::new(
                    station.building_length / 2.0,
                    2.8,
                    station.building_depth / 2.0,
                ),
                cream,
            );
            mb.add_roof(
                Vec3::new(x, ground + 6.0, building_z),
                station.building_length / 2.0 + 0.3,
                station.building_depth / 2.0 + 0.3,
                2.4,
                Quat::from_rotation_y(0.0),
                roof,
            );
            mb.add_box(
                Vec3::new(x, ground + 7.6, building_z),
                Vec3::new(0.45, 1.8, 0.45),
                brick,
            );
        }
        for (d, z, kind) in [
            (station.water_tower_d, station.water_tower_z, 0u8),
            (station.signal_box_d, station.signal_box_z, 1u8),
        ] {
            if z < z0 || z > z1 {
                continue;
            }
            let x = world.track.x_at(z) + d;
            let ground = terrain.height(x, z, false);
            if kind == 0 {
                mb.add_cylinder(Vec3::new(x, ground + 3.0, z), 0.3, 3.0, Vec3::Y, 6, timber);
                mb.add_cylinder(Vec3::new(x, ground + 6.5, z), 2.2, 2.2, Vec3::Y, 8, timber);
                mb.add_cone(Vec3::new(x, ground + 8.7, z), 2.4, 1.5, 8, roof);
            } else {
                mb.add_box(
                    Vec3::new(x, ground + 1.8, z),
                    Vec3::new(2.0, 1.8, 2.2),
                    brick,
                );
                mb.add_roof(
                    Vec3::new(x, ground + 3.6, z),
                    2.3,
                    2.4,
                    1.2,
                    Quat::IDENTITY,
                    roof,
                );
            }
        }
        for house in &plan.houses {
            if house.z < z0 || house.z > z1 {
                continue;
            }
            let x = world.track.x_at(house.z) + house.d;
            let ground = terrain.height(x, house.z, false);
            let wall = if house.variant % 3 == 0 {
                brick
            } else if house.variant % 3 == 1 {
                cream
            } else {
                stone
            };
            let w = 4.2 * house.scale;
            let l = 5.2 * house.scale;
            let h = 3.4 * house.scale;
            mb.add_box_rot(
                Vec3::new(x, ground + h / 2.0, house.z),
                Vec3::new(w, h / 2.0, l),
                Quat::from_rotation_y(house.yaw),
                wall,
            );
            mb.add_roof(
                Vec3::new(x, ground + h, house.z),
                w + 0.35,
                l + 0.35,
                2.2 * house.scale,
                Quat::from_rotation_y(house.yaw),
                roof,
            );
            mb.add_box_rot(
                Vec3::new(x + w * 0.45, ground + h + 1.8, house.z),
                Vec3::new(0.25, 0.7, 0.25),
                Quat::from_rotation_y(house.yaw),
                brick,
            );
        }
        if plan.church.z > z0 && plan.church.z < z1 {
            let x = world.track.x_at(plan.church.z) + plan.church.d;
            let ground = terrain.height(x, plan.church.z, false);
            mb.add_box_rot(
                Vec3::new(x, ground + 3.0, plan.church.z),
                Vec3::new(4.0, 3.0, 7.0),
                Quat::from_rotation_y(plan.church.yaw),
                stone,
            );
            mb.add_roof(
                Vec3::new(x, ground + 6.0, plan.church.z),
                4.3,
                7.3,
                2.6,
                Quat::from_rotation_y(plan.church.yaw),
                roof,
            );
            mb.add_box_rot(
                Vec3::new(x, ground + 6.0, plan.church.z + 8.0),
                Vec3::new(1.6, 6.0, 1.6),
                Quat::from_rotation_y(plan.church.yaw),
                stone,
            );
            mb.add_cone(
                Vec3::new(x, ground + 12.0, plan.church.z + 8.0),
                1.9,
                5.5,
                6,
                dark,
            );
        }
        for lamp in &plan.lamps {
            if lamp.z < z0 || lamp.z > z1 {
                continue;
            }
            let x = world.track.x_at(lamp.z) + lamp.d;
            let ground = terrain.height(x, lamp.z, false);
            mb.add_cylinder(
                Vec3::new(x, ground + 1.8, lamp.z),
                0.05,
                1.8,
                Vec3::Y,
                5,
                dark,
            );
            mb.add_box(
                Vec3::new(x, ground + 3.7, lamp.z),
                Vec3::new(0.18, 0.22, 0.18),
                lin(0xe8c98a),
            );
        }
    }
}

fn add_water(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let white = [1.0, 1.0, 1.0];
    let terrain = &world.terrain;
    for feature in terrain.near((z0 + z1) / 2.0) {
        if let Some(lake) = &feature.lake {
            if lake.cz < z0 || lake.cz > z1 {
                continue;
            }
            let center = Vec3::new(lake.cx, lake.level, lake.cz);
            let segments = 48;
            for i in 0..segments {
                let a0 = i as f32 / segments as f32 * std::f32::consts::TAU;
                let a1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
                let p0 = center + Vec3::new(a0.cos() * lake.rx, 0.0, a0.sin() * lake.rz);
                let p1 = center + Vec3::new(a1.cos() * lake.rx, 0.0, a1.sin() * lake.rz);
                mb.triangle_n(center, p1, p0, Vec3::Y, white);
            }
        } else if let Some(river) = &feature.river {
            if (river.zr - z0).abs() > CHUNK_LEN * 3.0 {
                continue;
            }
            let cx = world.track.x_at(river.zr);
            let mut prev: Option<(Vec3, Vec3)> = None;
            let mut x = cx - 760.0;
            while x <= cx + 760.0 {
                let zc = terrain.river_z(river, x, feature.segment.index);
                let w = terrain.river_width(river, x, feature.segment.index);
                let a = Vec3::new(x, river.level, zc - w);
                let b = Vec3::new(x, river.level, zc + w);
                if let Some((pa, pb)) = prev {
                    mb.quad_n(pa, pb, b, a, Vec3::Y, white);
                }
                prev = Some((a, b));
                x += 25.0;
            }
        } else if let Some(v) = &feature.valley {
            if (v.zv - z0).abs() > CHUNK_LEN * 3.0 {
                continue;
            }
            let mut prev: Option<(Vec3, Vec3)> = None;
            let mut x = v.xv - 760.0;
            while x <= v.xv + 760.0 {
                let zc = terrain.valley_river_z(v, x, feature.segment.index);
                let a = Vec3::new(x, v.level, zc - 15.0);
                let b = Vec3::new(x, v.level, zc + 15.0);
                if let Some((pa, pb)) = prev {
                    mb.quad_n(pa, pb, b, a, Vec3::Y, white);
                }
                prev = Some((a, b));
                x += 25.0;
            }
        }
    }
}
