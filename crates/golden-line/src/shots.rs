//! The cinematic rigs and the driver's view, a compact port of
//! `src/camera/shots.js`. Positions are true world coordinates; the camera
//! system applies the floating origin.

use bevy::prelude::*;

use crate::app::Ride;
use crate::config::TUNNEL_CROWN;
use crate::consist::{TRAIN_LENGTH, Train};
use crate::core::{clamp, lerp, smootherstep, smoothstep};
use crate::layout::SegmentType;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Drone,
    Trackside,
    Bridge,
    Interior,
    Tunnel,
    Cab,
}

impl CameraMode {
    /// The driver looks out over the engine, beyond the cab side sheet.
    pub fn enclosed(self) -> bool {
        self == Self::Interior
    }
}

pub struct ShotPose {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov: f32,
    pub interior: bool,
}

#[derive(Default)]
struct TracksideSpot {
    s: f32,
    side: f32,
    lateral: f32,
    height: f32,
}

#[derive(Default)]
struct BridgeView {
    position: Vec3,
    target: Vec3,
    fov: f32,
}

#[derive(Resource, Default)]
pub struct ShotState {
    trackside: Option<TracksideSpot>,
    bridge: Option<BridgeView>,
    tunnel_exit: Option<f32>,
    drone_t: f32,
    drone_lift: Option<f32>,
}

/// `GOLDEN_LINE_PRESET=sunset`: the opening again at sunset, a little lower,
/// so the engine stands dark against the burning haze.
static SUNSET: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    std::env::var("GOLDEN_LINE_PRESET").is_ok_and(|preset| preset == "sunset")
});

pub fn sunset() -> bool {
    *SUNSET
}

/// True when no ground rises into the sight line.
fn line_clear(world: &World, from: Vec3, to: Vec3, margin: f32, samples: usize) -> bool {
    (1..samples).all(|i| {
        let t = i as f32 / samples as f32;
        let x = lerp(from.x, to.x, t);
        let z = lerp(from.z, to.z, t);
        let y = lerp(from.y, to.y, t);
        world.terrain.height(x, z, false) <= y - margin * (1.0 - t)
    })
}

fn line_state_tunnel(world: &World, z: f32) -> bool {
    world.terrain.line_state_at(z).tunnel
}

fn in_tunnel_between(world: &World, s0: f32, s1: f32, step: f32) -> bool {
    let mut s = s0;
    while s <= s1 {
        if line_state_tunnel(world, world.track.z_of_s_at(s)) {
            return true;
        }
        s += step;
    }
    false
}

fn viaduct_near(world: &World, z: f32) -> Option<(usize, f32, f32, f32)> {
    for feature in world.terrain.near(z) {
        if feature.segment.kind != SegmentType::Viaduct {
            continue;
        }
        let (a, b) = world.terrain.bridge_span(&feature);
        if z > a - 700.0 && z < b + 700.0 {
            let floor = feature.valley.as_ref().map(|v| v.floor_y).unwrap_or(0.0);
            return Some((feature.segment.index, a, b, floor));
        }
    }
    None
}

fn next_viaduct(world: &World, z: f32) -> Option<(usize, f32, f32, f32)> {
    if let Some(hit) = viaduct_near(world, z) {
        return Some(hit);
    }
    let seg = world.layout.next_of_type(SegmentType::Viaduct, z);
    let feature = world.terrain.feature(&seg);
    let (a, b) = world.terrain.bridge_span(&feature);
    let floor = feature.valley.as_ref().map(|v| v.floor_y).unwrap_or(0.0);
    Some((seg.index, a, b, floor))
}

fn tunnel_exit_ahead(world: &World, z: f32) -> Option<f32> {
    for feature in world.terrain.near(z) {
        if feature.segment.kind != SegmentType::Tunnel {
            continue;
        }
        let (a, b) = world.terrain.tunnel_span(&feature);
        if z > a - 200.0 && z < b + 100.0 {
            return Some(world.track.s_of_z_at(b));
        }
    }
    let seg = world.layout.next_of_type(SegmentType::Tunnel, z - 200.0);
    let feature = world.terrain.feature(&seg);
    let (_, b) = world.terrain.tunnel_span(&feature);
    Some(world.track.s_of_z_at(b))
}

