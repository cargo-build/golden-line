//! The sky, film response, sun, ground and environment follow one hour.
use super::{CameraRig, RenderOrigin, Ride, materials::WorldMaterials, ride::EYE_OPEN};
use crate::film::Film;
use crate::sky::{self, SkyHandles, SkyRefs, SkyState, SunLight};
use crate::tod::TimeOfDay;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;

/// The sky as the view's environment map, filtered by the renderer.
#[derive(Resource)]
pub(super) struct Environment(pub Handle<Image>);

#[derive(Resource, Default)]
pub(super) struct EnvironmentClock {
    pub last_t: f32,
    pub timer: f32,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_sky(
    time: Res<Time>,
    tod: Res<TimeOfDay>,
    ride: Res<Ride>,
    origin: Res<RenderOrigin>,
    mut state: ResMut<SkyState>,
    handles: Res<SkyHandles>,
    refs: Res<SkyRefs>,
    mut sky_materials: ResMut<Assets<sky::SkyMaterial>>,
    mut water_materials: ResMut<Assets<sky::WaterMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sun: Query<
        (&mut DirectionalLight, &mut Transform),
        (With<SunLight>, Without<sky::SkyDome>),
    >,
    mut dome: Query<&mut Transform, (With<sky::SkyDome>, Without<SunLight>)>,
    camera: Query<
        (&Transform, &Projection),
        (With<CameraRig>, Without<SunLight>, Without<sky::SkyDome>),
    >,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut lens: Query<
        (
            &mut Film,
            &mut Bloom,
            &mut bevy::light::GeneratedEnvironmentMapLight,
        ),
        With<CameraRig>,
    >,
) {
    let p = &tod.params;
    let elapsed = ride.time;
    let pixel = camera
        .single()
        .map(|(_, projection)| {
            let vertical = match projection {
                Projection::Perspective(persp) => persp.fov,
                _ => 33.0f32.to_radians(),
            };
            2.0 * (vertical / 2.0).tan() / 1080.0
        })
        .unwrap_or(0.000_95);
    let camera_transform = camera
        .single()
        .map(|(transform, _)| *transform)
        .unwrap_or(Transform::IDENTITY);
    // The painted ridges ring the camera in true world metres.
    let true_position = camera_transform.translation + Vec3::Z * origin.0;
    let shifts = sky::ridge_shifts(true_position);

    state.timer += time.delta_secs();
    if state.timer > 0.6 && (p.t - state.last_t).abs() > 0.0015 {
        state.timer = 0.0;
        state.last_t = p.t;
        if let Some(mut material) = sky_materials.get_mut(&handles.material) {
            material.update(p);
        }
    }
    if let Some(mut material) = sky_materials.get_mut(&handles.material) {
        let u = &mut material.uniforms;
        u.frame = Vec4::new(elapsed * 0.00042, elapsed * 0.00017, pixel, elapsed);
        u.ridge_a = Vec4::new(shifts[0].x, shifts[0].y, shifts[1].x, shifts[1].y);
        u.ridge_b = Vec4::new(shifts[2].x, shifts[2].y, shifts[3].x, shifts[3].y);
    }
    if let Some(mut material) = water_materials.get_mut(&refs.water) {
        material.update(p, elapsed);
    }
    // The one sun, in the reference's light units; its key never drops below
    // 1.8 degrees even after the true sun has set.
    let light_dir = sky::sun_direction(p.sun_elevation.max(1.8));
    if let Ok((mut light, mut transform)) = sun.single_mut() {
        *transform = Transform::from_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, -light_dir));
        light.color = Color::linear_rgb(p.sun_color[0], p.sun_color[1], p.sun_color[2]);
        light.illuminance = p.sun_intensity;
        light.shadow_depth_bias = 0.03;
        light.shadow_normal_bias = 2.5;
        light.shadow_maps_enabled = p.sun_elevation > -2.0;
    }
    if let Ok(mut transform) = dome.single_mut() {
        transform.translation = camera_transform.translation;
    }
    // The reference's hemisphere light: sky colour from above, ground colour
    // from below, at its own intensity. The sky environment itself arrives
    // through the view's environment map; the ground and the crop, which
    // shade themselves, thin it by their own account.
    let hemi = p.hemi_intensity * std::f32::consts::FRAC_1_PI;
    ambient.color = Color::linear_rgb(
        (p.hemi_sky[0] + p.hemi_ground[0]) * hemi,
        (p.hemi_sky[1] + p.hemi_ground[1]) * hemi,
        (p.hemi_sky[2] + p.hemi_ground[2]) * hemi,
    );
    ambient.brightness = 1.0 - 0.8 * ride.in_bore;

    let Ok((mut film, mut bloom, mut environment)) = lens.single_mut() else {
        return;
    };
    environment.intensity = super::scene::SKY_INTENSITY * (1.0 - 0.7 * ride.in_bore);
    expose(&ride, p.exposure, &mut film, &mut bloom);
    if let Some(mut lamp) = materials.get_mut(&refs.lamp) {
        lamp.emissive = LinearRgba::rgb(1.0, 0.62, 0.24) * (0.1 + p.lamps * 34.0);
    }
    if let Some(mut window) = materials.get_mut(&refs.window) {
        window.emissive = LinearRgba::rgb(1.0, 0.68, 0.32) * (0.02 + p.lamps * 1.8);
    }
}

