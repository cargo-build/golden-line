//! Natural landforms in segment order, before railway cuts or embankments.
use super::{LakeFeature, RiverFeature, Terrain, TunnelFeature, ViaductFeature};
use crate::core::{lerp, smoothstep};
use crate::layout::SegmentType;
use crate::town::TownPlan;
impl Terrain {
    pub fn valley_centre(&self, f: &ViaductFeature, x: f32, index: usize) -> f32 {
        f.zv + f.amp * (((x - f.xv) * 0.0042 + f.phase).sin() - f.phase.sin())
            + 38.0
                * (self.noise.noise1(x / 430.0, index as i32)
                    - self.noise.noise1(f.xv / 430.0, index as i32))
    }

    pub fn valley_river_z(&self, f: &ViaductFeature, x: f32, index: usize) -> f32 {
        self.valley_centre(f, x, index)
            + 34.0 * (x / 97.0 + f.phase * 2.0).sin()
            + 14.0 * self.noise.noise1(x / 61.0, index as i32 + 3)
    }

    pub fn river_z(&self, f: &RiverFeature, x: f32, index: usize) -> f32 {
        f.zr + f.skew * (x - f.xr)
            + f.amp * (((x - f.xr) * 0.0085 + f.phase).sin() - f.phase.sin())
            + 16.0
                * (self.noise.noise1(x / 96.0, index as i32)
                    - self.noise.noise1(f.xr / 96.0, index as i32))
    }

    fn river_slope(&self, f: &RiverFeature, x: f32, index: usize) -> f32 {
        (self.river_z(f, x + 2.0, index) - self.river_z(f, x - 2.0, index)) / 4.0
    }

    pub fn river_width(&self, f: &RiverFeature, x: f32, index: usize) -> f32 {
        f.width * (1.0 + 0.22 * self.noise.noise1(x / 130.0, index as i32 + 9))
    }

    fn lake_q(&self, f: &LakeFeature, x: f32, z: f32) -> f32 {
        let qx = (x - f.cx) / f.rx;
        let qz = (z - f.cz) / f.rz;
        (qx * qx + qz * qz).sqrt()
            + 0.17 * self.noise.noise2(x / 96.0, z / 96.0)
            + 0.07 * self.noise.noise2(x / 29.0, z / 29.0)
    }

    fn base(&self, x: f32, z: f32, d: f32, track_y: f32, detail: bool) -> f32 {
        let ad = d.abs();
        let mut h = track_y - 1.1;
        h += lerp(2.4, 31.0, smoothstep(30.0, 520.0, ad))
            * self
                .noise
                .fbm(x / 290.0, z / 290.0, if detail { 4 } else { 3 })
            * 1.5;
        h += lerp(0.8, 5.5, smoothstep(14.0, 280.0, ad))
            * self
                .noise
                .fbm(x / 78.0 + 5.1, z / 78.0 - 2.7, if detail { 3 } else { 2 })
            * 1.3;
        if detail {
            h += 0.16 * self.noise.noise2(x / 11.0, z / 11.0)
                + 0.05 * self.noise.noise2(x / 3.3, z / 3.3);
        }
        let far = smoothstep(560.0, 1900.0, ad);
        if far > 0.0 {
            let gate = smoothstep(
                -0.4,
                0.4,
                self.noise.noise2(x / 1900.0 + 11.0, z / 1900.0 - 4.0),
            );
            let crest = self
                .noise
                .ridged(x / 840.0, z / 840.0, if detail { 4 } else { 3 });
            let crest = if crest > 0.46 {
                0.46 + (crest - 0.46) * 0.45
            } else {
                crest
            };
            h += far * (18.0 + 235.0 * crest * gate);
        }
        h
    }

    /// Landforms only: no tunnel-cover clamp, no railway earthworks.
    pub fn natural_raw(&self, x: f32, z: f32, detail: bool) -> f32 {
        let track_y = self.track.y_at(z);
        let d = x - self.track.x_at(z);
        let mut h = self.base(x, z, d, track_y, detail);
        let list = self.near(z);

        for f in &list {
            let i = f.segment.index;
            h = match f.segment.kind {
                SegmentType::Tunnel => f
                    .ridge
                    .as_ref()
                    .map_or(h, |ridge| self.ridge(ridge, x, z, d, h)),
                SegmentType::Viaduct => f
                    .valley
                    .as_ref()
                    .map_or(h, |v| self.valley(v, i, x, z, d, h)),
                SegmentType::River => f
                    .river
                    .as_ref()
                    .map_or(h, |river| self.bank(river, i, x, z, d, h)),
                SegmentType::Lake => f
                    .lake
                    .as_ref()
                    .map_or(h, |lake| self.basin(lake, x, z, d, h)),
                SegmentType::Town => f
                    .town
                    .as_ref()
                    .map_or(h, |town| self.station(town, x, z, d, h)),
                _ => h,
            };
        }
        h
    }

    fn ridge(&self, ridge: &TunnelFeature, x: f32, z: f32, d: f32, mut h: f32) -> f32 {
        let zc = ridge.zt + 34.0 * ((d * 0.0058 + ridge.phase).sin() - ridge.phase.sin());
        let t = (z - zc).abs() / ridge.half;
        if t >= 1.0 {
            return h;
        }
        let shape = (1.0 - t * t) * (1.0 - t * t);
        let lateral = 0.86
            + 0.34 * self.noise.fbm(x / 230.0, z / 230.0, 3)
            + 0.3 * smoothstep(60.0, 520.0, d.abs());
        h += ridge.height * shape * lateral
            + 7.0
                * shape
                * self.noise.ridged(x / 95.0, z / 95.0, 3)
                * smoothstep(8.0, 60.0, d.abs());

        h
    }