fn trackside_spot(world: &World, s: f32) -> TracksideSpot {
    let z = world.track.z_of_s_at(s);
    let f = world.track.frame_at(s);
    // Stand on the sun side, so the engine's flank and the stubble are lit
    // rather than left as a backlit silhouette.
    let (side, lateral, ground) = {
        let x = f.x + f.sx * 9.0;
        let zz = f.z + f.sz * 9.0;
        (1.0f32, 9.0f32, world.terrain.height(x, zz, false))
    };
    let _ = z;
    TracksideSpot {
        s,
        side,
        lateral,
        height: clamp(ground - f.y + 2.0, 0.8, 2.4),
    }
}

pub fn prepare(mode: CameraMode, world: &World, ride: &mut Ride, state: &mut ShotState) {
    match mode {
        CameraMode::Trackside => {
            let lead = ride.speed.max(9.0) * 3.0 + 8.0;
            let mut spot = trackside_spot(world, ride.s_front + lead);
            if in_tunnel_between(world, spot.s - 26.0, spot.s + 26.0, 13.0) {
                spot = trackside_spot(world, ride.s_front + lead + 80.0);
            }
            state.trackside = Some(spot);
        }
        CameraMode::Bridge => {
            let z = world.track.z_of_s_at(ride.s_front);
            if let Some((_, a, b, floor)) = next_viaduct(world, z) {
                let s0 = world.track.s_of_z_at(a);
                let s1 = world.track.s_of_z_at(b);
                if !(ride.s_front > s0 + 45.0 && ride.s_front < s1 + 35.0) {
                    ride.s_front = s0 + 120.0;
                }
                let mid = (a + b) / 2.0;
                let deck = world.track.y_at(mid);
                // Across the valley and a little down the line: the whole span
                // stands side-on against the haze, as in the reference still.
                let target = Vec3::new(world.track.x_at(mid), floor + (deck - floor) * 0.68, mid);
                // The release shot is wide; a close variant is available for
                // inspecting the masonry without moving the real camera.
                let close = std::env::var_os("GOLDEN_LINE_BRIDGE_CLOSE").is_some();
                let (lateral, down_line, rise) = if close {
                    (120.0, -42.0, 16.0)
                } else {
                    (320.0, -125.0, 34.0)
                };
                let x = world.track.x_at(mid) - lateral;
                let zc = mid + down_line;
                let ground = world.terrain.height(x, zc, false);
                let position = Vec3::new(x, (floor + rise).max(ground + 8.0), zc);
                let dist = position.distance(target);
                let hfov = 2.0 * ((b - a) * 0.68 / dist.max(1.0)).atan();
                let fov = clamp(
                    (2.0 * (hfov / 2.0).tan() / (16.0 / 9.0))
                        .atan()
                        .to_degrees(),
                    25.0,
                    44.0,
                );
                state.bridge = Some(BridgeView {
                    position,
                    target,
                    fov,
                });
            }
        }
        CameraMode::Tunnel => {
            let z = world.track.z_of_s_at(ride.s_front);
            if let Some(exit_s) = tunnel_exit_ahead(world, z) {
                let lead = clamp(ride.speed, 10.0, 30.0) * 2.0;
                if exit_s - ride.s_front > lead * 2.0 || exit_s - ride.s_front < -10.0 {
                    ride.s_front = exit_s - lead;
                }
                state.tunnel_exit = Some(exit_s);
            }
        }
        CameraMode::Drone | CameraMode::Interior | CameraMode::Cab => {}
    }
}

