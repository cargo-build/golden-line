//! Terrain: rolling country, the set-piece landforms and the railway earthworks,
//! ported from `src/world/terrain.js`.
//!
//! The height function is shared by the chunk builder, the camera logic and the
//! placement of trees and structures; it must stay deterministic.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::config::{FORMATION, OPENING_STRETCH, PORTAL_HALF_W, TUNNEL_COVER};
use crate::core::{Noise, hash_float, lerp, lin, mix3, saturate, smoothstep};
use crate::layout::{Lake, Layout, Ridge, River, Segment, SegmentType, Valley};
use crate::town::{TownPlan, plan_town};
use crate::track::Track;

const SEGMENT_REACH: f32 = 720.0;

#[derive(Clone, Debug)]
pub struct LakeFeature {
    pub cz: f32,
    pub cx: f32,
    pub rx: f32,
    pub rz: f32,
    pub offset: f32,
    pub side: f32,
    pub level: f32,
}

#[derive(Clone, Debug)]
pub struct ViaductFeature {
    pub zv: f32,
    pub xv: f32,
    pub half: f32,
    pub phase: f32,
    pub amp: f32,
    pub floor_y: f32,
    pub level: f32,
}

#[derive(Clone, Debug)]
pub struct TunnelFeature {
    pub zt: f32,
    pub half: f32,
    pub height: f32,
    pub phase: f32,
}

#[derive(Clone, Debug)]
pub struct RiverFeature {
    pub zr: f32,
    pub xr: f32,
    pub width: f32,
    pub phase: f32,
    pub amp: f32,
    pub skew: f32,
    pub level: f32,
}

#[derive(Debug)]
pub struct Feature {
    pub segment: Segment,
    pub lake: Option<LakeFeature>,
    pub valley: Option<ViaductFeature>,
    pub ridge: Option<TunnelFeature>,
    pub river: Option<RiverFeature>,
    pub town: Option<TownPlan>,
    span: Mutex<Option<(f32, f32)>>,
}

