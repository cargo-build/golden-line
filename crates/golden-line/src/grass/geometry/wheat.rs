//! Stems, seed heads, leaves and awns in the two near rings.
use super::{Clump, EAR, Rng, SOLID, curve, disc, ear_axis};
struct Stalk {
    base: [f32; 2],
    dir: [f32; 2],
    height: f32,
    lean: f32,
    droop: f32,
    variant: usize,
    rnd: f32,
    ear_len: f32,
}

fn wheat_stalks(r: &mut Rng, count: usize, radius: f32) -> Vec<Stalk> {
    (0..count)
        .map(|i| {
            let base = disc(r, radius, i, count);
            let a = r.range(0.0, std::f32::consts::TAU);
            let dir = [a.cos(), a.sin()];
            let height = r.range(0.68, 0.98) * if r.next_f32() < 0.12 { 1.12 } else { 1.0 };
            let lean = r.range(0.02, 0.16);
            let droop = 0.15 + 1.75 * r.next_f32().powf(1.7);
            let variant = (r.range(0.0, 3.999)).floor() as usize;
            let rnd = r.next_f32();
            let ear_len = r.range(0.19, 0.26);
            Stalk {
                base,
                dir,
                height,
                lean,
                droop,
                variant,
                rnd,
                ear_len,
            }
        })
        .collect()
}

/// The awns: fine pale bristles rising past the ear, as stem ribbons.
fn awns(c: &mut Clump, r: &mut Rng, axis: &[[f32; 3]], rnd: f32, count: usize, width: f32) {
    let tip = axis[axis.len() - 1];
    for i in 0..count {
        let from = axis[axis.len() - 2 - (i % 2)];
        let a = r.range(0.0, std::f32::consts::TAU);
        let spread = r.range(0.025, 0.06);
        let reach = r.range(0.07, 0.13);
        let end = [
            tip[0] + a.cos() * spread,
            tip[1] + reach,
            tip[2] + a.sin() * spread,
        ];
        c.ribbon(&[from, end], &[width, 0.0], 0.0, rnd, SOLID);
    }
}

/// Twelve bearded stalks with their dry flag leaves: the clump nearest the lens.
pub(super) fn wheat_near() -> Clump {
    let mut r = Rng::new(11);
    let mut c = Clump::default();
    for s in wheat_stalks(&mut r, 12, 0.2) {
        let pts = curve(s.base, s.height, s.dir, s.lean, 3, 2.0);
        c.ribbon(&pts, &[0.0032, 0.0028, 0.0024, 0.0019], 0.0, s.rnd, SOLID);
        if r.next_f32() < 0.8 {
            let t = r.range(0.22, 0.62);
            let from = [
                s.base[0] + s.dir[0] * s.lean * t * t,
                s.height * t,
                s.base[1] + s.dir[1] * s.lean * t * t,
            ];
            let a = r.range(0.0, std::f32::consts::TAU);
            let reach = r.range(0.09, 0.22);
            let mid = [
                from[0] + a.cos() * reach * 0.55,
                from[1] + r.range(0.04, 0.13),
                from[2] + a.sin() * reach * 0.55,
            ];
            let end = [
                from[0] + a.cos() * reach,
                from[1] + r.range(-0.1, 0.05),
                from[2] + a.sin() * reach,
            ];
            c.ribbon(
                &[from, mid, end],
                &[0.0052, 0.004, 0.0],
                0.0,
                r.next_f32(),
                SOLID,
            );
        }
        // Withered lower leaves close the dark foot of the crop.
        let a = r.range(0.0, std::f32::consts::TAU);
        let reach = r.range(0.05, 0.16);
        let from = [
            s.base[0] + r.range(-0.05, 0.05),
            0.0,
            s.base[1] + r.range(-0.05, 0.05),
        ];
        c.ribbon(
            &[
                from,
                [
                    from[0] + a.cos() * reach * 0.5,
                    r.range(0.14, 0.3),
                    from[2] + a.sin() * reach * 0.5,
                ],
                [
                    from[0] + a.cos() * reach,
                    r.range(0.1, 0.34),
                    from[2] + a.sin() * reach,
                ],
            ],
            &[0.009, 0.007, 0.0],
            0.0,
            r.next_f32(),
            SOLID,
        );
        let start = (s.lean * 2.0 / s.height.max(0.3)).atan();
        let axis = ear_axis(pts[3], s.dir, s.ear_len, s.droop, 3, start);
        c.ribbon(
            &axis,
            &[0.027, 0.032, 0.033, 0.03],
            1.0,
            s.rnd,
            EAR[s.variant],
        );
        awns(&mut c, &mut r, &axis, s.rnd, 3, 0.0011);
    }
    c
}

/// A leaner clump for the middle ring.
pub(super) fn wheat_mid() -> Clump {
    let mut r = Rng::new(23);
    let mut c = Clump::default();
    for s in wheat_stalks(&mut r, 9, 0.36) {
        let pts = curve(s.base, s.height, s.dir, s.lean, 2, 2.0);
        c.ribbon(&pts, &[0.0055, 0.0045, 0.0038], 0.0, s.rnd, SOLID);
        let axis = ear_axis(pts[2], s.dir, s.ear_len * 1.08, s.droop, 2, 0.1);
        c.ribbon(&axis, &[0.035, 0.043, 0.039], 1.0, s.rnd, EAR[s.variant]);
        awns(&mut c, &mut r, &axis, s.rnd, 2, 0.0014);
        if r.next_f32() < 0.5 {
            let a = r.range(0.0, std::f32::consts::TAU);
            let from = [s.base[0], s.height * 0.35, s.base[1]];
            c.ribbon(
                &[
                    from,
                    [
                        from[0] + a.cos() * 0.1,
                        from[1] + 0.12,
                        from[2] + a.sin() * 0.1,
                    ],
                    [
                        from[0] + a.cos() * 0.2,
                        from[1] + 0.08,
                        from[2] + a.sin() * 0.2,
                    ],
                ],
                &[0.008, 0.006, 0.0],
                0.0,
                r.next_f32(),
                SOLID,
            );
        }
    }
    c
}
