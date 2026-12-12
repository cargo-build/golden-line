//! Fit a centre and radius by puff age, then shape each lobe against that tube.
use super::{Kind, Plume, Puff, saturate, smoothstep};

const BINS: usize = 40;
const AGE_SPAN: f64 = 5.5;

/// A smooth spine through the puffs by age, with the radius of the tube
/// around it.
pub(super) struct Spine {
    weight: [f64; BINS],
    at: [[f64; BINS]; 3],
    scatter: [f64; BINS],
    mass: [f64; BINS],
    radius: [f64; BINS],
    scratch: [f64; BINS],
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
    saturate(age / AGE_SPAN).sqrt() * (BINS as f64 - 1.001)
}

impl Plume {
    pub fn shade(&mut self) {
        let Some(&first) = self.alive.first() else {
            return;
        };
        let origin = self.puffs[first as usize].at;
        self.spine.fit_centres(&self.puffs, &self.alive, origin);
        self.spine.fit_radii(&self.puffs, &self.alive, origin);
        for &slot in &self.alive {
            self.spine
                .shape(&mut self.puffs[slot as usize], origin, self.aerial);
        }
    }
}

impl Spine {
    fn fit_centres(&mut self, puffs: &[Puff], alive: &[u32], origin: [f64; 3]) {
        let Self {
            weight,
            at,
            scratch,
            ..
        } = self;
        weight.fill(0.0);
        for axis in at.iter_mut() {
            axis.fill(0.0);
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
    }

    fn fit_radii(&mut self, puffs: &[Puff], alive: &[u32], origin: [f64; 3]) {
        let Self {
            scatter,
            mass,
            at,
            radius,
            scratch,
            ..
        } = self;
        scatter.fill(0.0);
        mass.fill(0.0);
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
    }

    fn shape(&self, p: &mut Puff, origin: [f64; 3], aerial: f64) {
        let Self { at, radius, .. } = self;
        if matches!(p.kind, Kind::Cock | Kind::Valve | Kind::Mouth) {
            p.across = [0.0, 0.12, 0.0];
            return;
        }
        let f = bin_of(p.age);
        let i = f as usize;
        let t = f - i as f64;
        let tube = radius[i] + (radius[i + 1] - radius[i]) * t;
        let mut m: [f64; 3] = std::array::from_fn(|axis| {
            (p.at[axis] - origin[axis] - (at[axis][i] + (at[axis][i + 1] - at[axis][i]) * t)) / tube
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
