//! The camera's optical depth and front-most light, from effects/field.js.

use bevy::math::{DVec2, DVec3};

use super::{Plume, View, lerp};

pub(crate) const WIDTH: usize = 128;
pub(crate) const HEIGHT: usize = 72;
const RANGE: f64 = 6.0;
const CLEAR: [f32; 3] = [0.0, 0.7, 0.78];

pub(crate) struct Field {
    rays: Vec<[f32; 3]>,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            rays: vec![CLEAR; WIDTH * HEIGHT],
        }
    }
}

impl Field {
    pub(crate) fn project(
        &mut self,
        plume: &Plume,
        view: &View,
        tan_v: f32,
        aspect: f32,
        dst: &mut [u8],
    ) {
        self.rays.fill(CLEAR);
        let half = DVec2::new(WIDTH as f64, HEIGHT as f64) * 0.5;
        let scale = half / DVec2::new(f64::from(aspect), 1.0) / f64::from(tan_v);
        let eye = DVec3::from_array(view.at);
        let right = DVec3::from_array(view.right);
        let up = DVec3::from_array(view.up);
        for &slot in &plume.draw {
            let p = &plume.puffs[slot as usize];
            if p.depth < p.radius * 0.3 + 0.4 {
                continue;
            }
            let d = DVec3::from_array(p.at) - eye;
            let at =
                half - DVec2::splat(0.5) + DVec2::new(d.dot(right), -d.dot(up)) * scale / p.depth;
            let radius = p.radius * 0.94 * scale.y / p.depth;
            if at.x + radius < 0.0
                || at.x - radius > (WIDTH - 1) as f64
                || at.y + radius < 0.0
                || at.y - radius > (HEIGHT - 1) as f64
            {
                continue;
            }
            // Spreading a subpixel puff over a texel conserves its total cover.
            let energy = (radius * radius / 1.21).min(1.0);
            let mass = p.draw_alpha.max(p.opacity * 0.8);
            let depth = mass * (1.0 - 0.55 * p.draw_ero) * (1.0 - 0.62 * p.brk) * 0.8 * energy;
            self.splat(at, radius.clamp(1.1, 36.0), depth, p.sun, p.belly);
        }
        assert_eq!(dst.len(), self.rays.len() * 4);
        for (texel, &[depth, sun, sky]) in dst.as_chunks_mut::<4>().0.iter_mut().zip(&self.rays) {
            texel.copy_from_slice(&[
                (f64::from(depth) * (255.0 / RANGE)) as u8,
                (f64::from(sun) * 255.0) as u8,
                (f64::from(sky) * 255.0) as u8,
                255,
            ]);
        }
    }

    fn splat(&mut self, centre: DVec2, radius: f64, depth: f64, sun: f64, sky: f64) {
        for (k, weight) in disc::<WIDTH, HEIGHT>(centre, radius) {
            let [total, lit, belly] = &mut self.rays[k];
            let t = weight * depth;
            let over = t / (1.0 + t);
            *total = (f64::from(*total) + t) as f32;
            *lit = lerp(f64::from(*lit), sun, over) as f32;
            *belly = lerp(f64::from(*belly), sky, over) as f32;
        }
    }
}

pub(super) fn disc<const W: usize, const H: usize>(
    centre: DVec2,
    radius: f64,
) -> impl Iterator<Item = (usize, f64)> {
    let lo = (centre - DVec2::splat(radius)).ceil().max(DVec2::ZERO);
    let hi = (centre + DVec2::splat(radius))
        .floor()
        .min(DVec2::new((W - 1) as f64, (H - 1) as f64));
    let inv = 1.0 / (radius * radius);
    (lo.y as usize..=hi.y as usize).flat_map(move |y| {
        let qy = (y as f64 - centre.y).powi(2) * inv;
        (lo.x as usize..=hi.x as usize).filter_map(move |x| {
            let q = (x as f64 - centre.x).powi(2) * inv + qy;
            (q < 1.0).then_some((y * W + x, 1.0 - q))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_disc_is_encoded_once_and_an_empty_view_clears_the_field() {
        let mut plume = Plume::new();
        let mut dst = vec![0; WIDTH * HEIGHT * 4];
        let mut grid = Field::default();
        let view = View {
            at: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            back: [0.0, 0.0, 1.0],
            drone: true,
            interior: false,
            tunnel: 0.0,
            cut: 1,
        };
        let p = &mut plume.puffs[0];
        p.depth = 36.0;
        p.at = [0.5, -0.5, -36.0];
        p.radius = 3.0;
        p.draw_alpha = 1.0;
        plume.draw.push(0);
        grid.project(&plume, &view, 1.0, 16.0 / 9.0, &mut dst);
        let i = ((HEIGHT / 2) * WIDTH + WIDTH / 2) * 4;
        assert_eq!(dst[i], 34); // 0.8 / 6 * 255
        let first = dst.clone();
        plume.puffs[0].rot = 2.3;
        grid.project(&plume, &view, 1.0, 16.0 / 9.0, &mut dst);
        assert_eq!(first, dst);
        plume.draw.clear();
        grid.project(&plume, &view, 1.0, 16.0 / 9.0, &mut dst);
        assert!(
            dst.as_chunks::<4>()
                .0
                .iter()
                .all(|texel| *texel == [0, 178, 198, 255])
        );
    }

    #[test]
    fn front_puff_controls_light_while_cover_adds() {
        let mut field = Field::default();
        field.splat(DVec2::ZERO, 2.0, 1.0, 0.0, 0.0);
        field.splat(DVec2::ZERO, 2.0, 1.0, 1.0, 1.0);
        let [depth, lit, sky] = field.rays[0];
        assert_eq!(depth, 2.0);
        assert!((lit - 0.675).abs() < 1e-6);
        assert!((sky - 0.695).abs() < 1e-6);
        assert_eq!(field.rays[WIDTH][0], 1.5);
        assert_eq!(field.rays[2], CLEAR);
        assert_eq!(field.rays[WIDTH - 1], CLEAR);
    }
}
