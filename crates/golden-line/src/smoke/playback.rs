//! Play live exhaust or replay the warm-up and fixed ticks of a still.
use crate::app::Ride;
use crate::plume::{Frame, Plume};
use crate::shots::CameraMode;
use crate::world::World;

#[derive(Default)]
pub(super) struct Playback {
    /// The ride's clock and shot as they were: their steps tell this frame's.
    time: f32,
    take: Option<Frame>,
    mode: Option<CameraMode>,
    mode_time: f32,

    pub cut: i64,
}

impl Playback {
    pub(super) fn advance(&mut self, plume: &mut Plume, world: &World, ride: &Ride) -> Frame {
        // The ride may be held at one instant: its clock's step is this frame's.
        let mut frame = Frame {
            dt: f64::from((ride.time - self.time).clamp(0.0, 0.05)),
            time: f64::from(ride.time),
            s_front: f64::from(ride.s_front),
            speed: f64::from(ride.speed),
        };
        if crate::app::FREEZE.is_some() {
            let held = self.take.get_or_insert_with(|| {
                compose_start(
                    plume,
                    world,
                    frame.s_front - frame.speed * frame.time,
                    frame.speed,
                )
            });
            frame = compose_until(plume, world, held, frame);
        } else {
            plume.advance(world, &frame);
        }
        self.time = ride.time;
        if self.mode != Some(ride.mode) || ride.mode_time < self.mode_time {
            self.cut += 1;
        }
        self.mode = Some(ride.mode);
        self.mode_time = ride.mode_time;

        frame
    }
}

const TICK: f64 = 1.0 / 60.0;

fn compose_start(plume: &mut Plume, world: &World, start: f64, speed: f64) -> Frame {
    // The opening runs during shader warm-up. Composing a new shot rebuilds
    // the trail without reseeding either random stream (main.js).
    let mut frame = Frame {
        s_front: world.track.s_of_z_f64_at(f64::from(crate::config::START_Z)),
        speed: f64::from(crate::config::CRUISE),
        ..Frame::default()
    };
    plume.reset(world, &frame);
    for _ in 0..2 {
        frame.dt = TICK;
        frame.time += TICK;
        frame.s_front += frame.speed * TICK;
        plume.advance(world, &frame);
    }
    frame.dt = 0.0;
    frame.s_front = start;
    frame.speed = speed;
    plume.reset(world, &frame);
    frame
}

fn compose_until(plume: &mut Plume, world: &World, cursor: &mut Frame, ride: Frame) -> Frame {
    let end = ride.time + 2.0 * TICK;
    if (cursor.s_front - ride.s_front).abs() > 25.0 {
        *cursor = Frame {
            time: end,
            dt: 0.0,
            ..ride
        };
        plume.reset(world, cursor);
    }
    while cursor.time + 1e-6 < end {
        cursor.dt = if end - cursor.time >= TICK - 1e-6 {
            TICK
        } else {
            end - cursor.time
        };
        cursor.time += cursor.dt;
        cursor.speed = ride.speed;
        cursor.s_front += cursor.speed * cursor.dt;
        plume.advance(world, cursor);
    }
    Frame {
        dt: ride.dt,
        ..*cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consist::Train;
    use crate::plume::View;
    #[test]
    fn held_composition_keeps_streams_independent_of_render_cadence() {
        let world = crate::world::World::new(crate::config::SEED);
        let start = world.track.s_of_z_f64_at(1675.0);
        let replay = |stride| {
            let mut plume = Plume::new();
            let mut cursor = compose_start(&mut plume, &world, start, 18.0);
            for i in (0..=180).step_by(stride) {
                let time = i as f64 * TICK;
                let ride = Frame {
                    dt: TICK,
                    time,
                    s_front: start + 18.0 * time,
                    speed: 18.0,
                };
                compose_until(&mut plume, &world, &mut cursor, ride);
            }
            let lens = View {
                at: [-25.1, 1.5, 1703.5],
                right: [1.0, 0.0, 0.0],
                up: [0.0, 1.0, 0.0],
                back: [0.0, 0.0, -1.0],
                drone: true,
                interior: false,
                tunnel: 0.0,
                cut: 1,
            };
            let mut train = Train::new();
            train.update(&world.track, cursor.s_front as f32, 3.0, 18.0);
            plume.evaluate(
                &world,
                &cursor,
                &lens,
                &crate::plume::Consist::of(&train),
                0.0,
            );
            plume.shade();
            plume.write(&lens);
            let sprites = plume.sprites(1024.0).collect::<Vec<_>>();
            assert!(!sprites.is_empty());
            for (p, q) in sprites.iter().zip(plume.sprites(2048.0)) {
                let a = p.place[2] - (lens.at[2] as f32 - 1024.0);
                let b = q.place[2] - (lens.at[2] as f32 - 2048.0);
                assert!((a - b).abs() < 0.0001);
            }
            sprites
        };
        assert_eq!(replay(1), replay(3));
    }
}
