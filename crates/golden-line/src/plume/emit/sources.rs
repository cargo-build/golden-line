//! Source-specific jets. The order of random draws is part of the upstream replay.
use super::Emission;
use crate::core::Rng;
use crate::plume::{
    Billow, Kind, LOCO_ANCHORS, LocoPose, Plume, Puff, Span, World, anchor_at, loco_pose, noise,
    saturate, smoothstep, span_at,
};
use std::f64::consts::TAU;

/// Cells in a puff atlas; the last four are torn shreds.
const ATLAS_VARIANTS: i32 = 16;
const WISPY_FIRST: i32 = 12;
/// A light breeze toward the sun side and back down the line.
pub(super) const WIND: [f64; 2] = [0.85, -0.7];
/// A firm lobe of the atlas.
pub(super) fn firm_cell(rand: &mut Rng) -> i32 {
    (rand.next_f64() * f64::from(WISPY_FIRST)).floor() as i32
}

/// One of the torn shreds.
pub(super) fn torn_cell(rand: &mut Rng) -> i32 {
    WISPY_FIRST + (rand.next_f64() * f64::from(ATLAS_VARIANTS - WISPY_FIRST)).floor() as i32
}

struct Launch {
    local: [f64; 3],
    forward: f64,
    up: f64,
    lateral: f64,
    jitter: f64,
}

impl Launch {
    fn chimney(forward: f64, up: f64, lateral: f64, jitter: f64) -> Self {
        Self {
            local: LOCO_ANCHORS.chimney,
            forward,
            up,
            lateral,
            jitter,
        }
    }
}

impl Puff {
    pub(super) fn release(
        &mut self,
        loco: &LocoPose,
        spans: &[Span],
        speed: f64,
        velocity: [f64; 3],
    ) {
        let [fwd, up, out] = velocity;
        self.thrown = [
            loco.forward[0] * fwd + loco.lateral[0] * out,
            loco.forward[1] * fwd + up,
            loco.forward[2] * fwd + loco.lateral[2] * out,
        ];
        self.streak = loco.forward.map(|v| v * speed);
        let inside = span_at(spans, self.born[2], 0.0).is_some();
        self.inside_at_birth = inside;
        if inside {
            self.life *= 0.8;
            self.wind[0] *= 0.2;
            self.wind[1] *= 0.2;
        }
    }

    fn slipstream(&mut self, speed: f64) {
        let kind = self.kind;
        // Hot steam spreads upward and sideways far more readily than it sags.
        if matches!(kind, Kind::Core | Kind::Knuckle) && self.offset[1] < 0.0 {
            self.offset[1] *= 0.55;
        }
        // No lone ball may pop out of the top: anything reaching far above the rest is drawn back in.
        if matches!(kind, Kind::Core | Kind::Knuckle | Kind::Wisp) && self.offset[1] > 0.6 {
            self.offset[1] = 0.6 + (self.offset[1] - 0.6) * 0.2;
        }
        // At speed the slipstream shreds the plume sooner, and each puff is smeared wider.
        let fast = smoothstep(19.0, 36.0, speed);
        if matches!(kind, Kind::Core | Kind::Knuckle | Kind::Wisp) {
            self.life *= 1.0 - 0.3 * fast;
            self.rg *= 1.0 + 0.2 * fast;
            self.th *= 1.0 - 0.12 * fast;
            let tight = 1.0 - 0.34 * fast;
            self.offset = self.offset.map(|v| v * tight);
        }
    }
}

pub(super) fn wind(world: &World, time: f64, huge: f64, s3: f64) -> [f64; 2] {
    let wind = 1.0 + 0.35 * noise(world, time * 0.23, 76);
    [WIND[0] * wind + 0.35 * huge, WIND[1] * wind + 0.3 * s3]
}

