//! Keep steam under the arch, in front of the portal and above carriage roofs.
use crate::plume::{
    HALF_W, Kind, Puff, SPRING, Span, World, clamp, lerp, rail_x, rail_y, saturate, smoothstep,
    span_at,
};

impl Puff {
    pub(super) fn clear_obstacles(
        &mut self,
        world: &World,
        spans: &[Span],
        roof_z: f64,
        tail: f64,
    ) -> f64 {
        self.day = 1.0;
        self.low_shade = 1.0;
        let inside = match span_at(spans, self.at[2], 4.0) {
            Some([enter, leave, _]) => self.follow_bore(world, enter, leave),
            None => 0.0,
        };
        self.clear_roof(world, roof_z, tail, inside);
        self.shade_mouth(world);
        self.ero = saturate(self.ero);
        self.brk = saturate(self.brk);
        inside
    }

    fn follow_bore(&mut self, world: &World, enter: f64, leave: f64) -> f64 {
        self.deflect(world, enter, leave);
        let deep = (self.at[2] - enter).min(leave - self.at[2]);
        let inside = smoothstep(-0.5, 2.8, deep);
        self.follow_arch(world, deep, inside);
        if inside > 0.0 {
            // Daylight dies quickly beyond the mouth, so steam breaking out of the dark
            // brightens as it goes.
            self.day = 1.0 - inside * (1.0 - (0.1 + 0.9 * (-deep.max(0.0) / 2.6).exp()));
            self.opacity *= 1.0 - 0.2 * inside;
            // Rolling along the roof, the older steam is torn into rags; smooth lobes would
            // hang there like wet cloth.
            self.brk = lerp(
                self.brk,
                (self.brk * 0.7).max(0.6 * smoothstep(0.45, 1.4, self.age)),
                inside,
            );
        }

        inside
    }

    fn deflect(&mut self, world: &World, enter: f64, leave: f64) {
        let (age, r) = (self.age, self.radius);
        let at = &mut self.at;
        // Steam made outside, above the arch, must stay in front of the stone of that portal.
        if !self.inside_at_birth {
            let high = at[1] - rail_y(world, at[2]) - (SPRING + 2.5);
            if high > 0.0 {
                let lift = smoothstep(0.0, 1.6, high);
                if self.born[2] <= enter && at[2] > enter - r * 0.8 && at[2] < enter + 14.0 {
                    let over = at[2] - (enter - r * 0.8);
                    at[2] -= over * lift;
                    at[1] += age * 1.2 * lift * smoothstep(0.0, 2.5, over);
                } else if self.born[2] >= leave && at[2] < leave + r * 0.6 && at[2] > leave - 14.0 {
                    let over = leave + r * 0.6 - at[2];
                    at[2] += over * lift;
                    at[1] += age * 0.8 * lift * smoothstep(0.0, 2.5, over);
                }
            }
        }
    }

    fn follow_arch(&mut self, world: &World, deep: f64, inside: f64) {
        let mut r = self.radius;
        let at = &mut self.at;
        // Steam that came from the bore (or low enough to go into it) is held under the
        // arch. The ceiling lifts with distance out from the mouth, so it rolls out and
        // curls up the face of the portal without ever passing through the stone, and with
        // no jump where it crosses the portal plane.
        let held = self.inside_at_birth || at[1] - rail_y(world, at[2]) < SPRING + 2.5;
        if held && deep > -5.0 {
            let r_in = r.min(if self.inside_at_birth { 2.3 } else { 1.8 });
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
                    * (if self.offset[0] >= 0.0 { 1.0 } else { -1.0 })
                    * inside;
                d = clamp(d + spill, -max_d - rise, max_d + rise);
                hgt = knee + 0.9 * (1.0 - (-(hgt - knee) / 0.9).exp());
            }
            at[0] = cx + d;
            at[1] = cy + hgt.max(0.6 * inside + hgt.min(0.6) * (1.0 - inside));
        }

        self.radius = r;
    }

    fn clear_roof(&mut self, world: &World, roof_z: f64, tail: f64, inside: f64) {
        let at = &mut self.at;
        let age = self.age;
        let r = self.radius;
        if inside < 1.0 && self.kind != Kind::Cock && at[2] < roof_z && at[2] > tail && age > 0.35 {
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
    }

    fn shade_mouth(&mut self, world: &World) {
        let at = self.at;
        // The bore's breath lies in the shadow of its own arch low down and catches the sun as it rolls uself.

        if self.kind == Kind::Mouth {
            let up = smoothstep(4.6, 9.2, at[1] - rail_y(world, at[2]));
            self.low_shade = 0.2 + 0.8 * up;
            self.day = self.day.min(0.3 + 0.7 * up);
        }

        // Steam hanging in the dark is a soft see-through haze: torn rags there read as scraps of paper.
        if self.day < 1.0 {
            let dim = 1.0 - self.day;
            self.brk *= 1.0 - 0.8 * dim;
            self.ero *= 1.0 - 0.35 * dim;
            if self.kind != Kind::Jet {
                self.opacity *= 1.0 - 0.22 * dim;
            }
        }
    }
}
