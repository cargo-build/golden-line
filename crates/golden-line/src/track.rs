//! The railway centreline, ported from `src/world/track.js`.
//!
//! Z is the direction of travel: the line is `x = X(z)`, `y = Y(z)`, where Y
//! is the rail head. Arc length is tabulated so bogies can be placed exactly.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::config::LAYOUT_BEGIN_Z;
use crate::core::{Noise, lerp, smoothstep};
use crate::layout::{Layout, Segment, SegmentType};

const ARC_STEP: f32 = 1.0;
const X_STEP: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub sx: f32,
    pub sz: f32,
    pub heading: f32,
    pub curvature: f32,
}

#[derive(Clone, Copy)]
struct Anchor {
    zc: f32,
    dx: f32,
    y: f32,
}

struct Tables {
    flat: HashMap<usize, Anchor>,
    bins: HashMap<i32, Vec<Segment>>,
    xs: Vec<f32>,
    arc: Vec<f32>,
    last_x: f32,
    last_y: f32,
}

pub struct Track {
    layout: Arc<Layout>,
    noise: Noise,
    tables: Mutex<Tables>,
}

impl Track {
    pub fn new(layout: Arc<Layout>, noise: Noise) -> Self {
        let first_x = Self::raw_x(&noise, LAYOUT_BEGIN_Z);
        let first_y = Self::raw_y(&noise, LAYOUT_BEGIN_Z);
        Self {
            layout,
            noise,
            tables: Mutex::new(Tables {
                flat: HashMap::new(),
                bins: HashMap::new(),
                xs: vec![first_x],
                arc: vec![0.0],
                last_x: first_x,
                last_y: first_y,
            }),
        }
    }

    fn raw_x(noise: &Noise, z: f32) -> f32 {
        66.0 * noise.noise1(z / 1280.0, 3) + 15.0 * noise.noise1(z / 540.0, 8)
    }

    fn raw_y(noise: &Noise, z: f32) -> f32 {
        3.0 * noise.noise1(z / 1750.0, 12) + 0.9 * noise.noise1(z / 690.0, 19)
    }