impl Plume {
    pub(super) fn spawn(&mut self, world: &World, kind: Kind, e: &Emission, side: f64) {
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

        let s3 = noise(world, e.time * 1.7, 73);
        let huge = noise(world, e.time * 0.42, 75);
        puff.wind = wind(world, e.time, huge, s3);
        let Launch {
            local,
            forward,
            up,
            lateral,
            jitter,
        } = match kind {
            Kind::Core | Kind::Burst => core(puff, rand, billow, e, world, s3, huge),
            Kind::Knuckle => knuckle(puff, rand, billow, e, world),
            Kind::Wisp => wisp(puff, rand, billow, e),
            Kind::Jet => jet(puff, rand, e),
            Kind::Cock => drain(puff, rand, e.speed, side),
            Kind::Valve => valve(puff, rand, e.speed),
            Kind::Swell | Kind::Mouth => unreachable!("born by their own emitters"),
        };
        puff.slipstream(e.speed);
        let at_chimney = matches!(
            kind,
            Kind::Core | Kind::Burst | Kind::Knuckle | Kind::Wisp | Kind::Jet
        );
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

        puff.release(&loco, spans, e.speed, [forward, up, lateral]);
    }
}

fn core(
    puff: &mut Puff,
    rand: &mut Rng,
    billow: &Billow,
    e: &Emission,
    world: &World,
    s3: f64,
    huge: f64,
) -> Launch {
    let kind = puff.kind;
    let (speed, effort, beat) = (e.speed, e.effort, e.beat);
    let s1 = noise(world, e.time * 2.3, 71);
    let s2 = noise(world, e.time * 2.1, 72);
    let big = noise(world, e.time * 0.9, 74);
    let swell = (1.0 + 0.16 * big + 0.12 * huge) * billow.size;
    puff.life =
        rand.range_f64(2.8, 4.1) * billow.life * (if kind == Kind::Burst { 0.85 } else { 1.0 });
    puff.r0 = rand.range_f64(0.27, 0.35);
    puff.rg = rand.range_f64(1.25, 1.9) * swell * (0.85 + 0.2 * effort);
    puff.tg = rand.range_f64(1.15, 1.6);
    puff.rl = rand.range_f64(0.07, 0.14);
    puff.th = rand.range_f64(0.34, 0.52);
    puff.tv = rand.range_f64(0.5, 0.68);
    puff.buoy = rand.range_f64(0.48, 0.76) + 0.22 * s1 + 0.2 * billow.offset[1];
    let fwd = speed * rand.range_f64(0.84, 0.93);
    let mut up = (5.4 + 2.2 * effort)
        * (0.84 + 0.32 * beat)
        * rand.range_f64(0.92, 1.08)
        * (1.0 + 0.1 * big + 0.12 * billow.offset[1]);
    let mut out = rand.range_f64(-0.5, 0.5);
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

    Launch::chimney(fwd, up, out, 0.1)
}

fn knuckle(
    puff: &mut Puff,
    rand: &mut Rng,
    billow: &Billow,
    e: &Emission,
    world: &World,
) -> Launch {
    let (speed, effort, beat) = (e.speed, e.effort, e.beat);
    let s1 = noise(world, e.time * 2.3, 71);
    let big = noise(world, e.time * 0.9, 74);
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
    let fwd = speed * rand.range_f64(0.83, 0.93);
    let up = (5.4 + 2.2 * effort)
        * (0.84 + 0.32 * beat)
        * rand.range_f64(0.9, 1.08)
        * (1.0 + 0.1 * big + 0.12 * billow.offset[1]);
    let out = rand.range_f64(-0.7, 0.7);
    let reach = rand.range_f64(0.85, 1.35);
    puff.offset = [
        billow.offset[0] * 0.9 + a.cos() * r * reach,
        billow.offset[1] * 0.85 + c * reach * 0.82,
        billow.offset[2] * 0.9 + a.sin() * r * reach,
    ];
    puff.variant = firm_cell(rand);
    puff.alpha = rand.range_f64(0.6, 0.82) * billow.density;
    puff.soot = saturate(0.03 + rand.range_f64(0.0, 0.08));

    Launch::chimney(fwd, up, out, 0.16)
}

