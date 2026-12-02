//! World-wide constants shared by every system, ported from `src/world/config.js`.

pub const SEED: u32 = 1927;
/// Metres of line per streamed chunk.
pub const CHUNK_LEN: f32 = 200.0;
/// Floating origin snap, metres.
pub const ORIGIN_STEP: f32 = 1024.0;
/// Where the opening shot begins: the lake is already in view.
pub const START_Z: f32 = 1675.0;
pub const LAYOUT_BEGIN_Z: f32 = -2000.0;

/// The first view is composed like a film set (see the reference's `OPENING_STRETCH`).
pub const OPENING_STRETCH: OpeningStretch = OpeningStretch {
    z0: 1545.0,
    z1: 2110.0,
    near: -78.0,
    lane: 25.0,
    green: 38.0,
    hedge: 60.5,
    far: 64.0,
};

#[derive(Clone, Copy)]
pub struct OpeningStretch {
    pub z0: f32,
    pub z1: f32,
    pub near: f32,
    pub lane: f32,
    pub green: f32,
    pub hedge: f32,
    pub far: f32,
}

/// One sun drives sky, light, shadows, haze and water. Azimuth from +Z toward +X.
pub const SUN_AZIMUTH: f32 = 0.663_225_1; // 38 degrees

pub const GAUGE: f32 = 1.435;
pub const RAIL_HEAD_W: f32 = 0.07;
pub const RAIL_CENTRE: f32 = GAUGE / 2.0 + RAIL_HEAD_W / 2.0;
pub const FORMATION: f32 = -0.78;

pub const TUNNEL_HALF_W: f32 = 5.0;
pub const TUNNEL_SPRING: f32 = 3.0;
pub const TUNNEL_CROWN: f32 = TUNNEL_SPRING + TUNNEL_HALF_W;
pub const TUNNEL_COVER: f32 = 11.0;
pub const PORTAL_HALF_W: f32 = 9.0;

pub const TERRAIN_HALF_W: f32 = 2600.0;

pub const TREE_CELL: f32 = 50.0;

pub const POLE_SPACING: f32 = 46.0;

/// Speed limits of the reference ride, metres per second.
pub const MAX_SPEED: f32 = 36.0;
pub const CRUISE: f32 = 18.0;
