//! Fields and land cover used by the terrain material and vegetation.
use super::{Biome, Field, Terrain};
use crate::config::OPENING_STRETCH;
use crate::core::{hash_float, lerp, saturate, smoothstep};
use crate::layout::SegmentType;
impl Terrain {
    fn opening_field(&self, x: f32, z: f32, field: &mut Field) -> bool {
        let o = OPENING_STRETCH;
        if z <= o.z0 || z >= o.z1 {
            return false;
        }
        let d = x - self.track.x_at(z);
        if d <= o.near || d >= o.far {
            return false;
        }
        let ends = (z - o.z0).min(o.z1 - z);
        let sun_side = d >= 0.0;
        let green = d >= o.green;
        let to_lane = (d - o.lane).abs();
        let to_green = (d - o.green).abs();
        let to_hedge = (d - o.hedge).abs();
        field.id = if green {
            -3
        } else if sun_side {
            -2
        } else {
            -1
        };
        field.kind = if green { 5 } else { 0 };
        field.tint = if green {
            0.45
        } else if sun_side {
            0.28
        } else {
            0.8
        };
        field.row = if sun_side { 0.0 } else { 1.0 };
        field.edge = ends.min(d - o.near).min(o.far - d).min(if sun_side {
            (to_lane + 0.9).min(to_green + 1.9).min(to_hedge)
        } else {
            99.0
        });
        field.track = sun_side && to_lane <= to_hedge.min(to_green);
        true
    }

    pub fn field_at(&self, x: f32, z: f32) -> Field {
        let mut field = Field::default();
        if self.opening_field(x, z, &mut field) {
            return field;
        }
        const FC: f32 = 0.973_730_9; // cos(0.23)
        const FS: f32 = 0.227_977_98; // sin(0.23)
        let u = x * FC - z * FS;
        let v = x * FS + z * FC;
        let cw = 74.0;
        let ch = 106.0;
        let iu = (u / cw).floor() as i32;
        let iv = (v / ch).floor() as i32;
        let mut best = 1e9f32;
        let mut second = 1e9f32;
        let mut bi = 0;
        let mut bj = 0;
        let mut si = 0;
        let mut sj = 0;
        for di in -1..=1 {
            for dj in -1..=1 {
                let i = iu + di;
                let j = iv + dj;
                let pu = (i as f32 + 0.24 + 0.52 * hash_float(i, j, 11)) * cw;
                let pv = (j as f32 + 0.24 + 0.52 * hash_float(i, j, 12)) * ch;
                let dist = ((u - pu) / cw).abs().max((v - pv) / ch);
                if dist < best {
                    second = best;
                    si = bi;
                    sj = bj;
                    best = dist;
                    bi = i;
                    bj = j;
                } else if dist < second {
                    second = dist;
                    si = i;
                    sj = j;
                }
            }
        }
        let swap = hash_float(bi, bj, 13);
        field.id = bi.wrapping_mul(7349).wrapping_add(bj);
        let pick = hash_float(bi, bj, 17);
        field.kind = if swap < 0.07 {
            5
        } else if pick < 0.40 {
            0
        } else if pick < 0.56 {
            2
        } else if pick < 0.68 {
            3
        } else if pick < 0.84 {
            4
        } else if pick < 0.94 {
            1
        } else {
            0
        };
        field.edge = (second - best) * 44.0;
        field.tint = hash_float(bi, bj, 14);
        let pair = hash_float(
            bi.min(si) * 31 + bi.max(si),
            bj.min(sj) * 31 + bj.max(sj),
            15,
        );
        field.track = pair > 0.87;
        field.row = if hash_float(bi, bj, 16) < 0.5 {
            0.0
        } else {
            1.0
        };
        field
    }

    fn segment_weight(&self, kind: SegmentType, z: f32, fade: f32) -> f32 {
        let mut w = 0.0f32;
        for s in self.layout.in_range(z - fade, z + fade) {
            if s.kind != kind {
                continue;
            }
            w = w.max(
                smoothstep(s.z0 - fade, s.z0 + fade * 0.5, z)
                    * smoothstep(s.z1 + fade, s.z1 - fade * 0.5, z),
            );
        }
        w
    }

    pub fn biome_at(&self, z: f32) -> Biome {
        Biome {
            pine: self.segment_weight(SegmentType::Pine, z, 90.0),
            tunnel: self.segment_weight(SegmentType::Tunnel, z, 60.0),
            viaduct: self.segment_weight(SegmentType::Viaduct, z, 70.0),
        }
    }

    pub fn forest_at(&self, x: f32, z: f32, h: f32, slope: f32, d: f32, biome: Biome) -> f32 {
        let ad = d.abs();
        let patch = self.noise.fbm(x / 250.0 + 3.1, z / 250.0 - 8.2, 3);
        let mut f = smoothstep(0.13, 0.34, patch) * 0.62;
        if biome.pine > 0.0 {
            let clearing = smoothstep(
                0.28,
                0.55,
                self.noise.noise2(x / 74.0 - 4.0, z / 74.0 + 9.0),
            );
            f = lerp(f, 0.97 - clearing * 0.85, biome.pine);
        }
        if biome.tunnel > 0.0 {
            f = lerp(
                f,
                0.85 - 0.45 * smoothstep(0.1, 0.4, self.noise.noise2(x / 90.0, z / 90.0)),
                biome.tunnel,
            );
        }
        if biome.viaduct > 0.0 {
            let wooded =
                smoothstep(0.1, 0.24, slope) * (0.55 + 0.45 * smoothstep(-0.25, 0.15, patch));
            f = lerp(f, wooded.max(f * 0.5), biome.viaduct);
        }
        let hills = smoothstep(220.0, 520.0, ad)
            * smoothstep(-0.24, 0.16, self.noise.fbm(x / 420.0, z / 420.0, 2));
        f = f.max(hills);
        // Valley sides and riverbanks carry woods wherever the ground is not
        // flat enough to plough, so the country reads forested as upstream.
        f = f.max(smoothstep(0.055, 0.15, slope) * 0.78);
        f = f.max(smoothstep(0.02, 0.09, slope) * smoothstep(20.0, 70.0, ad) * 0.55);
        let above = h - self.track.y_at(z);
        f *= smoothstep(
            330.0,
            250.0,
            above + 45.0 * self.noise.noise2(x / 160.0, z / 160.0),
        );
        f *= smoothstep(1.25, 0.8, slope);
        let open = lerp(
            lerp(0.12, 1.0, smoothstep(25.0, 120.0, ad)),
            1.0,
            biome.pine.max(biome.tunnel * 0.8),
        );
        if open < 0.999 && !self.line_state_at(z).tunnel {
            f *= open;
        }
        saturate(f)
    }
}
