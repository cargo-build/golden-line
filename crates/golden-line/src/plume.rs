//! The steam itself, ported from `src/effects/plume.js`. Puffs are born in
//! world space at the chimney, the cylinder cocks and the safety valves, so
//! they hang in the air and trail behind the moving train. Each puff's motion
//! is closed-form in its age, which lets a jump rebuild the whole history in
//! one step.
//!
//! The arithmetic is `f64`, as the reference's doubles are: given the same
//! streams and the same frames, the same puffs come out. The fixture test
//! reads that.

pub(crate) mod field;
pub(crate) mod light;

use std::f64::consts::{PI, TAU};

use bevy::math::Vec3;
use bevy::prelude::Resource;

use crate::config::{TUNNEL_HALF_W, TUNNEL_SPRING};
use crate::consist::{self, LOCO_ANCHORS, VehicleKind};
use crate::core::Rng;
use crate::layout::SegmentType;
use crate::world::World;

/// Puffs the pool holds, as the reference's `CAPACITY`.
pub const CAPACITY: usize = 1900;
/// Cells in a puff atlas; the last four are torn shreds.
pub const ATLAS_VARIANTS: i32 = 16;
pub const WISPY_FIRST: i32 = 12;
/// Both streams are mulberry32 of these seeds, and `reset` never rewinds
/// them: a jump rebuilds the puffs, not the draws.
pub const MAIN_SEED: u32 = 1927;
pub const SWELL_SEED: u32 = 6201;

const HALF_W: f64 = TUNNEL_HALF_W as f64;
const SPRING: f64 = TUNNEL_SPRING as f64;
const RISE_TIME: f64 = 2.6;
const HISTORY: f64 = 7.2;
const LINGER: f64 = 1.5;
const SUBSTEP: f64 = 1.0 / 240.0;
/// Metres of travel per exhaust beat: four to a turn of the driving wheels.
const BEAT: f64 = consist::DRIVER_RADIUS * PI / 2.0;
/// A light breeze toward the sun side and back down the line.
const WIND: [f64; 2] = [0.85, -0.7];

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

/// One puff as the smoke shader draws it: the reference's five buffers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// Centre in render space, and its radius.
    pub place: [f32; 4],
    /// Rotation, atlas cell (negative for the mirrored copy), alpha, erosion.
    pub sprite: [f32; 4],
    /// Sun on it, sky openness, tunnel light, warm glow.
    pub light: [f32; 4],
    /// Stretch direction on screen, stretch amount, the land's sun and soot.
    pub shape: [f32; 4],
    /// Where it sits across the tube of the plume, and its break-up.
    pub across: [f32; 4],
}

