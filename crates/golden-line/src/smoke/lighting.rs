//! Daylight, ambient and scattered light at the current hour.
use super::SmokeUniforms;
use crate::plume::{lerp, smoothstep};
use crate::tod::Params;
use bevy::prelude::*;
/// How the hour lights the steam.
#[derive(Clone, Copy, Default, PartialEq)]
struct SmokeLight {
    sun: [f32; 3],
    rim: [f32; 3],
    core: [f32; 3],
    belly: [f32; 3],
    sky: [f32; 3],
    side: [f32; 3],
    ground: [f32; 3],
    glow: [f32; 3],
}

fn widen(c: [f32; 3]) -> [f64; 3] {
    c.map(f64::from)
}

fn narrow(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| v as f32)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| lerp(a[i], b[i], t))
}

fn scale(c: [f64; 3], k: f64) -> [f64; 3] {
    c.map(|v| v * k)
}

/// Pulled toward its own luma by `k`.
fn desaturate(c: [f64; 3], k: f64) -> [f64; 3] {
    let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    std::array::from_fn(|i| lerp(c[i], luma, k))
}

/// Steam hangs above the ground, so it catches the sun a little longer than the
/// land does, and at dusk it takes the colour of the sky around it: a port of
/// `lightSmoke` in `src/effects/lighting.js`.
fn light_smoke(p: &Params) -> SmokeLight {
    let t = f64::from(p.t);
    let sun_up = smoothstep(-2.4, 2.2, f64::from(p.sun_elevation));
    let evening = smoothstep(0.16, 0.46, t);
    let dusk = smoothstep(0.5, 0.74, t);

    // Key light: the low sun, whitened a little because dense steam scatters many times.
    let sun_color = widen(p.sun_color);
    let peak = sun_color[0].max(sun_color[1]).max(sun_color[2]);
    let sun = scale(
        mix(
            sun_color,
            [peak * 0.96, peak * 0.87, peak * 0.74],
            lerp(0.4, 0.07, evening),
        ),
        f64::from(p.sun_intensity) * lerp(0.23, 0.33, evening) * sun_up,
    );
    // Fill from above: the blue of the sky.
    let sky = scale(
        desaturate(mix(widen(p.sky_mid), widen(p.sky_zenith), 0.35), 0.24),
        lerp(lerp(0.64, 0.5, evening), 1.16, dusk),
    );
    // Fill from the horizon: warm grey all round.
    let side = scale(
        desaturate(
            mix(widen(p.sky_horizon_away), widen(p.sky_horizon_sun), 0.38),
            0.22,
        ),
        lerp(lerp(0.36, 0.27, evening), 0.48, dusk),
    );
    // Bounce from the golden land below.
    let ground = std::array::from_fn(|i| {
        f64::from(p.hemi_ground[i]) * 0.72 + f64::from(p.fog_sun[i]) * 0.07
    });
    // Forward-scattered light through the thin silhouette: peach-gold, deepening to orange at sunset.
    let rim = scale(
        mix(widen(p.sky_glow), [1.0, 0.7, 0.42], lerp(0.5, 0.2, evening)),
        (f64::from(p.sun_intensity) * 0.34 * sun_up + f64::from(p.glow) * 0.38)
            * lerp(1.0, 0.4, dusk),
    );
    // Looking into the sun, the thick of the plume stands darker than the sky, a warm brown-grey.
    let core = [
        lerp(lerp(0.79, 0.66, evening), 0.92, dusk),
        lerp(lerp(0.755, 0.52, evening), 0.88, dusk),
        lerp(lerp(0.74, 0.5, evening), 0.9, dusk),
    ];
    // The underside is a warm grey by day; after sundown a cool, soft grey like the rest.
    let belly = [
        lerp(lerp(0.635, 0.64, evening), 0.84, dusk),
        lerp(lerp(0.595, 0.56, evening), 0.85, dusk),
        lerp(lerp(0.55, 0.54, evening), 0.9, dusk),
    ];
    SmokeLight {
        sun: narrow(sun),
        rim: narrow(rim),
        core: narrow(core),
        belly: narrow(belly),
        sky: narrow(sky),
        side: narrow(side),
        ground: narrow(ground),
        glow: [0.55, 0.209, 0.044],
    }
}