pub fn persistent(world: &World, ride: &Ride, state: &mut ShotState) -> bool {
    match ride.mode {
        CameraMode::Tunnel => {
            let z = world.track.z_of_s_at(ride.s_front);
            if let Some(exit_s) = tunnel_exit_ahead(world, z) {
                state.tunnel_exit = Some(exit_s);
                true
            } else {
                false
            }
        }
        CameraMode::Bridge => {
            let z = world.track.z_of_s_at(ride.s_front);
            next_viaduct(world, z).is_some()
        }
        _ => true,
    }
}

/// Cubic Hermite interpolation with Catmull-Rom slopes for unequal key spacing.
fn keyed<const N: usize>(keys: &[(f32, [f32; N])], x: f32) -> [f32; N] {
    let last = keys.len() - 1;
    let t = x.clamp(keys[0].0, keys[last].0);
    let i = keys
        .partition_point(|(at, _)| *at < t)
        .saturating_sub(1)
        .min(last - 1);
    let (a, b) = (keys[i], keys[i + 1]);
    let span = b.0 - a.0;
    let u = (t - a.0) / span;
    let u2 = u * u;
    let u3 = u2 * u;
    std::array::from_fn(|c| {
        let start = if i > 0 {
            let prev = keys[i - 1];
            (b.1[c] - prev.1[c]) / (b.0 - prev.0) * span
        } else {
            0.0
        };
        let end = if i + 1 < last {
            let next = keys[i + 2];
            (next.1[c] - a.1[c]) / (next.0 - a.0) * span
        } else {
            b.1[c] - a.1[c]
        };
        (2.0 * u3 - 3.0 * u2 + 1.0) * a.1[c]
            + (u3 - 2.0 * u2 + u) * start
            + (-2.0 * u3 + 3.0 * u2) * b.1[c]
            + (u3 - u2) * end
    })
}

const EXIT_EYE: [(f32, [f32; 2]); 8] = [
    (-100.0, [1.2, 0.0]),
    (-14.0, [1.24, 0.05]),
    (6.0, [1.65, 0.35]),
    (22.0, [2.85, 1.0]),
    (36.0, [2.5, 0.92]),
    (56.0, [1.76, 0.55]),
    (84.0, [1.36, 0.35]),
    (150.0, [1.1, 0.2]),
];

impl ShotState {
    pub(crate) fn clear_poles(&self, world: &World, ride: &Ride) -> Option<(f32, f32)> {
        match ride.mode {
            CameraMode::Tunnel => self.tunnel_exit.map(|exit| {
                (
                    world.track.z_of_s_at(exit) - 8.,
                    world.track.z_of_s_at(exit + 440.),
                )
            }),
            CameraMode::Drone if sunset() => Some((1640., 2160.)),
            _ => None,
        }
    }

    pub fn exit_light(&self, ride: &Ride, lamps: f32) -> (f32, f32) {
        if ride.mode == CameraMode::Tunnel
            && let Some(s) = self.tunnel_exit
        {
            let [exposure, glare] = keyed(&EXIT_EYE, ride.s_front - s);
            let daylight = 1.0 - 0.8 * lamps;
            ((exposure - 1.0) * daylight, glare.max(0.0) * daylight)
        } else {
            (0.0, 0.0)
        }
    }
}

const EXIT_KEYS: [(f32, [f32; 7]); 11] = [
    (-100.0, [45.5, 2.6, 2.05, 0.0, -0.1, 3.5, 23.5]),
    (-40.0, [43.5, 2.65, 1.95, 0.0, -0.1, 3.45, 23.5]),
    (-12.0, [41.0, 2.85, 1.8, 0.0, -0.05, 3.4, 23.0]),
    (4.0, [40.0, 3.2, 1.7, 2.5, 0.1, 3.3, 23.0]),
    (18.0, [41.5, 3.9, 1.8, 10.0, 0.15, 3.2, 25.0]),
    (30.0, [47.0, 4.5, 2.05, 21.5, 0.2, 3.1, 26.5]),
    (46.0, [60.0, 5.3, 2.25, 37.5, 0.3, 3.05, 29.0]),
    (66.0, [78.0, 6.8, 2.5, 58.0, 0.35, 3.0, 32.0]),
    (96.0, [106.5, 9.2, 2.85, 89.0, 0.2, 2.95, 35.0]),
    (140.0, [149.5, 11.5, 3.3, 134.0, 0.0, 2.95, 38.0]),
    (190.0, [199.5, 11.5, 3.3, 184.0, 0.0, 2.95, 38.0]),
];

