//! The steam itself, ported from `src/effects/plume.js`. Puffs are born in
//! world space at the chimney, the cylinder cocks and the safety valves, so
//! they hang in the air and trail behind the moving train. Each puff's motion
//! is closed-form in its age, which lets a jump rebuild the whole history in
//! one step.
//!
//! The arithmetic is `f64`, as the reference's doubles are: given the same
//! streams and the same frames, the same puffs come out. The fixture test
//! reads that.

mod draw;
mod emit;
mod evaluate;
pub(crate) mod field;
pub(crate) mod light;
mod spine;
#[cfg(test)]
mod tests;

use bevy::math::Vec3;
use bevy::prelude::Resource;
use spine::Spine;

use crate::config::{TUNNEL_HALF_W, TUNNEL_SPRING};
use crate::consist::{self, LOCO_ANCHORS, VehicleKind};
use crate::core::Rng;
use crate::world::World;

/// Puffs the pool holds, as the reference's `CAPACITY`.
pub const CAPACITY: usize = 1900;
/// Both streams are mulberry32 of these seeds, and `reset` never rewinds
/// them: a jump rebuilds the puffs, not the draws.
pub const MAIN_SEED: u32 = 1927;
pub const SWELL_SEED: u32 = 6201;

const HALF_W: f64 = TUNNEL_HALF_W as f64;
const SPRING: f64 = TUNNEL_SPRING as f64;
/// Where a puff comes from, in the reference's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Core,
    Knuckle,
    Cock,
    Valve,
    Burst,
    Jet,
    Wisp,
    Swell,
    Mouth,
}

impl Kind {
    fn long(self) -> bool {
        matches!(self, Self::Core | Self::Knuckle | Self::Wisp | Self::Swell)
    }

    fn body(self) -> bool {
        matches!(self, Self::Core | Self::Knuckle | Self::Burst | Self::Swell)
    }

    fn in_spine(self) -> bool {
        matches!(
            self,
            Self::Core | Self::Knuckle | Self::Burst | Self::Jet | Self::Swell
        )
    }
}

/// One frame of the ride, as the plume reads it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub dt: f64,
    pub time: f64,
    pub s_front: f64,
    pub speed: f64,
}

/// The camera the plume is drawn for, in true world space.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Where the lens stands.
    pub at: [f64; 3],
    /// Its right, up and backward axes.
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub back: [f64; 3],
    /// The drone or the tool camera: the high chase view.
    pub drone: bool,
    pub interior: bool,
    /// How deep the lens is in a bore, 0 in the open.
    pub tunnel: f64,
    /// Numbers the cuts, so that a new shot snaps instead of easing.
    pub cut: i64,
}

/// Where the consist stands this frame, in true world space.
#[derive(Clone, Copy, Debug)]
pub struct Consist {
    /// The engine's centre.
    pub engine: [f64; 3],
    /// Eleven metres behind the last vehicle: the tail of the train.
    pub tail: f64,
    /// The cab's firebox and the headlamp, which warm the young steam.
    pub cab: [f64; 3],
    pub lamp: [f64; 3],
}

