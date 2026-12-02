//! Builds one streamed chunk: the ground, the permanent way, trees, bridges,
//! tunnels, towns and water, merged into two meshes (opaque and water).
//!
//! The geometry is generated on a worker thread. Heights and colours come from
//! the shared deterministic world, so every rebuild is identical.

use bevy::prelude::*;
use bevy::render::mesh::Mesh;

use crate::config::{
    CHUNK_LEN, OPENING_STRETCH, POLE_SPACING, PORTAL_HALF_W, RAIL_CENTRE, RAIL_HEAD_W,
    TERRAIN_HALF_W, TREE_CELL, TUNNEL_HALF_W, TUNNEL_SPRING,
};
use crate::core::{hash_float, lin, smoothstep};
use crate::layout::SegmentType;
use crate::mesh::MeshBuilder;
use crate::terrain::Terrain;
use crate::world::World;

const ROW_STEP: f32 = 2.5;
const COLUMNS: &[f32] = &[
    -2600.0,
    -2472.0,
    -2346.0,
    -2222.0,
    -2102.0,
    -1986.0,
    -1874.0,
    -1766.0,
    -1662.0,
    -1562.0,
    -1466.0,
    -1374.0,
    -1286.0,
    -1202.0,
    -1122.0,
    -1046.0,
    -974.0,
    -906.0,
    -842.0,
    -782.0,
    -724.0,
    -670.0,
    -620.0,
    -574.0,
    -532.0,
    -494.0,
    -460.0,
    -430.0,
    -404.0,
    -382.0,
    -362.0,
    -344.0,
    -328.0,
    -313.0,
    -299.0,
    -286.0,
    -273.5,
    -261.0,
    -249.0,
    -237.5,
    -226.0,
    -215.0,
    -204.5,
    -194.0,
    -184.0,
    -174.0,
    -165.0,
    -156.0,
    -147.5,
    -139.0,
    -131.0,
    -123.0,
    -115.5,
    -108.0,
    -101.0,
    -94.0,
    -87.5,
    -81.0,
    -75.0,
    -69.0,
    -63.5,
    -58.0,
    -53.0,
    -48.5,
    -44.0,
    -40.0,
    -36.0,
    -32.5,
    -29.0,
    -26.0,
    -23.0,
    -20.4,
    -18.0,
    -15.8,
    -13.8,
    -12.0,
    -10.4,
    -9.0,
    -7.8,
    -6.6,
    -5.5,
    -4.6,
    -3.8,
    -3.1,
    -2.6,
    -1.6,
    0.0,
    1.6,
    2.6,
    3.1,
    3.8,
    4.6,
    5.5,
    6.6,
    7.8,
    9.0,
    10.4,
    12.0,
    13.8,
    15.8,
    18.0,
    20.4,
    23.0,
    26.0,
    29.0,
    32.5,
    36.0,
    40.0,
    44.0,
    48.5,
    53.0,
    58.0,
    63.5,
    69.0,
    75.0,
    81.0,
    87.5,
    94.0,
    101.0,
    108.0,
    115.5,
    123.0,
    131.0,
    139.0,
    147.5,
    156.0,
    165.0,
    174.0,
    184.0,
    194.0,
    204.5,
    215.0,
    226.0,
    237.5,
    249.0,
    261.0,
    273.5,
    286.0,
    299.0,
    313.0,
    328.0,
    344.0,
    362.0,
    382.0,
    404.0,
    430.0,
    460.0,
    494.0,
    532.0,
    574.0,
    620.0,
    670.0,
    724.0,
    782.0,
    842.0,
    906.0,
    974.0,
    1046.0,
    1122.0,
    1202.0,
    1286.0,
    1374.0,
    1466.0,
    1562.0,
    1662.0,
    1766.0,
    1874.0,
    1986.0,
    2102.0,
    2222.0,
    2346.0,
    2472.0,
    TERRAIN_HALF_W,
];

pub struct ChunkData {
    pub z0: f32,
    pub opaque: Mesh,
    pub water: Option<Mesh>,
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
    let mut water = MeshBuilder::with_capacity(600);

