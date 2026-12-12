//! Accumulate opacity from the sun and the zenith, then sample the land
//! between the moving trail and the sun (effects/plume.js).

use super::{Kind, Plume, Puff, World, field::disc, lerp, rail_x, rail_y, saturate, smoothstep};
use bevy::math::{DVec2, DVec3, Vec3};

pub(crate) const GRID: usize = 72;
const SPACING: f64 = 22.0;
const REACH: [f64; 8] = [9.0, 18.0, 34.0, 64.0, 120.0, 230.0, 420.0, 760.0];

pub(crate) struct ShadowMap {
    pub reference: DVec3,
    pub u: DVec3,
    pub v: DVec3,
    pub min: DVec2,
    pub cell: f64,
    grid: Vec<f32>,
    heights: Vec<f32>,
}

impl Default for ShadowMap {
    fn default() -> Self {
        Self {
            reference: DVec3::ZERO,
            u: DVec3::X,
            v: DVec3::Y,
            min: DVec2::ZERO,
            cell: 1.0,
            grid: vec![0.0; GRID * GRID],
            heights: vec![0.0; GRID * GRID],
        }
    }
}

impl ShadowMap {
    fn sample(&self, uv: DVec2) -> f64 {
        let ix = (uv.x as usize).min(GRID - 2);
        let iy = (uv.y as usize).min(GRID - 2);
        let fx = saturate(uv.x - ix as f64);
        let fy = saturate(uv.y - iy as f64);
        let k = iy * GRID + ix;
        let row = |i: usize| lerp(f64::from(self.grid[i]), f64::from(self.grid[i + 1]), fx);
        lerp(row(k), row(k + GRID), fy)
    }

    pub(crate) fn pack(&self, data: &mut [u8]) {
        for ((texel, &depth), &height) in data
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&self.grid)
            .zip(&self.heights)
        {
            let elevation = if depth > 1e-4 { height / depth } else { 0.0 };
            texel[0] = (depth * 85.0) as u8;
            texel[1] = ((elevation + 24.0) * (255.0 / 64.0)) as u8;
        }
    }

    fn trace(
        &mut self,
        light: DVec3,
        puffs: &mut [Puff],
        alive: &[u32],
        aerial: f64,
        order: &mut Vec<Ray>,
        sun: bool,
    ) {
        self.reference = DVec3::from_array(puffs[alive[0] as usize].at);
        let side = DVec3::Y.cross(light);
        self.u = if side.length() < 1e-3 {
            DVec3::X
        } else {
            side.normalize()
        };
        self.v = light.cross(self.u);
        self.grid.fill(0.0);
        if sun {
            self.heights.fill(0.0);
        }
        order.clear();
        let mut min = DVec2::splat(f64::INFINITY);
        let mut max = -min;
        for &slot in alive {
            let delta = DVec3::from_array(puffs[slot as usize].at) - self.reference;
            let at = DVec2::new(delta.dot(self.u), delta.dot(self.v));
            min = min.min(at);
            max = max.max(at);
            order.push(Ray {
                slot,
                at,
                distance: delta.dot(light),
            });
        }
        order.sort_by(|a, b| b.distance.total_cmp(&a.distance));
        self.min = min - DVec2::splat(4.0);
        self.cell = (((max - min).max_element() + 8.0) / (GRID - 3) as f64).max(0.6);
        for ray in order {
            let p = &mut puffs[ray.slot as usize];
            let uv = (ray.at - self.min) / self.cell + DVec2::ONE;
            // Each puff sees the steam closer to the light, excluding itself.
            let tau = self.sample(uv);
            if sun {
                p.tau = tau;
            } else {
                p.tau_up = tau;
            }
            let radius = (p.radius * 0.9 / self.cell).max(1.1);
            let weight = p.opacity
                * match p.kind {
                    Kind::Core | Kind::Burst => 0.17,
                    Kind::Knuckle => 0.10,
                    _ => 0.05,
                }
                * smoothstep(0.25, 1.4, p.radius)
                * (1.0 - 0.26 * aerial);
            for (k, cover) in disc::<GRID, GRID>(uv, radius) {
                let t = weight * cover;
                self.grid[k] = (f64::from(self.grid[k]) + t) as f32;
                if sun {
                    self.heights[k] =
                        (f64::from(self.heights[k]) + t * (p.at[1] - self.reference.y)) as f32;
                }
            }
        }
    }
}

struct Ray {
    slot: u32,
    at: DVec2,
    distance: f64,
}

pub(super) struct Lighting {
    pub sun: ShadowMap,
    zenith: ShadowMap,
    order: Vec<Ray>,
    horizon: [f32; 6],
    frame: u64,
    snap: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            sun: ShadowMap::default(),
            zenith: ShadowMap::default(),
            order: Vec::new(),
            horizon: [1.0; 6],
            frame: 0,
            snap: true,
        }
    }
}

impl Lighting {
    pub(super) fn jump(&mut self) {
        self.snap = true;
    }