impl Feature {
    fn new(seg: &Segment, track: &Track) -> Self {
        let mut feature = Self {
            segment: seg.clone(),
            lake: None,
            valley: None,
            ridge: None,
            river: None,
            town: None,
            span: Mutex::new(None),
        };
        match seg.kind {
            SegmentType::Lake => {
                let Lake { z, offset, rx, rz } = seg.lake.expect("lake");
                feature.lake = Some(LakeFeature {
                    cz: z,
                    cx: track.x_at(z) + seg.side * offset,
                    rx,
                    rz,
                    offset,
                    side: seg.side,
                    level: track.y_at(z) - 3.4,
                });
            }
            SegmentType::Viaduct => {
                let Valley {
                    z,
                    half,
                    depth,
                    phase,
                    amp,
                } = seg.valley.expect("valley");
                let deck_y = track.y_at(z);
                feature.valley = Some(ViaductFeature {
                    zv: z,
                    xv: track.x_at(z),
                    half,
                    phase,
                    amp,
                    floor_y: deck_y - depth,
                    level: deck_y - depth - 0.5,
                });
            }
            SegmentType::Tunnel => {
                let Ridge {
                    z,
                    half,
                    height,
                    phase,
                } = seg.ridge.expect("ridge");
                feature.ridge = Some(TunnelFeature {
                    zt: z,
                    half,
                    height,
                    phase,
                });
            }
            SegmentType::River => {
                let River {
                    z,
                    width,
                    phase,
                    amp,
                    skew,
                } = seg.river.expect("river");
                feature.river = Some(RiverFeature {
                    zr: z,
                    xr: track.x_at(z),
                    width,
                    phase,
                    amp,
                    skew,
                    level: track.y_at(z) - 4.0,
                });
            }
            SegmentType::Town => {
                feature.town = Some(plan_town(seg));
            }
            SegmentType::Fields | SegmentType::Pine => {}
        }
        feature
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Biome {
    pub pine: f32,
    pub tunnel: f32,
    pub viaduct: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Field {
    pub id: i32,
    pub kind: u8,
    pub edge: f32,
    pub tint: f32,
    pub track: bool,
    pub row: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct LineState {
    pub tunnel: bool,
    pub bridge: bool,
    pub span: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug)]
pub struct GroundColor {
    pub color: [f32; 3],
    /// How much of the ground is grass, standing crop, woodland floor and rock.
    pub weights: [f32; 4],
    /// The railway's cinders, wet shore and road over it.
    pub extra: [f32; 3],
    /// How plainly the field's drill rows show, and which way they run (0 or 1).
    pub field: [f32; 2],
}

pub struct Terrain {
    layout: std::sync::Arc<Layout>,
    track: std::sync::Arc<Track>,
    noise: Noise,
    features: Mutex<HashMap<usize, Arc<Feature>>>,
    near: Mutex<HashMap<i32, Vec<Arc<Feature>>>>,
}

impl Terrain {
    pub fn new(layout: std::sync::Arc<Layout>, track: std::sync::Arc<Track>, noise: Noise) -> Self {
        Self {
            layout,
            track,
            noise,
            features: Mutex::new(HashMap::new()),
            near: Mutex::new(HashMap::new()),
        }
    }

    pub fn near(&self, z: f32) -> Vec<Arc<Feature>> {
        let bin = (z / 100.0).floor() as i32;
        if let Some(list) = self
            .near
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&bin)
        {
            return list.clone();
        }
        let mut list: Vec<Arc<Feature>> = self
            .layout
            .in_range(
                bin as f32 * 100.0 - SEGMENT_REACH,
                bin as f32 * 100.0 + 100.0 + SEGMENT_REACH,
            )
            .into_iter()
            .filter(|s| !matches!(s.kind, SegmentType::Fields | SegmentType::Pine))
            .map(|s| self.feature(&s))
            .collect();
        let order = |kind| match kind {
            SegmentType::Tunnel => 0,
            SegmentType::Viaduct => 1,
            SegmentType::River => 2,
            SegmentType::Lake => 3,
            SegmentType::Town => 4,
            _ => 5,
        };
        list.sort_by(|a, b| {
            order(a.segment.kind)
                .cmp(&order(b.segment.kind))
                .then(a.segment.index.cmp(&b.segment.index))
        });
        self.near
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(bin, list.clone());
        list
    }

    pub fn feature(&self, seg: &Segment) -> Arc<Feature> {
        if let Some(f) = self
            .features
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&seg.index)
        {
            return f.clone();
        }
        let f = Arc::new(Feature::new(seg, &self.track));
        self.features
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(seg.index, f.clone());
        f
    }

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
            let seg = &f.segment;
            match seg.kind {
                SegmentType::Tunnel => {
                    let Some(ridge) = &f.ridge else { continue };
                    let zc =
                        ridge.zt + 34.0 * ((d * 0.0058 + ridge.phase).sin() - ridge.phase.sin());
                    let t = (z - zc).abs() / ridge.half;
                    if t >= 1.0 {
                        continue;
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
                }
                SegmentType::Viaduct => {
                    let Some(v) = &f.valley else { continue };
                    if (z - v.zv).abs() > 640.0 {
                        continue;
                    }
                    let zc = self.valley_centre(v, x, seg.index);
                    let widen = 1.0 + 0.55 * smoothstep(130.0, 950.0, (x - v.xv).abs());
                    let mut t = (z - zc).abs() / (v.half * widen);
                    if t < 1.4 {
                        t += 0.1
                            * self.noise.noise2(x / 135.0, z / 135.0)
                            * smoothstep(0.12, 0.6, t);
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
                        let dist =
                            (z - self.valley_river_z(v, x, seg.index)).abs() / (1.0 + 0.4 * coarse);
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
                }
                SegmentType::River => {
                    let Some(r) = &f.river else { continue };
                    if (z - r.zr).abs() > 640.0 {
                        continue;
                    }
                    let reach = smoothstep(1150.0, 780.0, d.abs());
                    if reach <= 0.0 {
                        continue;
                    }
                    let sl = self.river_slope(r, x, seg.index);
                    let dist = (z - self.river_z(r, x, seg.index)).abs() / (1.0 + sl * sl).sqrt();
                    if dist >= 170.0 {
                        continue;
                    }
                    let w = self.river_width(r, x, seg.index);
                    let top = r.level
                        + 1.0
                        + 0.0f32.max(dist - w) * 0.075
                        + 0.5 * self.noise.noise2(x / 24.0, z / 24.0);
                    h = lerp(h, h.min(top), smoothstep(170.0, 85.0, dist) * reach);
                    if dist < w + 5.0 {
                        let bed = r.level - 2.4 + 3.3 * smoothstep(w * 0.45, w + 4.0, dist);
                        h = lerp(h, h.min(bed), reach);
                    }
                }
                SegmentType::Lake => {
                    let Some(lake) = &f.lake else { continue };
                    let dz = (z - lake.cz).abs();
                    if dz > lake.rz * 2.1 {
                        continue;
                    }
                    let sd = lake.side * d;
                    if sd > 5.0 && sd < lake.offset + 20.0 {
                        let open = smoothstep(5.0, 34.0, sd)
                            * smoothstep(lake.rz * 1.3, lake.rz * 0.8, dz);
                        if open > 0.0 {
                            h = lerp(
                                h,
                                h.min(
                                    lake.level + 2.0 + 0.9 * self.noise.noise2(x / 45.0, z / 45.0),
                                ),
                                open,
                            );
                        }
                    }
                    if (x - lake.cx).abs() > lake.rx * 2.1 {
                        continue;
                    }
                    let q = self.lake_q(lake, x, z);
                    if q >= 1.9 {
                        continue;
                    }
                    let target = (lake.level - 6.5).max(lake.level + (q - 1.0) * 21.0);
                    h = lerp(h, h.min(target), smoothstep(1.9, 1.28, q));
                    if q < 1.06 {
                        h = h.min(lake.level + (q - 1.0) * 14.0);
                    } else {
                        h = h.max(lake.level + 0.3 * smoothstep(1.06, 1.16, q));
                    }
                }
                SegmentType::Town => {
                    let Some(plan) = &f.town else { continue };
                    let m = smoothstep(310.0, 185.0, (z - plan.zc).abs())
                        * smoothstep(255.0, 150.0, d.abs());
                    if m > 0.0 {
                        let flat = plan.station.zc - 0.62
                            + 0.22 * self.noise.noise2(x / 42.0, z / 42.0)
                            + 3.5
                                * smoothstep(75.0, 245.0, d.abs())
                                * self.noise.fbm(x / 120.0, z / 120.0, 2);
                        h = lerp(h, flat, m);
                    }
                }
                _ => {}
            }
        }
        h
    }

    fn scan_span(zc: f32, max_reach: f32, test: impl Fn(f32) -> bool) -> (f32, f32) {
        let mut a = zc;
        let mut b = zc;
        while a > zc - max_reach && test(a - 1.0) {
            a -= 1.0;
        }
        while b < zc + max_reach && test(b + 1.0) {
            b += 1.0;
        }
        (a, b)
    }

    fn cached_span(&self, f: &Feature, compute: impl FnOnce() -> (f32, f32)) -> (f32, f32) {
        let mut span = f.span.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = *span {
            return s;
        }
        let s = compute();
        *span = Some(s);
        s
    }

    pub fn tunnel_span(&self, f: &Feature) -> (f32, f32) {
        self.cached_span(f, || {
            let ridge = f.ridge.as_ref().expect("ridge");
            let covered = |z: f32| {
                self.natural_raw(self.track.x_at(z), z, true) - self.track.y_at(z) > TUNNEL_COVER
            };
            Self::scan_span(ridge.zt.round(), ridge.half, covered)
        })
    }

    pub fn bridge_span(&self, f: &Feature) -> (f32, f32) {
        self.cached_span(f, || {
            let gap = if f.segment.kind == SegmentType::Viaduct {
                6.0
            } else {
                2.7
            };
            let hanging =
                |z: f32| self.track.y_at(z) - self.natural_raw(self.track.x_at(z), z, true) > gap;
            let nominal = if let Some(v) = &f.valley {
                v.zv
            } else if let Some(r) = &f.river {
                r.zr
            } else {
                f.segment.zc
            };
            let mut centre = nominal.round();
            for o in 0..90 {
                if hanging(centre) {
                    break;
                }
                if hanging(centre + o as f32) {
                    centre += o as f32;
                } else if hanging(centre - o as f32) {
                    centre -= o as f32;
                }
            }
            let reach = if f.segment.kind == SegmentType::Viaduct {
                340.0
            } else {
                70.0
            };
            Self::scan_span(centre, reach, hanging)
        })
    }

    pub fn line_state_at(&self, z: f32) -> LineState {
        for f in self.near(z) {
            if f.segment.kind == SegmentType::Tunnel {
                let (a, b) = self.tunnel_span(&f);
                if z > a && z < b {
                    return LineState {
                        tunnel: true,
                        bridge: false,
                        span: Some((a, b)),
                    };
                }
            } else if matches!(f.segment.kind, SegmentType::Viaduct | SegmentType::River) {
                let (a, b) = self.bridge_span(&f);
                if z > a && z < b {
                    return LineState {
                        tunnel: false,
                        bridge: true,
                        span: Some((a, b)),
                    };
                }
            }
        }
        LineState {
            tunnel: false,
            bridge: false,
            span: None,
        }
    }

    pub fn natural(&self, x: f32, z: f32, detail: bool) -> f32 {
        let mut h = self.natural_raw(x, z, detail);
        for f in self.near(z) {
            if f.segment.kind != SegmentType::Tunnel {
                continue;
            }
            let (a, b) = self.tunnel_span(&f);
            if z < a || z > b {
                continue;
            }
            let track_y = self.track.y_at(z);
            let ad = (x - self.track.x_at(z)).abs();
            if ad < 18.0 {
                let floor =
                    track_y + TUNNEL_COVER + 0.2 - 4.0 * smoothstep(PORTAL_HALF_W + 1.0, 18.0, ad);
                h = h.max(floor);
                let face = smoothstep(14.0, 0.0, z - a).max(smoothstep(14.0, 0.0, b - z))
                    * smoothstep(15.0, PORTAL_HALF_W, ad);
                if face > 0.0 {
                    h = lerp(h, h.min(track_y + TUNNEL_COVER + 1.2), face);
                }
            }
        }
        h
    }

    pub fn perpendicular_d(&self, x: f32, z: f32) -> f32 {
        let s = self.track.slope_x_at(z);
        (x - self.track.x_at(z)) / (1.0 + s * s).sqrt()
    }

    fn near_portal(&self, z: f32) -> f32 {
        for f in self.near(z) {
            if f.segment.kind != SegmentType::Tunnel {
                continue;
            }
            let (a, b) = self.tunnel_span(&f);
            let gap = if z <= a {
                a - z
            } else if z >= b {
                z - b
            } else {
                0.0
            };
            if gap < 110.0 {
                return smoothstep(110.0, 40.0, gap);
            }
        }
        0.0
    }

    /// Final ground height including cuttings and embankments.
    pub fn height(&self, x: f32, z: f32, detail: bool) -> f32 {
        let h = self.natural(x, z, detail);
        let rough = (x - self.track.x_at(z)).abs();
        if rough > 130.0 {
            return h;
        }
        let state = self.line_state_at(z);
        if state.tunnel || state.bridge {
            return h;
        }
        let ad = self.perpendicular_d(x, z).abs();
        let formation = self.track.y_at(z) + FORMATION;
        if ad <= 3.1 {
            return formation;
        }
        let diff = h - formation;
        let rock = self.near_portal(z);
        let mut width = 4.5f32.max(if diff > 0.0 {
            diff * lerp(1.35, 0.55, rock)
        } else {
            -diff * 1.55
        });
        if diff < 0.0 && x < self.track.x_at(z) {
            let o = OPENING_STRETCH;
            let ease = smoothstep(o.z0, o.z0 + 50.0, z) * smoothstep(o.z1, o.z1 - 50.0, z);
            if ease > 0.0 {
                width = lerp(width, width.max(-diff * 6.5).max(10.0), ease);
            }
        }
        let lin01 = saturate((ad - 3.1) / width);
        let t = lerp(lin01, lin01 * lin01 * (3.0 - 2.0 * lin01), 0.55);
        lerp(formation, h, t)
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

    pub fn town_influence(&self, x: f32, z: f32) -> Option<(f32, Arc<TownPlan>)> {
        for f in self.near(z) {
            if f.segment.kind != SegmentType::Town {
                continue;
            }
            let plan = f.town.clone()?;
            let m = smoothstep(260.0, 190.0, (z - plan.zc).abs())
                * smoothstep(190.0, 135.0, (x - self.track.x_at(z)).abs());
            if m > 0.0 {
                return Some((m, Arc::new(plan)));
            }
        }
        None
    }

    /// Ground colour and cover weights at a point, the main input to the
    /// terrain's vertex colours.
    pub fn material_at(
        &self,
        x: f32,
        z: f32,
        h: f32,
        ny: f32,
        d: f32,
        biome: Biome,
    ) -> GroundColor {
        // Palette from the reference's `COL`.
        let wheat_a = lin(0xc49a44);
        let wheat_b = lin(0xd9b862);
        let wheat_c = lin(0xab8234);
        let pasture = lin(0x566a26);
        let pasture_b = lin(0x758032);
        let stubble = lin(0xc2a268);
        let plough = lin(0x5a4532);
        let meadow = lin(0x817f36);
        let beet = lin(0x45581f);
        let beet_b = lin(0x5d6a24);
        let verge = lin(0x77743a);
        let dry = lin(0xa88f52);
        let soil = lin(0x6f5a43);
        let forest = lin(0x363018);
        let forest_moss = lin(0x45431d);
        let far_forest = lin(0x27321d);
        let rock = lin(0x7b7065);
        let rock_warm = lin(0x93806a);
        let sand = lin(0x8f7b58);
        let mud = lin(0x4f4330);
        let sedge = lin(0x55501f);
        let reed_bed = lin(0x6e5a2a);
        let road = lin(0x93805f);
        let garden = lin(0x6c7436);
        let yard = lin(0x8a775a);
        let track_col = lin(0xa08a66);
        let cinder = lin(0x716452);
        let heath = lin(0x6e5f3c);

        let ad = d.abs();
        let slope = (1.0 - ny * ny).max(0.0).sqrt() / ny.max(0.05);
        let n1 = self.noise.noise2(x / 37.0, z / 37.0);
        let n2 = self.noise.noise2(x / 9.5 + 40.0, z / 9.5);
        let fld = self.field_at(x, z);
        let kind = if biome.viaduct > 0.35 && (fld.kind == 3 || fld.kind == 2) {
            if fld.kind == 3 { 4 } else { 1 }
        } else {
            fld.kind
        };
        let far_open = smoothstep(900.0, 600.0, ad);
        // Stubble shows its rows plainly, plough furrows nearly as much, standing wheat only faintly.
        let mut rows = match kind {
            2 => 1.0,
            3 => 0.9,
            0 => 0.3,
            5 => 0.55,
            _ => 0.0,
        };
        let (mut grass, mut wheat, mut forest_floor, mut rock_cover) = (0.0f32, 0.0, 0.0, 0.0);
        let (mut cinder_cover, mut shore, mut road_cover) = (0.0f32, 0.0, 0.0);

        let mut c = match kind {
            0 => {
                let t = (fld.tint - 0.5).abs() * 1.6;
                wheat = 1.0;
                mix3(wheat_a, if fld.tint > 0.5 { wheat_b } else { wheat_c }, t)
            }
            1 => {
                grass = 1.0;
                mix3(pasture, pasture_b, fld.tint)
            }
            2 => {
                wheat = 0.25;
                grass = 0.25;
                mix3(stubble, dry, fld.tint * 0.6)
            }
            3 => mix3(plough, soil, fld.tint * 0.7),
            5 => {
                grass = 1.0;
                mix3(beet, beet_b, fld.tint)
            }
            _ => {
                grass = 0.9;
                mix3(meadow, dry, fld.tint)
            }
        };

        // Field margins and cart tracks.
        let margin = smoothstep(3.4, 1.4, fld.edge) * far_open;
        if margin > 0.0 {
            rows *= 1.0 - margin;
            let edge_col = if fld.track { track_col } else { verge };
            c = mix3(c, edge_col, margin);
            wheat *= 1.0 - margin;
            grass = lerp(grass, if fld.track { 0.0 } else { 1.0 }, margin);
            if fld.track {
                road_cover = margin * 0.8;
            }
        }

        // Outside the farmed belt the country turns to rough grass and heath.
        let wild = (1.0 - far_open)
            .max(smoothstep(0.16, 0.3, slope))
            .max(biome.tunnel)
            .max(biome.viaduct * smoothstep(0.1, 0.2, slope));
        if wild > 0.0 {
            let tmp = mix3(meadow, heath, saturate(0.5 + n1));
            c = mix3(c, tmp, wild);
            wheat *= 1.0 - wild;
            grass = lerp(grass, 0.8, wild);
            rows *= 1.0 - wild;
        }

        let mut line_d = ad;
        if ad < 20.0 {
            let state = self.line_state_at(z);
            if state.tunnel || state.bridge {
                line_d = 100.0;
            }
        }
        let opening = z > OPENING_STRETCH.z0 && z < OPENING_STRETCH.z1;
        let verge_w = if opening {
            if d < 0.0 {
                smoothstep(5.5 + n1 * 0.7, 4.5, line_d)
            } else {
                smoothstep(11.0 + n1 * 2.0, 8.0, line_d)
            }
        } else {
            smoothstep(10.0 + n1 * 3.5, 6.0, line_d)
        };
        if verge_w > 0.0 {
            let tmp = mix3(verge, dry, saturate(0.55 + n2 * 0.8));
            c = mix3(c, tmp, verge_w);
            wheat *= 1.0 - verge_w;
            grass = lerp(grass, 1.0, verge_w);
            road_cover *= 1.0 - verge_w;
            rows *= 1.0 - verge_w;
        }

        let forest_w = self.forest_at(x, z, h, slope, d, biome);
        if forest_w > 0.05 {
            let k = smoothstep(0.15, 0.6, forest_w) * smoothstep(7.0, 11.0, line_d);
            let mut tmp = mix3(forest, forest_moss, saturate(0.5 + n2));
            // Distant woodland is painted as canopy, because the individual trees thin out.
            tmp = mix3(tmp, far_forest, smoothstep(350.0, 800.0, ad));
            c = mix3(c, tmp, k);
            forest_floor = k;
            wheat *= 1.0 - k;
            grass *= 1.0 - k * 0.65;
            rows *= 1.0 - k;
        }

        let rocky = smoothstep(0.62, 0.95, slope + 0.1 * n1)
            .max(smoothstep(185.0, 235.0, h - self.track.y_at(z) + 30.0 * n1) * 0.9);
        if rocky > 0.0 {
            let tmp = mix3(
                rock,
                rock_warm,
                saturate(0.5 + self.noise.noise2(x / 21.0, h / 6.0)),
            );
            c = mix3(c, tmp, rocky);
            rock_cover = rocky;
            grass *= 1.0 - rocky;
            wheat *= 1.0 - rocky;
            forest_floor *= 1.0 - rocky * 0.7;
            rows *= 1.0 - rocky;
        }

        if let Some((k, plan)) = self.town_influence(x, z) {
            let tmp = mix3(
                garden,
                yard,
                smoothstep(-0.15, 0.35, self.noise.noise2(x / 14.0, z / 14.0)),
            );
            c = mix3(c, tmp, k);
            wheat *= 1.0 - k;
            forest_floor *= 1.0 - k;
            grass = lerp(grass, 0.7, k);
            rows *= 1.0 - k;
            let mut road_in = 0.0f32;
            for s in &plan.streets {
                if z > s.z0 && z < s.z1 {
                    road_in = road_in.max(smoothstep(
                        s.width / 2.0 + 0.9,
                        s.width / 2.0 - 0.3,
                        (d - s.d).abs(),
                    ));
                }
            }
            for l in &plan.lanes {
                if d > l.d0.min(l.d1) && d < l.d0.max(l.d1) {
                    road_in = road_in.max(smoothstep(
                        l.width / 2.0 + 0.9,
                        l.width / 2.0 - 0.3,
                        (z - l.z).abs(),
                    ));
                }
            }
            if road_in > 0.0 {
                c = mix3(c, road, road_in);
                road_cover = road_cover.max(road_in);
                grass *= 1.0 - road_in;
            }
        }

        if let Some(level) = self.water_level_at(x, z) {
            let wet = smoothstep(level + 1.9, level + 0.35, h);
            if wet > 0.0 {
                // Sedge and reed litter above the water line, bare silt below it.
                let mut tmp = mix3(sedge, reed_bed, saturate(0.5 + n2 * 1.4));
                tmp = mix3(
                    tmp,
                    sand,
                    smoothstep(0.35, 0.7, self.noise.noise2(x / 53.0 + 7.0, z / 53.0)) * 0.5,
                );
                tmp = mix3(tmp, mud, smoothstep(level + 0.12, level - 1.6, h));
                c = mix3(c, tmp, wet);
                shore = wet;
                grass *= 1.0 - wet;
                wheat *= 1.0 - wet;
                forest_floor *= 1.0 - wet;
                rows *= 1.0 - wet;
            }
        }

        // Cinders and spilled ballast right beside the track.
        let cinder_w = smoothstep(4.7, 3.25, line_d + n2 * 0.75);
        if cinder_w > 0.0 {
            c = mix3(c, cinder, cinder_w);
            cinder_cover = cinder_w;
            grass *= 1.0 - cinder_w;
            wheat *= 1.0 - cinder_w;
            rows *= 1.0 - cinder_w;
        }

        // Patchy sun-bleached and damp areas keep big surfaces from reading as one flat tone.
        let shade = 1.0 + 0.13 * n1 + 0.07 * n2 + 0.08 * self.noise.noise2(x / 170.0, z / 170.0);
        // The headland: round the edge of a field the drill has turned and run the other way.
        let direction = if fld.id > 0 || fld.id < -3 {
            if fld.edge < 10.0 {
                1.0 - fld.row
            } else {
                fld.row
            }
        } else {
            fld.row
        };
        GroundColor {
            color: [c[0] * shade, c[1] * shade, c[2] * shade],
            weights: [grass, wheat, forest_floor, rock_cover],
            extra: [cinder_cover, shore, road_cover],
            field: [rows, direction],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn world() -> (Arc<crate::layout::Layout>, Arc<Track>, Terrain) {
        let layout = Arc::new(crate::layout::Layout::new(crate::config::SEED));
        let track = Arc::new(Track::new(layout.clone(), Noise::new(crate::config::SEED)));
        let terrain = Terrain::new(
            layout.clone(),
            track.clone(),
            Noise::new(crate::config::SEED),
        );
        (layout, track, terrain)
    }

    #[test]
    fn heights_match_the_reference_world() {
        let (_layout, track, terrain) = world();
        // Values generated with the reference `createWorld(1927)`.
        let cases = [
            (1675.0, -2.746_797),
            (1800.0, -2.665_589),
            (2000.0, -1.747_112),
            (4000.0, -1.945_454),
        ];
        for (z, expected) in cases {
            let x = track.x_at(z);
            let h = terrain.height(x, z, true);
            assert!(
                (h - expected).abs() < 0.02,
                "height at {z}: {h} vs {expected}"
            );
        }
    }

    #[test]
    fn opening_is_wheat_and_the_lake_has_water() {
        let (_layout, track, terrain) = world();
        let x = track.x_at(1675.0) + 30.0;
        let field = terrain.field_at(x, 1675.0);
        assert_eq!(field.kind, 0);
        assert!((field.tint - 0.28).abs() < 0.001);
        let lake = terrain.water_level_at(track.x_at(1690.0) + 200.0, 1690.0);
        assert!(lake.is_some());
        assert!((lake.unwrap_or_default() - -5.411_413).abs() < 0.05);
    }
}