impl SmokeUniforms {
    pub(super) fn set_lighting(&mut self, p: &Params, tunnel: f32, dazzle: f32) {
        let light = light_smoke(p);
        let rgb = |c: [f32; 3]| Vec4::new(c[0], c[1], c[2], 0.0);
        let mouth = tunnel * (1.0 - 0.8 * p.lamps);
        // No sun reaches round the plume in the bore.
        let rim = Vec4::new(light.rim[0], light.rim[1], light.rim[2], 0.0) * (1.0 - 0.85 * tunnel);

        // Hold back some of the tunnel-exit glare to keep the plume's relief.
        let held = (1.0 + dazzle * 0.55).recip();
        self.sun = rgb(light.sun) * held;
        self.rim = rim * held;
        self.core = rgb(light.core);
        self.belly = rgb(light.belly);
        self.sky = rgb(light.sky) * held;
        self.side = rgb(light.side) * held;
        self.ground = rgb(light.ground) * held;
        self.glow = rgb(light.glow);
        self.portal = Vec4::new(1.0, 0.82, 0.58, 0.0) * (0.6 * mouth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky;
    use crate::smoke::LOW_SUN;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../tests/fixtures/plume-sunset.json");

    /// The hour as the reference's `lightSmoke` read it, in the fixture.
    fn hour(params: &Value) -> Params {
        let scalar = |name: &str| params[name].as_f64().expect("scalar") as f32;
        let colour = |name: &str| {
            std::array::from_fn(|i| params[name][i].as_f64().expect("colour channel") as f32)
        };
        Params {
            t: scalar("t"),
            sun_elevation: scalar("sunElevation"),
            sun_intensity: scalar("sunIntensity"),
            hemi_intensity: scalar("hemiIntensity"),
            ground_fill: scalar("groundFill"),
            fog_density: scalar("fogDensity"),
            valley_density: scalar("valleyDensity"),
            exposure: scalar("exposure"),
            lamps: scalar("lamps"),
            cloud_amount: scalar("cloudAmount"),
            glow: scalar("glow"),
            stars: scalar("stars"),
            sun_color: colour("sunColor"),
            sky_zenith: colour("skyZenith"),
            sky_mid: colour("skyMid"),
            sky_horizon_sun: colour("skyHorizonSun"),
            sky_horizon_away: colour("skyHorizonAway"),
            sky_glow: colour("skyGlow"),
            fog_sun: colour("fogSun"),
            fog_away: colour("fogAway"),
            hemi_sky: colour("hemiSky"),
            hemi_ground: colour("hemiGround"),
            cloud_lit: colour("cloudLit"),
            cloud_shade: colour("cloudShade"),
        }
    }

    /// The eight lights of the steam against `lightSmoke` run in node at four
    /// hours, from the hour the fixture holds. The port's hour is `f32`, so the
    /// lights agree to a few parts in ten million.
    #[test]
    fn light_smoke_matches_the_reference() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        for at in ["0.1", "0.36", "0.6", "0.78"] {
            let mine = light_smoke(&hour(&fixture["light"][at]["params"]));
            let theirs = &fixture["light"][at]["light"];
            for (name, mine) in [
                ("sun", mine.sun),
                ("rim", mine.rim),
                ("core", mine.core),
                ("belly", mine.belly),
                ("sky", mine.sky),
                ("side", mine.side),
                ("ground", mine.ground),
                ("glow", mine.glow),
            ] {
                for axis in 0..3 {
                    let want = theirs[name][axis].as_f64().expect("light");
                    assert!(
                        (f64::from(mine[axis]) - want).abs() <= 1.0e-6f64.max(want.abs() * 1.0e-6),
                        "at {at}, {name}[{axis}]: {} against the reference's {want}",
                        mine[axis]
                    );
                }
            }
        }
    }

    /// The key light at the sunset take is the reference's own direction to its sun.
    #[test]
    fn key_light_is_the_references() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
        let tod = &fixture["tod"];
        let elevation = tod["sunElevation"].as_f64().expect("elevation") as f32;
        let key = sky::sun_direction(elevation.max(LOW_SUN));
        for (axis, mine) in key.to_array().into_iter().enumerate() {
            let want = tod["lightDir"][axis].as_f64().expect("direction") as f32;
            assert!(
                (mine - want).abs() < 1.0e-6,
                "axis {axis}: {mine} against {want}"
            );
        }
    }
}
