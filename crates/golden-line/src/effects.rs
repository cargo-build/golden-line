//! A compact steam plume: billboarded soft puffs left in world space behind
//! the chimney. The upstream's ray-marched atlas is out of scope; this keeps
//! the silhouette and the way the plume hangs over the train.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::app::{RenderOrigin, Ride};
use crate::consist::Train;
use crate::core::Rng;

const PUFFS: usize = 56;
const LIFE: f32 = 5.0;

#[derive(Component)]
pub struct SteamPuff {
    pub age: f32,
    pub life: f32,
    pub velocity: Vec3,
    pub size: f32,
    pub material: Handle<StandardMaterial>,
    pub active: bool,
}

#[derive(Resource)]
pub struct Steam {
    pub next: usize,
    pub timer: f32,
    rng: Rng,
}

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mesh = meshes.add(Circle::new(1.0));
    let mut pixels = vec![0u8; 64 * 64 * 4];
    for y in 0..64 {
        for x in 0..64 {
            let dx = (x as f32 + 0.5) / 64.0 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / 64.0 * 2.0 - 1.0;
            let r = (dx * dx + dy * dy).sqrt();
            let alpha = (1.0 - r).clamp(0.0, 1.0).powf(1.5);
            let i = (y * 64 + x) * 4;
            pixels[i] = 255;
            pixels[i + 1] = 252;
            pixels[i + 2] = 245;
            pixels[i + 3] = (alpha * 255.0) as u8;
        }
    }
    let image = images.add(Image::new(
        Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));
    for _ in 0..PUFFS {
        let material = materials.add(StandardMaterial {
            base_color: Color::srgba(0.96, 0.93, 0.88, 0.0),
            base_color_texture: Some(image.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_scale(Vec3::ZERO),
            Visibility::Hidden,
            SteamPuff {
                age: 0.0,
                life: LIFE,
                velocity: Vec3::ZERO,
                size: 2.0,
                material,
                active: false,
            },
        ));
    }
    commands.insert_resource(Steam {
        next: 0,
        timer: 0.0,
        rng: Rng::new(0x57ea_1234),
    });
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    time: Res<Time>,
    ride: Res<Ride>,
    train: Res<Train>,
    origin: Res<RenderOrigin>,
    mut steam: ResMut<Steam>,
    mut puffs: Query<(&mut SteamPuff, &mut Transform, &mut Visibility)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
) {
    let dt = time.delta_secs().min(0.05);
    let loco = train.vehicles[0].pose;
    let chimney = loco.transform_point(Vec3::new(0.0, 4.12, 4.85));
    steam.timer += dt;
    if steam.timer > 0.05 && ride.speed > 0.4 {
        steam.timer = 0.0;
        let index = steam.next % PUFFS;
        steam.next += 1;
        let jitter = Vec3::new(
            steam.rng.range(-0.25, 0.25),
            steam.rng.range(-0.15, 0.15),
            steam.rng.range(-0.25, 0.25),
        );
        let forward = loco.rotation * Vec3::Z;
        let velocity = forward * (ride.speed * 0.86) + Vec3::Y * steam.rng.range(0.8, 1.3);
        if let Some((mut puff, mut transform, mut visibility)) = puffs.iter_mut().nth(index) {
            puff.active = true;
            puff.age = 0.0;
            puff.velocity = velocity;
            puff.size = steam.rng.range(0.6, 1.0);
            transform.translation = chimney + jitter - Vec3::Z * origin.0;
            *visibility = Visibility::Visible;
        }
    }

    let camera_position = camera
        .single()
        .map(|c| c.translation())
        .unwrap_or(Vec3::ZERO);
    for (mut puff, mut transform, mut visibility) in &mut puffs {
        if !puff.active {
            *visibility = Visibility::Hidden;
            continue;
        }
        puff.age += dt;
        if puff.age >= puff.life {
            puff.active = false;
            *visibility = Visibility::Hidden;
            continue;
        }
        let t = puff.age / puff.life;
        puff.velocity *= 1.0 - dt * 0.55;
        puff.velocity.y += dt * 0.12;
        transform.translation += puff.velocity * dt;
        let grow = 1.0 + t * 1.8;
        let scale = puff.size * grow;
        transform.scale = Vec3::new(scale, scale, scale);
        let to_camera = (camera_position - transform.translation).normalize_or_zero();
        transform.rotation = Quat::from_rotation_arc(Vec3::Z, to_camera);
        *visibility = Visibility::Visible;
        let alpha = (t * 14.0).min(1.0) * (1.0 - t).powf(1.3) * 0.45;
        if let Some(mut material) = materials.get_mut(&puff.material) {
            material.base_color = Color::srgba(0.97, 0.94, 0.89, alpha);
        }
    }
}
