//! Image decoding, colour-space handling and coverage-preserving mip generation.
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    CompressedImageFormats, Image, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::prelude::*;
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sheet {
    Data,
    Cutout,
    Decals,
}

/// RGBA data sheets have four independent channels. Only a cutout uses
/// the fourth channel to weight colours at the edge of a visible texel.
fn mip_chain(data: &mut Vec<u8>, base_w: u32, base_h: u32, max_levels: u32, sheet: Sheet) -> u32 {
    let levels = (base_w.max(base_h).ilog2() + 1).min(max_levels);
    let linear = std::array::from_fn::<_, 256, _>(|i| Srgba::gamma_function(i as f32 / 255.0));
    let (mut w, mut h) = (base_w, base_h);
    for _ in 1..levels {
        let previous = data.len() - (w * h * 4) as usize;
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut mip = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0u32; 4];
                let mut weighted = [0u32; 3];
                let mut radiance = [0.0; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (x * 2 + dx).min(w - 1);
                    let sy = (y * 2 + dy).min(h - 1);
                    let o = previous + ((sy * w + sx) * 4) as usize;
                    let alpha = u32::from(data[o + 3]);
                    for c in 0..3 {
                        sum[c] += u32::from(data[o + c]);
                        weighted[c] += u32::from(data[o + c]) * alpha;
                        if sheet == Sheet::Decals {
                            radiance[c] += linear[data[o + c] as usize];
                        }
                    }
                    sum[3] += alpha;
                }
                let t = ((y * nw + x) * 4) as usize;
                for c in 0..3 {
                    mip[t + c] = match (sheet, weighted[c].checked_div(sum[3])) {
                        (Sheet::Cutout, Some(colour)) => colour as u8,
                        (Sheet::Decals, _) => (255.0
                            * Srgba::gamma_function_inverse(radiance[c] * 0.25))
                        .round() as u8,
                        _ => ((sum[c] + 2) / 4) as u8,
                    };
                }
                mip[t + 3] = ((sum[3] + 2) / 4) as u8;
            }
        }
        data.extend_from_slice(&mip);
        w = nw;
        h = nh;
    }
    levels
}

/// A tiling sheet read the way the reference reads its own: filtered, with a
/// mip chain and 8x anisotropy, so its grain keeps its far levels from shimmering.
pub(super) fn tiling_image(png: &[u8], sheet: &'static str) -> Image {
    filtered_image(png, sheet, Sheet::Data)
}

pub(super) fn filtered_image(png: &[u8], label: &'static str, sheet: Sheet) -> Image {
    let addressing = if sheet == Sheet::Decals {
        ImageAddressMode::ClampToEdge
    } else {
        ImageAddressMode::Repeat
    };
    with_mips(
        Image::from_buffer(
            png,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            sheet == Sheet::Decals,
            ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: addressing,
                address_mode_v: addressing,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 8,
                ..default()
            }),
            RenderAssetUsages::RENDER_WORLD,
        )
        .expect(label),
        sheet,
    )
}

pub(crate) fn with_mips(mut image: Image, sheet: Sheet) -> Image {
    let (w, h) = (image.width(), image.height());
    if let Some(data) = image.data.as_mut() {
        image.texture_descriptor.mip_level_count = mip_chain(data, w, h, u32::MAX, sheet);
    }
    image
}

