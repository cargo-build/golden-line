//! Deterministic thinning and placement in world cells. Test the frustum
//! before expensive ground and noise lookups.
use super::{FLOWER, GRASS, GROUND_HALF_D, POOL, WHEAT, view::Lens};
use crate::{
    app::GroundGrids,
    chunk::GroundCell,
    core::{lerp, smoothstep},
};
use bevy::mesh::MeshTag;
use bevy::prelude::*;

/// A candidate lattice around the camera: spacing in metres, cells per side,
/// and the distances between which a cell fades in and out. Spacings divide
/// 1024 m, so cell identities survive floating-origin shifts.
#[derive(Clone, Copy)]
struct Ring {
    spacing: f32,
    grid: i32,
    inner: (f32, f32),
    outer: (f32, f32),
    /// Metres the bounding sphere reaches beyond the clump's centre.
    reach: f32,
}

const RINGS: [Ring; 3] = [
    Ring {
        spacing: 0.32,
        grid: 116,
        inner: (0.0, 0.0),
        outer: (13.0, 17.5),
        reach: 0.55,
    },
    Ring {
        spacing: 0.64,
        grid: 168,
        inner: (13.0, 17.5),
        outer: (43.0, 52.0),
        reach: 0.75,
    },
    Ring {
        spacing: 1.28,
        grid: 220,
        inner: (43.0, 52.0),
        outer: (108.0, 138.0),
        reach: 1.35,
    },
];

/// The noise sheet on the CPU, for the patches and drifts that shape the crop.
#[derive(Resource)]
pub(super) struct NoiseSheet(pub Vec<u8>);

impl NoiseSheet {
    fn sample(&self, p: f32, q: f32, channel: usize) -> f32 {
        const N: f32 = 512.0;
        let x = (p.rem_euclid(1.0)) * N - 0.5;
        let y = (q.rem_euclid(1.0)) * N - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let at = |cx: f32, cy: f32| {
            let i = (((cy as i32 & 511) * 512) + (cx as i32 & 511)) as usize;
            f32::from(self.0[i * 4 + channel]) / 255.0
        };
        at(x0, y0) * (1.0 - fx) * (1.0 - fy)
            + at(x0 + 1.0, y0) * fx * (1.0 - fy)
            + at(x0, y0 + 1.0) * (1.0 - fx) * fy
            + at(x0 + 1.0, y0 + 1.0) * fx * fy
    }
}