pub fn pose(world: &World, train: &Train, ride: &Ride, state: &mut ShotState, dt: f32) -> ShotPose {
    state.drone_t += dt;
    if let Ok(values) = std::env::var("GOLDEN_LINE_DEBUG_CAM") {
        let v: Vec<f32> = values.split(',').filter_map(|t| t.parse().ok()).collect();
        if v.len() == 7 {
            let (d, up, back, fov) = (v[0], v[1], v[2], v[3]);
            let position = train.point_along(world, ride.s_front, back, d, up);
            let target = train.point_along(world, ride.s_front, v[6], v[4], v[5]);
            return ShotPose {
                position,
                target,
                up: Vec3::Y,
                fov,
                interior: false,
            };
        }
    }
    match ride.mode {
        CameraMode::Drone => drone_pose(world, train, ride, state, dt),
        CameraMode::Trackside => trackside_pose(world, train, ride, state),
        CameraMode::Bridge => bridge_pose(train, ride, state),
        CameraMode::Interior => interior_pose(train, ride),
        CameraMode::Tunnel => tunnel_pose(world, train, ride, state),
        CameraMode::Cab => cab_pose(train),
    }
}

fn drone_pose(
    world: &World,
    train: &Train,
    ride: &Ride,
    state: &mut ShotState,
    dt: f32,
) -> ShotPose {
    let opening_end = world.track.s_of_z_at(2110.0) + 200.0;
    if ride.s_front < opening_end && ride.s_front > world.track.s_of_z_at(1500.0) {
        // The composed opening: a low lens behind the engine's left shoulder,
        // holding the engine and the horizon on the marks the reference uses.
        let (lat, up, fov, place) = if *SUNSET {
            ([19.5, 18.0], [3.5, 3.2], 34.0, [0.665, 0.5, 0.66, 0.51])
        } else {
            ([19.0, 17.2], [3.5, 3.15], 33.0, [0.65, 0.44, 0.675, 0.455])
        };
        // The lowest the lens rides over the ground; standing crop this tall
        // must never hide the running gear; how well the ground clears the sight line.
        let (clear, crop, sight) = (2.2, 1.7, 0.5);
        let t = state.drone_t;
        let u = 0.5 - 0.5 * (std::f32::consts::PI * (t / 11.0).min(1.0)).cos();
        let drift = (t - 11.0).max(0.0);
        // Left running past its move, the take climbs, swings out and holds the
        // engine instead, however high the ground or the trees have made it climb.
        let retire = smoothstep(0.0, 14.0, drift);
        let a = lerp(-15.5, -18.0, u) + 14.0 * (drift * 0.07).sin() - 13.0 * retire;
        let l = lerp(lat[0], lat[1], u) + 3.0 * (drift * 0.053).sin() + 9.0 * retire;
        let h = lerp(up[0], up[1], u) + 1.1 * (drift * 0.041).sin() + 6.5 * retire;
        let mut position = train.point_along(world, ride.s_front, 13.0 - a, -l, h);
        let engine = train.point_along(world, ride.s_front, 6.3, 0.0, 2.2);

        // Stay above ground and canopy.
        let biome = world.terrain.biome_at(position.z);
        let canopy = biome.pine.max(biome.tunnel * 0.8) * 13.0;
        let floor = world.terrain.height(position.x, position.z, false) + clear + canopy;
        let mut need = (floor - position.y).max(0.0);
        if retire < 1.0 {
            // Where the ground rises toward the line, standing wheat would
            // swallow the wheels: look over it. Only ever a small lift.
            let p = train.point_along(world, ride.s_front, 8.0, 0.0, 0.35);
            let over = (3..=14)
                .map(|i| {
                    let s = i as f32 / 18.0;
                    let top = world.terrain.height(
                        lerp(position.x, p.x, s),
                        lerp(position.z, p.z, s),
                        false,
                    ) + crop;
                    (top - p.y * s) / (1.0 - s) - position.y
                })
                .fold(0.0f32, f32::max);
            need = need.max(over.min(2.5) * (1.0 - retire));
        }
        // Rise until the train is actually visible.
        let mut probe = position + Vec3::Y * need;
        while !line_clear(world, probe, engine, sight, 18) && need < 35.0 {
            probe.y += 5.0;
            need += 5.0;
        }
        let lift = match state.drone_lift {
            None => need,
            Some(previous) => {
                let rate = if need > previous { 2.4 } else { 0.7 };
                previous + (need - previous) * (1.0 - (-dt * rate).exp())
            }
        };
        state.drone_lift = Some(lift);
        position.y += lift;

        let ex = lerp(place[0], place[2], u);
        let hz = lerp(place[1], place[3], u);
        let target = marked_target(position, engine, fov, ex, hz, true).lerp(
            marked_target(position, engine, fov, ex, 0.63, false),
            retire,
        );
        return ShotPose {
            position,
            target,
            up: Vec3::Y,
            fov,
            interior: false,
        };
    }
    let f = world.track.frame_at(ride.s_front - 5.0);
    let off = (37.0f32 + 3.5 * (state.drone_t * 0.19).sin() * smoothstep(0.0, 3.0, state.drone_t))
        .to_radians();
    let dist = 42.0 + 3.0 * (state.drone_t * 0.057).sin();
    let flat = (f.tx * f.tx + f.tz * f.tz).sqrt().max(0.001);
    let ahead = dist * off.sin();
    let abeam = -dist * off.cos();
    let mut position = Vec3::new(
        f.x + (f.tx / flat) * ahead + f.sx * abeam,
        f.y + 2.6 + dist * 0.25 + 1.2 * (state.drone_t * 0.043).sin(),
        f.z + (f.tz / flat) * ahead + f.sz * abeam,
    );
    let floor = world.terrain.height(position.x, position.z, false) + 5.5;
    position.y = position.y.max(floor);
    let aim = Vec3::new(f.x, f.y + 2.6, f.z);
    ShotPose {
        position,
        target: marked_target(position, aim, 34.0, 0.65, 0.64, false),
        up: Vec3::Y,
        fov: 34.0,
        interior: false,
    }
}