/// The reference's coverage-preserving mip chain for an alpha atlas. A box
/// filter would thin alpha-tested foliage until it vanished with distance, so
/// every level is re-scaled per cell until it keeps the base level's share of
/// texels above `cutoff`; colour is dilated into transparent texels so edges
/// do not darken. `cells` are `[x, y, width, height]` in base texels and the
/// chain stops at `levels`, as the reference's does.
pub(crate) fn with_coverage_mips<const N: usize>(
    mut image: Image,
    cells: [[u32; 4]; N],
    levels: u32,
    cutoff: f32,
) -> Image {
    let (base_w, base_h) = (image.width() as usize, image.height() as usize);
    let Some(data) = image.data.as_mut() else {
        return image;
    };
    let levels = mip_chain(data, base_w as u32, base_h as u32, levels, Sheet::Cutout) as usize;
    let cut = cutoff * 255.0;
    let size = |level: usize| ((base_w >> level).max(1), (base_h >> level).max(1));
    let mut offsets = Vec::with_capacity(levels + 1);
    let mut offset = 0;
    for level in 0..=levels {
        offsets.push(offset);
        offset += size(level).0 * size(level).1 * 4;
    }
    // Colour dilation from the next coarser level into fully transparent texels.
    for level in (0..levels.saturating_sub(1)).rev() {
        let (lw, lh) = size(level);
        let (cw, ch) = size(level + 1);
        let (lo, co) = (offsets[level], offsets[level + 1]);
        for y in 0..lh {
            for x in 0..lw {
                let o = lo + (y * lw + x) * 4;
                if data[o + 3] > 8 {
                    continue;
                }
                let p = co + ((y >> 1).min(ch - 1) * cw + (x >> 1).min(cw - 1)) * 4;
                let colour = [data[p], data[p + 1], data[p + 2]];
                data[o..o + 3].copy_from_slice(&colour);
            }
        }
    }
    // The coverage each cell keeps at the base level is every smaller level's target.
    let mut targets = [0.0f32; N];
    for (ci, &[x, y, cw, ch]) in cells.iter().enumerate() {
        let mut n = 0u32;
        for ty in y as usize..((y + ch) as usize).min(base_h) {
            for tx in x as usize..((x + cw) as usize).min(base_w) {
                if f32::from(data[(ty * base_w + tx) * 4 + 3]) > cut {
                    n += 1;
                }
            }
        }
        targets[ci] = n as f32 / (cw * ch) as f32;
    }
    for (level, pair) in offsets.windows(2).enumerate().skip(1) {
        let (lw, lh) = size(level);
        let lo = pair[0];
        for (ci, &[x, y, cw, ch]) in cells.iter().enumerate() {
            let x0 = (x >> level) as usize;
            let y0 = (y >> level) as usize;
            let x1 = (((x + cw) >> level) as usize).max(x0 + 1).min(lw);
            let y1 = (((y + ch) >> level) as usize).max(y0 + 1).min(lh);
            if targets[ci] <= 0.0 || x0 >= x1 || y0 >= y1 {
                continue;
            }
            let mut alphas = Vec::with_capacity((x1 - x0) * (y1 - y0));
            for ty in y0..y1 {
                for tx in x0..x1 {
                    alphas.push(data[lo + (ty * lw + tx) * 4 + 3]);
                }
            }
            alphas.sort_unstable_by(|a, b| b.cmp(a));
            let keep = ((targets[ci] * alphas.len() as f32).round() as i64 - 1)
                .clamp(0, alphas.len() as i64 - 1) as usize;
            let threshold = u32::from(alphas[keep]).max(1);
            let scale = ((cut + 1.0) / threshold as f32).clamp(1.0, 3.2);
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let o = lo + (ty * lw + tx) * 4 + 3;
                    data[o] = ((f32::from(data[o]) * scale).min(255.0)) as u8;
                }
            }
        }
    }
    image.texture_descriptor.mip_level_count = levels as u32;
    image
}

/// Decode the upstream foliage data sheet (R luminance, G yellowness, B twig)
/// into leaf and bark albedo, so per-tree vertex tints modulate real colours.
pub(super) fn decode_foliage() -> Image {
    let png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/foliage-atlas.png"
    ));
    let source = Image::from_buffer(
        png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::linear(),
        RenderAssetUsages::MAIN_WORLD,
    )
    .expect("foliage atlas");
    let width = source.width() as usize;
    let height = source.height() as usize;
    let src = source.data.as_ref().expect("foliage pixels");
    let mut out = vec![0u8; width * height * 4];
    for i in 0..width * height {
        let lum = src[i * 4] as f32 / 255.0;
        let yellow = src[i * 4 + 1] as f32 / 255.0;
        let twig = src[i * 4 + 2] as f32 / 255.0;
        let leaf = crate::core::mix3([0.19, 0.34, 0.12], [0.52, 0.50, 0.16], yellow);
        let scale = 0.35 + 0.95 * lum;
        let bark = [0.30, 0.22, 0.14];
        let t = (twig * 1.4).min(1.0);
        for c in 0..3 {
            let leaf_c = (leaf[c] * scale).min(1.0);
            out[i * 4 + c] = ((leaf_c + (bark[c] - leaf_c) * t) * 255.0) as u8;
        }
        out[i * 4 + 3] = src[i * 4 + 3];
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        out,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

pub(super) fn luminance(mut image: Image) -> Image {
    if let Some(data) = image.data.as_mut() {
        for pixel in data.chunks_mut(4) {
            pixel[1] = pixel[0];
            pixel[2] = pixel[0];
        }
    }
    image
}

pub(super) fn grass_atlas() -> Image {
    let grass_png = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/textures/grass-atlas.png"
    ));
    let grass_image = Image::from_buffer(
        grass_png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("grass atlas");

    luminance(grass_image)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smallest_mip_covers_the_entire_sheet() {
        let mut pixels = (0..16)
            .flat_map(|i| [if i < 8 { 0 } else { 200 }, 0, 0, 255])
            .collect::<Vec<_>>();
        assert_eq!(mip_chain(&mut pixels, 4, 4, 3, Sheet::Cutout), 3);
        assert_eq!(&pixels[pixels.len() - 4..], &[100, 0, 0, 255]);
    }

    #[test]
    fn lettering_filters_in_linear_light() {
        let mut pixels = vec![255, 255, 255, 255, 0, 0, 0, 0];
        mip_chain(&mut pixels, 2, 1, 7, Sheet::Decals);
        assert_eq!(pixels[8..], [188, 188, 188, 128]);
    }

    #[test]
    fn data_and_cutouts_filter_independent_and_coverage_channels() {
        let mut data = vec![200, 0, 0, 255, 0, 0, 0, 0];
        let mut cutout = data.clone();
        assert_eq!(mip_chain(&mut data, 2, 1, 7, Sheet::Data), 2);
        mip_chain(&mut cutout, 2, 1, 7, Sheet::Cutout);
        assert_eq!(data[8..], [100, 0, 0, 128]);
        assert_eq!(cutout[8..], [200, 0, 0, 128]);
    }
}
