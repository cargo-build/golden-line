//! Tree placement, crown cards and distant ground cover.
use bevy::prelude::*;

use crate::core::{hash_float, lin};
use crate::{mesh::MeshBuilder, world::World};

fn crown(kind: u8, tint: f32) -> ([Vec2; 4], [f32; 3]) {
    let cell = match kind {
        0 if tint < 0.5 => 3,
        0 => 4,
        1 if tint < 0.5 => 5,
        1 => 6,
        2 if tint < 0.34 => 0,
        2 if tint < 0.67 => 1,
        2 => 2,
        3 if tint < 0.5 => 9,
        3 => 8,
        _ => 11,
    };
    let color = if kind == 2 && tint > 0.84 {
        [2.1, 0.86, 0.30]
    } else {
        let v = 0.82 + 0.3 * tint;
        [v * (0.82 + 0.32 * tint), v, v * (0.78 + 0.2 * (1.0 - tint))]
    };
    (cell_uv(cell, 4, 4), color)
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
    let (uv, c) = crown(kind, tint);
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
    for (i, &(y, w, h)) in tiers.iter().enumerate() {
        let (ox, oz) = clusters[i.min(clusters.len() - 1)];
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
    let (uv, c) = crown(kind, tint);
    let (width, height, centre) = match kind {
        0 => (6.0, 9.6, 5.0),
        1 => (5.6, 10.2, 5.3),
        2 => (8.2, 7.8, 6.0),
        3 => (4.8, 10.0, 6.5),
        _ => (4.2, 3.2, 1.6),
    };
    let width = width * (0.9 + 0.22 * tint);
    let height = height * (0.92 + 0.18 * (1.0 - tint));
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

pub(super) fn add_cover(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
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

pub(super) fn add_trees(
    opaque: &mut MeshBuilder,
    leaves: &mut MeshBuilder,
    world: &World,
    z0: f32,
    z1: f32,
    exits: &[f32],
) {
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
                        let tint = hash_float(iz, id, 29);
                        if !super::tunnel::in_glade(exits, zj, dj, kind == 4, tint) {
                            add_tree(
                                opaque,
                                leaves,
                                kind,
                                Vec3::new(x, h, zj),
                                scale,
                                tint,
                                dj.abs() > 60. && dj.abs() < 340.,
                            );
                        }
                    }
                    d += step;
                    id += 1;
                }
                z += step;
                iz += 1;
            }
        }
    }

    opening_trees(opaque, leaves, world, z0, z1);
}

fn opening_trees(
    opaque: &mut MeshBuilder,
    leaves: &mut MeshBuilder,
    world: &World,
    z0: f32,
    z1: f32,
) {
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
}
