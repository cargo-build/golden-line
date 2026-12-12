//! Surface handles shared by streamed chunks. Upload each sheet once.
use super::textures::{
    Sheet, decode_foliage, filtered_image, grass_atlas, luminance, tiling_image,
};
use crate::{
    masonry::{Bore, Lining, Palette, Stone, Weather},
    sky,
    tod::Params,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

#[derive(Resource, Clone)]
pub(super) struct WorldMaterials {
    pub ground: Handle<crate::ground::GroundMaterial>,
    pub track: Handle<crate::trackway::TrackMaterial>,
    pub masonry: Palette,
    pub opaque: Handle<StandardMaterial>,
    pub leaves: Handle<StandardMaterial>,
    pub grass: Handle<StandardMaterial>,
    pub water: Handle<sky::WaterMaterial>,
}

#[derive(SystemParam)]
pub(super) struct SurfaceAssets<'w> {
    pub standard: ResMut<'w, Assets<StandardMaterial>>,
    water: ResMut<'w, Assets<sky::WaterMaterial>>,
    ground: ResMut<'w, Assets<crate::ground::GroundMaterial>>,
    track: ResMut<'w, Assets<crate::trackway::TrackMaterial>>,
    stone: ResMut<'w, Assets<Stone>>,
    lining: ResMut<'w, Assets<Lining>>,
    pub images: ResMut<'w, Assets<Image>>,
}

pub(super) struct SceneMaterials {
    pub world: WorldMaterials,
    pub decals: Handle<Image>,
    pub sky_noise: Handle<Image>,
}

impl SurfaceAssets<'_> {
    pub fn load(&mut self, commands: &mut Commands, sky_params: &Params) -> SceneMaterials {
        let images = &mut self.images;
        // Exact upstream noise, grayscale, gives the ground a fine grain between
        // the vertex-coloured field patches.
        let noise_png = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/textures/noise.png"
        ));
        // Tiling, filtered, with a mip chain and 8x anisotropy, as the reference
        // reads its sheet: the ground grain keeps its far levels from shimmering
        // and the sky picks its levels by hand.
        let noise_image = tiling_image(noise_png, "noise sheet");
        let sky_noise = images.add(noise_image.clone());

        let ground_noise = sky_noise.clone();
        let decals = images.add(filtered_image(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/train-decals.png"
            )),
            "train decals",
            Sheet::Decals,
        ));
        commands.insert_resource(crate::livery::Sheets::new(
            ground_noise.clone(),
            decals.clone(),
        ));
        // The slopes of the ground grain, read the same way as the noise sheet.
        let slopes = images.add(tiling_image(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/noise-normal.png"
            )),
            "slope sheet",
        ));
        // Two layers of the reference's surface sheets, one image each: ballast is its fourth.
        let ballast_albedo = images.add(tiling_image(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/surface-albedo-4.png"
            )),
            "ballast albedo sheet",
        ));
        let ballast_slopes = images.add(tiling_image(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/surface-normal-4.png"
            )),
            "ballast slope sheet",
        ));

        let opaque = opaque(&mut self.standard, images.add(luminance(noise_image)));
        let leaves = leaves(&mut self.standard, images.add(decode_foliage()));
        let grass = grass(&mut self.standard, images.add(grass_atlas()));
        let water = self.water.add(sky::WaterMaterial::from_params(
            sky_params,
            sky_noise.clone(),
        ));
        let world_materials = WorldMaterials {
            masonry: masonry(
                images,
                &mut self.stone,
                &mut self.lining,
                &sky_noise,
                &slopes,
                (ballast_albedo.clone(), ballast_slopes.clone()),
            ),
            ground: self.ground.add(crate::ground::ground_material(
                sky_params,
                ground_noise.clone(),
                slopes,
            )),
            track: self.track.add(crate::trackway::track_material(
                sky_params,
                ground_noise,
                ballast_albedo,
                ballast_slopes,
            )),
            opaque,
            leaves,
            grass,
            water,
        };

        SceneMaterials {
            world: world_materials,
            decals,
            sky_noise,
        }
    }
}

fn masonry(
    images: &mut Assets<Image>,
    stone: &mut Assets<Stone>,
    lining: &mut Assets<Lining>,
    noise: &Handle<Image>,
    slopes: &Handle<Image>,
    ballast: (Handle<Image>, Handle<Image>),
) -> Palette {
    macro_rules! layer {
        ($id:literal) => {{
            let a = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/surface-albedo-",
                $id,
                ".png"
            ));
            let n = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/textures/surface-normal-",
                $id,
                ".png"
            ));
            (
                images.add(tiling_image(a, "masonry albedo")),
                images.add(tiling_image(n, "masonry slopes")),
            )
        }};
    }
    let ivy = images.add(filtered_image(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/textures/ivy.png"
        )),
        "portal ivy",
        Sheet::Decals,
    ));
    let (brick, brick_slopes) = layer!(1);
    let mut surface = |(sheet, slopes), base| {
        stone.add(Stone {
            base,
            extension: Weather {
                light: default(),
                noise: noise.clone(),
                sheet,
                slopes,
            },
        })
    };
    let both = || StandardMaterial {
        cull_mode: None,
        double_sided: true,
        ..default()
    };
    Palette {
        wall: surface(layer!(0), default()),
        dressed: surface(layer!(5), default()),
        rock: surface(ballast, default()),
        turf: surface(
            (noise.clone(), slopes.clone()),
            StandardMaterial {
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
        ),
        ivy: surface(
            (ivy.clone(), slopes.clone()),
            StandardMaterial {
                base_color_texture: Some(ivy),
                alpha_mode: AlphaMode::Mask(0.45),
                ..both()
            },
        ),
        straw: surface((noise.clone(), slopes.clone()), both()),
        brick: lining.add(Lining {
            base: both(),
            extension: Bore {
                light: default(),
                noise: noise.clone(),
                brick,
                slopes: brick_slopes,
            },
        }),
    }
}

fn opaque(
    materials: &mut Assets<StandardMaterial>,
    noise_texture: Handle<Image>,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::linear_rgb(1.0, 1.0, 1.0),
        base_color_texture: Some(noise_texture),
        perceptual_roughness: 0.92,
        metallic: 0.0,
        cull_mode: None,
        ..default()
    })
}

fn leaves(
    materials: &mut Assets<StandardMaterial>,
    atlas: Handle<Image>,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color_texture: Some(atlas),
        alpha_mode: AlphaMode::Mask(0.32),
        perceptual_roughness: 0.9,
        cull_mode: None,
        emissive: LinearRgba::rgb(0.010, 0.017, 0.005),
        ..default()
    })
}

fn grass(
    materials: &mut Assets<StandardMaterial>,
    grass_texture: Handle<Image>,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color_texture: Some(grass_texture),
        alpha_mode: AlphaMode::Mask(0.35),
        perceptual_roughness: 0.95,
        cull_mode: None,
        // Stalks are thin enough to glow a little in their own shadow, as the
        // upstream translucency does; without it the train's shadow erases
        // the whole foreground field.
        emissive: LinearRgba::rgb(0.020, 0.015, 0.005),
        ..default()
    })
}