/// Turn the aim point so the subject lands on a chosen screen mark. With
/// `horizon` the pitch is taken from the horizon mark; otherwise the subject's
/// own level sets the pitch and `mark_y` offsets it.
fn marked_target(
    position: Vec3,
    aim: Vec3,
    fov: f32,
    mark_x: f32,
    mark_y: f32,
    horizon: bool,
) -> Vec3 {
    let tan_v = (fov * std::f32::consts::PI / 360.0).tan();
    let tan_h = tan_v * (16.0 / 9.0);
    let delta = aim - position;
    let yaw = delta.x.atan2(delta.z) + ((mark_x * 2.0 - 1.0) * tan_h).atan();
    let level = delta.y.atan2(delta.x.hypot(delta.z));
    let pitch = if horizon {
        ((mark_y * 2.0 - 1.0) * tan_v).atan()
    } else {
        level + ((mark_y * 2.0 - 1.0) * tan_v).atan()
    };
    position
        + Vec3::new(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ) * 40.0
}

fn trackside_pose(world: &World, train: &Train, ride: &Ride, state: &mut ShotState) -> ShotPose {
    let lead = ride.speed.max(9.0) * 3.0 + 8.0;
    let needs = match &state.trackside {
        None => true,
        // Cut to a new spot before the engine reaches the lens, so the shot
        // keeps its approach instead of dissolving into a wall of coach side.
        Some(spot) => ride.s_front > spot.s - 8.0,
    };
    if needs {
        let mut spot = trackside_spot(world, ride.s_front + lead);
        if in_tunnel_between(world, spot.s - 26.0, spot.s + 26.0, 13.0) {
            spot = trackside_spot(world, ride.s_front + lead + 80.0);
        }
        state.trackside = Some(spot);
    }
    let spot = state.trackside.as_ref().expect("trackside spot");
    let gap = spot.s - ride.s_front;
    let w = smoothstep(17.0, -9.0, gap);
    let position = train.point_along(world, spot.s, 0.0, spot.side * spot.lateral, spot.height);
    let engine = train.point_along(world, ride.s_front, 1.2, 0.0, 2.35);
    let back = clamp(ride.s_front - spot.s + 8.5, 2.0, TRAIN_LENGTH - 1.5);
    let car = train.point_along(world, ride.s_front, back, 0.0, 2.15);
    let target = engine.lerp(car, w);
    let abreast =
        smoothstep(26.0, 4.0, gap) * smoothstep(TRAIN_LENGTH + 22.0, TRAIN_LENGTH - 6.0, -gap);
    let amp = abreast * (ride.speed / 18.0).min(1.0);
    ShotPose {
        position: position + Vec3::new(0.0, amp * 0.02 * (ride.time * 27.0).sin(), 0.0),
        target: target + Vec3::new(0.0, amp * 0.05 * (ride.time * 21.0).sin(), 0.0),
        up: Vec3::Y,
        fov: lerp(37.0, 55.0, w),
        interior: false,
    }
}

