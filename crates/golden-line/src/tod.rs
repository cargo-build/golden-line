//! Time of day as one continuous track: golden hour, sunset, dusk, blue hour.
//! Ported from `src/render/timeofday.js` so sun, sky, haze and lamps agree.

use bevy::prelude::Resource;

use crate::core::{clamp, lerp, lin, smoothstep};

const COLOR_KEYS: [&str; 12] = [
    "sun_color",
    "sky_zenith",
    "sky_mid",
    "sky_horizon_sun",
    "sky_horizon_away",
    "sky_glow",
    "fog_sun",
    "fog_away",
    "hemi_sky",
    "hemi_ground",
    "cloud_lit",
    "cloud_shade",
];

#[derive(Clone, Debug)]
pub struct Params {
    pub t: f32,
    pub sun_elevation: f32,
    pub sun_intensity: f32,
    pub hemi_intensity: f32,
    pub ground_fill: f32,
    pub fog_density: f32,
    pub valley_density: f32,
    pub exposure: f32,
    pub lamps: f32,
    pub cloud_amount: f32,
    pub glow: f32,
    pub stars: f32,
    pub sun_color: [f32; 3],
    pub sky_zenith: [f32; 3],
    pub sky_mid: [f32; 3],
    pub sky_horizon_sun: [f32; 3],
    pub sky_horizon_away: [f32; 3],
    pub sky_glow: [f32; 3],
    pub fog_sun: [f32; 3],
    pub fog_away: [f32; 3],
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub cloud_lit: [f32; 3],
    pub cloud_shade: [f32; 3],
}

#[derive(Clone, Debug)]
struct Key {
    t: f32,
    sun_elevation: f32,
    sun_intensity: f32,
    hemi_intensity: f32,
    ground_fill: f32,
    fog_density: f32,
    valley_density: f32,
    exposure: f32,
    lamps: f32,
    cloud_amount: f32,
    glow: f32,
    stars: f32,
    colors: [[f32; 3]; 12],
}

#[allow(clippy::too_many_arguments)]
const fn key(
    t: f32,
    sun_elevation: f32,
    sun_intensity: f32,
    hemi_intensity: f32,
    ground_fill: f32,
    fog_density: f32,
    valley_density: f32,
    exposure: f32,
    lamps: f32,
    cloud_amount: f32,
    glow: f32,
    stars: f32,
) -> Key {
    Key {
        t,
        sun_elevation,
        sun_intensity,
        hemi_intensity,
        ground_fill,
        fog_density,
        valley_density,
        exposure,
        lamps,
        cloud_amount,
        glow,
        stars,
        colors: [[0.0; 3]; 12],
    }
}

fn keys() -> Vec<Key> {
    let mut keys = vec![
        key(
            0.0, 11.0, 5.4, 1.0, 0.64, 0.00019, 0.0017, 0.98, 0.0, 0.46, 1.0, 0.0,
        ),
        key(
            0.24, 6.2, 5.0, 0.92, 0.68, 0.00021, 0.0021, 1.02, 0.0, 0.48, 1.15, 0.0,
        ),
        key(
            0.46, 1.8, 2.9, 1.12, 0.84, 0.00022, 0.0022, 1.12, 0.3, 0.5, 1.25, 0.0,
        ),
        key(
            0.6, -1.2, 0.62, 0.9, 1.0, 0.00022, 0.002, 1.24, 0.78, 0.5, 0.9, 0.08,
        ),
        key(
            0.78, -4.2, 0.3, 0.84, 1.0, 0.0002, 0.0017, 1.38, 1.0, 0.46, 0.55, 0.4,
        ),
        key(
            1.0, -7.5, 0.26, 0.76, 1.0, 0.00018, 0.0014, 1.5, 1.0, 0.42, 0.28, 0.85,
        ),
    ];
    let palette = [
        [0xffc683, 0xffac5e, 0xff7a34, 0xff6a46, 0x8a8fd0, 0x7c8cc8],
        [0x537aa9, 0x48699c, 0x3d5880, 0x233763, 0x142348, 0x0b1634],
        [0xa8b2bb, 0x949db2, 0x8a8b92, 0x51598a, 0x2e3d6c, 0x1c2a54],
        [0xf6cd98, 0xffbd78, 0xff8c44, 0xe8784e, 0x9c6270, 0x574a6c],
        [0xe3cbac, 0xc4aca8, 0x93809e, 0x5d628c, 0x34426c, 0x212e55],
        [0xffbd72, 0xffa653, 0xff7a30, 0xf2663a, 0xb05a58, 0x5c4668],
        [0xe9bd8c, 0xea9f68, 0xd57a52, 0x9c6366, 0x584a66, 0x35344f],
        [0xc3b1a6, 0xa19dac, 0x7a7494, 0x51587c, 0x2f3b61, 0x1f2a4a],
        [0xb3bbd2, 0x93a8d2, 0x978cb4, 0x6674ae, 0x4d609c, 0x394c86],
        [0x97744a, 0x7f5b3c, 0x77492f, 0x332a33, 0x1d1c28, 0x141520],
        [0xffe0b6, 0xffc08a, 0xff8d58, 0xe97a6a, 0x84607a, 0x453e60],
        [0x93929f, 0x7f7890, 0x584f73, 0x353a5c, 0x222b4a, 0x161d38],
    ];
    for (i, k) in keys.iter_mut().enumerate() {
        for (c, row) in palette.iter().enumerate() {
            k.colors[c] = lin(row[i]);
        }
    }
    keys
}