    fn valley(&self, v: &ViaductFeature, index: usize, x: f32, z: f32, d: f32, mut h: f32) -> f32 {
        if (z - v.zv).abs() > 640.0 {
            return h;
        }
        let zc = self.valley_centre(v, x, index);
        let widen = 1.0 + 0.55 * smoothstep(130.0, 950.0, (x - v.xv).abs());
        let mut t = (z - zc).abs() / (v.half * widen);
        if t < 1.4 {
            t += 0.1 * self.noise.noise2(x / 135.0, z / 135.0) * smoothstep(0.12, 0.6, t);
            let p = 1.0 - smoothstep(0.24, 1.06, t);
            if p > 0.0 {
                let floor = v.floor_y
                    + 1.4
                    + 2.0 * self.noise.fbm(x / 150.0, z / 150.0, 3)
                    + 2.2 * smoothstep(0.0, 0.3, t)
                    + (x - v.xv).abs() * 0.004;
                h = lerp(h, h.min(floor.max(v.level + 0.45)), p);
            }
            let coarse = smoothstep(120.0, 240.0, d.abs());
            let dist = (z - self.valley_river_z(v, x, index)).abs() / (1.0 + 0.4 * coarse);
            if dist < 16.0 + 10.0 * coarse {
                let bed = v.level - 1.7
                    + 2.9 * smoothstep(4.0, 14.0, dist)
                    + 0.0f32.max(dist - 14.0) * 0.9 * coarse;
                let k = 2.4 * coarse;
                let over = if k > 0.01 {
                    0.0f32.max(k - (h - bed).abs())
                } else {
                    0.0
                };
                h = h.min(bed) - (over * over) / (4.0 * k.max(0.01));
            }
        }

        h
    }

    fn bank(&self, r: &RiverFeature, index: usize, x: f32, z: f32, d: f32, mut h: f32) -> f32 {
        if (z - r.zr).abs() > 640.0 {
            return h;
        }
        let reach = smoothstep(1150.0, 780.0, d.abs());
        if reach <= 0.0 {
            return h;
        }
        let sl = self.river_slope(r, x, index);
        let dist = (z - self.river_z(r, x, index)).abs() / (1.0 + sl * sl).sqrt();
        if dist >= 170.0 {
            return h;
        }
        let w = self.river_width(r, x, index);
        let top = r.level
            + 1.0
            + 0.0f32.max(dist - w) * 0.075
            + 0.5 * self.noise.noise2(x / 24.0, z / 24.0);
        h = lerp(h, h.min(top), smoothstep(170.0, 85.0, dist) * reach);
        if dist < w + 5.0 {
            let bed = r.level - 2.4 + 3.3 * smoothstep(w * 0.45, w + 4.0, dist);
            h = lerp(h, h.min(bed), reach);
        }

        h
    }

    fn basin(&self, lake: &LakeFeature, x: f32, z: f32, d: f32, mut h: f32) -> f32 {
        let dz = (z - lake.cz).abs();
        if dz > lake.rz * 2.1 {
            return h;
        }
        let sd = lake.side * d;
        if sd > 5.0 && sd < lake.offset + 20.0 {
            let open = smoothstep(5.0, 34.0, sd) * smoothstep(lake.rz * 1.3, lake.rz * 0.8, dz);
            if open > 0.0 {
                h = lerp(
                    h,
                    h.min(lake.level + 2.0 + 0.9 * self.noise.noise2(x / 45.0, z / 45.0)),
                    open,
                );
            }
        }
        if (x - lake.cx).abs() > lake.rx * 2.1 {
            return h;
        }
        let q = self.lake_q(lake, x, z);
        if q >= 1.9 {
            return h;
        }
        let target = (lake.level - 6.5).max(lake.level + (q - 1.0) * 21.0);
        h = lerp(h, h.min(target), smoothstep(1.9, 1.28, q));
        if q < 1.06 {
            h = h.min(lake.level + (q - 1.0) * 14.0);
        } else {
            h = h.max(lake.level + 0.3 * smoothstep(1.06, 1.16, q));
        }

        h
    }

    fn station(&self, plan: &TownPlan, x: f32, z: f32, d: f32, mut h: f32) -> f32 {
        let m = smoothstep(310.0, 185.0, (z - plan.zc).abs()) * smoothstep(255.0, 150.0, d.abs());
        if m > 0.0 {
            let flat = self.track.y_at(plan.zc) - 0.62
                + 0.22 * self.noise.noise2(x / 42.0, z / 42.0)
                + 3.5 * smoothstep(75.0, 245.0, d.abs()) * self.noise.fbm(x / 120.0, z / 120.0, 2);
            h = lerp(h, flat, m);
        }

        h
    }

    /// Water surface level covering `(x, z)`, or `None`.
    pub fn water_level_at(&self, x: f32, z: f32) -> Option<f32> {
        for f in self.near(z) {
            if let Some(lake) = &f.lake {
                if (x - lake.cx).abs() < lake.rx * 1.35
                    && (z - lake.cz).abs() < lake.rz * 1.35
                    && self.lake_q(lake, x, z) < 1.07
                {
                    return Some(lake.level);
                }
            } else if let Some(r) = &f.river {
                if (x - self.track.x_at(z)).abs() < 1150.0
                    && (z - self.river_z(r, x, f.segment.index)).abs()
                        < self.river_width(r, x, f.segment.index) + 6.0
                {
                    return Some(r.level);
                }
            } else if let Some(v) = &f.valley
                && (z - v.zv).abs() < 640.0
                && (z - self.valley_river_z(v, x, f.segment.index)).abs() < 15.0
            {
                return Some(v.level);
            }
        }
        None
    }
}
