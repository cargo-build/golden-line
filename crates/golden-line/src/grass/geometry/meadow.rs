//! Grass blades, flowering heads and seed stems.
use super::{Clump, FLOWER_CELL, Rng, SEED, SOLID, curve, disc, ear_axis};
fn blades(c: &mut Clump, r: &mut Rng, count: usize, radius: f32, segments: usize, width: f32) {
    for i in 0..count {
        let base = disc(r, radius, i, count);
        let out = (base[1]).atan2(base[0]) + r.range(-1.2, 1.2);
        let dir = [out.cos(), out.sin()];
        let height = 0.26 + r.next_f32().powf(0.9) * 0.74;
        let lean = r.range(0.05, 0.42) * (1.2 - height * 0.4);
        let pts = curve(base, height, dir, lean, segments, 2.2);
        let w = width * r.range(0.7, 1.3);
        let widths: Vec<f32> = (0..=segments)
            .map(|k| {
                if k == segments {
                    0.0
                } else {
                    w * (1.0 - 0.45 * (k as f32 / segments as f32))
                }
            })
            .collect();
        c.ribbon(&pts, &widths, 0.0, r.next_f32(), SOLID);
    }
}

fn seed_stems(
    c: &mut Clump,
    r: &mut Rng,
    count: usize,
    radius: f32,
    head_width: f32,
    head_length: f32,
    stem_width: f32,
) {
    for i in 0..count {
        let base = disc(r, radius, i, count);
        let a = r.range(0.0, std::f32::consts::TAU);
        let dir = [a.cos(), a.sin()];
        let height = r.range(0.72, 1.12);
        let lean = r.range(0.04, 0.24);
        let pts = curve(base, height, dir, lean, 2, 2.0);
        let rnd = r.next_f32();
        c.ribbon(
            &pts,
            &[stem_width, stem_width * 0.85, stem_width * 0.7],
            0.0,
            rnd,
            SOLID,
        );
        let kind = (r.range(0.0, 3.999).floor() as usize) % 3;
        let axis = ear_axis(
            pts[2],
            dir,
            head_length * r.range(0.8, 1.2),
            r.range(0.15, 1.1),
            2,
            0.15,
        );
        c.ribbon(
            &axis,
            &[head_width * 0.9, head_width, head_width * 0.9],
            1.0,
            rnd,
            SEED[kind],
        );
    }
}

pub(super) fn grass_near() -> Clump {
    let mut r = Rng::new(41);
    let mut c = Clump::default();
    blades(&mut c, &mut r, 30, 0.2, 3, 0.0055);
    seed_stems(&mut c, &mut r, 4, 0.15, 0.03, 0.17, 0.0022);
    c
}

pub(super) fn grass_mid() -> Clump {
    let mut r = Rng::new(47);
    let mut c = Clump::default();
    blades(&mut c, &mut r, 17, 0.38, 2, 0.0105);
    seed_stems(&mut c, &mut r, 3, 0.3, 0.045, 0.2, 0.0042);
    c
}

pub(super) fn flowers(seed: u32, count: usize, radius: f32, head: f32, leaves: usize) -> Clump {
    let mut r = Rng::new(seed);
    let mut c = Clump::default();
    for i in 0..count {
        let base = disc(&mut r, radius, i, count);
        let a = r.range(0.0, std::f32::consts::TAU);
        let dir = [a.cos(), a.sin()];
        let height = r.range(0.55, 1.0);
        let pts = curve(base, height, dir, r.range(0.02, 0.14), 2, 2.0);
        let rnd = r.next_f32();
        c.ribbon(&pts, &[0.0032, 0.0028, 0.0022], 0.0, rnd, SOLID);
        c.head(pts[2], head * r.range(0.72, 1.25), rnd, FLOWER_CELL);
    }
    blades(&mut c, &mut r, leaves, radius, 2, 0.008);
    c
}