    fn flatteners(layout: &Layout, tables: &mut Tables, z: f32) -> Vec<Segment> {
        let bin = (z / 128.0).floor() as i32;
        if let Some(list) = tables.bins.get(&bin) {
            return list.clone();
        }
        let list: Vec<Segment> = layout
            .in_range(bin as f32 * 128.0 - 440.0, bin as f32 * 128.0 + 570.0)
            .into_iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    SegmentType::Town | SegmentType::Viaduct | SegmentType::River
                )
            })
            .collect();
        tables.bins.insert(bin, list.clone());
        list
    }

    fn anchor(noise: &Noise, tables: &mut Tables, seg: &Segment) -> Anchor {
        if let Some(a) = tables.flat.get(&seg.index) {
            return *a;
        }
        let zc = match seg.kind {
            SegmentType::Viaduct => seg.valley.map(|v| v.z).unwrap_or(seg.zc),
            SegmentType::River => seg.river.map(|r| r.z).unwrap_or(seg.zc),
            _ => seg.town.as_ref().map(|t| t.z).unwrap_or(seg.zc),
        };
        let a = Anchor {
            zc,
            dx: (Self::raw_x(noise, zc + 5.0) - Self::raw_x(noise, zc - 5.0)) / 10.0,
            y: Self::raw_y(noise, zc),
        };
        tables.flat.insert(seg.index, a);
        a
    }

    fn blended_slope(&self, tables: &mut Tables, z: f32) -> f32 {
        let mut slope =
            (Self::raw_x(&self.noise, z + 2.0) - Self::raw_x(&self.noise, z - 2.0)) / 4.0;
        for s in Self::flatteners(&self.layout, tables, z) {
            if s.kind != SegmentType::Town {
                continue;
            }
            let a = Self::anchor(&self.noise, tables, &s);
            let w = smoothstep(430.0, 165.0, (z - a.zc).abs());
            if w > 0.0 {
                slope = lerp(slope, a.dx, w);
            }
        }
        slope
    }

    fn ensure_x(&self, tables: &mut Tables, i: usize) {
        while tables.xs.len() <= i {
            let z = LAYOUT_BEGIN_Z + (tables.xs.len() - 1) as f32 * X_STEP;
            let slope = self.blended_slope(tables, z + X_STEP / 2.0);
            let next = tables.xs.last().copied().expect("track table") + slope * X_STEP;
            tables.xs.push(next);
        }
    }

    fn x(&self, tables: &mut Tables, z: f32) -> f32 {
        let f = 1.0f32.max((z - LAYOUT_BEGIN_Z) / X_STEP);
        let i = f.floor() as usize;
        self.ensure_x(tables, i + 2);
        let t = f - i as f32;
        let p0 = tables.xs[i - 1];
        let p1 = tables.xs[i];
        let p2 = tables.xs[i + 1];
        let p3 = tables.xs[i + 2];
        p1 + 0.5
            * t
            * (p2 - p0
                + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
    }

    fn y(&self, tables: &mut Tables, z: f32) -> f32 {
        let mut y = Self::raw_y(&self.noise, z);
        for s in Self::flatteners(&self.layout, tables, z) {
            let a = Self::anchor(&self.noise, tables, &s);
            let reach = if s.kind == SegmentType::Viaduct {
                420.0
            } else {
                320.0
            };
            let w = smoothstep(reach, reach - 170.0, (z - a.zc).abs());
            if w > 0.0 {
                y = lerp(y, a.y, w);
            }
        }
        y
    }

    fn slope_x(&self, tables: &mut Tables, z: f32) -> f32 {
        let a = self.x(tables, z + 1.0);
        let b = self.x(tables, z - 1.0);
        (a - b) / 2.0
    }

    fn slope_y(&self, tables: &mut Tables, z: f32) -> f32 {
        let a = self.y(tables, z + 1.0);
        let b = self.y(tables, z - 1.0);
        (a - b) / 2.0
    }

    fn extend_arc(&self, tables: &mut Tables) {
        let z = LAYOUT_BEGIN_Z + tables.arc.len() as f32 * ARC_STEP;
        let x = self.x(tables, z);
        let y = self.y(tables, z);
        let d = ((x - tables.last_x).powi(2) + (y - tables.last_y).powi(2) + ARC_STEP * ARC_STEP)
            .sqrt();
        tables
            .arc
            .push(tables.arc.last().copied().expect("track table") + d);
        tables.last_x = x;
        tables.last_y = y;
    }

    fn s_of_z(&self, tables: &mut Tables, z: f32) -> f32 {
        let f = 0.0f32.max((z - LAYOUT_BEGIN_Z) / ARC_STEP);
        let i = f.floor() as usize;
        while tables.arc.len() <= i + 1 {
            self.extend_arc(tables);
        }
        tables.arc[i] + (tables.arc[i + 1] - tables.arc[i]) * (f - i as f32)
    }

    fn z_of_s(&self, tables: &mut Tables, s: f32) -> f32 {
        while tables.arc.last().copied().expect("track table") <= s {
            self.extend_arc(tables);
        }
        let mut lo = 0usize;
        let mut hi = tables.arc.len() - 1;
        while hi - lo > 1 {
            let mid = (lo + hi) >> 1;
            if tables.arc[mid] <= s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let span = tables.arc[hi] - tables.arc[lo];
        let span = if span == 0.0 { 1.0 } else { span };
        LAYOUT_BEGIN_Z + (lo as f32 + (s - tables.arc[lo]) / span) * ARC_STEP
    }

    pub fn x_at(&self, z: f32) -> f32 {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        self.x(&mut t, z)
    }

    pub fn y_at(&self, z: f32) -> f32 {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        self.y(&mut t, z)
    }

    pub fn slope_x_at(&self, z: f32) -> f32 {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        self.slope_x(&mut t, z)
    }

    pub fn s_of_z_at(&self, z: f32) -> f32 {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        self.s_of_z(&mut t, z)
    }

    pub fn z_of_s_at(&self, s: f32) -> f32 {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        self.z_of_s(&mut t, s)
    }

    /// Full frame at arc length `s`, in true world coordinates.
    pub fn frame_at(&self, s: f32) -> Frame {
        let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        let z = self.z_of_s(&mut t, s);
        let dx = self.slope_x(&mut t, z);
        let dy = self.slope_y(&mut t, z);
        let len = (dx * dx + dy * dy + 1.0).sqrt();
        let hl = (dx * dx + 1.0).sqrt();
        let k = (self.slope_x(&mut t, z + 6.0) - self.slope_x(&mut t, z - 6.0)) / 12.0;
        Frame {
            x: self.x(&mut t, z),
            y: self.y(&mut t, z),
            z,
            tx: dx / len,
            ty: dy / len,
            tz: 1.0 / len,
            sx: 1.0 / hl,
            sz: -dx / hl,
            heading: dx.atan2(1.0),
            curvature: k / (1.0 + dx * dx).powf(1.5),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> Track {
        Track::new(Arc::new(Layout::new(1927)), Noise::new(1927))
    }

    #[test]
    fn centreline_is_finite_and_smooth() {
        let track = world();
        for z in (-1500..12_000).step_by(250) {
            let x = track.x_at(z as f32);
            let y = track.y_at(z as f32);
            assert!(x.is_finite() && y.is_finite());
            assert!(x.abs() < 400.0 && y.abs() < 40.0);
        }
        let a = track.x_at(1000.0);
        let b = track.x_at(1000.5);
        assert!((a - b).abs() < 1.0);
    }

    #[test]
    fn arc_and_z_round_trip() {
        let track = world();
        let s = track.s_of_z_at(4000.0);
        let z = track.z_of_s_at(s);
        assert!((z - 4000.0).abs() < 0.01, "z was {z}");
    }

    #[test]
    fn frame_matches_reference_values() {
        // Generated with the reference `frameAt` (see the migration record).
        let track = world();
        let f = track.frame_at(track.s_of_z_at(1675.0));
        assert!((f.x - -11.773_697).abs() < 0.01, "x {}", f.x);
        assert!((f.y - -1.966_797_4).abs() < 0.01, "y {}", f.y);
        assert!((f.z - 1675.0).abs() < 0.01);
        assert!((f.tx - 0.225_378_7).abs() < 1e-3, "tx {}", f.tx);
        assert!((f.tz - 0.974_269_4).abs() < 1e-3, "tz {}", f.tz);
    }
}
