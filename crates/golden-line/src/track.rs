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

/// The same line in the reference's doubles. The world's line is single
/// precision and must not change; the steam follows this twin, operation for
/// operation as `track.js` has it, because a few centimetres of arc length are
/// a hair of rail slope, and that shifts an exhaust beat.
#[derive(Default)]
struct Tables64 {
    /// Where stations level the line, and the slope they level it to.
    level: HashMap<usize, (f64, f64)>,
    /// The line's `x`, integrated every `X_STEP` metres.
    xs: Vec<f64>,
    arc: Vec<f64>,
    last_x: f64,
    last_y: f64,
}

pub struct Track {
    layout: Arc<Layout>,
    noise: Noise,
    tables: Mutex<Tables>,
    tables64: Mutex<Tables64>,
}

impl Track {
    pub fn new(layout: Arc<Layout>, noise: Noise) -> Self {
        let first_x = Self::raw_x(&noise, LAYOUT_BEGIN_Z);
        let first_y = Self::raw_y(&noise, LAYOUT_BEGIN_Z);
        let begin = f64::from(LAYOUT_BEGIN_Z);
        let tables = Mutex::new(Tables {
            flat: HashMap::new(),
            bins: HashMap::new(),
            xs: vec![first_x],
            arc: vec![0.0],
            last_x: first_x,
            last_y: first_y,
        });
        let mut tables64 = Tables64 {
            xs: vec![Self::raw_x_64(&noise, begin)],
            arc: vec![0.0],
            last_x: 0.0,
            last_y: Self::raw_y_f64(&noise, begin),
            ..Tables64::default()
        };
        // The table runs from the line as its spline reads it at the start, not from the raw noise there.
        tables64.last_x = Self::x_64(&noise, &layout, &tables, &mut tables64, begin);
        Self {
            layout,
            noise,
            tables,
            tables64: Mutex::new(tables64),
        }
    }

    fn raw_x(noise: &Noise, z: f32) -> f32 {
        66.0 * noise.noise1(z / 1280.0, 3) + 15.0 * noise.noise1(z / 540.0, 8)
    }

    fn raw_y(noise: &Noise, z: f32) -> f32 {
        3.0 * noise.noise1(z / 1750.0, 12) + 0.9 * noise.noise1(z / 690.0, 19)
    }

