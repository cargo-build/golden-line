//! Terrain: rolling country, the set-piece landforms and the railway earthworks,
//! ported from `src/world/terrain.js`.
//!
//! The height function is shared by the chunk builder, the camera logic and the
//! placement of trees and structures; it must stay deterministic.

mod cover;
mod earthworks;
mod landforms;
mod surface;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::core::Noise;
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
    layout: Arc<Layout>,
    track: Arc<Track>,
    noise: Noise,
    features: Mutex<HashMap<usize, Arc<Feature>>>,
    near: Mutex<HashMap<i32, Vec<Arc<Feature>>>>,
}

impl Terrain {
    pub fn new(layout: Arc<Layout>, track: Arc<Track>, noise: Noise) -> Self {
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
}
