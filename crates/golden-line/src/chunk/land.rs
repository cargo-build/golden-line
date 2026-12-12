//! Adaptive terrain strips and the baked skyline. Ghost rows affect normals
//! only, and the gap in a portal row is filled by the tunnel builder.
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};

use super::grid::ground_material;
use crate::config::{PORTAL_HALF_W, TERRAIN_HALF_W};
use crate::core::lerp;
use crate::layout::SegmentType;
use crate::terrain::Terrain;
use crate::world::World;

pub(super) const ROW_STEP: f32 = 2.5;
pub(crate) fn columns() -> &'static [f32] {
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

#[derive(Clone, Copy)]
struct Row {
    z: f32,
    sample: f32,
    portal_pair: bool,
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
            if pz == z0 {
                // The preceding chunk owns the cut and ends on its far lip.
                rows[0] = Row {
                    z: pz + 0.02,
                    sample: pz + 0.3,
                    portal_pair: false,
                };
            } else if pz > z0 && pz <= z1 {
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
    rows.sort_by(|a, b| a.z.total_cmp(&b.z));
    let portal_rows: Vec<f32> = rows
        .iter()
        .filter(|r| r.sample != r.z)
        .map(|r| r.z)
        .collect();
    rows.retain(|r| r.sample != r.z || !portal_rows.iter().any(|p| (*p - r.z).abs() < 0.4));
    rows
}

/// Distances in metres at which the skyline toward the sun is sampled.
const HORIZON_STEPS: [f32; 15] = [
    7.0, 14.0, 24.0, 36.0, 52.0, 72.0, 98.0, 130.0, 170.0, 220.0, 285.0, 365.0, 465.0, 590.0, 740.0,
];
pub(super) const SUN_X: f32 = 0.615_661_5;
pub(super) const SUN_Z: f32 = 0.788_010_8;

/// The tangent of the skyline toward the sun at each terrain vertex, baked
/// from the bare land. The shaders compare it with the sun's own tangent, so
/// a distant ridge throws a shadow kilometres long that grows as the sun sets.
#[derive(Default)]
pub(crate) struct Horizon {
    /// Row positions.
    rows: Vec<f32>,
    /// One value per row and column.
    values: Vec<f32>,
}

impl Horizon {
    /// Once the land has its natural horizon, remeasure the track bed
    /// in the excavated approach for the rails and vehicle light probes.
    pub(super) fn open_cutting(&mut self, world: &World, exits: &[f32]) {
        let cols = columns();
        let middle = cols.len() / 2;
        for (i, &z) in self.rows.iter().enumerate() {
            if !exits.iter().any(|&exit| z > exit && z <= exit + 40.) {
                continue;
            }
            let x = world.track.x_at(z);
            let y = world.terrain.height(x, z, false);
            let skyline = [
                3., 5., 7., 9., 11., 14., 17., 20., 24., 29., 36., 44., 52., 62., 72., 98., 130.,
                170., 220., 285., 365., 465., 590., 740.,
            ]
            .into_iter()
            .map(|t| {
                let h = world.terrain.height(x + SUN_X * t, z + SUN_Z * t, false);
                (h - y - 2.2) / t
            })
            .fold(-0.2_f32, f32::max);
            let centre = i * cols.len() + middle;
            for h in &mut self.values[centre - 1..=centre + 1] {
                *h = h.min(skyline);
            }
        }
    }