fn bridge_pose(train: &Train, ride: &Ride, state: &ShotState) -> ShotPose {
    let _ = (train, ride);
    match &state.bridge {
        Some(view) => ShotPose {
            position: view.position,
            target: view.target,
            up: Vec3::Y,
            fov: view.fov,
            interior: false,
        },
        None => ShotPose {
            position: Vec3::new(0.0, 12.0, 0.0),
            target: Vec3::new(0.0, 2.0, 10.0),
            up: Vec3::Y,
            fov: 35.0,
            interior: false,
        },
    }
}

fn interior_pose(train: &Train, ride: &Ride) -> ShotPose {
    static AISLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("GOLDEN_LINE_PRESET").is_ok_and(|preset| preset == "dusk-interior")
    });
    let (eye, aim, fov) = seat(*AISLE, ride.mode_time);
    let pose = train.vehicles[crate::consist::CAMERA_COACH].pose;
    ShotPose {
        position: pose.transform_point(eye),
        target: pose.transform_point(aim),
        up: pose.rotation * Vec3::Y,
        fov,
        interior: true,
    }
}

fn seat(aisle: bool, time: f32) -> (Vec3, Vec3, f32) {
    let u = smootherstep(0.0, 1.0, time / 11.0);
    let breathe = (time * 0.55).sin() * 0.012;
    if aisle {
        (
            Vec3::new(-0.4 + 0.08 * u, 2.59 + breathe, 0.8 - 0.12 * u),
            Vec3::new(1.0, 2.295 + breathe * 0.5, -0.62 + 0.12 * u),
            52.0,
        )
    } else {
        (
            Vec3::new(0.6 - 0.03 * u, 2.53 + breathe, 0.9 - 0.12 * u),
            Vec3::new(1.08 - 0.03 * u, 2.14 + breathe, -0.98 + 0.16 * u),
            60.0,
        )
    }
}

