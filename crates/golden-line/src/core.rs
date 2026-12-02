//! Deterministic hashing, random streams, simplex noise and small maths helpers.
//!
//! These are direct ports of the upstream `src/core/{rng,noise,math}.js` so that
//! the Rust world is laid out exactly like the one the reference ride shows.

#[inline]
pub fn clamp(v: f32, a: f32, b: f32) -> f32 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

#[inline]
pub fn saturate(v: f32) -> f32 {
    clamp(v, 0.0, 1.0)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// GLSL-style smoothstep; also works with `e0 > e1` (falling edge).
#[inline]
pub fn smoothstep(e0: f32, e1: f32, v: f32) -> f32 {
    let t = saturate((v - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn smootherstep(e0: f32, e1: f32, v: f32) -> f32 {
    let t = saturate((v - e0) / (e1 - e0));
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// sRGB byte hex to linear RGB, as the reference's colour table does.
pub fn lin(hex: u32) -> [f32; 3] {
    let channel = |shift: u32| {
        let v = ((hex >> shift) & 255) as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(16), channel(8), channel(0)]
}

#[inline]
pub fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
pub fn hash32(a: i32, b: i32, c: i32) -> u32 {
    let mut h: u32 = 0x9e37_79b9 ^ (a as u32).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h ^= (b as u32).wrapping_mul(0xc2b2_ae35);
    h = (h ^ (h >> 13)).wrapping_mul(0x297a_2d39);
    h ^= (c as u32).wrapping_mul(0x27d4_eb2f);
    h = (h ^ (h >> 16)).wrapping_mul(0x1656_67b1);
    h ^ (h >> 15)
}

#[inline]
pub fn hash_float(a: i32, b: i32, c: i32) -> f32 {
    hash32(a, b, c) as f32 / 4_294_967_296.0
}

/// Mulberry32: the reference's uniform random stream.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    pub fn next_f32(&mut self) -> f32 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64 / 4_294_967_296.0) as f32
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next_f32()
    }

    pub fn int(&mut self, a: i32, b: i32) -> i32 {
        (self.range(a as f32, (b + 1) as f32)).floor() as i32
    }

    pub fn sign(&mut self) -> f32 {
        if self.next_f32() < 0.5 { -1.0 } else { 1.0 }
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p
    }

    pub fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (1..list.len()).rev() {
            let j = (self.next_f32() * (i + 1) as f32).floor() as usize;
            list.swap(i, j);
        }
    }
}

/// Seeded 2D simplex noise plus fractal helpers, as in `src/core/noise.js`.
#[derive(Clone, Debug)]
pub struct Noise {
    perm: [u8; 512],
    perm_mod8: [u8; 512],
}

const F2: f32 = 0.5 * (1.732_050_8 - 1.0);
const G2: f32 = (3.0 - 1.732_050_8) / 6.0;
const GRAD: [f32; 16] = [
    1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, -1.0, 1.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, -1.0,
];

impl Noise {
    pub fn new(seed: u32) -> Self {
        let mut rand = Rng::new(seed);
        let mut p = [0u8; 256];
        for (i, slot) in p.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in (1..256).rev() {
            let j = (rand.next_f32() * (i + 1) as f32).floor() as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        let mut perm_mod8 = [0u8; 512];
        for i in 0..512 {
            perm[i] = p[i & 255];
            perm_mod8[i] = (perm[i] & 7) * 2;
        }
        Self { perm, perm_mod8 }
    }

    pub fn noise2(&self, xin: f32, yin: f32) -> f32 {
        let s = (xin + yin) * F2;
        let i = (xin + s).floor();
        let j = (yin + s).floor();
        let t = (i + j) * G2;
        let x0 = xin - i + t;
        let y0 = yin - j + t;
        let (i1, j1) = if x0 > y0 { (1i32, 0i32) } else { (0, 1) };
        let x1 = x0 - i1 as f32 + G2;
        let y1 = y0 - j1 as f32 + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;
        let ii = (i as i32 & 255) as usize;
        let jj = (j as i32 & 255) as usize;
        let mut n = 0.0f32;
        let a = 0.5 - x0 * x0 - y0 * y0;
        if a > 0.0 {
            let g = self.perm_mod8[ii + self.perm[jj] as usize] as usize;
            let a2 = a * a;
            n += a2 * a2 * (GRAD[g] * x0 + GRAD[g + 1] * y0);
        }
        let b = 0.5 - x1 * x1 - y1 * y1;
        if b > 0.0 {
            let g =
                self.perm_mod8[ii + i1 as usize + self.perm[jj + j1 as usize] as usize] as usize;
            let b2 = b * b;
            n += b2 * b2 * (GRAD[g] * x1 + GRAD[g + 1] * y1);
        }
        let c = 0.5 - x2 * x2 - y2 * y2;
        if c > 0.0 {
            let g = self.perm_mod8[ii + 1 + self.perm[jj + 1] as usize] as usize;
            let c2 = c * c;
            n += c2 * c2 * (GRAD[g] * x2 + GRAD[g + 1] * y2);
        }
        70.0 * n
    }

    pub fn fbm(&self, x: f32, y: f32, octaves: u32) -> f32 {
        self.fbm_gain(x, y, octaves, 0.5, 2.03)
    }

    pub fn fbm_gain(&self, x: f32, y: f32, octaves: u32, gain: f32, lacunarity: f32) -> f32 {
        let mut sum = 0.0;
        let mut amp = 0.5;
        let mut f = 1.0;
        for o in 0..octaves {
            let o = o as f32;
            sum += amp * self.noise2(x * f + o * 17.13, y * f - o * 9.71);
            f *= lacunarity;
            amp *= gain;
        }
        sum
    }

    pub fn ridged(&self, x: f32, y: f32, octaves: u32) -> f32 {
        let mut sum = 0.0;
        let mut amp = 0.5;
        let mut f = 1.0;
        let mut prev = 1.0;
        for o in 0..octaves {
            let o = o as f32;
            let mut n = 1.0 - self.noise2(x * f + o * 31.7, y * f + o * 3.3).abs();
            n *= n;
            sum += n * amp * prev;
            prev = n;
            f *= 2.07;
            amp *= 0.5;
        }
        sum.min(1.0)
    }

    #[inline]
    pub fn noise1(&self, x: f32, lane: i32) -> f32 {
        self.noise2(x, lane as f32 * 57.31 + 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_stable() {
        // Values produced by the reference implementation (`hash32` in src/core/rng.js).
        assert_eq!(hash32(1927, 77, 0), 843_866_630);
        assert_eq!(hash32(1927, 1000, 474), 3_098_087_779);
        assert_eq!(hash32(0, 0, 0), 2_514_165_108);
        assert!((hash_float(5, 7, 11) - 0.506_764_7).abs() < 1e-6);
    }

    #[test]
    fn mulberry_matches_reference() {
        let mut rng = Rng::new(123);
        let expected = [0.787_251_6, 0.178_543_57, 0.495_315_5, 0.231_361_96];
        for value in expected {
            assert!((rng.next_f32() - value).abs() < 1e-6);
        }
    }

    #[test]
    fn simplex_is_bounded_and_deterministic() {
        let noise = Noise::new(1927);
        let a = noise.noise2(12.34, -5.67);
        assert!((a - noise.noise2(12.34, -5.67)).abs() < f32::EPSILON);
        assert!(a.abs() <= 1.0);
        assert!(noise.fbm(3.0, 4.0, 4).abs() < 2.0);
        assert!((0.0..=1.0).contains(&noise.ridged(9.0, 2.0, 3)));
    }
}
