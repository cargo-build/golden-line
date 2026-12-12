//! The culling planes and pixel scale are constant for an entire frame.
use crate::core::smoothstep;
use bevy::prelude::*;
pub(super) struct Lens {
    pub eye: Vec3,
    pub cam_ground: f32,
    pub low_camera: f32,
    pub rise: f32,
    forward: Dir3,
    right: Dir3,
    up: Dir3,
    tan_v: f32,
    tan_h: f32,
    height: f32,
}

impl Lens {
    pub fn new(
        camera_transform: &Transform,
        projection: &Projection,
        camera: &Camera,
        eye: Vec3,
        cam_ground: f32,
    ) -> Self {
        // Keep blades out of the lens when the camera sits down in the grass.
        let low_camera = smoothstep(2.6, 1.0, eye.y - cam_ground);
        // The four side planes of the lens, as half-angles: a clump survives when
        // its centre lies within them, give or take the clump's reach.
        let (vertical, aspect, height) =
            match projection {
                Projection::Perspective(persp) => {
                    let (aspect, height) = camera.computed.target_info.as_ref().map_or(
                        (16.0 / 9.0, 1080.0),
                        |target| {
                            let (w, h) = (target.physical_size.x, target.physical_size.y.max(1));
                            (w as f32 / h as f32, h as f32)
                        },
                    );
                    (persp.fov, aspect, height)
                }
                _ => ((33.0f32).to_radians(), 16.0 / 9.0, 1080.0),
            };
        let tan_v = (vertical * 0.5).tan();
        let (tan_h, tan_v) = (tan_v * aspect, tan_v);
        let (forward, right, up) = (
            camera_transform.forward(),
            camera_transform.right(),
            camera_transform.up(),
        );

        let rise = (eye.y - cam_ground - 2.5).max(0.0);
        Self {
            eye,
            cam_ground,
            low_camera,
            rise,
            forward,
            right,
            up,
            tan_v,
            tan_h,
            height,
        }
    }

    pub fn pixel_size(&self) -> f32 {
        self.tan_v * 2.0 * 0.52 / self.height
    }

    pub fn inside(&self, offset: Vec3, reach: f32) -> bool {
        let depth = self.forward.dot(offset);
        depth > -reach
            && self.right.dot(offset).abs() < depth * self.tan_h + reach
            && self.up.dot(offset).abs() < depth * self.tan_v + reach
    }
}