impl Sprite {
    pub fn words(self) -> impl Iterator<Item = f32> {
        [self.place, self.sprite, self.light, self.shape, self.across]
            .into_iter()
            .flatten()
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

/// How a stretch of substeps is run: the engine's speed, how hard it is
/// working, and how long each substep lasts.
#[derive(Clone, Copy)]
struct Pace {
    speed: f64,
    effort: f64,
    working: f64,
    step: f64,
}

/// What every emitter of one substep shares.
#[derive(Clone, Copy)]
struct Emission {
    time: f64,
    s: f64,
    speed: f64,
    effort: f64,
    beat: f64,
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

const BINS: usize = 40;
const AGE_SPAN: f64 = 5.5;

/// A smooth spine through the puffs by age, with the radius of the tube
/// around it.
struct Spine {
    weight: [f64; BINS],
    at: [[f64; BINS]; 3],
    scatter: [f64; BINS],
    mass: [f64; BINS],
    radius: [f64; BINS],
    scratch: [f64; BINS],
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

/// Metres behind the front buffer where the chimney stands.
fn chimney_back() -> f64 {
    consist::spec(VehicleKind::Loco).length / 2.0 - LOCO_ANCHORS.chimney[2]
}

fn cocks_for(speed: f64, accel: f64) -> f64 {
    let crawling = if speed < 0.2 {
        0.28
    } else {
        smoothstep(8.5, 3.0, speed)
    };
    crawling.max(saturate((accel - 0.6) / 2.4))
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

/// One gulp of exhaust. `hash` is the reference's integer scramble of the gulp's number.
fn hash(i: i64, k: u32) -> f64 {
    let mut x = (((i + 1) as u32) ^ k.wrapping_mul(374_761_393)).wrapping_mul(2_654_435_761);
    x ^= x >> 15;
    x = x.wrapping_mul(2_246_822_519);
    x ^= x >> 13;
    f64::from(x) / 4_294_967_296.0
}

fn gulp_size(i: i64) -> f64 {
    let big = hash(i, 1);
    0.62 + 0.46 * hash(i, 2) + 0.56 * big * big * big
}

fn gulp_density(i: i64) -> f64 {
    if hash(i, 7) < 0.13 {
        0.68
    } else {
        0.86 + 0.26 * hash(i, 8)
    }
}

/// A firm lobe of the atlas.
fn firm_cell(rand: &mut Rng) -> i32 {
    (rand.next_f64() * f64::from(WISPY_FIRST)).floor() as i32
}

/// One of the torn shreds.
fn torn_cell(rand: &mut Rng) -> i32 {
    WISPY_FIRST + (rand.next_f64() * f64::from(ATLAS_VARIANTS - WISPY_FIRST)).floor() as i32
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

    fn effort_for(world: &World, speed: f64, accel: f64, s: f64) -> f64 {
        let z = rail_z(world, s);
        let climb = (rail_y(world, z + 4.0) - rail_y(world, z - 4.0)) / 8.0;
        clamp(
            0.66 + accel * 0.2 + climb * 26.0 + (speed - 18.0) * 0.008,
            0.3,
            1.3,
        )
    }

    fn refresh_spans(&mut self, world: &World, z: f64) {
        if (z - self.span_key).abs() < 60.0 {
            return;
        }
        self.span_key = z;
        self.spans.clear();
        for segment in world
            .layout
            .in_range((z - 900.0) as f32, (z + 700.0) as f32)
        {
            if segment.kind != SegmentType::Tunnel {
                continue;
            }
            let feature = world.terrain.feature(&segment);
            let (enter, leave) = world.terrain.tunnel_span(&feature);
            self.spans.push([
                f64::from(enter),
                f64::from(leave),
                world.track.s_of_z_f64_at(f64::from(leave)),
            ]);
        }
    }

    fn alloc(&mut self) -> usize {
        let slot = self.cursor;
        self.cursor = (self.cursor + 1) % CAPACITY;
        slot
    }

    fn set_billow(&mut self, phase: f64) {
        let i = phase.floor() as i64;
        let t = phase - phase.floor();
        let f = t * t * (3.0 - 2.0 * t);
        let j = i + 1;
        self.billow.size = lerp(gulp_size(i), gulp_size(j), f);
        self.billow.offset = [
            (lerp(hash(i, 3), hash(j, 3), f) - 0.5) * 1.2,
            (lerp(hash(i, 4), hash(j, 4), f) - 0.47) * 0.76,
            (lerp(hash(i, 5), hash(j, 5), f) - 0.5) * 0.7,
        ];
        self.billow.life = 0.74 + 0.48 * lerp(hash(i, 6), hash(j, 6), f);
        self.billow.density = lerp(gulp_density(i), gulp_density(j), f);
    }

    /// One substep of the emitters at absolute time `t`, the engine front at arc length `s`.
    fn emit(&mut self, world: &World, t: f64, s: f64, pace: Pace) {
        let Pace {
            speed,
            effort,
            working,
            step: h,
        } = pace;
        let beats = s / BEAT;
        let frac = (beats % 1.0 + 1.0) % 1.0;
        let chuff = beats.floor();
        let lump = ((frac - 0.22) * PI * 2.0).cos().max(0.0);
        let beat = lump * lump;
        // At a crawl each beat is a separate ball; at speed they merge into a rolling column.
        let pulse_depth = lerp(0.85, 0.34, smoothstep(4.0, 20.0, speed))
            * (1.0 - 0.55 * smoothstep(21.0, 34.0, speed));
        let pulse = 1.0 - pulse_depth + pulse_depth * beat * 4.0;
        let strength = 0.78
            + 0.22 * f64::from((chuff as u64).wrapping_mul(2_654_435_761) as u32) / 4_294_967_296.0;

        // Gulps of exhaust: about four a second at speed. Most of each gulp's steam leaves in its middle.
        self.billow_phase += h
            * lerp(1.7, 2.5, smoothstep(3.0, 17.0, speed))
            * (1.0 + 0.4 * noise(world, t * 1.9, 91));
        self.set_billow(self.billow_phase);
        let swell = ((self.billow_phase % 1.0) * PI).sin();
        let gulp = 0.87 + 0.26 * swell * swell;

        let pace = 12.0 + 1.5 * speed.min(36.0);
        self.acc[Kind::Core as usize] += pace * pulse * gulp * (0.7 + 0.3 * effort) * strength * h;
        self.acc[Kind::Knuckle as usize] += pace * 1.08 * pulse * gulp * (0.75 + 0.25 * effort) * h;
        self.acc[Kind::Jet as usize] += (20.0 + 1.7 * speed.min(36.0)) * (0.7 + beat * 1.2) * h;
        self.acc[Kind::Wisp as usize] += (9.0 + 0.7 * speed.min(36.0)) * h;
        if self.burst > 0.0 {
            self.acc[Kind::Burst as usize] += 16.0 * h;
        }
        // The bore breathes out behind the engine for a few seconds after the chimney has cleared it.
        for i in 0..self.spans.len() {
            let span = self.spans[i];
            let since = (s - chimney_back() - span[2]) / speed.max(6.0);
            if !(-0.3..=6.0).contains(&since) {
                continue;
            }
            self.acc[Kind::Mouth as usize] += 34.0
                * smoothstep(-0.3, 0.25, since)
                * (0.28 + 0.72 * (-since / 2.2).exp())
                * (1.0 - smoothstep(4.4, 6.0, since))
                * (0.55 + 0.9 * (noise(world, t * 1.7, 93) + 0.45).max(0.0))
                * h;
            while self.acc[Kind::Mouth as usize] >= 1.0 {
                self.acc[Kind::Mouth as usize] -= 1.0;
                self.spawn_mouth(world, t, span, speed);
            }
        }
        self.acc[Kind::Swell as usize] +=
            (6.0 + 0.85 * speed.min(24.0)) * (0.75 + pulse * 0.25) * h;
        while self.acc[Kind::Swell as usize] >= 1.0 {
            self.acc[Kind::Swell as usize] -= 1.0;
            self.spawn_swell(world, t, s, speed, effort * strength, beat);
        }
        let chimney = Emission {
            time: t,
            s,
            speed,
            effort: effort * strength,
            beat,
        };
        for kind in [Kind::Wisp, Kind::Jet, Kind::Core, Kind::Knuckle] {
            while self.acc[kind as usize] >= 1.0 {
                self.acc[kind as usize] -= 1.0;
                self.spawn(world, kind, &chimney, 1.0);
            }
        }
        let plain = Emission { effort, ..chimney };
        while self.acc[Kind::Burst as usize] >= 1.0 {
            self.acc[Kind::Burst as usize] -= 1.0;
            self.spawn(world, Kind::Burst, &plain, 1.0);
        }

        // Drain cocks blow when starting, creeping or pulling hard; the two cylinders alternate.
        if working > 0.02 {
            let side_beat = if chuff % 2.0 == 0.0 { 1.0 } else { -1.0 };
            self.acc[Kind::Cock as usize] += 112.0 * working * (0.65 + beat * 1.4) * h;
            while self.acc[Kind::Cock as usize] >= 1.0 {
                self.acc[Kind::Cock as usize] -= 1.0;
                let side = if self.rand.next_f64() < 0.72 {
                    side_beat
                } else {
                    -side_beat
                };
                self.spawn(world, Kind::Cock, &plain, side);
            }
        }
        // The safety valves lift now and then, longer when the engine is standing with a full head of steam.
        let cycle = ((t / 21.0 + 0.13) % 1.0 + 1.0) % 1.0;
        let share = if speed < 5.0 { 0.55 } else { 0.36 };
        if cycle < share {
            let ease = smoothstep(0.0, 0.04, cycle) * smoothstep(share, share - 0.05, cycle);
            self.acc[Kind::Valve as usize] += 64.0 * ease * h;
            while self.acc[Kind::Valve as usize] >= 1.0 {
                self.acc[Kind::Valve as usize] -= 1.0;
                self.spawn(world, Kind::Valve, &plain, 1.0);
            }
        }
    }

    /// Rebuild the recent past as if the engine had been running steadily up to this moment.
    pub fn reset(&mut self, world: &World, frame: &Frame) {
        self.lighting.jump();
        for puff in &mut self.puffs {
            puff.alive = false;
        }
        self.cursor = 0;
        self.acc = [0.0; 9];
        self.burst = 0.0;
        let Frame {
            time,
            s_front,
            speed,
            ..
        } = *frame;
        self.billow_phase = (time - HISTORY).max(0.0) * 2.5;
        let effort = Self::effort_for(world, speed, 0.0, s_front);
        let working = cocks_for(speed, 0.0);
        let pace = Pace {
            speed,
            effort,
            working,
            step: SUBSTEP,
        };
        self.refresh_spans(world, rail_z(world, s_front));
        let mut was_inside = None;
        let mut tick = 0u32;
        let mut back = HISTORY;
        while back > 0.0 {
            let s = s_front - speed * back;
            if tick.is_multiple_of(12) {
                let inside = span_at(&self.spans, rail_z(world, s - chimney_back()), 0.0).is_some();
                if was_inside == Some(true) && !inside {
                    self.burst = 1.3;
                }
                was_inside = Some(inside);
            }
            tick += 1;
            self.burst = (self.burst - SUBSTEP).max(0.0);
            self.emit(world, time - back, s, pace);
            back -= SUBSTEP;
        }
        self.emitter.was_in_tunnel = was_inside.unwrap_or(false);
        self.emitter.prev_s = Some(s_front);
        self.emitter.prev_speed = speed;
        self.emitter.accel = 0.0;
        self.emitter.effort = effort;
        self.emitter.working = working;
    }

    /// One frame. The first frame, and any jump of the train, rebuilds the history.
    pub fn advance(&mut self, world: &World, frame: &Frame) {
        let Frame {
            dt,
            time,
            s_front: s,
            speed,
        } = *frame;
        self.refresh_spans(world, rail_z(world, s));
        let Some(prev) = self.emitter.prev_s.filter(|prev| (s - prev).abs() <= 25.0) else {
            self.reset(world, frame);
            return;
        };
        if dt <= 0.0 {
            return;
        }
        let accel = (speed - self.emitter.prev_speed) / dt;
        self.emitter.accel += (accel - self.emitter.accel) * (1.0 - (-dt * 3.0).exp());
        self.emitter.effort += (Self::effort_for(world, speed, self.emitter.accel, s)
            - self.emitter.effort)
            * (1.0 - (-dt * 1.6).exp());
        let target = cocks_for(speed, self.emitter.accel);
        let closing = if target > self.emitter.working {
            5.0
        } else {
            1.1
        };
        self.emitter.working += (target - self.emitter.working) * (1.0 - (-dt * closing).exp());

        let inside = span_at(&self.spans, rail_z(world, s - chimney_back()), 0.0).is_some();
        if self.emitter.was_in_tunnel && !inside {
            self.burst = 1.3;
        }
        self.emitter.was_in_tunnel = inside;
        self.burst = (self.burst - dt).max(0.0);

        let steps = (dt / SUBSTEP).ceil().clamp(1.0, 24.0) as usize;
        let pace = Pace {
            speed,
            effort: self.emitter.effort,
            working: self.emitter.working,
            step: dt / steps as f64,
        };
        let (s0, t0) = (prev, time - dt);
        for i in 1..=steps {
            let f = i as f64 / steps as f64;
            self.emit(world, t0 + dt * f, s0 + (s - s0) * f, pace);
        }
        self.emitter.prev_s = Some(s);
        self.emitter.prev_speed = speed;
    }
}

impl Plume {
    /// A puff of the main stream: the chimney's CORE, KNUCKLE, WISP and JET, the bore's stale smoke
    /// (BURST), and the cocks and valves of their fittings.
    #[allow(clippy::too_many_lines)]
    fn spawn(&mut self, world: &World, kind: Kind, e: &Emission, side: f64) {
        let slot = self.alloc();
        let loco = loco_pose(world, e.s);
        let Self {
            puffs,
            rand,
            spans,
            billow,
            ..
        } = self;
        let puff = &mut puffs[slot];
        *puff = Puff {
            alive: true,
            kind,
            birth: e.time,
            ..Puff::default()
        };
        puff.rot = rand.range_f64(0.0, TAU);
        puff.spin = rand.range_f64(-0.35, 0.35);
        puff.phase = rand.range_f64(0.0, 100.0);
        puff.rate = rand.range_f64(0.7, 1.4);
        // Coherent in birth time, so neighbouring puffs swell and wander together: the big lumps of the plume.
        let (s1, s2, s3) = (
            noise(world, e.time * 2.3, 71),
            noise(world, e.time * 2.1, 72),
            noise(world, e.time * 1.7, 73),
        );
        let (big, huge) = (
            noise(world, e.time * 0.9, 74),
            noise(world, e.time * 0.42, 75),
        );
        let wind = 1.0 + 0.35 * noise(world, e.time * 0.23, 76);
        puff.wind = [WIND[0] * wind + 0.35 * huge, WIND[1] * wind + 0.3 * s3];
        let at_chimney = matches!(
            kind,
            Kind::Core | Kind::Burst | Kind::Knuckle | Kind::Wisp | Kind::Jet
        );
        let mut local = LOCO_ANCHORS.chimney;
        let (effort, speed, beat) = (e.effort, e.speed, e.beat);
        let (fwd, mut up, mut out);
        let mut jitter = 0.1;
        match kind {
            Kind::Core | Kind::Burst => {
                let swell = (1.0 + 0.16 * big + 0.12 * huge) * billow.size;
                puff.life = rand.range_f64(2.8, 4.1)
                    * billow.life
                    * (if kind == Kind::Burst { 0.85 } else { 1.0 });
                puff.r0 = rand.range_f64(0.27, 0.35);
                puff.rg = rand.range_f64(1.25, 1.9) * swell * (0.85 + 0.2 * effort);
                puff.tg = rand.range_f64(1.15, 1.6);
                puff.rl = rand.range_f64(0.07, 0.14);
                puff.th = rand.range_f64(0.34, 0.52);
                puff.tv = rand.range_f64(0.5, 0.68);
                puff.buoy = rand.range_f64(0.48, 0.76) + 0.22 * s1 + 0.2 * billow.offset[1];
                fwd = speed * rand.range_f64(0.84, 0.93);
                up = (5.4 + 2.2 * effort)
                    * (0.84 + 0.32 * beat)
                    * rand.range_f64(0.92, 1.08)
                    * (1.0 + 0.1 * big + 0.12 * billow.offset[1]);
                out = rand.range_f64(-0.5, 0.5);
                puff.offset = [
                    billow.offset[0] * 0.9 + s1 * 0.2 + rand.range_f64(-0.28, 0.28),
                    billow.offset[1] * 0.85 + s2 * 0.18 + rand.range_f64(-0.22, 0.22),
                    billow.offset[2] * 0.8 + s3 * 0.2 + rand.range_f64(-0.55, 0.55),
                ];
                puff.variant = firm_cell(rand);
                puff.alpha = rand.range_f64(0.74, 0.9) * billow.density;
                // Patches of warmer, dirtier and cleaner steam roll out together.
                puff.soot = saturate(
                    0.03 + 0.2 * noise(world, e.time * 1.3, 77).max(0.0) * effort
                        + 0.08 * noise(world, e.time * 3.4, 78).max(0.0)
                        + rand.range_f64(0.0, 0.07),
                );
                if kind == Kind::Burst {
                    // The bore's stale smoke dragged out with the engine: thinner, greyer, spreading wide.
                    puff.buoy += 0.5;
                    up *= 0.8;
                    puff.rg *= 1.2;
                    out = rand.range_f64(-2.4, 2.4);
                    puff.alpha *= 0.6;
                    puff.soot = saturate(puff.soot + 0.16);
                }
            }
            Kind::Knuckle => {
                // Smaller billows riding on the skin of the main mass: the cauliflower surface.
                let a = rand.next_f64() * TAU;
                let c = rand.range_f64(-0.65, 0.9);
                let r = (1.0 - c * c).sqrt();
                puff.life = rand.range_f64(1.8, 3.2) * billow.life;
                puff.r0 = rand.range_f64(0.15, 0.24);
                let skin = rand.next_f64();
                puff.rg = (0.4 + 1.15 * skin * skin) * billow.size * (1.0 + 0.14 * big);
                puff.tg = rand.range_f64(0.95, 1.5);
                puff.rl = rand.range_f64(0.05, 0.12);
                puff.th = rand.range_f64(0.36, 0.52);
                puff.tv = rand.range_f64(0.5, 0.68);
                puff.buoy = rand.range_f64(0.48, 0.78) + 0.22 * s1 + 0.2 * billow.offset[1];
                fwd = speed * rand.range_f64(0.83, 0.93);
                up = (5.4 + 2.2 * effort)
                    * (0.84 + 0.32 * beat)
                    * rand.range_f64(0.9, 1.08)
                    * (1.0 + 0.1 * big + 0.12 * billow.offset[1]);
                out = rand.range_f64(-0.7, 0.7);
                let reach = rand.range_f64(0.85, 1.35);
                puff.offset = [
                    billow.offset[0] * 0.9 + a.cos() * r * reach,
                    billow.offset[1] * 0.85 + c * reach * 0.82,
                    billow.offset[2] * 0.9 + a.sin() * r * reach,
                ];
                puff.variant = firm_cell(rand);
                puff.alpha = rand.range_f64(0.6, 0.82) * billow.density;
                puff.soot = saturate(0.03 + rand.range_f64(0.0, 0.08));
                jitter = 0.16;
            }
            Kind::Wisp => {
                // Torn shreds pulled off the flanks and belly where the plume breaks up. They stay
                // hidden inside the young exhaust and only show once the mass starts to come apart.
                let a = rand.next_f64() * TAU;
                let c = rand.range_f64(-0.8, 0.45);
                let r = (1.0 - c * c).sqrt();
                puff.life = rand.range_f64(2.2, 4.0) * billow.life;
                puff.r0 = 0.18;
                puff.rg = rand.range_f64(0.75, 1.45);
                puff.tg = rand.range_f64(1.1, 1.8);
                puff.rl = rand.range_f64(0.14, 0.3);
                puff.th = rand.range_f64(0.36, 0.56);
                puff.tv = rand.range_f64(0.5, 0.7);
                puff.buoy = rand.range_f64(0.3, 0.8);
                fwd = speed * rand.range_f64(0.8, 0.93);
                up = (5.2 + 2.1 * effort) * rand.range_f64(0.78, 1.04);
                out = rand.range_f64(-1.3, 1.3);
                let reach = rand.range_f64(0.9, 1.5);
                puff.offset = [
                    billow.offset[0] + a.cos() * r * reach,
                    billow.offset[1] * 0.6 + c * reach * 0.8,
                    billow.offset[2] + a.sin() * r * reach,
                ];
                puff.variant = torn_cell(rand);
                puff.alpha = rand.range_f64(0.5, 0.72);
                puff.soot = saturate(0.04 + rand.range_f64(0.0, 0.1));
                jitter = 0.2;
            }
            Kind::Jet => {
                // The hard blast at the lip: small, dense and fast, gone within a few metres.
                puff.life = rand.range_f64(0.55, 0.9);
                puff.r0 = rand.range_f64(0.25, 0.3);
                puff.rg = rand.range_f64(0.6, 0.92);
                puff.tg = 0.42;
                puff.rl = 0.26;
                puff.th = rand.range_f64(0.36, 0.5);
                puff.tv = rand.range_f64(0.5, 0.66);
                puff.buoy = rand.range_f64(0.55, 0.85);
                fwd = speed * rand.range_f64(0.87, 0.94);
                up = (5.9 + 2.4 * effort) * (0.88 + 0.26 * beat) * rand.range_f64(0.88, 1.06);
                out = rand.range_f64(-0.3, 0.3);
                puff.offset = [
                    rand.range_f64(-0.22, 0.22),
                    rand.range_f64(-0.22, 0.22),
                    rand.range_f64(-0.22, 0.22),
                ];
                puff.variant = firm_cell(rand);
                puff.alpha = rand.range_f64(0.86, 0.98);
                puff.soot =
                    saturate(0.2 + rand.range_f64(0.0, 0.12) + 0.14 * (effort - 0.6).max(0.0));
                jitter = 0.045;
            }
            Kind::Cock => {
                // Cylinder drain cocks: hard flat jets either side that bloom and vanish.
                local = LOCO_ANCHORS.cylinder_cocks[usize::from(side <= 0.0)];
                puff.life = rand.range_f64(0.6, 2.1);
                puff.r0 = 0.07;
                puff.rg = rand.range_f64(0.3, 0.85);
                puff.tg = 0.5;
                puff.rl = rand.range_f64(0.2, 0.55);
                puff.th = rand.range_f64(0.22, 0.62);
                puff.tv = 0.5;
                puff.buoy = rand.range_f64(0.2, 1.9);
                fwd = speed * rand.range_f64(0.6, 0.98) + rand.range_f64(-1.0, 4.5);
                up = rand.range_f64(-1.5, 0.9);
                let (die, dice) = (rand.next_f64(), rand.next_f64());
                out = side * (2.5 + 11.0 * die * dice + rand.range_f64(0.0, 1.5));
                puff.offset = [
                    rand.range_f64(-0.5, 0.5),
                    rand.range_f64(-0.15, 0.5),
                    rand.range_f64(-0.5, 0.5),
                ];
                puff.variant = if rand.next_f64() < 0.4 {
                    torn_cell(rand)
                } else {
                    firm_cell(rand)
                };
                puff.alpha = rand.range_f64(0.2, 0.42);
                jitter = 0.16;
            }
            Kind::Valve => {
                // Safety valves: a short, hot, very white feather of steam above the firebox. It
                // condenses and is gone within a couple of metres, so it never hangs about as a
                // faint ball of its own.
                local = LOCO_ANCHORS.safety_valves;
                puff.life = rand.range_f64(0.13, 0.23);
                puff.r0 = 0.13;
                puff.rg = rand.range_f64(0.24, 0.42);
                puff.tg = 0.4;
                puff.rl = 0.2;
                puff.th = rand.range_f64(0.3, 0.4);
                puff.tv = 0.3;
                puff.buoy = rand.range_f64(0.5, 0.9);
                fwd = speed * rand.range_f64(0.86, 0.95);
                up = rand.range_f64(3.4, 5.0);
                out = rand.range_f64(-0.5, 0.5);
                puff.offset = [
                    rand.range_f64(-0.3, 0.3),
                    rand.range_f64(-0.3, 0.3),
                    rand.range_f64(-0.3, 0.3),
                ];
                puff.variant = if rand.next_f64() < 0.5 {
                    torn_cell(rand)
                } else {
                    firm_cell(rand)
                };
                puff.alpha = rand.range_f64(0.34, 0.5);
                jitter = 0.05;
            }
            Kind::Swell | Kind::Mouth => unreachable!("born by their own emitters"),
        }
        // Hot steam spreads upward and sideways far more readily than it sags.
        if matches!(kind, Kind::Core | Kind::Knuckle) && puff.offset[1] < 0.0 {
            puff.offset[1] *= 0.55;
        }
        // No lone ball may pop out of the top: anything reaching far above the rest is drawn back in.
        if matches!(kind, Kind::Core | Kind::Knuckle | Kind::Wisp) && puff.offset[1] > 0.6 {
            puff.offset[1] = 0.6 + (puff.offset[1] - 0.6) * 0.2;
        }
        // At speed the slipstream shreds the plume sooner, and each puff is smeared wider.
        let fast = smoothstep(19.0, 36.0, speed);
        if matches!(kind, Kind::Core | Kind::Knuckle | Kind::Wisp) {
            puff.life *= 1.0 - 0.3 * fast;
            puff.rg *= 1.0 + 0.2 * fast;
            puff.th *= 1.0 - 0.12 * fast;
            let tight = 1.0 - 0.34 * fast;
            puff.offset = puff.offset.map(|v| v * tight);
        }
        // Mirrored copies double the library.
        if rand.next_f64() < 0.5 {
            puff.variant = -(puff.variant + 1);
        }
        let at = anchor_at(&loco, local);
        let dx = rand.range_f64(-jitter, jitter);
        let rise = if kind == Kind::Jet {
            rand.range_f64(0.02, 0.1)
        } else if at_chimney {
            // The broader puffs start just clear of the lip.
            rand.range_f64(0.16, 0.3)
        } else {
            rand.range_f64(-0.04, 0.12)
        };
        let dz = rand.range_f64(-jitter, jitter);
        puff.born = [at[0] + dx, at[1] + rise, at[2] + dz];
        puff.thrown = [
            loco.forward[0] * fwd + loco.lateral[0] * out,
            loco.forward[1] * fwd + up,
            loco.forward[2] * fwd + loco.lateral[2] * out,
        ];
        puff.streak = loco.forward.map(|v| v * speed);
        let inside = span_at(spans, puff.born[2], 0.0).is_some();
        puff.inside_at_birth = inside;
        if inside {
            puff.life *= 0.8;
            puff.wind[0] *= 0.2;
            puff.wind[1] *= 0.2;
        }
    }

    /// A billow of the high chase view. Its offsets are a place in the plume's cross-section (a
    /// unit disc), not a multiple of its own size, so it fills out the swelling tube whatever its
    /// scale. It draws on its own stream, so every low view of the plume is the same whether or
    /// not these are shown.
    #[allow(clippy::too_many_lines)]
    fn spawn_swell(
        &mut self,
        world: &World,
        birth: f64,
        s_front: f64,
        speed: f64,
        effort: f64,
        beat: f64,
    ) {
        let slot = self.alloc();
        let loco = loco_pose(world, s_front);
        let Self {
            puffs,
            swell_rand: rand,
            spans,
            billow,
            ..
        } = self;
        let puff = &mut puffs[slot];
        *puff = Puff {
            alive: true,
            kind: Kind::Swell,
            birth,
            ..Puff::default()
        };
        puff.rot = rand.range_f64(0.0, TAU);
        puff.spin = rand.range_f64(-0.28, 0.28);
        puff.phase = rand.range_f64(0.0, 100.0);
        puff.rate = rand.range_f64(0.6, 1.2);
        let s1 = noise(world, birth * 2.3, 71);
        let s3 = noise(world, birth * 1.7, 73);
        let huge = noise(world, birth * 0.42, 75);
        let wind = 1.0 + 0.35 * noise(world, birth * 0.23, 76);
        puff.wind = [WIND[0] * wind + 0.35 * huge, WIND[1] * wind + 0.3 * s3];
        // A wide spread of lifetimes, so the tail thins out in stages instead of stopping at a rounded end.
        puff.life =
            rand.range_f64(2.9, 4.8) * billow.life * (1.0 - 0.3 * smoothstep(19.0, 36.0, speed));
        // Three clearly different sizes: a few great domes, middling billows and many small heads.
        let pick = rand.next_f64();
        let size = if pick < 0.17 {
            rand.range_f64(2.3, 3.0)
        } else if pick < 0.52 {
            rand.range_f64(1.35, 1.95)
        } else {
            rand.range_f64(0.6, 1.1)
        };
        let small = pick >= 0.52;
        puff.r0 = 0.24;
        puff.rg = size * (0.9 + 0.18 * billow.size);
        puff.tg = rand.range_f64(1.1, 1.9);
        puff.rl = rand.range_f64(0.06, 0.16);
        puff.th = rand.range_f64(0.38, 0.52);
        puff.tv = rand.range_f64(0.5, 0.68);
        puff.buoy = rand.range_f64(0.48, 0.76) + 0.2 * s1 + 0.2 * billow.offset[1];
        let fwd = speed * rand.range_f64(0.83, 0.92);
        let up = (5.4 + 2.2 * effort) * (0.84 + 0.32 * beat) * rand.range_f64(0.92, 1.08);
        let out = rand.range_f64(-0.5, 0.5);
        // Small heads ride on the skin of the tube, the great domes sit nearer its middle.
        let a = rand.next_f64() * TAU;
        let reach = if small {
            rand.range_f64(0.55, 0.9)
        } else {
            rand.range_f64(0.15, 0.7)
        };
        puff.offset = [
            a.cos() * reach + billow.offset[0] * 0.4,
            a.sin() * reach * 0.9 + billow.offset[1] * 0.5,
            rand.range_f64(-0.55, 0.55),
        ];
        puff.variant = firm_cell(rand);
        if rand.next_f64() < 0.5 {
            puff.variant = -(puff.variant + 1);
        }
        puff.alpha = (if small {
            rand.range_f64(0.7, 0.9)
        } else {
            rand.range_f64(0.62, 0.82)
        }) * billow.density;
        puff.soot = saturate(0.02 + rand.range_f64(0.0, 0.07));
        let at = anchor_at(&loco, LOCO_ANCHORS.chimney);
        puff.born = [
            at[0] + rand.range_f64(-0.15, 0.15),
            at[1] + rand.range_f64(0.16, 0.3),
            at[2] + rand.range_f64(-0.15, 0.15),
        ];
        puff.thrown = [
            loco.forward[0] * fwd + loco.lateral[0] * out,
            loco.forward[1] * fwd + up,
            loco.forward[2] * fwd + loco.lateral[2] * out,
        ];
        puff.streak = loco.forward.map(|v| v * speed);
        let inside = span_at(spans, puff.born[2], 0.0).is_some();
        puff.inside_at_birth = inside;
        if inside {
            puff.life *= 0.8;
            puff.wind[0] *= 0.2;
            puff.wind[1] *= 0.2;
        }
    }

    /// Smoke the engine has left filling the bore, dragged out after it: it spills from under the
    /// crown of the way out, rolls up the face of the portal and thins in the open air.
    fn spawn_mouth(&mut self, world: &World, birth: f64, span: Span, speed: f64) {
        let slot = self.alloc();
        let Self {
            puffs,
            swell_rand: rand,
            ..
        } = self;
        let puff = &mut puffs[slot];
        *puff = Puff {
            alive: true,
            kind: Kind::Mouth,
            birth,
            ..Puff::default()
        };
        puff.rot = rand.range_f64(0.0, TAU);
        puff.spin = rand.range_f64(-0.45, 0.45);
        puff.phase = rand.range_f64(0.0, 100.0);
        puff.rate = rand.range_f64(0.8, 1.5);
        puff.wind = [WIND[0] * 0.7, 0.15];
        puff.life = rand.range_f64(2.4, 4.8);
        puff.r0 = rand.range_f64(0.45, 0.75);
        let big = rand.next_f64() < 0.2;
        puff.rg = if big {
            rand.range_f64(1.6, 2.3)
        } else {
            rand.range_f64(0.45, 1.2)
        };
        puff.tg = rand.range_f64(1.0, 1.8);
        puff.rl = rand.range_f64(0.08, 0.2);
        puff.th = rand.range_f64(0.8, 1.5);
        puff.tv = 0.8;
        // Warm and trapped until now: it rolls up the face of the portal.
        puff.buoy = rand.range_f64(1.7, 3.7);
        let z = span[1] - rand.range_f64(1.2, 6.5);
        let d = rand.range_f64(-1.0, 1.0) * rand.range_f64(0.5, 4.0);
        let crown = SPRING + (HALF_W * HALF_W - d * d).max(0.0).sqrt();
        puff.born = [
            rail_x(world, z) + d,
            rail_y(world, z) + crown - rand.range_f64(1.1, 2.2),
            z,
        ];
        let outward = rand.range_f64(2.2, 5.2) * (0.55 + 0.45 * (speed / 18.0).min(1.0));
        puff.thrown = [
            d * rand.range_f64(0.1, 0.55),
            rand.range_f64(0.1, 1.9),
            outward,
        ];
        puff.offset = [
            rand.range_f64(-0.35, 0.35),
            rand.range_f64(-0.25, 0.35),
            rand.range_f64(-0.3, 0.3),
        ];
        puff.variant = if rand.next_f64() < 0.45 {
            torn_cell(rand)
        } else {
            firm_cell(rand)
        };
        if rand.next_f64() < 0.5 {
            puff.variant = -(puff.variant + 1);
        }
        puff.alpha = rand.range_f64(0.34, 0.58);
        puff.soot = rand.range_f64(0.22, 0.42);
        puff.inside_at_birth = true;
    }
}

/// How opaque a puff is at a fraction `u` of its showing, how much its edges
/// are eaten (`ero`) and how far it is torn (`brk`).
fn weather(p: &Puff, age: f64, u: f64, aerial: f64, far_off: f64) -> (f64, f64, f64) {
    if p.kind == Kind::Swell {
        // Grows out of the young exhaust (never seen arriving), swells, then tears and thins away.
        (
            p.alpha * aerial * smoothstep(0.22, 0.85, age) * (1.0 - smoothstep(0.7, 1.0, u)),
            0.06 + 0.22 * smoothstep(0.9, 2.6, age) + 0.62 * smoothstep(0.5, 0.97, u),
            0.7 * smoothstep(0.45, 0.88, u),
        )
    } else if p.kind.body() {
        // The big view keeps its tail full for longer.
        let held = far_off.max(0.8 * aerial);
        (
            p.alpha
                * smoothstep(0.0, 0.035, age)
                * (1.0 - smoothstep(0.52, 1.0, u))
                * lerp(1.0, lerp(0.6, 0.86, aerial), smoothstep(1.0, 3.0, age))
                * (1.0 - 0.4 * smoothstep(2.0, 3.4, age) * (1.0 - held)),
            0.05 + 0.3 * smoothstep(0.35, 1.9, age) + 0.62 * smoothstep(0.44, 0.98, u),
            smoothstep(0.65, 2.3, age) * (1.0 - 0.45 * aerial * (1.0 - smoothstep(0.5, 0.85, u))),
        )
    } else if p.kind == Kind::Mouth {
        (
            p.alpha * smoothstep(0.0, 0.55, age) * (1.0 - smoothstep(0.55, 1.0, u)),
            0.14 + 0.24 * smoothstep(0.8, 2.6, age) + 0.5 * smoothstep(0.55, 0.98, u),
            0.3 + 0.45 * smoothstep(0.8, 2.6, age),
        )
    } else if p.kind == Kind::Wisp {
        (
            p.alpha * smoothstep(0.5, 1.3, age) * (1.0 - smoothstep(0.52, 1.0, u)),
            0.26 + 0.34 * smoothstep(1.2, 3.2, age) + 0.36 * smoothstep(0.5, 1.0, u),
            0.42 + 0.5 * smoothstep(1.0, 3.0, age),
        )
    } else if p.kind == Kind::Jet {
        // The lip must never show a gap, so the blast is solid from its first instant.
        (
            p.alpha * smoothstep(-0.012, 0.012, age) * (1.0 - smoothstep(0.5, 1.0, u)),
            0.02 + 0.5 * smoothstep(0.5, 1.0, u),
            0.0,
        )
    } else {
        let valve = p.kind == Kind::Valve;
        let mut a = p.alpha
            * smoothstep(0.0, if valve { 0.02 } else { 0.035 }, age)
            * (1.0 - smoothstep(if valve { 0.15 } else { 0.45 }, 1.0, u));
        let ero = if valve {
            0.04 + 0.86 * smoothstep(0.2, 0.95, u)
        } else {
            0.2 + 0.7 * smoothstep(0.15, 0.95, u)
        };
        let mut brk = 0.0;
        // The drain-cock jets break into shreds as they spread, so none is left behind as a soft disc.
        if p.kind == Kind::Cock {
            brk = 0.85 * smoothstep(0.2, 0.75, u);
            a *= 1.0 - 0.3 * smoothstep(0.35, 0.8, u);
        }
        (a, ero, brk)
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Plume {
    /// Where every live puff stands this frame, given its age. `lamps` is how far the lamps are
    /// lit, 0 by day.
    #[allow(clippy::too_many_lines)]
    pub fn evaluate(
        &mut self,
        world: &World,
        frame: &Frame,
        view: &View,
        train: &Consist,
        lamps: f64,
    ) {
        let Frame {
            dt: _,
            time,
            s_front,
            speed,
            ..
        } = *frame;
        self.alive.clear();
        // Keep the trailing plume above the carriage roofs rather than inside the saloons.
        let roof_z = loco_pose(world, s_front).at[2] - 1.5;
        let trail_stretch = smoothstep(2.0, 9.0, speed);
        // From far off, the thinned end of the trail still reads as a pale line against the land (we
        // see through far more of it per pixel), so a distant camera is shown more of it.
        let far_off = smoothstep(130.0, 270.0, distance(train.engine, view.at));
        let persist = lerp(1.0, LINGER, far_off);
        self.distant = far_off;
        let aerial = self.watch_view(world, frame, view, train.engine, far_off);
        let drift_x = self.drift_x;
        // Is the camera still looking out through a tunnel mouth? Seen from inside the bore against
        // the blinding mouth, the dense blast at the lip stands dark.
        let mut bore = 0.0;
        if let Some(around) = span_at(&self.spans, view.at[2], 0.0)
            && (view.at[0] - rail_x(world, view.at[2])).abs() < HALF_W + 1.0
            && view.at[1] - rail_y(world, view.at[2]) < SPRING + HALF_W
        {
            bore = smoothstep(
                0.0,
                5.0,
                (view.at[2] - around[0]).min(around[1] - view.at[2]),
            );
        }

        let Self {
            puffs,
            spans,
            alive,
            ..
        } = self;
        for slot in 0..CAPACITY {
            let mut p = puffs[slot];
            if !p.alive {
                continue;
            }
            let age = time - p.birth;
            if age >= p.life * LINGER {
                p.alive = false;
                puffs[slot] = p;
                continue;
            }
            if p.kind == Kind::Swell && aerial < 0.02 {
                continue;
            }
            let span0 = if p.kind.long() {
                p.life * LINGER.min(persist + 0.48 * aerial)
            } else {
                p.life
            };
            if age < 0.0 || age >= span0 {
                continue;
            }
            let u = age / span0;
            let eh = (-age / p.th).exp();
            let ev = (-age / p.tv).exp();
            let kh = p.th * (1.0 - eh);
            let kv = p.tv * (1.0 - ev);
            let mut at = [
                p.born[0] + p.wind[0] * age + (p.thrown[0] - p.wind[0]) * kh,
                p.born[1]
                    + p.buoy * RISE_TIME * (1.0 - (-age / RISE_TIME).exp())
                    + 0.05 * age
                    + (p.thrown[1] - p.buoy) * kv,
                p.born[2] + p.wind[1] * age + (p.thrown[2] - p.wind[1]) * kh,
            ];
            let body = p.kind.body();
            let mut r = p.r0 + p.rg * (1.0 - (-age / p.tg).exp()) + p.rl * age;
            // Steam that is evaporating shrinks as well as fades, so the trail narrows into separate
            // rags rather than growing into broad faint sheets. The blast at the lip shrinks sooner:
            // a fading card that kept its size would hang beside the plume as a see-through disc.
            let waste = if body || p.kind == Kind::Wisp {
                1.0 - 0.36 * smoothstep(0.55, 1.0, u)
            } else if p.kind == Kind::Jet {
                1.0 - 0.46 * smoothstep(0.42, 0.95, u)
            } else {
                1.0
            };
            // How far this puff has swollen toward the big chase-view plume.
            let swollen = if aerial > 0.0 && (body || p.kind == Kind::Wisp) {
                aerial * smoothstep(0.25, 2.1, age)
            } else {
                0.0
            };

            // Billows wander from the centre line as they age, and keep slowly rolling.
            let spread = smoothstep(0.08, 1.5, age);
            let roll = age * p.rate;
            let churn = 0.16 * spread;
            if p.kind == Kind::Swell {
                let tube = 0.35 + 4.7 * (1.0 - (-age / 1.9).exp());
                at[0] += tube * p.offset[0] * spread + r * churn * (roll * 1.9 + p.phase).sin();
                at[1] += tube * p.offset[1] * spread * 0.82
                    + r * churn * 0.8 * (roll * 2.4 + p.phase * 1.7).sin();
                at[2] +=
                    tube * p.offset[2] * spread + r * churn * (roll * 1.6 + p.phase * 2.3).sin();
            } else {
                let wide = 1.0 + 0.45 * swollen;
                at[0] +=
                    r * (p.offset[0] * spread * 0.76 * wide + churn * (roll * 1.9 + p.phase).sin());
                at[1] += r
                    * (p.offset[1] * spread * 0.6 * wide
                        + churn * 0.8 * (roll * 2.4 + p.phase * 1.7).sin());
                at[2] +=
                    r * (p.offset[2] * spread * 0.76 + churn * (roll * 1.6 + p.phase * 2.3).sin());
            }
            r *= waste;
            // The wide views also see a fuller, taller trail, or at 300 m it shrinks to a chalk line.
            // The change comes with the cut to that camera, so it is never seen happening.
            if far_off > 0.0 {
                r *= 1.0 + 0.42 * far_off * smoothstep(0.1, 1.4, age);
                at[1] += 1.7 * far_off * (1.0 - (-age / 1.3).exp());
            }
            if aerial > 0.0 && (body || p.kind == Kind::Wisp || p.kind == Kind::Jet) {
                // Higher, fatter, and carried off to the side as it ages.
                r *= 1.0 + (if p.kind == Kind::Swell { 0.0 } else { 0.45 }) * swollen;
                at[1] += aerial * 2.4 * (1.0 - (-age / 1.5).exp());
                let late = (age - 0.5).max(0.0);
                at[0] += aerial * drift_x * (3.1 * late * late) / (late + 1.5);
                // The breeze is never even: the big body wanders sideways and up and down in long
                // slow bends, coherent with birth time so that neighbours bend together and it
                // stays one trail.
                let bend = aerial * smoothstep(0.8, 3.2, age);
                if bend > 0.0 {
                    at[0] += bend * 2.6 * noise(world, p.birth * 0.62, 81);
                    at[1] += bend * 1.35 * noise(world, p.birth * 0.74, 82);
                }
            }
            // "ero" eats into each puff's edges; "brk" lets the large-scale noise in the shader rip
            // whole holes through the trail.
            let (mut a, mut ero, mut brk) = weather(&p, age, u, aerial, far_off);
            // The far end of the big plume thins out into a ragged veil, never left as a rounded cap.
            if swollen > 0.0 && p.kind != Kind::Wisp {
                let old = aerial * smoothstep(3.3, 5.4, age);
                ero += 0.12 * old;
                brk += (1.0 - brk) * 0.3 * old;
                a *= 1.0 - 0.42 * old;
            }
            let tear = smoothstep(0.4, 1.0, u);
            if tear > 0.0 {
                at[0] += r * tear * 0.8 * (p.phase * 3.1).sin();
                at[1] += r * tear * 0.45 * (p.phase * 5.3).sin();
                at[2] += r * tear * 0.8 * (p.phase * 7.7).sin();
            }

            // ---- tunnels: stay under the arch, go dark, splash against a portal face
            // The arch takes hold gradually across the first metres inside a portal, so that
            // nothing jumps as it drifts through the mouth in either direction.
            let mut day = 1.0;
            let open = clamp(
                0.86 + (p.offset[1] * 0.44 + if p.kind == Kind::Knuckle { 0.04 } else { 0.0 })
                    * spread,
                0.48,
                1.16,
            );
            let mut inside = 0.0;
            if let Some(near) = span_at(spans, at[2], 4.0) {
                let (enter, leave) = (near[0], near[1]);
                // Steam made outside, above the arch, must stay in front of the stone of that portal.
                if !p.inside_at_birth {
                    let high = at[1] - rail_y(world, at[2]) - (SPRING + 2.5);
                    if high > 0.0 {
                        let lift = smoothstep(0.0, 1.6, high);
                        if p.born[2] <= enter && at[2] > enter - r * 0.8 && at[2] < enter + 14.0 {
                            let over = at[2] - (enter - r * 0.8);
                            at[2] -= over * lift;
                            at[1] += age * 1.2 * lift * smoothstep(0.0, 2.5, over);
                        } else if p.born[2] >= leave
                            && at[2] < leave + r * 0.6
                            && at[2] > leave - 14.0
                        {
                            let over = leave + r * 0.6 - at[2];
                            at[2] += over * lift;
                            at[1] += age * 0.8 * lift * smoothstep(0.0, 2.5, over);
                        }
                    }
                }
                let deep = (at[2] - enter).min(leave - at[2]);
                inside = smoothstep(-0.5, 2.8, deep);
                // Steam that came from the bore (or low enough to go into it) is held under the
                // arch. The ceiling lifts with distance out from the mouth, so it rolls out and
                // curls up the face of the portal without ever passing through the stone, and with
                // no jump where it crosses the portal plane.
                let held = p.inside_at_birth || at[1] - rail_y(world, at[2]) < SPRING + 2.5;
                if held && deep > -5.0 {
                    let r_in = r.min(if p.inside_at_birth { 2.3 } else { 1.8 });
                    r += (r_in - r) * inside;
                    let (cx, cy) = (rail_x(world, at[2]), rail_y(world, at[2]));
                    let mut d = at[0] - cx;
                    let mut hgt = at[1] - cy;
                    let max_d = (HALF_W - r_in * 0.75 - 0.25).max(0.4);
                    d += (max_d * (d / max_d).tanh() - d) * inside;
                    let across = d.abs().min(max_d);
                    let arch = SPRING + (HALF_W * HALF_W - across * across).max(0.0).sqrt();
                    let rise = (-deep).max(0.0);
                    let ceil = arch - r * 0.62 - 0.15 + rise * 1.7 + rise * rise * 0.35;
                    let knee = ceil - 0.9;
                    if hgt > knee {
                        // What cannot rise any further is turned aside: it rolls outward and down
                        // round the arch.
                        let spill = (hgt - knee).min(3.0)
                            * 0.45
                            * (if p.offset[0] >= 0.0 { 1.0 } else { -1.0 })
                            * inside;
                        d = clamp(d + spill, -max_d - rise, max_d + rise);
                        hgt = knee + 0.9 * (1.0 - (-(hgt - knee) / 0.9).exp());
                    }
                    at[0] = cx + d;
                    at[1] = cy + hgt.max(0.6 * inside + hgt.min(0.6) * (1.0 - inside));
                }
                if inside > 0.0 {
                    // Daylight dies quickly beyond the mouth, so steam breaking out of the dark
                    // brightens as it goes.
                    day = 1.0 - inside * (1.0 - (0.1 + 0.9 * (-deep.max(0.0) / 2.6).exp()));
                    a *= 1.0 - 0.2 * inside;
                    // Rolling along the roof, the older steam is torn into rags; smooth lobes would
                    // hang there like wet cloth.
                    brk = lerp(
                        brk,
                        (brk * 0.7).max(0.6 * smoothstep(0.45, 1.4, age)),
                        inside,
                    );
                }
            }

            if inside < 1.0
                && p.kind != Kind::Cock
                && at[2] < roof_z
                && at[2] > train.tail
                && age > 0.35
            {
                let lateral = (at[0] - rail_x(world, at[2])).abs();
                // eased in with age and toward the open air: applied all at once it made young puffs hop
                let keep = smoothstep(2.4 + r, 1.4 + r * 0.4, lateral)
                    * smoothstep(0.35, 0.8, age)
                    * (1.0 - inside);
                if keep > 0.0 {
                    let floor = rail_y(world, at[2]) + 4.1 + r * 0.5;
                    if at[1] < floor {
                        at[1] += (floor - at[1]) * keep;
                    }
                }
            }

            // The bore's breath lies in the shadow of its own arch low down and catches the sun as it rolls up.
            let mut low_shade = 1.0;
            if p.kind == Kind::Mouth {
                let up = smoothstep(4.6, 9.2, at[1] - rail_y(world, at[2]));
                low_shade = 0.2 + 0.8 * up;
                day = day.min(0.3 + 0.7 * up);
            }

            // Steam hanging in the dark is a soft see-through haze: torn rags there read as scraps of paper.
            if day < 1.0 {
                let dim = 1.0 - day;
                brk *= 1.0 - 0.8 * dim;
                ero *= 1.0 - 0.35 * dim;
                if p.kind != Kind::Jet {
                    a *= 1.0 - 0.22 * dim;
                }
            }

            // Warm light: the open firebox under the young exhaust and the cab, and the headlamp on low steam.
            let mut glow = 0.0;
            if lamps > 0.01 {
                let dc = distance(at, [train.cab[0], train.cab[1] + 1.2, train.cab[2]]);
                let dl = distance(at, train.lamp);
                glow = lamps
                    * ((-age * 11.0).exp() * 0.46
                        + smoothstep(4.6, 0.8, dc) * 0.3
                        + smoothstep(4.5, 0.6, dl) * 0.18);
                if p.kind == Kind::Valve {
                    glow *= 0.22;
                } else if p.kind == Kind::Cock {
                    glow *= 0.55;
                }
                glow *= 1.0 + 0.5 * inside;
            }

            p.age = age;
            p.at = at;
            p.radius = r;
            p.opacity = a;
            p.ero = saturate(ero);
            p.brk = saturate(brk);
            p.day = day;
            p.open = open;
            p.glow = glow;
            p.low_shade = low_shade;
            // Fresh exhaust is a darker, smokier grey for the first moments out of the chimney.
            p.soot_now = if body || p.kind == Kind::Jet {
                p.soot + 0.2 * (-age * 2.2).exp()
            } else {
                p.soot
            };
            if bore > 0.0 && (body || p.kind == Kind::Jet) {
                p.soot_now += 0.5 * bore * (-age * 2.0).exp();
            }

            // Direction of the visible streak: how the line of puffs runs at this age.
            let vx = p.wind[0] + (p.thrown[0] - p.wind[0]) * eh;
            let vz = p.wind[1] + (p.thrown[2] - p.wind[1]) * eh;
            let vy = p.buoy * (-age / RISE_TIME).exp() + 0.05 + (p.thrown[1] - p.buoy) * ev;
            p.flow = [p.streak[0] - vx, p.streak[1] - vy, p.streak[2] - vz];
            p.stretch = if p.kind == Kind::Mouth {
                0.22
            } else if p.kind == Kind::Cock {
                1.25 * (-age / 0.5).exp()
            } else if p.kind == Kind::Wisp {
                0.5 * trail_stretch
            } else {
                (if p.kind == Kind::Jet { 0.8 } else { 0.45 }) * (-age / 0.42).exp()
                    + 0.16 * smoothstep(1.5, 3.4, age) * trail_stretch
            };
            // Far off, the old end is drawn out along the line so that it stays a trail, not a row of dots.
            if far_off > 0.0 {
                p.stretch += 0.75 * far_off * smoothstep(1.2, 3.0, age) * trail_stretch;
            }
            // The torn end of the big plume is drawn out the same way, into veils rather than loose balls.
            if aerial > 0.0 {
                p.stretch += 0.65 * aerial * smoothstep(2.6, 4.6, age) * trail_stretch;
            }
            alive.push(slot as u32);
            puffs[slot] = p;
        }
    }

    /// How much of the swollen chase-view plume this shot shows. Only the drone (and the tool
    /// camera) can bring it on, so every view from rail height keeps the plume it was composed with.
    fn watch_view(
        &mut self,
        world: &World,
        frame: &Frame,
        view: &View,
        engine: [f64; 3],
        far_off: f64,
    ) -> f64 {
        let mut want = 0.0;
        if view.drone && !view.interior {
            let flat = ((view.at[0] - engine[0]).powi(2) + (view.at[2] - engine[2]).powi(2)).sqrt();
            want = smoothstep(6.0, 10.5, view.at[1] - rail_y(world, view.at[2]))
                * smoothstep(15.0, 28.0, flat)
                * (1.0 - far_off);
            // Close to a bore the cutting and the portal must stay readable.
            for span in &self.spans {
                if engine[2] > span[0] - 90.0 && engine[2] < span[1] + 45.0 {
                    want = 0.0;
                }
            }
        }
        // Away from the camera: the swelling tail must never roll over the train it came from.
        let nose = world.track.frame_at((frame.s_front - 20.0) as f32);
        let away = clamp((f64::from(nose.x) - view.at[0]) / 8.0, -1.0, 1.0);
        if self.view_cut != Some(view.cut) {
            self.view_cut = Some(view.cut);
            self.aerial = want;
            self.drift_x = if away >= 0.0 { 1.0 } else { -1.0 };
        } else {
            // Within a shot it only ever eases, over seconds, as the drone climbs or swings.
            let k = 1.0 - (-frame.dt.max(0.0) / 2.6).exp();
            self.aerial += (want - self.aerial) * k;
            self.drift_x += (away - self.drift_x) * k * 0.5;
        }
        self.aerial
    }
}

fn blur(values: &mut [f64; BINS], scratch: &mut [f64; BINS]) {
    for _ in 0..3 {
        scratch.copy_from_slice(values);
        for i in 0..BINS {
            values[i] = scratch[i] * 0.5
                + (scratch[i.saturating_sub(1)] + scratch[(i + 1).min(BINS - 1)]) * 0.25;
        }
    }
}

impl Default for Spine {
    fn default() -> Self {
        Self {
            weight: [0.0; BINS],
            at: [[0.0; BINS]; 3],
            scatter: [0.0; BINS],
            mass: [0.0; BINS],
            radius: [1.0; BINS],
            scratch: [0.0; BINS],
        }
    }
}

fn bin_of(age: f64) -> f64 {
    (clamp(age / AGE_SPAN, 0.0, 1.0)).sqrt() * (BINS as f64 - 1.001)
}

impl Plume {
    /// The centre line of the plume: a smooth spine through the puffs by age, with the radius of
    /// the tube around it. Each puff learns where it sits across that tube, so the shader can
    /// light the whole plume as one rounded body instead of as a heap of separately lit balls.
    pub fn shade(&mut self) {
        let Self {
            puffs,
            alive,
            spine,
            ..
        } = self;
        let Spine {
            weight,
            at,
            scatter,
            mass,
            radius,
            scratch,
        } = spine;
        weight.fill(0.0);
        scatter.fill(0.0);
        mass.fill(0.0);
        for axis in at.iter_mut() {
            axis.fill(0.0);
        }
        let Some(&first) = alive.first() else {
            return;
        };
        let origin = puffs[first as usize].at;
        for &slot in alive.iter() {
            let p = &puffs[slot as usize];
            if !p.kind.in_spine() {
                continue;
            }
            let f = bin_of(p.age);
            let i = f as usize;
            let t = f - i as f64;
            let w = p.opacity * (0.12 + p.radius * p.radius);
            for axis in 0..3 {
                let v = p.at[axis] - origin[axis];
                at[axis][i] += v * w * (1.0 - t);
                at[axis][i + 1] += v * w * t;
            }
            weight[i] += w * (1.0 - t);
            weight[i + 1] += w * t;
        }
        blur(weight, scratch);
        for axis in at.iter_mut() {
            blur(axis, scratch);
        }
        let mut seen = false;
        for i in 0..BINS {
            if weight[i] > 1.0e-6 {
                for axis in at.iter_mut() {
                    axis[i] /= weight[i];
                }
                if !seen {
                    seen = true;
                    for j in 0..i {
                        for axis in at.iter_mut() {
                            axis[j] = axis[i];
                        }
                    }
                }
            } else if i > 0 {
                for axis in at.iter_mut() {
                    axis[i] = axis[i - 1];
                }
            }
        }
        for &slot in alive.iter() {
            let p = &puffs[slot as usize];
            if !p.kind.in_spine() {
                continue;
            }
            let f = bin_of(p.age);
            let i = f as usize;
            let t = f - i as f64;
            let w = p.opacity * (0.12 + p.radius * p.radius);
            let d: [f64; 3] = std::array::from_fn(|axis| {
                p.at[axis] - origin[axis] - (at[axis][i] + (at[axis][i + 1] - at[axis][i]) * t)
            });
            let q = w * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + 0.25 * p.radius * p.radius);
            scatter[i] += q * (1.0 - t);
            scatter[i + 1] += q * t;
            mass[i] += w * (1.0 - t);
            mass[i + 1] += w * t;
        }
        blur(scatter, scratch);
        blur(mass, scratch);
        for i in 0..BINS {
            radius[i] = if mass[i] > 1.0e-6 {
                (scatter[i] / mass[i]).sqrt() * 1.3 + 0.25
            } else {
                1.0
            };
        }
        let aerial = self.aerial;
        for &slot in alive.iter() {
            let p = &mut puffs[slot as usize];
            if matches!(p.kind, Kind::Cock | Kind::Valve | Kind::Mouth) {
                p.across = [0.0, 0.12, 0.0];
                continue;
            }
            let f = bin_of(p.age);
            let i = f as usize;
            let t = f - i as f64;
            let tube = radius[i] + (radius[i + 1] - radius[i]) * t;
            let mut m: [f64; 3] = std::array::from_fn(|axis| {
                (p.at[axis] - origin[axis] - (at[axis][i] + (at[axis][i + 1] - at[axis][i]) * t))
                    / tube
            });
            // A lump that has climbed well clear of the rest would read as a ball on its own: bring
            // it down and let it thin. Only the older trail needs this; the young jet is narrow anyway.
            let over = m[1] - 0.46 - 0.26 * aerial - (0.22 * p.radius) / tube;
            if over > 0.0 && p.age > 0.65 {
                let w = smoothstep(0.65, 1.3, p.age);
                let pull = over * 0.78 * w;
                p.at[1] -= pull * tube;
                m[1] -= pull;
                p.opacity *= 1.0 - 0.34 * saturate(over * 1.7) * w;
                p.radius *= 1.0 - 0.1 * saturate(over * 1.7) * w;
            }
            // The same underneath: a lobe sagging below the rest is tucked back and torn to rags,
            // or it would hang over the country as a pale pane.
            let under = -m[1] - 0.22 - 0.3 * aerial - (0.08 * p.radius) / tube;
            if under > 0.0 && p.age > 0.75 {
                let w = smoothstep(0.75, 1.35, p.age);
                let pull = under * 0.7 * w;
                p.at[1] += pull * tube;
                m[1] += pull;
                let ragged = saturate(under * 2.4) * w;
                p.opacity *= 1.0 - 0.68 * ragged;
                p.radius *= 1.0 - 0.24 * ragged;
                p.ero = saturate(p.ero + 0.24 * ragged);
                p.brk = saturate(p.brk + 0.6 * ragged);
            }
            let len = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
            if len > 1.25 {
                m = m.map(|v| v * (1.25 / len));
            }
            p.across = m;
        }
    }

    /// The draw list, farthest first, with every value the shader reads.
    pub fn write(&mut self, view: &View) {
        self.draw.clear();
        let (distant, aerial) = (self.distant, self.aerial);
        let Self {
            puffs, alive, draw, ..
        } = self;
        for &slot in alive.iter() {
            let p = &mut puffs[slot as usize];
            let d = [
                p.at[0] - view.at[0],
                p.at[1] - view.at[1],
                p.at[2] - view.at[2],
            ];
            // Positive in front of the lens.
            let depth = -(d[0] * view.back[0] + d[1] * view.back[1] + d[2] * view.back[2]);
            if depth < -p.radius {
                continue;
            }
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            // Never let a puff fill the lens: fade as the camera closes in, and by apparent size.
            let mut fade = smoothstep(p.radius * 0.7 + 0.9, p.radius * 2.1 + 4.2, dist);
            fade *= 1.0 - 0.7 * smoothstep(0.42, 0.95, p.radius / dist.max(0.1));
            // Riding through the bore, only the broad old steam is thinned: the fresh blast at the
            // chimney stays solid, or the plume would seem to start in mid air.
            if view.tunnel > 0.02 {
                fade *= lerp(
                    1.0,
                    0.14 + 0.56 * smoothstep(6.5, 22.0, dist),
                    view.tunnel * smoothstep(0.55, 1.7, p.radius),
                );
            }
            let mut a = p.opacity * fade;
            let reach = if p.kind == Kind::Wisp { 1.1 } else { 0.6 };
            a = (a * (1.0 + reach * distant)).min(0.97);
            if view.interior {
                a *= smoothstep(6.0, 16.0, dist);
            }
            // Faint leftovers are dropped outright, sooner the older they are: a broad card at a
            // tenth of full strength reads as a ghost sheet, not as steam.
            let floor = (0.03 + 0.12 * p.brk) * (1.0 - 0.75 * distant) * (1.0 - 0.55 * aerial);
            if a < floor && !(p.kind == Kind::Jet && a > 0.006) {
                continue;
            }
            p.draw_alpha = a
                * (if p.kind == Kind::Jet {
                    1.0
                } else {
                    smoothstep(floor, floor * 2.6, a)
                });
            // Steam thinned for the lens breaks into wisps, instead of turning into see-through discs.
            p.draw_ero = saturate((p.ero + (1.0 - fade) * 0.45) * (1.0 - 0.35 * distant));
            p.depth = depth;
            draw.push(slot);
        }
        draw.sort_by(|&a, &b| {
            puffs[b as usize]
                .depth
                .partial_cmp(&puffs[a as usize].depth)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for &slot in draw.iter() {
            let p = &mut puffs[slot as usize];
            // The streak of the jet drawn on the screen.
            let sx =
                p.flow[0] * view.right[0] + p.flow[1] * view.right[1] + p.flow[2] * view.right[2];
            let sy = p.flow[0] * view.up[0] + p.flow[1] * view.up[1] + p.flow[2] * view.up[2];
            let sl = (sx * sx + sy * sy).sqrt();
            let full =
                (p.flow[0] * p.flow[0] + p.flow[1] * p.flow[1] + p.flow[2] * p.flow[2]).sqrt();
            p.screen = if sl > 1.0e-4 {
                [sx / sl, sy / sl]
            } else {
                [1.0, 0.0]
            };
            p.screen_stretch = p.stretch * (sl / if full == 0.0 { 1.0 } else { full });
        }
    }

    /// How far the plume has swollen toward the big chase view: the heft the smoke is lit with.
    pub fn aerial(&self) -> f64 {
        self.aerial
    }

    /// All sources share one depth order, including jets close to the rails.
    pub fn sprites(&self, origin_z: f32) -> impl Iterator<Item = Sprite> + '_ {
        let metres = |v: f64| v as f32;
        let depth = move |z: f64| (z - f64::from(origin_z)) as f32;
        let lens = 1.0 + 0.5 * self.distant + 0.2 * self.aerial;
        // Torn steam counts for less from far off.
        let tear = 1.0 - 0.7 * self.distant;
        self.draw.iter().map(move |&slot| {
            let p = &self.puffs[slot as usize];
            Sprite {
                place: [
                    metres(p.at[0]),
                    metres(p.at[1]),
                    depth(p.at[2]),
                    metres(p.radius),
                ],
                sprite: [
                    metres(p.rot + p.spin * p.age),
                    metres(f64::from(p.variant)),
                    metres(p.draw_alpha),
                    metres(p.draw_ero),
                ],
                light: [
                    metres(p.sun),
                    metres(p.open * (0.52 + 0.56 * p.belly) * lens),
                    metres(p.day),
                    metres(p.glow),
                ],
                shape: [
                    metres(p.screen[0]),
                    metres(p.screen[1]),
                    metres(p.screen_stretch),
                    // The integer holds the hill shadow in 31 steps, the fraction holds soot.
                    metres((p.land * 31.0).round() + saturate(p.soot_now) * 0.96),
                ],
                across: [
                    metres(p.across[0]),
                    metres(p.across[1]),
                    metres(p.across[2]),
                    metres(p.brk * tear),
                ],
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consist::Train;
    use serde_json::Value;
    use std::sync::Arc;

    const FIXTURE: &str = include_str!("../tests/fixtures/plume-sunset.json");

    fn number(value: &Value) -> f64 {
        value.as_f64().expect("number")
    }

    fn numbers(values: &Value) -> Vec<f64> {
        values
            .as_array()
            .expect("array")
            .iter()
            .map(number)
            .collect()
    }

    fn rows(values: &Value) -> Vec<Vec<f64>> {
        values
            .as_array()
            .expect("array")
            .iter()
            .map(numbers)
            .collect()
    }

    /// The kinds in the reference's order, as its draw lists number them.
    const KINDS: [Kind; 9] = [
        Kind::Core,
        Kind::Knuckle,
        Kind::Cock,
        Kind::Valve,
        Kind::Burst,
        Kind::Jet,
        Kind::Wisp,
        Kind::Swell,
        Kind::Mouth,
    ];

    fn kind(index: f64) -> Kind {
        KINDS[index as usize]
    }

    fn kinds(values: &Value) -> Vec<Kind> {
        values
            .as_array()
            .expect("kinds")
            .iter()
            .map(|k| kind(number(k)))
            .collect()
    }

    fn state(section: &Value, stream: &str) -> u32 {
        u32::try_from(number(&section[stream]["state"]) as u64).expect("stream state")
    }

    /// A lens with the reference camera's axes, standing at `at`.
    fn view(fixture: &Value, at: [f64; 3], cut: i64) -> View {
        let matrix = numbers(&fixture["camera"]["matrix"]);
        let axis = |first: usize| [matrix[first], matrix[first + 1], matrix[first + 2]];
        View {
            at,
            right: axis(0),
            up: axis(4),
            back: axis(8),
            drone: true,
            interior: false,
            tunnel: 0.0,
            cut,
        }
    }

    /// A puff as it was born, in the fixture's order.
    fn birth(p: &Puff) -> Vec<f64> {
        vec![
            (p.kind as usize) as f64,
            p.birth,
            p.rot,
            p.spin,
            p.phase,
            p.rate,
            p.life,
            p.th,
            p.tv,
            p.buoy,
            p.r0,
            p.rg,
            p.tg,
            p.rl,
            p.offset[0],
            p.offset[1],
            p.offset[2],
            f64::from(p.variant),
            p.alpha,
            p.soot,
            f64::from(p.inside_at_birth),
            p.born[0],
            p.born[1],
            p.born[2],
            p.thrown[0],
            p.thrown[1],
            p.thrown[2],
            p.wind[0],
            p.wind[1],
        ]
    }

    /// The puffs of `kinds` born in `window` that the draw list shows, sorted by kind and instant.
    fn born(plume: &Plume, kinds: &[Kind], window: [f64; 2]) -> Vec<Vec<f64>> {
        let mut rows: Vec<_> = plume
            .draw
            .iter()
            .map(|&slot| &plume.puffs[slot as usize])
            .filter(|p| kinds.contains(&p.kind) && p.birth >= window[0] && p.birth <= window[1])
            .map(birth)
            .collect();
        rows.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        rows
    }

    fn assert_births(name: &str, mine: &[Vec<f64>], theirs: &[Vec<f64>]) {
        assert_eq!(
            mine.len(),
            theirs.len(),
            "{name}: {} births against the reference's {}",
            mine.len(),
            theirs.len()
        );
        for (index, (got, want)) in mine.iter().zip(theirs).enumerate() {
            for (field, (g, w)) in got.iter().zip(want).enumerate() {
                assert!(
                    (g - w).abs() <= 1.0e-9f64.max(w.abs() * 1.0e-9),
                    "{name} puff {index}, field {field}: {g} against the reference's {w}"
                );
            }
        }
    }

    /// One probe as the page read it: the plume evaluated at its time through its
    /// lens, shaped and drawn.
    fn read_probe(
        plume: &mut Plume,
        world: &World,
        consist: &Consist,
        lamps: f64,
        fixture: &Value,
        cut: i64,
        probe: &Value,
    ) -> Vec<Vec<f64>> {
        let view = view(
            fixture,
            numbers(&probe["lens"]).try_into().expect("three"),
            cut,
        );
        plume.evaluate(
            world,
            &Frame {
                dt: 0.0,
                time: number(&probe["at"]),
                s_front: number(&probe["sFront"]),
                speed: number(&probe["speed"]),
            },
            &view,
            consist,
            lamps,
        );
        plume.shade();
        plume.write(&view);
        born(
            plume,
            &kinds(&probe["kinds"]),
            [number(&probe["from"]), number(&probe["to"])],
        )
    }

    /// Every visible puff in draw order, against the
    /// reference's `[kind, birth, age, x, y, z, radius, alpha, cell, drawAlpha, rot, life]`.
    fn assert_view(name: &str, plume: &Plume, reference: &[Vec<f64>]) {
        let mine: Vec<&Puff> = plume
            .draw
            .iter()
            .map(|&slot| &plume.puffs[slot as usize])
            .collect();
        let theirs = reference;
        assert_eq!(
            mine.len(),
            theirs.len(),
            "{name}: {} puffs drawn against the reference's {}",
            mine.len(),
            theirs.len()
        );
        for (p, want) in mine.iter().zip(theirs) {
            assert_eq!(p.kind, kind(want[0]));
            // The turn of its card is a draw: the same puff, not its neighbour.
            assert!(
                (p.rot - want[10]).abs() < 1.0e-9 && (p.birth - want[1]).abs() < 1.0e-9,
                "{name}: another puff than the one born at {}",
                want[1]
            );
            let got = [
                p.age,
                p.at[0],
                p.at[1],
                p.at[2],
                p.radius,
                p.opacity,
                f64::from(p.variant),
                p.draw_alpha,
                p.life,
            ];
            let theirs = [
                want[2], want[3], want[4], want[5], want[6], want[7], want[8], want[9], want[11],
            ];
            for (field, (g, w)) in got.iter().zip(theirs).enumerate() {
                assert!(
                    (g - w).abs() <= 1.0e-9f64.max(w.abs() * 1.0e-9),
                    "{name}: the puff born at {} is read {got:?} against the reference's {theirs:?} (field {field})",
                    p.birth
                );
            }
        }
    }

    /// The world, and the consist where the page froze it: every probe is read against it.
    fn world_consist(fixture: &Value) -> (Arc<World>, Consist) {
        let world = World::new(crate::config::SEED);
        let take = &fixture["take"];
        let mut train = Train::new();
        train.update(
            &world.track,
            number(&take["finalS"]) as f32,
            number(&take["finalTime"]) as f32,
            number(&take["speed"]) as f32,
        );
        (world, Consist::of(&train))
    }

    #[test]
    fn valves_and_tunnel_exit_match_the_running_emitters() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/plume-exit.json"))
                .expect("exit replay");
        let world = World::new(crate::config::SEED);
        let mut train = Train::new();
        let mut plume = Plume::new();
        let matrix = numbers(&fixture["matrix"]);
        let axis = |k: usize| [matrix[k], matrix[k + 1], matrix[k + 2]];
        let lens = View {
            at: numbers(&fixture["at"]).try_into().expect("eye"),
            right: axis(0),
            up: axis(4),
            back: axis(8),
            drone: false,
            interior: false,
            tunnel: 0.0,
            cut: 1,
        };
        let key = Vec3::from_array(std::array::from_fn(|i| number(&fixture["key"][i]) as f32));
        let mut frame = Frame {
            s_front: number(&fixture["exit"]) - 36.0,
            speed: 18.0,
            ..Default::default()
        };
        let mut step = 0;
        let mut field = field::Field::default();
        let mut pixels = vec![0; field::WIDTH * field::HEIGHT * 4];
        let mut cost = std::time::Duration::ZERO;
        for sample in fixture["samples"].as_array().expect("held frames") {
            let target = number(&sample["frame"]) as usize;
            while step <= target {
                if step > 0 {
                    frame.dt = 1.0 / 60.0;
                    frame.time += frame.dt;
                    frame.s_front += frame.speed * frame.dt;
                }
                let start = std::time::Instant::now();
                plume.advance(&world, &frame);
                train.update(
                    &world.track,
                    frame.s_front as f32,
                    frame.time as f32,
                    frame.speed as f32,
                );
                plume.evaluate(&world, &frame, &lens, &Consist::of(&train), 0.0);
                plume.shade();
                plume.write(&lens);
                plume.illuminate(&world, key, &frame);
                field.project(
                    &plume,
                    &lens,
                    (26.5_f32.to_radians() * 0.5).tan(),
                    16.0 / 9.0,
                    &mut pixels,
                );
                if step > 0 {
                    cost += start.elapsed();
                }
                step += 1;
            }
            let mut counts = [0usize; 9];
            for &slot in &plume.draw {
                counts[plume.puffs[slot as usize].kind as usize] += 1;
            }
            let expected: [usize; 9] =
                std::array::from_fn(|i| number(&sample["counts"][i]) as usize);
            assert_eq!(counts, expected, "frame {target}");
            assert_eq!(plume.sprites(3072.0).count(), counts.iter().sum::<usize>());
            for row in rows(&sample["rows"]) {
                let puff = plume
                    .draw
                    .iter()
                    .map(|&i| &plume.puffs[i as usize])
                    .find(|p| p.kind == kind(row[0]) && (p.birth - row[1]).abs() < 1e-8)
                    .expect("matching birth");
                for (i, (value, &want)) in [
                    puff.at[0],
                    puff.at[1],
                    puff.at[2],
                    puff.radius,
                    puff.draw_alpha,
                    puff.sun,
                    puff.belly,
                    puff.tau,
                    puff.tau_up,
                    (puff.land * 31.0).round(),
                ]
                .into_iter()
                .zip(&row[2..])
                .enumerate()
                {
                    let tolerance = if i < 5 { 1e-5 } else { 1e-3 };
                    assert!(
                        (value - want).abs() <= tolerance,
                        "frame {target} {:?} field {i} {value} vs {want}",
                        puff.kind
                    );
                }
            }
        }
        eprintln!(
            "Tunnel plume and consist CPU time per step: {:?}",
            cost / (step - 1) as u32
        );
    }

    /// The sunset composition as the reference replays it:
    /// the two streams as they stood at the reset, the births of its first moments
    /// and of its first twelve frames, its own 180 frames, and at the end the
    /// opening lens and the chase view. Every step is read again the way the page
    /// read it, so that what one evaluation puts out, the other does too.
    #[test]
    fn sunset_take_matches_the_upstream_fixture() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        let take = &fixture["take"];
        let (world, consist) = world_consist(&fixture);
        let lamps = number(&fixture["camera"]["lamps"]);
        let births = &take["births"];
        let (speed, dt, steps) = (
            number(&births["frame"]["speed"]),
            number(&take["dt"]),
            take["steps"].as_u64().expect("steps") as usize,
        );
        let (mut time, mut s) = (
            number(&births["frame"]["time"]),
            number(&births["frame"]["sFront"]),
        );
        let mut plume = Plume::with_streams(state(take, "main"), state(take, "swell"));
        plume.reset(
            &world,
            &Frame {
                dt: 0.0,
                time,
                s_front: s,
                speed,
            },
        );

        let mut cut = 0;
        for probe in births["probes"].as_array().expect("probes") {
            cut += 1;
            let theirs = rows(&probe["rows"]);
            let mine = read_probe(&mut plume, &world, &consist, lamps, &fixture, cut, probe);
            assert_births(&format!("the history, probe {cut}"), &mine, &theirs);
        }
        let frames = births["frames"].as_array().expect("frames");
        let probed = frames.len();
        for (index, probe) in frames.iter().enumerate() {
            time += dt;
            s += speed * dt;
            plume.advance(
                &world,
                &Frame {
                    dt,
                    time,
                    s_front: s,
                    speed,
                },
            );
            cut += 1;
            let theirs = rows(&probe["rows"]);
            let mine = read_probe(&mut plume, &world, &consist, lamps, &fixture, cut, probe);
            assert_births(&format!("frame {index}"), &mine, &theirs);
        }
        for _ in probed..steps {
            time += dt;
            s += speed * dt;
            plume.advance(
                &world,
                &Frame {
                    dt,
                    time,
                    s_front: s,
                    speed,
                },
            );
        }
        let frame = Frame {
            dt: 0.0,
            time,
            s_front: s,
            speed,
        };
        let at: [f64; 3] = numbers(&fixture["camera"]["true"])
            .try_into()
            .expect("three");

        // The opening lens: the drone rides 3.5 m up, so the aerial billows are not shown.
        let lens = view(&fixture, at, cut + 1);
        plume.evaluate(&world, &frame, &lens, &consist, lamps);
        plume.shade();
        plume.write(&lens);
        assert_view("the opening lens", &plume, &rows(&fixture["low"]));

        // The chase view, from 40 m higher, brings them in: as evaluate leaves them, and shaped.
        let lens = view(&fixture, [at[0], at[1] + 40.0, at[2]], cut + 2);
        plume.evaluate(&world, &frame, &lens, &consist, lamps);
        plume.write(&lens);
        assert_view(
            "the chase view before its spine",
            &plume,
            &rows(&fixture["high"]["raw"]),
        );
        plume.shade();
        plume.write(&lens);
        assert_view("the chase view", &plume, &rows(&fixture["high"]["puffs"]));
    }

    /// A crawl, where the cylinder cocks blow: the births the composition never has.
    #[test]
    fn crawl_births_match_the_upstream_fixture() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        let crawl = &fixture["crawl"];
        let (world, consist) = world_consist(&fixture);
        let lamps = number(&fixture["camera"]["lamps"]);
        let births = &crawl["births"];
        let frame = &births["frame"];
        let mut plume = Plume::with_streams(state(crawl, "main"), state(crawl, "swell"));
        plume.reset(
            &world,
            &Frame {
                dt: 0.0,
                time: number(&frame["time"]),
                s_front: number(&frame["sFront"]),
                speed: number(&frame["speed"]),
            },
        );
        for (cut, probe) in births["probes"]
            .as_array()
            .expect("probes")
            .iter()
            .enumerate()
        {
            let theirs = rows(&probe["rows"]);
            let mine = read_probe(
                &mut plume,
                &world,
                &consist,
                lamps,
                &fixture,
                cut as i64 + 1,
                probe,
            );
            assert_births(&format!("the crawl, probe {cut}"), &mine, &theirs);
        }
    }
}
