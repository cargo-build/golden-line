//! The reach of the sun's shadows. The renderer fits each cascade tightly
//! around the camera's slice, so a caster is drawn only while it lies inside
//! the slice of the ground it shades: at a low sun a locomotive, a tree or a
//! pole stands many times its height away from its own shadow. The reference
//! keeps 750 m toward the sun in every cascade (`lightMargin` in
//! `render/lighting.js`); this moves each cascade's near plane back by the
//! same reach once the renderer has built it.

use bevy::light::{Cascades, DirectionalLight, cascade::Cascade};
use bevy::prelude::*;

/// Metres toward the sun that every cascade still draws, as in the reference.
const REACH: f32 = 750.0;

pub struct ShadowReachPlugin;

impl Plugin for ShadowReachPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            reach_of_cascades
                .after(bevy::light::cascade::build_directional_light_cascades)
                // The frusta that cull casters for each cascade are cut from the cascades after this.
                .before(bevy::light::update_directional_light_frusta),
        );
    }
}

fn reach_of_cascades(mut lights: Query<&mut Cascades, With<DirectionalLight>>) {
    for mut cascades in &mut lights {
        for views in cascades.cascades.values_mut() {
            for cascade in views.iter_mut() {
                extend_near(cascade, REACH);
            }
        }
    }
}

/// Move a cascade's near plane `reach` metres back along the light. Depth is
/// mapped from the new near plane to the old far one; the frame across the
/// light and its texel size stay as they were.
fn extend_near(cascade: &mut Cascade, reach: f32) {
    // Reverse Z puts the far plane at zero. Rescale just that row of the
    // world projection to preserve the renderer's snapped XY coordinates.
    cascade.world_from_cascade.w_axis += cascade.world_from_cascade.z_axis * reach;
    let scale = (1.0 + reach * cascade.clip_from_cascade.z_axis.z).recip();
    cascade.clip_from_cascade.z_axis.z *= scale;
    cascade.clip_from_world =
        Mat4::from_scale(Vec3::new(1.0, 1.0, scale)) * cascade.clip_from_world;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cascade whose light looks down world -z from a near plane 10 m up, 50 m deep, 4 m wide.
    fn cascade() -> Cascade {
        let world_from_cascade = Mat4::from_cols_array(&[
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 10.0, 1.0,
        ]);
        let clip_from_cascade = Mat4::from_cols_array(&[
            0.5,
            0.0,
            0.0,
            0.0,
            0.0,
            0.5,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0 / 50.0,
            0.0,
            0.0,
            0.0,
            1.0,
            1.0,
        ]);
        Cascade {
            clip_from_world: clip_from_cascade * world_from_cascade.inverse(),
            world_from_cascade,
            clip_from_cascade,
            texel_size: 0.1,
        }
    }

    /// The reach opens the near plane toward the light and leaves the far plane and the frame alone.
    #[test]
    fn reach_extends_only_the_near_plane() {
        let before = cascade();
        let mut after = cascade();
        extend_near(&mut after, 750.0);
        let depth_of =
            |c: &Cascade, z: f32| c.clip_from_world.transform_point3(Vec3::new(0.0, 0.0, z)).z;
        let near = |v: f32| (v - 1.0).abs() < 1e-5;
        // The far plane stays where it was: 750 m up the light now lies inside the map.
        assert!(near(depth_of(&before, 10.0)));
        assert!(depth_of(&after, -40.0).abs() < 1e-5);
        assert!((depth_of(&before, -40.0)).abs() < 1e-5);
        assert!(near(depth_of(&after, 760.0)));
        assert!((depth_of(&after, 10.0) - 50.0 / 800.0).abs() < 1e-6);
        // Reverse Z measures from the far plane at -40, towards the light.
        assert!((depth_of(&after, 500.0) - 540.0 / 800.0).abs() < 1e-6);
        let composed = after.clip_from_cascade * after.world_from_cascade.inverse();
        assert!(composed.abs_diff_eq(after.clip_from_world, 1e-6));
        // Across the light nothing moves, to the texel.
        for (x, y) in [(1.5, -0.5), (-2.0, 2.0)] {
            let old = before
                .clip_from_world
                .transform_point3(Vec3::new(x, y, 0.0));
            let new = after.clip_from_world.transform_point3(Vec3::new(x, y, 0.0));
            assert_eq!(old.xy(), new.xy());
        }
        assert_eq!(before.texel_size, after.texel_size);
    }
}