fn wisp(puff: &mut Puff, rand: &mut Rng, billow: &Billow, e: &Emission) -> Launch {
    let (speed, effort) = (e.speed, e.effort);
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
    let fwd = speed * rand.range_f64(0.8, 0.93);
    let up = (5.2 + 2.1 * effort) * rand.range_f64(0.78, 1.04);
    let out = rand.range_f64(-1.3, 1.3);
    let reach = rand.range_f64(0.9, 1.5);
    puff.offset = [
        billow.offset[0] + a.cos() * r * reach,
        billow.offset[1] * 0.6 + c * reach * 0.8,
        billow.offset[2] + a.sin() * r * reach,
    ];
    puff.variant = torn_cell(rand);
    puff.alpha = rand.range_f64(0.5, 0.72);
    puff.soot = saturate(0.04 + rand.range_f64(0.0, 0.1));

    Launch::chimney(fwd, up, out, 0.2)
}

fn jet(puff: &mut Puff, rand: &mut Rng, e: &Emission) -> Launch {
    let (speed, effort, beat) = (e.speed, e.effort, e.beat);
    // The hard blast at the lip: small, dense and fast, gone within a few metres.
    puff.life = rand.range_f64(0.55, 0.9);
    puff.r0 = rand.range_f64(0.25, 0.3);
    puff.rg = rand.range_f64(0.6, 0.92);
    puff.tg = 0.42;
    puff.rl = 0.26;
    puff.th = rand.range_f64(0.36, 0.5);
    puff.tv = rand.range_f64(0.5, 0.66);
    puff.buoy = rand.range_f64(0.55, 0.85);
    let fwd = speed * rand.range_f64(0.87, 0.94);
    let up = (5.9 + 2.4 * effort) * (0.88 + 0.26 * beat) * rand.range_f64(0.88, 1.06);
    let out = rand.range_f64(-0.3, 0.3);
    puff.offset = [
        rand.range_f64(-0.22, 0.22),
        rand.range_f64(-0.22, 0.22),
        rand.range_f64(-0.22, 0.22),
    ];
    puff.variant = firm_cell(rand);
    puff.alpha = rand.range_f64(0.86, 0.98);
    puff.soot = saturate(0.2 + rand.range_f64(0.0, 0.12) + 0.14 * (effort - 0.6).max(0.0));

    Launch::chimney(fwd, up, out, 0.045)
}

fn drain(puff: &mut Puff, rand: &mut Rng, speed: f64, side: f64) -> Launch {
    // Cylinder drain cocks: hard flat jets either side that bloom and vanish.
    let local = LOCO_ANCHORS.cylinder_cocks[usize::from(side <= 0.0)];
    puff.life = rand.range_f64(0.6, 2.1);
    puff.r0 = 0.07;
    puff.rg = rand.range_f64(0.3, 0.85);
    puff.tg = 0.5;
    puff.rl = rand.range_f64(0.2, 0.55);
    puff.th = rand.range_f64(0.22, 0.62);
    puff.tv = 0.5;
    puff.buoy = rand.range_f64(0.2, 1.9);
    let fwd = speed * rand.range_f64(0.6, 0.98) + rand.range_f64(-1.0, 4.5);
    let up = rand.range_f64(-1.5, 0.9);
    let (die, dice) = (rand.next_f64(), rand.next_f64());
    let out = side * (2.5 + 11.0 * die * dice + rand.range_f64(0.0, 1.5));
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

    Launch {
        local,
        forward: fwd,
        up,
        lateral: out,
        jitter: 0.16,
    }
}

fn valve(puff: &mut Puff, rand: &mut Rng, speed: f64) -> Launch {
    // Safety valves: a short, hot, very white feather of steam above the firebox. It
    // condenses and is gone within a couple of metres, so it never hangs about as a
    // faint ball of its own.
    let local = LOCO_ANCHORS.safety_valves;
    puff.life = rand.range_f64(0.13, 0.23);
    puff.r0 = 0.13;
    puff.rg = rand.range_f64(0.24, 0.42);
    puff.tg = 0.4;
    puff.rl = 0.2;
    puff.th = rand.range_f64(0.3, 0.4);
    puff.tv = 0.3;
    puff.buoy = rand.range_f64(0.5, 0.9);
    let fwd = speed * rand.range_f64(0.86, 0.95);
    let up = rand.range_f64(3.4, 5.0);
    let out = rand.range_f64(-0.5, 0.5);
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

    Launch {
        local,
        forward: fwd,
        up,
        lateral: out,
        jitter: 0.05,
    }
}