    pub(crate) fn at(&self, columns: &[f32], d: f32, z: f32) -> f32 {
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
pub(super) fn build(world: &World, z0: f32, z1: f32) -> (Mesh, Horizon) {
    let terrain = &world.terrain;
    let rows = rows_for(terrain, &world.layout, z0, z1);
    let columns = columns();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    if rows.len() < 2 {
        return (mesh, Horizon::default());
    }

    let (positions, normals) = sample_surface(world, &rows, columns, z0, z1);
    let horizon = skyline(terrain, &rows, columns.len(), &positions);
    write_vertices(
        &mut mesh,
        world,
        z0,
        &rows,
        &positions,
        &normals,
        &horizon.values,
    );
    mesh.insert_indices(triangles(&rows, columns));
    (mesh, horizon)
}

fn sample_surface(
    world: &World,
    rows: &[Row],
    columns: &[f32],
    z0: f32,
    z1: f32,
) -> (Vec<Vec3>, Vec<Vec3>) {
    let nc = columns.len();
    let terrain = &world.terrain;
    // Ghost rows keep normals continuous across chunk borders.
    let mut all = vec![Row {
        z: z0 - ROW_STEP,
        sample: z0 - ROW_STEP,
        portal_pair: false,
    }];
    all.extend_from_slice(rows);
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

    (positions, normals)
}

fn skyline(terrain: &Terrain, rows: &[Row], nc: usize, positions: &[Vec3]) -> Horizon {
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

    Horizon {
        rows: rows.iter().map(|row| row.z).collect(),
        values: horizon_values,
    }
}

fn triangles(rows: &[Row], columns: &[f32]) -> Indices {
    let (nr, nc) = (rows.len(), columns.len());
    let mut indices = Vec::with_capacity((nr - 1) * (nc - 1) * 6);
    for j in 0..nr - 1 {
        let face = rows[j + 1].portal_pair;
        for i in 0..nc - 1 {
            if face && columns[i] > -PORTAL_HALF_W - 0.01 && columns[i + 1] < PORTAL_HALF_W + 0.01 {
                continue;
            }
            let a = (j * nc + i) as u32;
            let (near, far, next) = (a, a + nc as u32, a + 1);
            indices.extend_from_slice(&[near, far, next, next, far, far + 1]);
        }
    }

    Indices::U32(indices)
}

fn write_vertices(
    mesh: &mut Mesh,
    world: &World,
    z0: f32,
    rows: &[Row],
    positions: &[Vec3],
    normals: &[Vec3],
    horizon_values: &[f32],
) {
    let terrain = &world.terrain;
    let columns = columns();
    let (nr, nc) = (rows.len(), columns.len());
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CHUNK_LEN, SEED, TUNNEL_COVER};

    #[test]
    fn a_cut_on_the_chunk_boundary_shares_its_far_lip() {
        let world = World::new(SEED);
        let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.0);
        let (entry, exit) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
        for z in [entry, exit] {
            let rows = |start| rows_for(&world.terrain, &world.layout, start, start + CHUNK_LEN);
            let prior = rows(z - CHUNK_LEN);
            let end = prior.last().expect("end of cut");
            let start = rows(z)[0];
            assert!(end.portal_pair && !start.portal_pair);
            assert_eq!((end.z, end.sample), (start.z, start.sample));
            assert_eq!(end.z, z + 0.02);
        }
    }

    #[test]
    fn the_cutting_opens_the_skyline_only_above_the_track() {
        let world = World::new(SEED);
        let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.);
        let (_, exit) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
        let rows = vec![exit - 1., exit + 15., exit + 41.];
        let cols = columns();
        let mut horizon = Horizon {
            values: vec![10.; rows.len() * cols.len()],
            rows,
        };
        horizon.open_cutting(&world, &[exit]);
        assert!(horizon.at(cols, 0., exit + 15.) < 1.);
        assert_eq!(horizon.at(cols, 2.6, exit + 15.), 10.);
        assert_eq!(horizon.at(cols, 0., exit - 1.), 10.);
        assert_eq!(horizon.at(cols, 0., exit + 41.), 10.);
    }

    #[test]
    fn both_cuts_keep_separate_hill_and_formation_rows() {
        let world = World::new(SEED);
        let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.0);
        let (entry, exit) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
        for (face, out) in [(entry, -1.0), (exit, 1.0)] {
            let z0 = ((face - 0.1) / CHUNK_LEN).floor() * CHUNK_LEN;
            let rows = rows_for(&world.terrain, &world.layout, z0, z0 + CHUNK_LEN);
            let edge: Vec<_> = rows.iter().filter(|r| (r.z - face).abs() < 0.4).collect();
            assert_eq!(edge.len(), 2, "terrain rows at portal {face}");
            assert!(edge[1].portal_pair && !edge[0].portal_pair);
            for (row, sign) in edge.iter().zip([-1.0, 1.0]) {
                assert_eq!(row.z, face + sign * 0.02);
                assert_eq!(row.sample, face + sign * 0.3);
                let height = world
                    .terrain
                    .height(world.track.x_at(row.z), row.sample, true)
                    - world.track.y_at(row.sample);
                if sign == out {
                    assert!(height < -0.7);
                } else {
                    assert!(height >= TUNNEL_COVER);
                }
            }
        }
    }
}