#[derive(Resource)]
pub struct TimeOfDay {
    keys: Vec<Key>,
    pub t: f32,
    held: f32,
    pub params: Params,
}

/// Seconds spent crossing each stretch of the day.
const PACE: [(f32, f32); 3] = [(0.46, 235.0), (0.78, 165.0), (1.0, 110.0)];

impl TimeOfDay {
    pub fn new(start: f32) -> Self {
        let mut this = Self {
            keys: keys(),
            t: clamp(start, 0.0, 1.0),
            held: 0.0,
            params: Params {
                t: 0.0,
                sun_elevation: 0.0,
                sun_intensity: 0.0,
                hemi_intensity: 0.0,
                ground_fill: 0.0,
                fog_density: 0.0,
                valley_density: 0.0,
                exposure: 1.0,
                lamps: 0.0,
                cloud_amount: 0.0,
                glow: 0.0,
                stars: 0.0,
                sun_color: [0.0; 3],
                sky_zenith: [0.0; 3],
                sky_mid: [0.0; 3],
                sky_horizon_sun: [0.0; 3],
                sky_horizon_away: [0.0; 3],
                sky_glow: [0.0; 3],
                fog_sun: [0.0; 3],
                fog_away: [0.0; 3],
                hemi_sky: [0.0; 3],
                hemi_ground: [0.0; 3],
                cloud_lit: [0.0; 3],
                cloud_shade: [0.0; 3],
            },
        };
        this.evaluate();
        this
    }

    fn evaluate(&mut self) {
        let v = clamp(self.t, 0.0, 1.0);
        let mut i = 0;
        while i < self.keys.len() - 2 && v > self.keys[i + 1].t {
            i += 1;
        }
        let a = &self.keys[i];
        let b = &self.keys[i + 1];
        let raw = (v - a.t) / (b.t - a.t);
        let f = smoothstep(0.0, 1.0, raw);
        let mix = lerp(raw, f, 0.35);
        self.params.t = v;
        self.params.sun_elevation = lerp(a.sun_elevation, b.sun_elevation, mix);
        self.params.sun_intensity = lerp(a.sun_intensity, b.sun_intensity, mix);
        self.params.hemi_intensity = lerp(a.hemi_intensity, b.hemi_intensity, mix);
        self.params.ground_fill = lerp(a.ground_fill, b.ground_fill, mix);
        self.params.fog_density = lerp(a.fog_density, b.fog_density, mix);
        self.params.valley_density = lerp(a.valley_density, b.valley_density, mix);
        self.params.exposure = lerp(a.exposure, b.exposure, mix);
        self.params.lamps = lerp(a.lamps, b.lamps, mix);
        self.params.cloud_amount = lerp(a.cloud_amount, b.cloud_amount, mix);
        self.params.glow = lerp(a.glow, b.glow, mix);
        self.params.stars = lerp(a.stars, b.stars, mix);
        for c in 0..12 {
            let color = [
                lerp(a.colors[c][0], b.colors[c][0], mix),
                lerp(a.colors[c][1], b.colors[c][1], mix),
                lerp(a.colors[c][2], b.colors[c][2], mix),
            ];
            match c {
                0 => self.params.sun_color = color,
                1 => self.params.sky_zenith = color,
                2 => self.params.sky_mid = color,
                3 => self.params.sky_horizon_sun = color,
                4 => self.params.sky_horizon_away = color,
                5 => self.params.sky_glow = color,
                6 => self.params.fog_sun = color,
                7 => self.params.fog_away = color,
                8 => self.params.hemi_sky = color,
                9 => self.params.hemi_ground = color,
                10 => self.params.cloud_lit = color,
                11 => self.params.cloud_shade = color,
                _ => {}
            }
        }
        let _ = COLOR_KEYS;
    }

    /// The clock `seconds` before `t` on the day's first stretch.
    pub fn before(t: f32, seconds: f32) -> f32 {
        t - seconds * PACE[0].0 / PACE[0].1
    }

    pub fn update(&mut self, dt: f32, speed: f32) {
        let step = dt * speed;
        if self.t >= 1.0 {
            self.held += step;
            return;
        }
        let leg = PACE.iter().position(|(to, _)| self.t < *to).unwrap_or(2);
        let from = if leg == 0 { 0.0 } else { PACE[leg - 1].0 };
        let (to, seconds) = PACE[leg];
        self.t = (self.t + step * (to - from) / seconds).min(1.0);
        self.evaluate();
    }

    pub fn wants_new_day(&self) -> bool {
        self.t >= 1.0 && self.held > 70.0
    }

    pub fn new_day(&mut self) {
        self.t = 0.02;
        self.held = 0.0;
        self.evaluate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference's own numbers at its sunset clock, read from the running build.
    #[test]
    fn sunset_take_reads_the_reference_clock() {
        let mut tod = TimeOfDay::new(TimeOfDay::before(0.36, 3.0));
        for _ in 0..300 {
            tod.update(0.01, 1.0);
        }
        assert!((tod.t - 0.36).abs() < 1e-4, "{}", tod.t);
        assert!((tod.params.sun_elevation - 3.76529).abs() < 1e-3);
        assert!((tod.params.sun_intensity - 3.83798).abs() < 1e-3);
    }
}
