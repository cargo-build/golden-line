//! Periodic billow and grain volume from effects/noise3d.js. Match the
//! original Float32Array stores between double-precision operations.

use crate::core::Rng;
use crate::plume::lerp;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

const N: usize = 64;
const COUNT: usize = N * N * N;

fn octave(period: usize, seed: u32) -> Vec<f32> {
    let mut random = Rng::new(seed);
    let lattice: Vec<_> = (0..period.pow(3))
        .map(|_| f64::from(random.next_f32()))
        .collect();
    let axes: [_; N] = std::array::from_fn(|i| {
        let f = (i * period) as f64 / N as f64;
        let k = f as usize;
        let u = f.fract();
        (k, (k + 1) % period, u * u * (3.0 - 2.0 * u))
    });
    let mut field = Vec::with_capacity(COUNT);
    for &(z0, z1, wz) in &axes {
        for &(y0, y1, wy) in &axes {
            for &(x0, x1, wx) in &axes {
                let row = |z: usize, y: usize| {
                    let k = (z * period + y) * period;
                    lerp(lattice[k + x0], lattice[k + x1], wx)
                };
                field.push(lerp(
                    lerp(row(z0, y0), row(z0, y1), wy),
                    lerp(row(z1, y0), row(z1, y1), wy),
                    wz,
                ) as f32);
            }
        }
    }
    field
}

fn cellular(period: usize, seed: u32) -> Vec<f32> {
    let mut random = Rng::new(seed);
    let sites: Vec<[f64; 3]> = (0..period.pow(3))
        .map(|_| std::array::from_fn(|_| f64::from(random.next_f32())))
        .collect();
    // Cache the periodic neighbour indices. Offsets stay unwrapped even
    // across a seam, so the closest seed can lie just outside this tile.
    let axes: [[(usize, f64); 3]; N] = std::array::from_fn(|i| {
        let p = (i * period) as f64 / N as f64;
        std::array::from_fn(|n| {
            let k = p as usize + n;
            ((k + period - 1) % period, k as f64 - 1.0 - p)
        })
    });
    let mut field = Vec::with_capacity(COUNT);
    for zs in &axes {
        for ys in &axes {
            for xs in &axes {
                let mut best = 1.0f64;
                for &(z, dz) in zs {
                    for &(y, dy) in ys {
                        let row = (z * period + y) * period;
                        for &(x, dx) in xs {
                            let [a, b, c] = sites[row + x];
                            let d = (a + dx) * (a + dx) + (b + dy) * (b + dy) + (c + dz) * (c + dz);
                            best = best.min(d);
                        }
                    }
                }
                field.push((1.0 - best.sqrt()) as f32);
            }
        }
    }
    field
}

fn pixels() -> Vec<u8> {
    let [o4, o8, o16, o32] = [(4, 301), (8, 302), (16, 303), (32, 304)].map(|(n, s)| octave(n, s));
    let [w5, w10] = [cellular(5, 401), cellular(10, 402)];
    let mut data = vec![255; 4 * COUNT];
    let mut field = Vec::with_capacity(COUNT);
    for (channel, mix) in [
        &[(&o4, 0.55), (&o8, 0.30), (&o16, 0.15)][..],
        &[(&w5, 0.66), (&w10, 0.34)],
        &[(&o16, 0.62), (&o32, 0.38)],
    ]
    .into_iter()
    .enumerate()
    {
        field.clear();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..COUNT {
            let v = mix.iter().map(|(f, w)| f64::from(f[i]) * w).sum::<f64>() as f32;
            lo = lo.min(f64::from(v));
            hi = hi.max(f64::from(v));
            field.push(v);
        }
        let scale = 255.0 / (hi - lo);
        for (texel, &v) in data.as_chunks_mut::<4>().0.iter_mut().zip(&field) {
            texel[channel] = ((f64::from(v) - lo) * scale).round() as u8;
        }
    }
    data
}

pub(super) fn volume() -> Image {
    let mut image = Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: N as u32,
        },
        TextureDimension::D3,
        pixels(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    #[test]
    fn billow_volume_matches_every_upstream_octave() {
        let rgba = super::pixels();
        assert_eq!(rgba.len(), 64 * 64 * 64 * 4);
        // FNV-1a over createNoise3D().image.data, including the alpha bytes.
        let digest = rgba.into_iter().fold(2_166_136_261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16_777_619)
        });
        assert_eq!(digest, 3_603_333_276);
    }
}
