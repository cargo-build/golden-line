//! One persistent octagon per pool slot. Update only the per-puff data.
use crate::plume::{CAPACITY, Plume};
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

const WORDS: usize = 20;
const ATLAS_A: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/textures/puff-atlas-a.png"
));
const ATLAS_B: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/textures/puff-atlas-b.png"
));

pub(super) fn atlases(images: &mut Assets<Image>) -> [Handle<Image>; 2] {
    [ATLAS_A, ATLAS_B].map(|bytes| images.add(atlas(bytes)))
}

/// The alpha of each puff atlas stores an independent light coefficient.
fn atlas(png: &[u8]) -> Image {
    let image = Image::from_buffer(
        png,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        false,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("puff atlas");
    crate::app::with_mips(image, crate::app::Sheet::Data)
}

/// An eight-sided card hugging the unit disc for every puff of the pool (17%
/// less overdraw than a quad): a centre, eight corners, eight triangles.
pub(super) fn cards() -> Mesh {
    let k = 1.0 / (std::f64::consts::PI / 8.0).cos();
    let mut corners = Vec::with_capacity(CAPACITY * 9);
    let mut indices = Vec::with_capacity(CAPACITY * 24);
    for card in 0..CAPACITY {
        let base = (card * 9) as u32;
        // The GPU vertex index includes Bevy's mesh allocation offset.
        // Keep the card number in the otherwise unused third coordinate.
        corners.push([0.0, 0.0, card as f32]);
        for i in 0..8 {
            let a = std::f64::consts::PI / 8.0 + (i as f64) * std::f64::consts::PI / 4.0;
            corners.push([(a.cos() * k) as f32, (a.sin() * k) as f32, card as f32]);
        }
        for i in 0..8u32 {
            indices.extend([base, base + 1 + i, base + 1 + (i + 1) % 8]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub(super) fn sprite_buffer() -> ShaderBuffer {
    ShaderBuffer::new(vec![0.0f32; CAPACITY * WORDS], RenderAssetUsages::default())
}

pub(super) fn upload(buffer: &mut ShaderBuffer, plume: &Plume, origin: f32) {
    let data = buffer
        .cast_slice_mut::<[f32; WORDS]>()
        .expect("allocated sprite pool");
    let mut slots = data.iter_mut();
    for sprite in plume.sprites(origin) {
        let slot = slots.next().expect("puff from the fixed pool");
        for (dst, src) in slot.iter_mut().zip(sprite.words()) {
            *dst = src;
        }
    }
    slots.into_slice().fill([0.0; WORDS]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_puff_has_one_octagon_without_duplicate_triangles() {
        let mesh = cards();
        let indices = mesh.indices().expect("card index buffer");
        assert_eq!(indices.len(), 24 * crate::plume::CAPACITY);
        for (i, &face) in indices
            .iter()
            .collect::<Vec<_>>()
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
        {
            let centre = (i / 8) * 9;
            assert_eq!(face, [centre, centre + i % 8 + 1, centre + (i + 1) % 8 + 1]);
        }
    }

    #[test]
    fn atlas_has_box_filtered_mips_down_to_one_texel() {
        let image = atlas(ATLAS_A);
        assert_eq!(image.texture_descriptor.mip_level_count, 11);
        let data = image.data.as_ref().expect("pixels");
        let levels = (0..11).map(|i| 1usize << (20 - 2 * i)).sum::<usize>();
        assert_eq!(data.len(), 4 * levels);
        // All four light coefficients are filtered as independent channels.
        let last = data.len() - 4;
        for channel in 0..4 {
            let sum = (0..4)
                .map(|i| u32::from(data[last - 16 + i * 4 + channel]))
                .sum::<u32>();
            assert_eq!(u32::from(data[last + channel]), (sum + 2) / 4);
        }
    }
}