fn expose(ride: &Ride, exposure: f32, film: &mut Film, bloom: &mut Bloom) {
    let interior = ride.mode.enclosed();
    // With the eye open, the daylight beyond a tunnel mouth becomes real glare.
    let open = if interior {
        0.0
    } else {
        ((ride.eye - 1.0) / (EYE_OPEN - 1.0)).clamp(0.0, 1.0)
    };

    film.exposure = exposure * ride.eye * (1.0 + ride.dazzle);
    bloom.intensity = 0.2 + open * 0.16 + ride.glare * 0.4;
    // Bevy adds the boost at each coarser mip. Preserve the resting
    // gain there so bright banks do not wash out the whole tunnel.
    bloom.low_frequency_boost = (0.9 - bloom.intensity).max(0.0);
    bloom.prefilter.threshold = (1.35 - open * 0.86 - ride.glare * (1.0 - open) * 0.68).max(0.0);
    bloom.prefilter.threshold_softness = 0.01 + open * 0.3 + ride.glare * 0.25;
}

/// The ground follows the hour, the clock and the render origin every frame:
/// its grain tiles over the true world, so it must not swim when the origin jumps.
pub(super) fn update_ground(
    ride: Res<Ride>,
    tod: Res<TimeOfDay>,
    origin: Res<RenderOrigin>,
    materials: Res<WorldMaterials>,
    mut ground_assets: ResMut<Assets<crate::ground::GroundMaterial>>,
    mut track_assets: ResMut<Assets<crate::trackway::TrackMaterial>>,
) {
    let land = crate::ground::uniforms(&tod.params, ride.time, origin.0);
    if let Some(mut material) = track_assets.get_mut(&materials.track) {
        material.extension.uniforms = crate::trackway::TrackUniforms::of(&land, &tod.params);
    }
    if let Some(mut material) = ground_assets.get_mut(&materials.ground) {
        material.extension.uniforms = land;
    }
}

/// Re-evaluates the environment cubemap when the hour has moved enough to
/// show in its light. A 64-face cube of a few hundred directions is cheap
/// enough to fill on the main thread about twice a second.
pub(super) fn update_environment(
    time: Res<Time>,
    tod: Res<TimeOfDay>,
    environment: Res<Environment>,
    mut clock: ResMut<EnvironmentClock>,
    mut images: ResMut<Assets<Image>>,
) {
    clock.timer += time.delta_secs();
    if clock.timer < 0.5 || (tod.params.t - clock.last_t).abs() < 0.001 {
        return;
    }
    clock.timer = 0.0;
    clock.last_t = tod.params.t;
    let Some(mut image) = images.get_mut(&environment.0) else {
        return;
    };
    let fresh = sky::environment_image(&tod.params, image.width());
    image.data = fresh.data;
}
