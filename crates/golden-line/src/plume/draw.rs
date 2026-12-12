//! Visibility, depth sorting and packing for the steam material.
use super::{Kind, Plume, View, lerp, saturate, smoothstep};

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

impl Plume {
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
    use crate::shots::CameraMode;

    #[test]
    fn only_a_passenger_sees_near_steam_fade_through_the_window() {
        let mut plume = Plume::new();
        plume.alive.push(0);
        let puff = &mut plume.puffs[0];
        puff.at = [0., 0., 11.];
        puff.radius = 0.5;
        puff.opacity = 0.8;
        let mut opacity = |mode: CameraMode| {
            plume.write(&View {
                at: [0.; 3],
                right: [1., 0., 0.],
                up: [0., 1., 0.],
                back: [0., 0., -1.],
                drone: false,
                interior: mode.enclosed(),
                tunnel: 0.,
                cut: 1,
            });
            assert_eq!(plume.draw.as_slice(), &[0]);
            plume.puffs[0].draw_alpha
        };
        assert_eq!(opacity(CameraMode::Cab), 0.8);
        assert_eq!(opacity(CameraMode::Interior), 0.4);
    }
}
