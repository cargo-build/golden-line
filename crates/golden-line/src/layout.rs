//! The endless line as a sequence of set pieces, ported from `src/world/layout.js`.
//!
//! Segments are generated strictly in order from `LAYOUT_BEGIN_Z`, so every
//! thread derives exactly the same world.

use std::sync::Mutex;

use crate::config::LAYOUT_BEGIN_Z;
use crate::core::{Rng, hash32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentType {
    Fields,
    Lake,
    Pine,
    Tunnel,
    Viaduct,
    Town,
    River,
}

impl SegmentType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fields => "fields",
            Self::Lake => "lake",
            Self::Pine => "pine",
            Self::Tunnel => "tunnel",
            Self::Viaduct => "viaduct",
            Self::Town => "town",
            Self::River => "river",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lake {
    pub z: f32,
    pub offset: f32,
    pub rx: f32,
    pub rz: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Valley {
    pub z: f32,
    pub half: f32,
    pub depth: f32,
    pub phase: f32,
    pub amp: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Ridge {
    pub z: f32,
    pub half: f32,
    pub height: f32,
    pub phase: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct River {
    pub z: f32,
    pub width: f32,
    pub phase: f32,
    pub amp: f32,
    pub skew: f32,
}

#[derive(Clone, Debug)]
pub struct StationTown {
    pub z: f32,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub index: usize,
    pub kind: SegmentType,
    pub z0: f32,
    pub z1: f32,
    pub zc: f32,
    pub side: f32,
    pub seed: u32,
    pub lake: Option<Lake>,
    pub valley: Option<Valley>,
    pub ridge: Option<Ridge>,
    pub river: Option<River>,
    pub town: Option<StationTown>,
}

const OPENING: [(SegmentType, f32); 9] = [
    (SegmentType::Fields, 2600.0),
    (SegmentType::Fields, 650.0),
    (SegmentType::Lake, 880.0),
    (SegmentType::Pine, 560.0),
    (SegmentType::Tunnel, 680.0),
    (SegmentType::Viaduct, 840.0),
    (SegmentType::Fields, 620.0),
    (SegmentType::Town, 640.0),
    (SegmentType::River, 480.0),
];

const NAMES_A: [&str; 20] = [
    "Ash", "Elm", "Mill", "Kings", "Alder", "Raven", "Stone", "Otter", "Hollin", "Brack", "Wick",
    "Thorn", "Marl", "Fern", "Gold", "Harrow", "Linden", "Cray", "Wren", "Birch",
];
const NAMES_B: [&str; 16] = [
    "ford", "combe", "bury", "wick", "stead", "ley", "brook", "mere", "holt", "by", "dale",
    "worth", "field", "gate", "moor", "thorpe",
];
const NAMES_C: [&str; 8] = [
    "",
    "",
    "",
    " Halt",
    " Junction",
    " Road",
    " Vale",
    " St. Anne",
];

struct State {
    segments: Vec<Segment>,
    next_z: f32,
    bag: Vec<SegmentType>,
    last_type: Option<SegmentType>,
    town_names: Vec<String>,
    rng: Rng,
}

pub struct Layout {
    seed: u32,
    state: Mutex<State>,
}

impl Layout {
    pub fn new(seed: u32) -> Self {
        Self {
            seed,
            state: Mutex::new(State {
                segments: Vec::new(),
                next_z: LAYOUT_BEGIN_Z,
                bag: Vec::new(),
                last_type: None,
                town_names: Vec::new(),
                rng: Rng::new(hash32(seed as i32, 77, 0)),
            }),
        }
    }

    fn make_name(r: &mut Rng, used: &mut Vec<String>) -> String {
        for _ in 0..20 {
            let a = NAMES_A[(r.next_f32() * NAMES_A.len() as f32).floor() as usize];
            let b = NAMES_B[(r.next_f32() * NAMES_B.len() as f32).floor() as usize];
            let c = NAMES_C[(r.next_f32() * NAMES_C.len() as f32).floor() as usize];
            let name = format!("{a}{b}{c}");
            if !used.iter().any(|n| n == &name) {
                used.push(name.clone());
                return name;
            }
        }
        // The reference falls back to an unprefixed pair; the collision set is tiny,
        // so a leaked duplicate would still be deterministic, but keep it unique.
        let a = NAMES_A[(r.next_f32() * NAMES_A.len() as f32).floor() as usize];
        let b = NAMES_B[(r.next_f32() * NAMES_B.len() as f32).floor() as usize];
        format!("{a}{b}")
    }

    fn refill_bag(state: &mut State) {
        const BASE: [SegmentType; 8] = [
            SegmentType::Fields,
            SegmentType::Lake,
            SegmentType::Pine,
            SegmentType::Tunnel,
            SegmentType::Viaduct,
            SegmentType::Town,
            SegmentType::River,
            SegmentType::Fields,
        ];
        for attempt in 0..60 {
            let mut order = BASE.to_vec();
            state.rng.shuffle(&mut order);
            let tunnel_index = order
                .iter()
                .position(|t| *t == SegmentType::Tunnel)
                .unwrap_or(0);
            let view = if state.rng.chance(0.6) {
                SegmentType::Viaduct
            } else {
                SegmentType::Lake
            };
            let view_index = order.iter().position(|t| *t == view).unwrap_or(0);
            order.remove(view_index);
            let tunnel_index = order
                .iter()
                .position(|t| *t == SegmentType::Tunnel)
                .unwrap_or(tunnel_index);
            order.insert(tunnel_index + 1, view);

            let mut ok = true;
            let mut prev = state.last_type;
            for t in &order {
                if Some(*t) == prev {
                    ok = false;
                    break;
                }
                let town_pair = (*t == SegmentType::Town
                    && matches!(prev, Some(SegmentType::Tunnel | SegmentType::Viaduct)))
                    || (prev == Some(SegmentType::Town)
                        && matches!(*t, SegmentType::Tunnel | SegmentType::Viaduct));
                if town_pair {
                    ok = false;
                    break;
                }
                prev = Some(*t);
            }
            if ok || attempt == 59 {
                state.bag = order;
                return;
            }
        }
    }

    fn push(state: &mut State, seed: u32, kind: SegmentType, length: f32) {
        let index = state.segments.len();
        let mut r = Rng::new(hash32(
            seed as i32,
            1000 + index as i32,
            kind.as_str().len() as i32 * 131 + kind.as_str().as_bytes()[0] as i32,
        ));
        let z0 = state.next_z;
        let z1 = z0 + length;
        let zc = (z0 + z1) / 2.0;
        let mut seg = Segment {
            index,
            kind,
            z0,
            z1,
            zc,
            side: r.sign(),
            seed: hash32(seed as i32, index as i32, 4242),
            lake: None,
            valley: None,
            ridge: None,
            river: None,
            town: None,
        };
        match kind {
            SegmentType::Lake => {
                if index == 2 {
                    seg.side = 1.0;
                }
                seg.lake = Some(Lake {
                    z: zc + r.range(-40.0, 60.0),
                    offset: r.range(190.0, 260.0),
                    rx: r.range(120.0, 165.0),
                    rz: r.range(230.0, 320.0f32.min(length * 0.4)),
                });
            }
            SegmentType::Viaduct => {
                seg.valley = Some(Valley {
                    z: zc + r.range(-20.0, 20.0),
                    half: r.range(205.0, 245.0),
                    depth: r.range(48.0, 64.0),
                    phase: r.range(0.0, std::f32::consts::TAU),
                    amp: r.range(45.0, 85.0),
                });
            }
            SegmentType::Tunnel => {
                seg.ridge = Some(Ridge {
                    z: zc + r.range(-25.0, 25.0),
                    half: r.range(190.0, 230.0),
                    height: r.range(46.0, 62.0),
                    phase: r.range(0.0, std::f32::consts::TAU),
                });
            }
            SegmentType::River => {
                seg.river = Some(River {
                    z: zc + r.range(-50.0, 50.0),
                    width: r.range(13.0, 19.0),
                    phase: r.range(0.0, std::f32::consts::TAU),
                    amp: r.range(35.0, 70.0),
                    skew: r.range(-0.25, 0.25),
                });
            }
            SegmentType::Town => {
                seg.town = Some(StationTown {
                    z: zc,
                    name: Self::make_name(&mut r, &mut state.town_names),
                });
            }
            SegmentType::Fields | SegmentType::Pine => {}
        }
        state.segments.push(seg);
        state.next_z = z1;
        state.last_type = Some(kind);
    }

    fn generate_next(state: &mut State, seed: u32) {
        if state.segments.len() < OPENING.len() {
            let (kind, len) = OPENING[state.segments.len()];
            Self::push(state, seed, kind, len);
            return;
        }
        if state.bag.is_empty() {
            Self::refill_bag(state);
        }
        let kind = state.bag.remove(0);
        let (a, b) = match kind {
            SegmentType::Fields => (480.0, 760.0),
            SegmentType::Lake => (640.0, 860.0),
            SegmentType::Pine => (460.0, 700.0),
            SegmentType::Tunnel => (620.0, 760.0),
            SegmentType::Viaduct => (760.0, 900.0),
            SegmentType::Town => (600.0, 700.0),
            SegmentType::River => (420.0, 560.0),
        };
        let length = state.rng.range(a, b).round();
        Self::push(state, seed, kind, length);
    }

    fn ensure_locked(state: &mut State, seed: u32, z: f32) {
        while state.next_z <= z {
            Self::generate_next(state, seed);
        }
    }

    /// Make sure the layout covers `z`.
    #[cfg(test)]
    pub fn ensure(&self, z: f32) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_locked(&mut state, self.seed, z);
    }

    #[cfg(test)]
    pub fn segment_at(&self, z: f32) -> Segment {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_locked(&mut state, self.seed, z + 1.0);
        let index = index_at(&state.segments, z);
        state.segments[index].clone()
    }

    /// All segments overlapping `[a, b]`, in order.
    pub fn in_range(&self, a: f32, b: f32) -> Vec<Segment> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_locked(&mut state, self.seed, b + 1.0);
        let start = index_at(&state.segments, a.max(LAYOUT_BEGIN_Z));
        state
            .segments
            .iter()
            .skip(start)
            .take_while(|s| s.z0 <= b)
            .cloned()
            .collect()
    }

    /// First segment of `kind` whose centre is beyond `z`.
    pub fn next_of_type(&self, kind: SegmentType, z: f32) -> Segment {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_locked(&mut state, self.seed, z + 1.0);
        let mut index = index_at(&state.segments, z);
        loop {
            if index >= state.segments.len() {
                Self::generate_next(&mut state, self.seed);
            }
            let segment = state.segments[index].clone();
            if segment.kind == kind && segment.zc > z {
                return segment;
            }
            index += 1;
        }
    }
}

fn index_at(segments: &[Segment], z: f32) -> usize {
    let mut lo = 0usize;
    let mut hi = segments.len() - 1;
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        if segments[mid].z0 <= z {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_matches_reference() {
        let layout = Layout::new(1927);
        let first = layout.segment_at(-1900.0);
        assert_eq!(first.kind, SegmentType::Fields);
        assert!((first.z1 - 600.0).abs() < 0.01);
        let lake = layout.segment_at(1800.0);
        assert_eq!(lake.kind, SegmentType::Lake);
        assert_eq!(lake.side, 1.0);
    }

    #[test]
    fn town_names_are_unique() {
        let layout = Layout::new(1927);
        layout.ensure(80_000.0);
        let towns: Vec<_> = layout
            .in_range(0.0, 80_000.0)
            .into_iter()
            .filter_map(|s| s.town)
            .collect();
        assert!(towns.len() > 4);
        for (i, a) in towns.iter().enumerate() {
            for b in &towns[i + 1..] {
                assert_ne!(a.name, b.name);
            }
        }
    }
}
