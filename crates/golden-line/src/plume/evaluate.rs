//! A puff is evaluated at absolute age. Only expiration removes it from the
//! pool; a change in view can bring an old puff back into the draw list.
mod clearance;
use super::{
    Consist, Frame, HALF_W, Kind, Plume, Puff, SPRING, View, World, clamp, lerp, loco_pose, noise,
    rail_x, rail_y, smoothstep, span_at,
};

const RISE_TIME: f64 = 2.6;
const LINGER: f64 = 1.5;

struct Trail {
    far_off: f64,
    aerial: f64,
    drift_x: f64,
    stretch: f64,
    bore: f64,
    persist: f64,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Plume {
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

        let trail = Trail {
            far_off,
            aerial,
            drift_x,
            stretch: trail_stretch,
            bore,
            persist,
        };
        for (slot, puff) in self.puffs.iter_mut().enumerate() {
            let Some(fraction) = trail.visible_age(puff, time) else {
                continue;
            };
            trail.move_puff(world, puff, fraction);
            let inside = puff.clear_obstacles(world, &self.spans, roof_z, train.tail);
            puff.glow = puff.lamp_glow(train, lamps, inside);
            self.alive.push(slot as u32);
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

impl Trail {
    fn visible_age(&self, p: &mut Puff, time: f64) -> Option<f64> {
        let Self {
            persist, aerial, ..
        } = *self;
        if !p.alive {
            return None;
        }
        let age = time - p.birth;
        if age >= p.life * LINGER {
            p.alive = false;
            return None;
        }
        if p.kind == Kind::Swell && aerial < 0.02 {
            return None;
        }
        let span0 = if p.kind.long() {
            p.life * LINGER.min(persist + 0.48 * aerial)
        } else {
            p.life
        };
        if age < 0.0 || age >= span0 {
            return None;
        }

        p.age = age;
        Some(age / span0)
    }

    fn move_puff(&self, world: &World, p: &mut Puff, u: f64) {
        let age = p.age;
        let aerial = self.aerial;
        let body = p.kind.body();
        // How far this puff has swollen toward the big chase-view plume.
        let swollen = if aerial > 0.0 && (body || p.kind == Kind::Wisp) {
            aerial * smoothstep(0.25, 2.1, age)
        } else {
            0.0
        };

        let spread = smoothstep(0.08, 1.5, age);
        p.integrate();
        p.expand(u, spread, swollen);
        self.widen_view(world, p, swollen);
        self.erode(p, u, swollen);
        self.stretch_jet(p);
        p.open = clamp(
            0.86 + (p.offset[1] * 0.44 + if p.kind == Kind::Knuckle { 0.04 } else { 0.0 }) * spread,
            0.48,
            1.16,
        );

        let bore = self.bore;
        // Fresh exhaust is a darker, smokier grey for the first moments out of the chimney.
        p.soot_now = if body || p.kind == Kind::Jet {
            p.soot + 0.2 * (-age * 2.2).exp()
        } else {
            p.soot
        };
        if bore > 0.0 && (body || p.kind == Kind::Jet) {
            p.soot_now += 0.5 * bore * (-age * 2.0).exp();
        }
    }

    fn widen_view(&self, world: &World, p: &mut Puff, swollen: f64) {
        let Self {
            far_off,
            aerial,
            drift_x,
            ..
        } = *self;
        let age = p.age;
        let body = p.kind.body();
        let at = &mut p.at;
        // The wide views also see a fuller, taller trail, or at 300 m it shrinks to a chalk line.
        // The change comes with the cut to that camera, so it is never seen happening.
        if far_off > 0.0 {
            p.radius *= 1.0 + 0.42 * far_off * smoothstep(0.1, 1.4, age);
            at[1] += 1.7 * far_off * (1.0 - (-age / 1.3).exp());
        }
        if aerial > 0.0 && (body || p.kind == Kind::Wisp || p.kind == Kind::Jet) {
            // Higher, fatter, and carried off to the side as it ages.
            p.radius *= 1.0 + (if p.kind == Kind::Swell { 0.0 } else { 0.45 }) * swollen;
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
    }

    fn erode(&self, p: &mut Puff, u: f64, swollen: f64) {
        let age = p.age;
        let Self {
            far_off, aerial, ..
        } = *self;
        // "ero" eats into each puff's edges; "brk" lets the large-scale noise in the shader rip
        // whole holes through the trail.
        let (mut a, mut ero, mut brk) = weather(p, age, u, aerial, far_off);
        // The far end of the big plume thins out into a ragged veil, never left as a rounded cap.
        if swollen > 0.0 && p.kind != Kind::Wisp {
            let old = aerial * smoothstep(3.3, 5.4, age);
            ero += 0.12 * old;
            brk += (1.0 - brk) * 0.3 * old;
            a *= 1.0 - 0.42 * old;
        }

        let at = &mut p.at;
        let r = p.radius;
        let tear = smoothstep(0.4, 1.0, u);
        if tear > 0.0 {
            at[0] += r * tear * 0.8 * (p.phase * 3.1).sin();
            at[1] += r * tear * 0.45 * (p.phase * 5.3).sin();
            at[2] += r * tear * 0.8 * (p.phase * 7.7).sin();
        }

        p.opacity = a;
        p.ero = ero;
        p.brk = brk;
    }

    fn stretch_jet(&self, p: &mut Puff) {
        let Self {
            stretch: trail_stretch,
            far_off,
            aerial,
            ..
        } = *self;
        let age = p.age;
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
    }
}

impl Puff {
    fn integrate(&mut self) {
        let age = self.age;
        let eh = (-age / self.th).exp();
        let ev = (-age / self.tv).exp();
        let kh = self.th * (1.0 - eh);
        let kv = self.tv * (1.0 - ev);
        self.at = [
            self.born[0] + self.wind[0] * age + (self.thrown[0] - self.wind[0]) * kh,
            self.born[1]
                + self.buoy * RISE_TIME * (1.0 - (-age / RISE_TIME).exp())
                + 0.05 * age
                + (self.thrown[1] - self.buoy) * kv,
            self.born[2] + self.wind[1] * age + (self.thrown[2] - self.wind[1]) * kh,
        ];
        // Direction of the visible streak: how the line of puffs runs at this age.
        let vx = self.wind[0] + (self.thrown[0] - self.wind[0]) * eh;
        let vz = self.wind[1] + (self.thrown[2] - self.wind[1]) * eh;
        let vy = self.buoy * (-age / RISE_TIME).exp() + 0.05 + (self.thrown[1] - self.buoy) * ev;
        self.flow = [
            self.streak[0] - vx,
            self.streak[1] - vy,
            self.streak[2] - vz,
        ];
    }

    fn expand(&mut self, u: f64, spread: f64, swollen: f64) {
        let age = self.age;
        let at = &mut self.at;
        let body = self.kind.body();
        let mut r = self.r0 + self.rg * (1.0 - (-age / self.tg).exp()) + self.rl * age;
        // Steam that is evaporating shrinks as well as fades, so the trail narrows into separate
        // rags rather than growing into broad faint sheets. The blast at the lip shrinks sooner:
        // a fading card that kept its size would hang beside the plume as a see-through disc.
        let waste = if body || self.kind == Kind::Wisp {
            1.0 - 0.36 * smoothstep(0.55, 1.0, u)
        } else if self.kind == Kind::Jet {
            1.0 - 0.46 * smoothstep(0.42, 0.95, u)
        } else {
            1.0
        };
        // Billows wander from the centre line as they age, and keep slowly rolling.
        let roll = age * self.rate;
        let churn = 0.16 * spread;
        if self.kind == Kind::Swell {
            let tube = 0.35 + 4.7 * (1.0 - (-age / 1.9).exp());
            at[0] += tube * self.offset[0] * spread + r * churn * (roll * 1.9 + self.phase).sin();
            at[1] += tube * self.offset[1] * spread * 0.82
                + r * churn * 0.8 * (roll * 2.4 + self.phase * 1.7).sin();
            at[2] +=
                tube * self.offset[2] * spread + r * churn * (roll * 1.6 + self.phase * 2.3).sin();
        } else {
            let wide = 1.0 + 0.45 * swollen;
            at[0] += r
                * (self.offset[0] * spread * 0.76 * wide + churn * (roll * 1.9 + self.phase).sin());
            at[1] += r
                * (self.offset[1] * spread * 0.6 * wide
                    + churn * 0.8 * (roll * 2.4 + self.phase * 1.7).sin());
            at[2] += r
                * (self.offset[2] * spread * 0.76 + churn * (roll * 1.6 + self.phase * 2.3).sin());
        }
        r *= waste;

        self.radius = r;
    }

    fn lamp_glow(&self, train: &Consist, lamps: f64, inside: f64) -> f64 {
        let age = self.age;
        let at = self.at;
        // Warm light: the open firebox under the young exhaust and the cab, and the headlamp on low steam.
        let mut glow = 0.0;
        if lamps > 0.01 {
            let dc = distance(at, [train.cab[0], train.cab[1] + 1.2, train.cab[2]]);
            let dl = distance(at, train.lamp);
            glow = lamps
                * ((-age * 11.0).exp() * 0.46
                    + smoothstep(4.6, 0.8, dc) * 0.3
                    + smoothstep(4.5, 0.6, dl) * 0.18);
            if self.kind == Kind::Valve {
                glow *= 0.22;
            } else if self.kind == Kind::Cock {
                glow *= 0.55;
            }
            glow *= 1.0 + 0.5 * inside;
        }

        glow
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
