//! One deterministic world description shared by the app and its chunk tasks,
//! ported from `src/world/world.js`.

use std::sync::Arc;

use crate::core::Noise;
use crate::layout::Layout;
use crate::terrain::Terrain;
use crate::track::Track;

pub struct World {
    pub layout: Arc<Layout>,
    pub track: Arc<Track>,
    pub terrain: Terrain,
    pub noise: Noise,
}

impl World {
    pub fn new(seed: u32) -> Arc<Self> {
        let noise = Noise::new(seed);
        let layout = Arc::new(Layout::new(seed));
        let track = Arc::new(Track::new(layout.clone(), noise.clone()));
        let terrain = Terrain::new(layout.clone(), track.clone(), noise.clone());
        Arc::new(Self {
            layout,
            track,
            terrain,
            noise,
        })
    }
}
