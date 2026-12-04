//! The ground material: the reference's terrain shading over the renderer's
//! own lit pipeline (`ground.wesl`). It extends the standard material, so the
//! sun's cascaded shadows and the environment light arrive as for any surface;
//! its own vertex stage hands the cover weights to the fragment un-normalized;
//! its uniforms carry the sun and sky of the hour and follow the render
//! origin, so the grain never swims.

use bevy::asset::{Handle, embedded_asset};
use bevy::image::Image;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, StandardMaterial};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::tod::Params;

/// The land under the ground material: a standard surface plus this extension.
pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundExtension>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct GroundExtension {
    #[uniform(100)]
    pub uniforms: GroundUniforms,
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
    /// Slopes of the ground grain, two channels.
    #[texture(103)]
    #[sampler(104)]
    pub slopes: Handle<Image>,
}

#[derive(Clone, ShaderType)]
pub struct GroundUniforms {
    /// Toward the true sun; `w`: sun visible.
    pub sun_dir: Vec4,
    /// Tangent of the true elevation, the ground fill, time, render origin.
    pub sun_tan: Vec4,
    /// Warm light thrown back by the sunlit country.
    pub bounce: Vec4,
    /// Hemisphere sky less its ground; `w`: hemisphere intensity.
    pub hemi: Vec4,
}

impl MaterialExtension for GroundExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/ground_vertex.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/ground.wesl".into()
    }
}

pub fn ground_material(p: &Params, noise: Handle<Image>, slopes: Handle<Image>) -> GroundMaterial {
    let mut material = GroundMaterial {
        base: StandardMaterial {
            perceptual_roughness: 1.0,
            metallic: 0.0,
            ..default()
        },
        extension: GroundExtension {
            uniforms: GroundUniforms {
                sun_dir: Vec4::ZERO,
                sun_tan: Vec4::ZERO,
                bounce: Vec4::ZERO,
                hemi: Vec4::ZERO,
            },
            noise,
            slopes,
        },
    };
    update_ground_material(&mut material, p, 0.0, 0.0);
    material
}

/// Follows the hour, the clock and the render origin.
pub fn update_ground_material(
    material: &mut GroundMaterial,
    p: &Params,
    elapsed: f32,
    origin: f32,
) {
    let sun = crate::sky::sun_direction(p.sun_elevation);
    let visible = ((p.sun_elevation + 1.0) / 2.0).clamp(0.0, 1.0);
    let uniforms = &mut material.extension.uniforms;
    uniforms.sun_dir = Vec4::new(sun.x, sun.y, sun.z, visible);
    uniforms.sun_tan = Vec4::new(
        p.sun_elevation.to_radians().tan(),
        p.ground_fill,
        elapsed,
        origin,
    );
    let bounce = p.sun_intensity * 0.036 * visible;
    uniforms.bounce = Vec4::new(
        p.sun_color[0] * bounce,
        p.sun_color[1] * bounce,
        p.sun_color[2] * bounce,
        0.0,
    );
    uniforms.hemi = Vec4::new(
        p.hemi_sky[0] - p.hemi_ground[0],
        p.hemi_sky[1] - p.hemi_ground[1],
        p.hemi_sky[2] - p.hemi_ground[2],
        p.hemi_intensity,
    );
}

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "ground.wesl");
        embedded_asset!(app, "src/", "ground_vertex.wesl");
        app.add_plugins(MaterialPlugin::<GroundMaterial>::default());
    }
}