    add_terrain(&mut opaque, world, z0, z1);
    add_track(&mut opaque, world, z0, z1);
    add_lineside(&mut opaque, world, z0, z1);
    add_trees(&mut opaque, world, z0, z1);
    add_cover(&mut opaque, world, z0, z1);
    add_bridges(&mut opaque, world, z0, z1);
    add_tunnels(&mut opaque, world, z0, z1);
    add_towns(&mut opaque, world, z0, z1);
    add_water(&mut water, world, z0, z1);
    opaque.translate(Vec3::new(0.0, 0.0, -z0));
    water.translate(Vec3::new(0.0, 0.0, -z0));

    ChunkData {
        z0,
        opaque: opaque.build(),
        water: if water.is_empty() {
            None
        } else {
            Some(water.build())
        },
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
fn add_terrain(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let rows = rows_for(terrain, &world.layout, z0, z1);
    if rows.len() < 2 {
        return;
    }
    // Ghost rows keep normals continuous across chunk borders.
    let mut all = Vec::with_capacity(rows.len() + 2);
    all.push(Row {
        z: z0 - ROW_STEP,
        sample: z0 - ROW_STEP,
        portal_pair: false,
    });
    all.extend_from_slice(&rows);
    all.push(Row {
        z: z1 + ROW_STEP,
        sample: z1 + ROW_STEP,
        portal_pair: false,
    });

    let nc = COLUMNS.len();
    let mut positions = vec![Vec3::ZERO; all.len() * nc];
    let mut heights = vec![0.0f32; all.len() * nc];
    for (j, row) in all.iter().enumerate() {
        let cx = world.track.x_at(row.z);
        for (i, d) in COLUMNS.iter().enumerate() {
            let x = cx + d;
            let h = terrain.height(x, row.sample, true);
            heights[j * nc + i] = h;
            positions[j * nc + i] = Vec3::new(x, h, row.z);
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
    let mut colors = vec![[0.0f32; 3]; all.len() * nc];
    for j in 0..all.len() {
        let biome = terrain.biome_at(all[j].z);
        for i in 0..nc {
            let v = j * nc + i;
            let p = positions[v];
            let ny = normals[v].y.max(0.05);
            colors[v] = terrain
                .material_at(p.x, all[j].z, p.y, ny, COLUMNS[i], biome)
                .color;
        }
    }

    for j in 0..rows.len() - 1 {
        let gj = j + 1;
        let face = rows[j + 1].portal_pair;
        for i in 0..nc - 1 {
            if face && COLUMNS[i] > -PORTAL_HALF_W - 0.01 && COLUMNS[i + 1] < PORTAL_HALF_W + 0.01 {
                continue;
            }
            let idx = [
                gj * nc + i,
                (gj + 1) * nc + i,
                (gj + 1) * nc + i + 1,
                gj * nc + i + 1,
            ];
            let p = [
                positions[idx[0]],
                positions[idx[1]],
                positions[idx[2]],
                positions[idx[3]],
            ];
            let n = [
                normals[idx[0]],
                normals[idx[1]],
                normals[idx[2]],
                normals[idx[3]],
            ];
            mb.quad4(
                p[0],
                p[1],
                p[2],
                p[3],
                n[0],
                n[1],
                n[2],
                n[3],
                colors[idx[0]],
            );
        }
    }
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

fn add_tree(mb: &mut MeshBuilder, kind: u8, base: Vec3, scale: f32, tint: f32) {
    let trunk = lin(0x4a3522);
    let leaf_a = lin(0x2f3a1c);
    let leaf_b = lin(0x45501f);
    let leaf = crate::core::mix3(leaf_a, leaf_b, tint);
    match kind {
        0 => {
            // spruce: a stack of narrow tiers
            mb.add_cylinder(
                base + Vec3::Y * 1.0 * scale,
                0.16 * scale,
                1.0 * scale,
                Vec3::Y,
                5,
                trunk,
            );
            for (i, (y, r)) in [(1.2, 1.7), (2.4, 1.35), (3.6, 1.0), (4.7, 0.62)]
                .iter()
                .enumerate()
            {
                let _ = i;
                mb.add_cone(
                    base + Vec3::Y * (*y * scale),
                    r * scale,
                    1.7 * scale,
                    7,
                    leaf,
                );
            }
        }
        1 => {
            // pine: bare trunk with a high tuft
            mb.add_cylinder(
                base + Vec3::Y * 2.2 * scale,
                0.18 * scale,
                2.2 * scale,
                Vec3::Y,
                5,
                trunk,
            );
            mb.add_cone(
                base + Vec3::Y * 3.7 * scale,
                1.6 * scale,
                2.2 * scale,
                7,
                leaf,
            );
            mb.add_cone(
                base + Vec3::Y * 4.6 * scale,
                1.05 * scale,
                1.6 * scale,
                7,
                leaf,
            );
        }
        2 => {
            // oak: broad crown
            mb.add_cylinder(
                base + Vec3::Y * 1.8 * scale,
                0.24 * scale,
                1.8 * scale,
                Vec3::Y,
                6,
                trunk,
            );
            mb.add_sphere(base + Vec3::Y * 4.0 * scale, 2.1 * scale, 5, 7, leaf);
            mb.add_sphere(
                base + Vec3::new(1.1, 3.3, 0.2) * scale,
                1.35 * scale,
                4,
                6,
                leaf,
            );
        }
        3 => {
            // poplar: a tall narrow column
            mb.add_cylinder(
                base + Vec3::Y * 2.0 * scale,
                0.18 * scale,
                2.0 * scale,
                Vec3::Y,
                5,
                trunk,
            );
            mb.add_cone(
                base + Vec3::Y * 2.8 * scale,
                1.15 * scale,
                5.2 * scale,
                7,
                leaf,
            );
            mb.add_cone(
                base + Vec3::Y * 4.2 * scale,
                0.85 * scale,
                3.4 * scale,
                7,
                leaf,
            );
        }
        _ => {
            mb.add_sphere(base + Vec3::Y * 0.8 * scale, 1.0 * scale, 4, 6, leaf);
        }
    }
}

fn add_cover(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let wheat_a = lin(0xc49a44);
    let wheat_b = lin(0xe0c070);
    let grass_a = lin(0x566a26);
    let grass_b = lin(0x758032);
    let mut z = z0;
    while z < z1 {
        let mut d = -58.0;
        while d < 58.0 {
            let x = world.track.x_at(z) + d;
            let field = world.terrain.field_at(x, z);
            let opening = z > OPENING_STRETCH.z0 && z < OPENING_STRETCH.z1;
            let near_verge = d.abs() < 20.0;
            if opening || near_verge {
                let level = world.terrain.water_level_at(x, z);
                let h = world.terrain.height(x, z, true);
                if level.map(|l| h < l + 0.3).unwrap_or(false) || d.abs() < 3.4 {
                    d += 1.4;
                    continue;
                }
                let (color, tall) = match field.kind {
                    0 => (crate::core::mix3(wheat_a, wheat_b, field.tint), 0.92),
                    1 | 4 => (crate::core::mix3(grass_a, grass_b, field.tint), 0.38),
                    5 => (crate::core::mix3(grass_a, grass_b, field.tint), 0.5),
                    _ => (grass_a, 0.26),
                };
                let jitter = hash_float((x * 11.0) as i32, (z * 11.0) as i32, 41);
                if jitter < 0.08 {
                    d += 1.4;
                    continue;
                }
                let width = if field.kind == 0 { 0.05 } else { 0.09 };
                let bj = hash_float((x * 13.0) as i32, (z * 13.0) as i32, 43);
                let hh = tall * (0.7 + 0.6 * bj);
                let base = Vec3::new(x, h, z);
                let angle =
                    hash_float((x * 5.0) as i32, (z * 5.0) as i32, 42) * std::f32::consts::PI;
                let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
                let lean = dir * (0.06 + 0.12 * bj);
                let a = base - dir * width;
                let b = base + dir * width;
                let at = base + Vec3::Y * hh + lean;
                let bt = base + Vec3::Y * hh + lean;
                let c = [color[0] * 0.8, color[1] * 0.8, color[2] * 0.8];
                mb.quad_n(a, b, bt, at, Vec3::Y, c);
            }
            d += if opening { 1.4 } else { 2.2 };
        }
        z += if z > OPENING_STRETCH.z0 && z < OPENING_STRETCH.z1 {
            1.4
        } else {
            2.2
        };
    }
}

fn add_trees(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let mut z = z0 - TREE_CELL;
    while z < z1 + TREE_CELL {
        let mut d = -820.0;
        while d < 820.0 {
            let ix = (d / TREE_CELL).floor() as i32;
            let iz = (z / TREE_CELL).floor() as i32;
            let jx = hash_float(ix, iz, 21);
            let jz = hash_float(ix, iz, 22);
            let cell_x = (ix as f32 + 0.15 + 0.7 * jx) * TREE_CELL;
            let cell_z = (iz as f32 + 0.15 + 0.7 * jz) * TREE_CELL;
            let x = world.track.x_at(cell_z) + cell_x;
            if cell_z > z0 && cell_z < z1 && cell_x.abs() < 820.0 {
                let h = terrain.height(x, cell_z, false);
                let slope = (terrain.height(x + 2.0, cell_z, false)
                    - terrain.height(x - 2.0, cell_z, false))
                    / 4.0;
                let biome = terrain.biome_at(cell_z);
                let f = terrain.forest_at(x, cell_z, h, slope, cell_x, biome);
                let roll = hash_float(ix, iz, 23);
                if roll < f * 0.95 && cell_x.abs() > 7.0 {
                    let kind = if biome.pine > 0.4 || f > 0.65 {
                        if hash_float(ix, iz, 24) < 0.55 { 0 } else { 1 }
                    } else if hash_float(ix, iz, 25) < 0.32 {
                        2
                    } else if hash_float(ix, iz, 26) < 0.18 {
                        3
                    } else if hash_float(ix, iz, 27) < 0.3 {
                        4
                    } else {
                        2
                    };
                    let scale = 0.75 + hash_float(ix, iz, 28) * 0.7;
                    add_tree(
                        mb,
                        kind,
                        Vec3::new(x, h, cell_z),
                        scale,
                        hash_float(ix, iz, 29),
                    );
                }
            }
            d += TREE_CELL;
        }
        z += TREE_CELL;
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
        add_tree(mb, *kind, Vec3::new(x, h, *z), *scale, 0.4);
    }

    // Keep the opening's crop clear of stray saplings.
    if z1 > OPENING_STRETCH.z0 && z0 < OPENING_STRETCH.z1 {
        let _ = smoothstep(OPENING_STRETCH.z0, OPENING_STRETCH.z1, z0);
    }
}

fn add_bridges(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let stone = lin(0x8a7a63);
    let stone_dark = lin(0x655847);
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
            let mut z = a.max(z0);
            while z < b.min(z1) {
                let f = world.track.frame_at(world.track.s_of_z_at(z));
                let x = f.x;
                let ground = terrain.height(x, z, false);
                let bottom = ground - 2.0;
                let top = f.y - 1.6;
                if top > bottom {
                    let mid = (bottom + top) / 2.0;
                    mb.add_box_rot(
                        Vec3::new(x, mid, z),
                        Vec3::new(1.8, (top - bottom) / 2.0, 1.1),
                        Quat::from_rotation_y(f.heading),
                        stone_dark,
                    );
                }
                z += 24.0;
            }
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
                mb.triangle_n(center, p0, p1, Vec3::Y, white);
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
                    mb.quad_n(pa, a, b, pb, Vec3::Y, white);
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
                    mb.quad_n(pa, a, b, pb, Vec3::Y, white);
                }
                prev = Some((a, b));
                x += 25.0;
            }
        }
    }
}