impl Consist {
    pub fn of(train: &crate::consist::Train) -> Self {
        let metres = |p: Vec3| [f64::from(p.x), f64::from(p.y), f64::from(p.z)];
        let on_engine = |local: [f64; 3]| {
            metres(train.vehicles[0].pose.transform_point(Vec3::new(
                local[0] as f32,
                local[1] as f32,
                local[2] as f32,
            )))
        };
        Self {
            engine: metres(train.vehicles[0].pose.position),
            tail: f64::from(train.vehicles[train.vehicles.len() - 1].pose.position.z) - 11.0,
            cab: on_engine(LOCO_ANCHORS.cab_glow),
            lamp: on_engine(LOCO_ANCHORS.headlamp),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Puff {
    alive: bool,
    kind: Kind,
    /// When it was born, on the ride's clock, and how long it lives.
    birth: f64,
    life: f64,
    /// Where it was born, how it was thrown, and the breeze it settles into.
    born: [f64; 3],
    thrown: [f64; 3],
    wind: [f64; 2],
    /// How fast its throw decays, sideways `th` and upwards `tv`, and how hard it rises.
    th: f64,
    tv: f64,
    buoy: f64,
    /// Size at birth, how far it grows and how fast, and how it keeps widening.
    r0: f64,
    rg: f64,
    tg: f64,
    rl: f64,
    /// Where it sits off the plume's centre line.
    offset: [f64; 3],
    /// Where in its roll it starts, how fast it rolls, the turn of its card and its spin.
    phase: f64,
    rate: f64,
    rot: f64,
    spin: f64,
    /// The atlas cell; a negative value is the mirrored copy of `-(cell + 1)`.
    variant: i32,
    alpha: f64,
    soot: f64,
    inside_at_birth: bool,
    /// Velocity of the emitter at birth, for stretching young puffs along the jet.
    streak: [f64; 3],
    // ---- evaluated every frame
    age: f64,
    at: [f64; 3],
    radius: f64,
    opacity: f64,
    ero: f64,
    brk: f64,
    soot_now: f64,
    stretch: f64,
    flow: [f64; 3],
    open: f64,
    day: f64,
    glow: f64,
    low_shade: f64,
    // ---- the draw list
    draw_alpha: f64,
    draw_ero: f64,
    depth: f64,
    tau: f64,
    tau_up: f64,
    last_draw: Option<u64>,
    land: f64,
    sun: f64,
    belly: f64,
    across: [f64; 3],
    screen: [f64; 2],
    screen_stretch: f64,
}

/// One gulp of exhaust: its size, place off the centre line, staying power and density.
#[derive(Clone, Copy, Default)]
struct Billow {
    size: f64,
    offset: [f64; 3],
    life: f64,
    density: f64,
}

/// A tunnel bore: where it opens, where it ends, and the arc length at the way out.
type Span = [f64; 3];

#[derive(Default)]
struct Emitter {
    prev_s: Option<f64>,
    prev_speed: f64,
    accel: f64,
    effort: f64,
    working: f64,
    was_in_tunnel: bool,
}

#[derive(Clone, Copy, Default)]
struct LocoPose {
    at: [f64; 3],
    forward: [f64; 3],
    lateral: [f64; 3],
    up: [f64; 3],
}

/// The steam. A resource: advance it, evaluate it, shape it, then read its
/// sprites.
#[derive(Resource)]
pub struct Plume {
    puffs: Box<[Puff]>,
    cursor: usize,
    acc: [f64; 9],
    burst: f64,
    billow: Billow,
    billow_phase: f64,
    spans: Vec<Span>,
    span_key: f64,
    rand: Rng,
    swell_rand: Rng,
    emitter: Emitter,
    alive: Vec<u32>,
    /// 0 beside the train .. 1 from the wide valley views: a distant camera is shown more of the trail.
    distant: f64,
    /// How far the plume has swollen toward the big chase view.
    aerial: f64,
    drift_x: f64,
    view_cut: Option<i64>,
    spine: Spine,
    lighting: light::Lighting,
    draw: Vec<u32>,
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

fn saturate(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}

pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// GLSL-style; also works with `e0 > e1` (a falling edge).
pub(crate) fn smoothstep(e0: f64, e1: f64, v: f64) -> f64 {
    let t = saturate((v - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

fn rail_x(world: &World, z: f64) -> f64 {
    world.track.x_f64_at(z)
}

fn rail_y(world: &World, z: f64) -> f64 {
    world.track.y_f64_at(z)
}

fn rail_z(world: &World, s: f64) -> f64 {
    world.track.z_of_s_f64_at(s)
}

/// A point of the line at arc length `s`: where `x`, how high, and at what depth.
fn rail_point(world: &World, s: f64) -> [f64; 3] {
    let z = rail_z(world, s);
    [rail_x(world, z), rail_y(world, z), z]
}

fn noise(world: &World, x: f64, lane: i32) -> f64 {
    world.noise.noise1_f64(x, lane)
}

fn span_at(spans: &[Span], z: f64, margin: f64) -> Option<Span> {
    spans
        .iter()
        .copied()
        .find(|span| z > span[0] - margin && z < span[1] + margin)
}

/// The locomotive's pose at any distance along the line, without its roll or bounce.
fn loco_pose(world: &World, s_front: f64) -> LocoPose {
    let loco = consist::spec(VehicleKind::Loco);
    let (front, rear) = (loco.pivot_front, loco.pivot_rear);
    let mid = (loco.length / 2.0 - front) / (rear - front);
    let a = rail_point(world, s_front - front);
    let b = rail_point(world, s_front - rear);
    let mix = |a: f64, b: f64| a + (b - a) * mid;
    let mut forward = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let n = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2])
        .sqrt()
        .max(0.0);
    let n = if n == 0.0 { 1.0 } else { n };
    forward = [forward[0] / n, forward[1] / n, forward[2] / n];
    // Up x forward, flattened.
    let mut lateral = [forward[2], 0.0, -forward[0]];
    let m = (lateral[0] * lateral[0] + lateral[2] * lateral[2]).sqrt();
    let m = if m == 0.0 { 1.0 } else { m };
    lateral = [lateral[0] / m, 0.0, lateral[2] / m];
    LocoPose {
        at: [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])],
        forward,
        lateral,
        up: [
            forward[1] * lateral[2],
            forward[2] * lateral[0] - forward[0] * lateral[2],
            -forward[1] * lateral[0],
        ],
    }
}

fn anchor_at(pose: &LocoPose, local: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|a| {
        pose.at[a] + pose.lateral[a] * local[0] + pose.up[a] * local[1] + pose.forward[a] * local[2]
    })
}

impl Plume {
    pub fn new() -> Self {
        Self::with_streams(MAIN_SEED, SWELL_SEED)
    }

    /// The streams at given states, as a fixture recorded them.
    pub fn with_streams(main: u32, swell: u32) -> Self {
        Self {
            puffs: vec![Puff::default(); CAPACITY].into_boxed_slice(),
            cursor: 0,
            acc: [0.0; 9],
            burst: 0.0,
            billow: Billow {
                size: 1.0,
                ..Billow::default()
            },
            billow_phase: 0.0,
            spans: Vec::new(),
            span_key: -1.0e9,
            rand: Rng::new(main),
            swell_rand: Rng::new(swell),
            emitter: Emitter {
                prev_speed: 18.0,
                effort: 0.65,
                ..Emitter::default()
            },
            alive: Vec::with_capacity(CAPACITY),
            distant: 0.0,
            aerial: 0.0,
            drift_x: 1.0,
            view_cut: None,
            spine: Spine::default(),
            lighting: light::Lighting::default(),
            draw: Vec::with_capacity(CAPACITY),
        }
    }

    fn alloc(&mut self) -> usize {
        let slot = self.cursor;
        self.cursor = (self.cursor + 1) % CAPACITY;
        slot
    }

    /// How far the plume has swollen toward the big chase view: the heft the smoke is lit with.
    pub fn aerial(&self) -> f64 {
        self.aerial
    }
}
