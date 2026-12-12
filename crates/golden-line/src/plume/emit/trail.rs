//! The independent stream for high chase views and steam retained in a bore.
use super::sources::{WIND, firm_cell, torn_cell, wind};
use crate::plume::{
    HALF_W, Kind, LOCO_ANCHORS, Plume, Puff, SPRING, Span, World, anchor_at, loco_pose, noise,
    rail_x, rail_y, saturate, smoothstep,
};
use std::f64::consts::TAU;

impl Plume {
    /// A billow of the high chase view. Its offsets are a place in the plume's cross-section (a
    /// unit disc), not a multiple of its own size, so it fills out the swelling tube whatever its
    /// scale. It draws on its own stream, so every low view of the plume is the same whether or
    /// not these are shown.
    pub(super) fn spawn_swell(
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

        puff.wind = wind(world, birth, huge, s3);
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

        puff.release(&loco, spans, speed, [fwd, up, out]);
    }

    /// Smoke the engine has left filling the bore, dragged out after it: it spills from under the
    /// crown of the way out, rolls up the face of the portal and thins in the open air.
    pub(super) fn spawn_mouth(&mut self, world: &World, birth: f64, span: Span, speed: f64) {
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