    fn probe(&mut self, world: &World, light: DVec3, front: f64, dt: f64) {
        let flat = light.x.hypot(light.z).max(1e-6);
        let rise = light.y.max(0.02) / flat;
        let ease = if self.snap && dt <= 0.0 {
            1.0
        } else {
            1.0 - (-3.0 * dt).exp()
        };
        self.snap = false;
        if ease <= 0.0 {
            return;
        }
        for (i, lit) in self.horizon.iter_mut().enumerate() {
            let z = front - i as f64 * SPACING;
            let x = rail_x(world, z);
            let y = rail_y(world, z) + if i == 0 { 6.0 } else { 9.0 };
            let mut open: f64 = 1.0;
            for d in REACH {
                let hill = world.terrain.height(
                    (x + light.x * d / flat) as f32,
                    (z + light.z * d / flat) as f32,
                    false,
                );
                open = open.min(smoothstep(
                    -2.5,
                    2.5 + d * 0.02,
                    y + rise * d - f64::from(hill),
                ));
                if open <= 0.01 {
                    break;
                }
            }
            *lit = lerp(f64::from(*lit), open, ease) as f32;
        }
    }

    fn sun_on(&self, world: &World, front: f64, at: [f64; 3]) -> f64 {
        let f = ((front - at[2]) / SPACING).clamp(0.0, self.horizon.len() as f64 - 1.001);
        let i = f as usize;
        let lit = lerp(
            f64::from(self.horizon[i]),
            f64::from(self.horizon[i + 1]),
            f.fract(),
        );
        saturate(lit + (at[1] - rail_y(world, at[2]) - 10.0).max(0.0) * 0.12)
    }
}

impl Plume {
    pub(crate) fn illuminate(&mut self, world: &World, key: Vec3, frame: &super::Frame) {
        let light = key.as_dvec3();
        let front = super::loco_pose(world, frame.s_front).at[2] + 5.0;
        let dt = frame.dt;
        let lighting = &mut self.lighting;
        lighting.probe(world, light, front, dt);
        lighting.frame += 1;
        if self.alive.is_empty() {
            return;
        }
        lighting.sun.trace(
            light,
            &mut self.puffs,
            &self.alive,
            self.aerial,
            &mut lighting.order,
            true,
        );
        lighting.zenith.trace(
            DVec3::Y,
            &mut self.puffs,
            &self.alive,
            self.aerial,
            &mut lighting.order,
            false,
        );
        let ease = 1.0 - (-14.0 * dt).exp();
        for &slot in &self.draw {
            let p = &mut self.puffs[slot as usize];
            p.land = lighting.sun_on(world, front, p.at);
            let low = (-p.tau_up * 0.75).exp();
            let sun = (0.13 + 0.87 * (-p.tau * 0.8).exp())
                * (0.76 + 0.24 * low)
                * (0.24 + 0.76 * p.land)
                * p.low_shade;
            let k = if p.last_draw == Some(lighting.frame - 1) {
                ease
            } else {
                1.0
            };
            p.last_draw = Some(lighting.frame);
            p.sun = lerp(p.sun, sun, k);
            p.belly = lerp(p.belly, low, k);
        }
    }

    pub(crate) fn shadow_bounds(&self, world: &World, light: Vec3, origin: f32) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for &slot in self.draw.iter().step_by(3) {
            let puff = &self.puffs[slot as usize];
            let at = DVec3::from_array(puff.at).as_vec3();
            let rail = world.track.y_at(at.z);
            let low = rail - 7.0;
            let high = (at.y - 1.2).min(rail + 3.5).max(low + 1.0);
            let m = puff.radius as f32 + 3.0;
            for h in [low, high] {
                let fall = ((at.y - h).max(0.0) / light.y.max(0.05)).min(140.0);
                let centre = Vec3::new(at.x - light.x * fall, h, at.z - light.z * fall - origin);
                let margin = Vec3::new(m, 0.0, m);
                min = min.min(centre - margin);
                max = max.max(centre + margin);
            }
        }
        ((min + max) * 0.5, max - min)
    }

    pub(crate) fn shadow_map(&self) -> Option<&ShadowMap> {
        (self.draw.len() > 8).then_some(&self.lighting.sun)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_only_shades_puffs_behind_it() {
        let mut map = ShadowMap::default();
        let mut puffs = [Puff {
            opacity: 1.0,
            radius: 2.0,
            ..Default::default()
        }; 2];
        puffs[1].at[1] = 4.0;
        let mut order = Vec::new();
        map.trace(DVec3::Y, &mut puffs, &[0, 1], 0.0, &mut order, true);
        assert!(puffs[0].tau > 0.1);
        assert_eq!(puffs[1].tau, 0.0);
        let mut pixels = vec![0; GRID * GRID * 2];
        map.pack(&mut pixels);
        assert!(
            pixels
                .as_chunks::<2>()
                .0
                .iter()
                .any(|p| p[0] > 0 && p[1] == 103)
        );
        map.trace(DVec3::X, &mut puffs, &[0, 1], 0.0, &mut order, true);
        assert_eq!(puffs[0].tau, 0.0);
        assert_eq!(puffs[1].tau, 0.0);
    }
}