/// The same integer hash in the shader, so a clump's random stream is the
/// same on both sides of the bus.
#[inline]
fn hash(seed: u32) -> u32 {
    let state = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = (state >> ((state >> 28).wrapping_add(4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

#[inline]
fn hash01(seed: u32) -> f32 {
    hash(seed) as f32 / 4_294_967_295.0
}

pub(super) struct Place {
    pub position: Vec3,
    height: f32,
    kind: u8,
    tint: f32,
    horizon: f32,
    verge: f32,
    rnd: f32,
    /// The terrain's albedo under the clump, eight bits a channel.
    albedo: [u8; 3],
}

#[cfg(test)]
mod tests;

impl Place {
    /// Keep the transform axis-aligned. The 23 mantissa bits of scale.x hold
    /// the kind (3), tint (8) and skyline tangent (12) read by grass.wesl.
    pub fn scale(&self) -> Vec3 {
        let tint = (self.tint * 255.0).round() as u32;
        let ridge = ((self.horizon.clamp(-1.0, 1.0) + 1.0) * 2047.5).round() as u32;
        let field =
            f32::from_bits(1.0f32.to_bits() | (u32::from(self.kind) << 20) | (tint << 12) | ridge);
        Vec3::new(field, 1.0 + self.rnd, self.height)
    }

    pub fn tag(&self) -> MeshTag {
        let [r, g, b] = self.albedo;
        MeshTag::new(u32::from_le_bytes([
            r,
            g,
            b,
            (self.verge * 255.0).round() as u8,
        ]))
    }
}

pub(super) fn select(
    lens: &Lens,
    grids: &GroundGrids,
    noise: &NoiseSheet,
    survivors: &mut [Vec<Place>; 8],
) {
    survivors.iter_mut().for_each(Vec::clear);
    let eye = lens.eye;
    for (ring_index, ring) in RINGS.iter().enumerate() {
        let spacing = ring.spacing;
        let half = ring.grid / 2;
        let snap_x = (eye.x / spacing).floor() as i32 - half;
        let snap_z = (eye.z / spacing).floor() as i32 - half;
        for row in 0..ring.grid {
            for col in 0..ring.grid {
                let gx = snap_x + col;
                let gz = snap_z + row;

                let Some(sample) = Sample::visible(gx, gz, ring_index, lens, grids) else {
                    continue;
                };
                let Some((bucket, place)) = sample.plant(lens, noise) else {
                    continue;
                };
                let list = &mut survivors[bucket];
                if list.len() < POOL[bucket] {
                    list.push(place);
                }
            }
        }
    }
}

struct Sample {
    cell: GroundCell,
    seed: u32,
    ring_index: usize,
    px: f32,
    pz: f32,
    flat: f32,
    dist: f32,
    lateral: f32,
    low_camera: f32,
}

impl Sample {
    fn visible(
        gx: i32,
        gz: i32,
        ring_index: usize,
        lens: &Lens,
        grids: &GroundGrids,
    ) -> Option<Self> {
        let ring = RINGS[ring_index];
        let spacing = ring.spacing;
        let eye = lens.eye;
        let cam_ground = lens.cam_ground;
        let seed = ((gx + 1_048_576) as u32)
            .wrapping_mul(7919)
            // This grid already uses true Z. Applying the origin twice
            // would replace every blade when the origin moves.
            .wrapping_add(((gz + 4_194_304) as u32).wrapping_mul(104_729))
            .wrapping_add(ring_index as u32 * 15_485_863);
        let h1 = hash01(seed);
        let h2 = hash01(seed.wrapping_add(1));
        let px = (gx as f32 + h1 * 0.92 + 0.04) * spacing;
        let pz = (gz as f32 + h2 * 0.92 + 0.04) * spacing;
        let dx = px - eye.x;
        let dz = pz - eye.z;
        let flat = (dx * dx + dz * dz).sqrt();
        let rise = lens.rise;
        let dist = (flat * flat + rise * rise).sqrt();
        // Rings hand over to each other by thinning stochastically
        // across the overlap; the nearest has no fade and starts at the lens.
        let fade_in = if ring.inner.1 > 0.0 {
            smoothstep(ring.inner.0, ring.inner.1, dist)
        } else {
            1.0
        };
        let fade = fade_in * (1.0 - smoothstep(ring.outer.0, ring.outer.1, dist));
        if hash01(seed.wrapping_add(2)) >= fade {
            return None;
        }
        // A cheap test against the lens first, on the camera's own
        // ground and with slack for the ground's rise and fall.
        if !lens.inside(Vec3::new(dx, cam_ground - eye.y, dz), ring.reach + 7.0) {
            return None;
        }

        let cell = grids.at(pz)?.lookup(px, pz)?;
        let lateral = cell.lateral.abs();
        // Never on the track: clumps keep their whole footprint clear of the ballast shoulder.
        if lateral <= 3.55 || lateral >= GROUND_HALF_D - 1.0 {
            return None;
        }

        Some(Self {
            low_camera: smoothstep(2.6, 1.0, eye.y - cell.ground),
            cell,
            seed,
            ring_index,
            px,
            pz,
            flat,
            dist,
            lateral,
        })
    }

    fn plant(&self, lens: &Lens, noise: &NoiseSheet) -> Option<(usize, Place)> {
        let Self {
            ref cell,
            seed,
            ring_index,
            px,
            pz,
            flat,
            lateral,
            ..
        } = *self;
        let h4 = hash01(seed.wrapping_add(3));
        let h5 = hash01(seed.wrapping_add(4));
        let h6 = hash01(seed.wrapping_add(5));
        // Stubble is a dense short pile, not a scatter of lone stalks.
        let stubble = cell.kind == 2;
        // A few short, tough tufts creep out into the cinders, so the strip has no ruled edge.
        let creeping = smoothstep(3.55, 3.8, lateral)
            * (1.0 - smoothstep(4.4, 5.1, lateral))
            * smoothstep(0.42, 0.7, noise.sample(px / 8.0 + 0.29, pz / 8.0 + 0.41, 1));
        let wheat_share = (cell.wheat * if stubble { 2.65 } else { 1.0 }).min(1.0);
        let is_wheat = h4 < wheat_share;
        let is_grass = !is_wheat && h4 < wheat_share + cell.grass.max(creeping * 0.5);
        // Bare rock stays bare.
        if !(is_wheat || is_grass) || hash01(seed.wrapping_add(7)) < cell.bare {
            return None;
        }
        let verge = smoothstep(15.0, 8.0, lateral);

        let height = self.height(noise, is_wheat, verge, h5);
        if !self.in_view(lens, is_wheat, verge, height, h5, h6) {
            return None;
        }
        // Wildflowers gather in drifts, thickest on the verge and in hay meadows.
        let drift = noise.sample(px / 32.0 + 0.71, pz / 32.0 + 0.11, 1);
        let bloom = smoothstep(0.56, 0.74, drift)
            * (verge * 0.7 + if cell.kind == 4 { 0.75 } else { 0.12 });
        // A flower head close to a low lens reads as a flat paper shape, so none grow within a few metres.
        let under_lens = lerp(1.0, smoothstep(4.5, 9.0, flat), self.low_camera);
        let is_flower = is_grass
            && ring_index < 2
            && h6 < bloom * if ring_index == 0 { 0.5 } else { 0.7 } * under_lens;
        let bucket = if ring_index == 2 {
            6 + usize::from(!is_wheat)
        } else {
            ring_index * 3
                + match (is_wheat, is_flower) {
                    (true, _) => WHEAT,
                    (false, true) => FLOWER,
                    (false, false) => GRASS,
                } as usize
        };
        // Heads ride down among the blades rather than standing clear on top of them.
        let tall = if is_flower {
            height * 0.82 + 0.05
        } else {
            height
        };

        Some((
            bucket,
            Place {
                position: Vec3::new(px, cell.ground, pz),
                height: tall,
                horizon: cell.horizon,
                kind: if is_flower {
                    let patch = noise.sample(px / 64.0 + 0.43, pz / 64.0 + 0.87, 1);
                    ((patch * 5.3 + hash01(seed.wrapping_add(6)) * 0.22).fract() * 5.0) as u8
                } else {
                    cell.kind
                },
                tint: cell.tint,
                verge,
                rnd: h6,
                albedo: cell
                    .albedo
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8),
            },
        ))
    }

    fn height(&self, noise: &NoiseSheet, is_wheat: bool, verge: f32, h5: f32) -> f32 {
        let Self {
            ref cell,
            px,
            pz,
            lateral,
            flat,
            dist,
            ring_index,
            ..
        } = *self;
        let stubble = cell.kind == 2;
        let mut height = if is_wheat {
            let wheat_height = if stubble {
                0.17
            } else {
                0.84 + (noise.sample(px / 64.0 + 0.19, pz / 64.0 + 0.53, 1) - 0.5) * 0.22
                    + (cell.tint - 0.5) * 0.12
            };

            wheat_height * (h5 * 0.18 + 0.91)
        } else {
            let patchy = (
                noise.sample(px / 16.0, pz / 16.0, 0),
                noise.sample(px / 16.0, pz / 16.0, 1),
            );
            // (kind 5, a green leaf crop, stands knee-high and even)
            let mut meadow = match cell.kind {
                4 => 0.52,
                1 => 0.19,
                5 => 0.36,
                _ => 0.27,
            };
            // No rank tufts in cut stubble or a leaf crop.
            let rank = smoothstep(0.52, 0.74, patchy.1)
                * if stubble || cell.kind == 5 { 0.0 } else { 1.0 };
            meadow += rank * if cell.kind == 1 { 0.12 } else { 0.24 };
            meadow = lerp(meadow, 0.4 + smoothstep(0.35, 0.75, patchy.0) * 0.4, verge);
            // A trimmed shoulder right beside the ballast.
            meadow *= smoothstep(3.4, 5.4, lateral) * 0.46 + 0.54;
            // Turf grows in thick patches and thin ones, and no two tufts stand the same height.
            let thick = noise.sample(px / 8.0 + 0.13, pz / 8.0 + 0.67, 1);
            meadow *= smoothstep(0.3, 0.72, thick) * 0.42 + 0.81;

            meadow * (h5 * h5 * 0.8 + 0.77)
        };
        // Keep blades out of the lens when the camera sits down in the grass.
        height *= lerp(
            1.0,
            smoothstep(0.8, 4.4, flat) * 0.56 + 0.44,
            self.low_camera,
        );
        if ring_index == 2 {
            height *= 1.0 - smoothstep(104.0, 140.0, dist) * 0.45;
        }

        height
    }

    fn in_view(
        &self,
        lens: &Lens,
        is_wheat: bool,
        verge: f32,
        height: f32,
        h5: f32,
        h6: f32,
    ) -> bool {
        let Self {
            ref cell,
            px,
            pz,
            seed,
            flat,
            dist,
            ring_index,
            ..
        } = *self;
        let ring = RINGS[ring_index];
        let eye = lens.eye;
        let reach = ring.reach + height * 0.5;
        let mut visible = flat > lerp(0.0, 0.42, self.low_camera);
        // Seen from far off, stubble and grazed turf are flat: the terrain carries them better than cards.
        if ring_index == 2 {
            visible &= height
                > if is_wheat {
                    0.3
                } else {
                    hash01(seed.wrapping_add(8)) * 0.34 + 0.2
                };
        }
        // The stubble's own pile ends well short of the horizon; the ground's drill rows carry on.
        if ring_index > 0 {
            visible &= cell.kind != 2
                || dist < h5 * 16.0 + 24.0
                || (verge > 0.35 && dist < h6 * 34.0 + 28.0);
        }
        if ring_index == 2 {
            let looking_down = (eye.y - cell.ground) / flat.max(1.0);
            visible &= is_wheat || looking_down < h6 * 0.1 + 0.15;
        }

        visible && lens.inside(Vec3::new(px, cell.ground + height * 0.5, pz) - eye, reach)
    }
}
