//! Exhaust cadence, independent random streams and rebuilding history after a cut.
mod sources;
mod trail;
use super::{
    Frame, Kind, LOCO_ANCHORS, Plume, VehicleKind, World, clamp, consist, lerp, noise, rail_y,
    rail_z, saturate, smoothstep, span_at,
};
use crate::layout::SegmentType;
use std::f64::consts::PI;

const HISTORY: f64 = 7.2;
const SUBSTEP: f64 = 1.0 / 240.0;
/// Metres of travel per exhaust beat: four to a turn of the driving wheels.
const BEAT: f64 = consist::DRIVER_RADIUS * PI / 2.0;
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

impl Plume {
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

        self.vent_portals(world, t, s, speed, h);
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

        self.vent_fittings(world, &plain, working, chuff, h);
    }

    fn vent_portals(&mut self, world: &World, t: f64, s: f64, speed: f64, h: f64) {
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
    }

    fn vent_fittings(&mut self, world: &World, plain: &Emission, working: f64, chuff: f64, h: f64) {
        let Emission {
            time: t,
            speed,
            beat,
            ..
        } = *plain;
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
                self.spawn(world, Kind::Cock, plain, side);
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
                self.spawn(world, Kind::Valve, plain, 1.0);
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