    fn raw_y_f64(noise: &Noise, z: f64) -> f64 {
        3.0 * noise.noise1_f64(z / 1750.0, 12) + 0.9 * noise.noise1_f64(z / 690.0, 19)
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

    fn raw_x_64(noise: &Noise, z: f64) -> f64 {
        66.0 * noise.noise1_f64(z / 1280.0, 3) + 15.0 * noise.noise1_f64(z / 540.0, 8)
    }

    /// Where a station centres, and the slope it straightens the line to.
    fn station_64(noise: &Noise, tables: &mut Tables64, segment: &Segment) -> (f64, f64) {
        if let Some(station) = tables.level.get(&segment.index) {
            return *station;
        }
        let zc = f64::from(segment.town.as_ref().map(|t| t.z).unwrap_or(segment.zc));
        let station = (
            zc,
            (Self::raw_x_64(noise, zc + 5.0) - Self::raw_x_64(noise, zc - 5.0)) / 10.0,
        );
        tables.level.insert(segment.index, station);
        station
    }

    fn blended_slope_64(
        noise: &Noise,
        layout: &Layout,
        world: &Mutex<Tables>,
        tables: &mut Tables64,
        z: f64,
    ) -> f64 {
        let mut slope = (Self::raw_x_64(noise, z + 2.0) - Self::raw_x_64(noise, z - 2.0)) / 4.0;
        let flatteners = {
            let mut t = world.lock().unwrap_or_else(|e| e.into_inner());
            Self::flatteners(layout, &mut t, z as f32)
        };
        for segment in flatteners {
            if segment.kind != SegmentType::Town {
                continue;
            }
            let (zc, dx) = Self::station_64(noise, tables, &segment);
            let t = (((z - zc).abs() - 430.0) / -265.0).clamp(0.0, 1.0);
            let w = t * t * (3.0 - 2.0 * t);
            if w > 0.0 {
                slope += (dx - slope) * w;
            }
        }
        slope
    }

    fn ensure_x_64(
        noise: &Noise,
        layout: &Layout,
        world: &Mutex<Tables>,
        tables: &mut Tables64,
        i: usize,
    ) {
        let step = f64::from(X_STEP);
        while tables.xs.len() <= i {
            let z = f64::from(LAYOUT_BEGIN_Z) + (tables.xs.len() - 1) as f64 * step;
            let slope = Self::blended_slope_64(noise, layout, world, tables, z + step / 2.0);
            let next = tables.xs.last().copied().expect("track table") + slope * step;
            tables.xs.push(next);
        }
    }

    fn x_64(
        noise: &Noise,
        layout: &Layout,
        world: &Mutex<Tables>,
        tables: &mut Tables64,
        z: f64,
    ) -> f64 {
        let f = ((z - f64::from(LAYOUT_BEGIN_Z)) / f64::from(X_STEP)).max(1.0);
        let i = f.floor() as usize;
        Self::ensure_x_64(noise, layout, world, tables, i + 2);
        let t = f - i as f64;
        let (p0, p1, p2, p3) = (
            tables.xs[i - 1],
            tables.xs[i],
            tables.xs[i + 1],
            tables.xs[i + 2],
        );
        p1 + 0.5
            * t
            * (p2 - p0
                + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
    }

    fn extend_arc_64(&self, tables: &mut Tables64) {
        let z = f64::from(LAYOUT_BEGIN_Z) + tables.arc.len() as f64 * f64::from(ARC_STEP);
        let x = Self::x_64(&self.noise, &self.layout, &self.tables, tables, z);
        let y = self.y_f64_at(z);
        let step = ((x - tables.last_x).powi(2) + (y - tables.last_y).powi(2) + 1.0).sqrt();
        let reached = tables.arc.last().copied().expect("track table") + step;
        tables.arc.push(reached);
        tables.last_x = x;
        tables.last_y = y;
    }

    /// The emitters schedule both the warm-up and tunnel exit in double precision.
    pub fn s_of_z_f64_at(&self, z: f64) -> f64 {
        let f = ((z - f64::from(LAYOUT_BEGIN_Z)) / f64::from(ARC_STEP)).max(0.0);
        let i = f.floor() as usize;
        let mut t = self.tables64.lock().unwrap_or_else(|e| e.into_inner());
        while t.arc.len() <= i + 1 {
            self.extend_arc_64(&mut t);
        }
        t.arc[i] + (t.arc[i + 1] - t.arc[i]) * (f - i as f64)
    }

    /// The world depth at arc length `s`, as the reference's table has it.
    pub fn z_of_s_f64_at(&self, s: f64) -> f64 {
        let mut t = self.tables64.lock().unwrap_or_else(|e| e.into_inner());
        while t.arc.last().copied().expect("track table") <= s {
            self.extend_arc_64(&mut t);
        }
        let arc = &t.arc;
        let (mut lo, mut hi) = (0usize, arc.len() - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) >> 1;
            if arc[mid] <= s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let span = arc[hi] - arc[lo];
        let span = if span == 0.0 { 1.0 } else { span };
        f64::from(LAYOUT_BEGIN_Z) + (lo as f64 + (s - arc[lo]) / span) * f64::from(ARC_STEP)
    }

    /// Where the line is at depth `z`, in the reference's doubles.
    pub fn x_f64_at(&self, z: f64) -> f64 {
        let mut t = self.tables64.lock().unwrap_or_else(|e| e.into_inner());
        Self::x_64(&self.noise, &self.layout, &self.tables, &mut t, z)
    }

    /// The rail head in double precision, the same sum as [`Self::y_at`].
    pub fn y_f64_at(&self, z: f64) -> f64 {
        let flatteners = {
            let mut t = self.tables.lock().unwrap_or_else(|e| e.into_inner());
            Self::flatteners(&self.layout, &mut t, z as f32)
        };
        let raw = |at: f64| Self::raw_y_f64(&self.noise, at);
        let mut y = raw(z);
        for segment in flatteners {
            let centre = match segment.kind {
                SegmentType::Viaduct => segment.valley.map(|v| v.z),
                SegmentType::River => segment.river.map(|r| r.z),
                _ => segment.town.as_ref().map(|t| t.z),
            }
            .unwrap_or(segment.zc);
            let reach = if segment.kind == SegmentType::Viaduct {
                420.0
            } else {
                320.0
            };
            let t = (((z - f64::from(centre)).abs() - reach) / -170.0).clamp(0.0, 1.0);
            let w = t * t * (3.0 - 2.0 * t);
            if w > 0.0 {
                y += (raw(f64::from(centre)) - y) * w;
            }
        }
        y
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

    /// The double twin against `createTrack` in node: `X`, `Y`, `sOfZ` at ten
    /// depths and the way back. The steam follows these, draw for draw.
    #[test]
    fn doubles_match_the_reference_track() {
        let track = world();
        let depths = [
            -2000.0, -1999.0, -1998.0, -1500.0, -1000.0, 0.0, 800.0, 1600.0, 1675.0, 1728.0,
        ];
        let arcs = [
            0.0,
            1.0000000050715203,
            2.000000008149679,
            512.5404541149792,
            1018.726503010717,
            2023.7987660653273,
            2828.528018487966,
            3637.8006251660977,
            3715.0198139136414,
            3769.2333006813515,
        ];
        for (z, arc) in depths.into_iter().zip(arcs) {
            assert_eq!(track.s_of_z_f64_at(z), arc, "arc length at {z}");
            assert!((track.z_of_s_f64_at(arc) - z).abs() < 1e-9, "back to {z}");
        }
        assert_eq!(track.x_f64_at(1675.0), -11.773_696_597_629_252);
        assert_eq!(track.x_f64_at(-1500.0), 1.788_675_780_060_181_8);
        assert_eq!(track.y_f64_at(1675.0), -1.966_797_415_457_520_5);
        assert_eq!(track.y_f64_at(-1000.0), -3.003_144_197_664_566);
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