fn tunnel_pose(world: &World, train: &Train, ride: &Ride, state: &mut ShotState) -> ShotPose {
    let z = world.track.z_of_s_at(ride.s_front);
    if state.tunnel_exit.is_none() {
        state.tunnel_exit = tunnel_exit_ahead(world, z);
    }
    let Some(exit_s) = state.tunnel_exit else {
        return drone_pose(world, train, ride, state, 0.0);
    };
    let past = ride.s_front - exit_s;
    let k = keyed(&EXIT_KEYS, past);
    let mut ahead = k[0];
    let mut side = k[1];
    let mut high = k[2];
    let mut aim_ahead = k[3];
    let aim_side = k[4];
    let aim_high = k[5];
    let lens = k[6];
    ahead += (EXIT_KEYS[0].0 - past).clamp(0.0, 260.0) * 0.03;
    let run = (past - EXIT_KEYS[EXIT_KEYS.len() - 1].0).max(0.0);
    if run > 0.0 {
        let settle = smootherstep(30.0, 260.0, run);
        ahead += run;
        aim_ahead += run;
        side = lerp(side, -5.2, settle);
        high = lerp(high, 4.6, settle);
    }
    let mut position = train.point_along(world, exit_s + ahead, 0.0, side, high);
    let mut target = train.point_along(world, exit_s + aim_ahead, 0.0, aim_side, aim_high);
    let near = smoothstep(34.0, 9.0, ahead - past)
        * smoothstep(-6.0, 14.0, past)
        * (ride.speed / 18.0).min(1.0);
    let seed = crate::core::Rng::new(2).range_f64(0.0, 100.0);
    let noise = |rate: f64, lane: f64| {
        world.noise.noise2_f64(
            f64::from(ride.mode_time) * rate,
            (seed + lane) * 57.31 + 0.5,
        ) as f32
    };
    position.x += 0.01 * (0.35 + near) * noise(6.1, 0.0) + 0.009 * near * noise(17.0, 4.0);
    position.y += 0.012 * (0.35 + near) * noise(7.7, 1.0) + 0.01 * near * noise(19.0, 5.0);
    target.y += 0.025 * (0.3 + near) * noise(5.3, 2.0) + 0.026 * near * noise(15.0, 6.0);
    let roll = 0.0022 * (0.3 + near) * noise(4.1, 3.0);
    if !world.terrain.line_state_at(position.z).tunnel {
        let floor = world.terrain.height(position.x, position.z, false) + 0.7;
        let over = position.y - floor;
        if over < 1.5 {
            position.y = floor + (over * 6.0).exp().ln_1p() / 6.0;
        }
    }
    ShotPose {
        position,
        target,
        up: Quat::from_axis_angle((position - target).normalize(), roll) * Vec3::Y,
        fov: lens,
        interior: false,
    }
}

fn cab_pose(train: &Train) -> ShotPose {
    let loco = train.vehicles[0].pose;
    let eye = Vec3::new(1.74, 3.18, -4.92);
    let aim = Vec3::new(0.9, 2.05, 6.0);
    ShotPose {
        position: loco.transform_point(eye),
        target: loco.transform_point(aim),
        up: loco.rotation * Vec3::Y,
        fov: 58.0,
        interior: false,
    }
}

/// Light spilling through the portal reaches the train before the eye closes.
pub fn tunnel_light(world: &World, position: Vec3) -> (f32, f32) {
    let state = world.terrain.line_state_at(position.z);
    if !state.tunnel {
        return (0.0, 0.0);
    }
    let dx = (position.x - world.track.x_at(position.z)).abs();
    let dy = position.y - world.track.y_at(position.z);
    if dx > 6.2 || dy > TUNNEL_CROWN + 0.5 {
        return (0.0, 0.0);
    }
    let (a, b) = state.span.expect("tunnel boundaries");
    let darkness = smoothstep(0.0, 24.0, position.z - a).min(smoothstep(-0.6, 1.8, b - position.z));
    (
        smoothstep(0.0, 34.0, (position.z - a).min(b - position.z)),
        darkness,
    )
}

#[test]
fn central_bay_seats_look_back_toward_the_window() {
    for (aisle, lens) in [(true, 52.0), (false, 60.0)] {
        let (eye, aim, fov) = seat(aisle, 2.5);
        assert_eq!(eye.x < 0.0, aisle);
        assert!(aim.x > eye.x && aim.z < eye.z);
        assert_eq!(fov, lens);
        assert_eq!(seat(aisle, 11.0).0.x, seat(aisle, 12.0).0.x);
    }
}
