//! Per-frame ride order: controls, motion, director, consist, eye and lens.
use super::{CameraRig, FREEZE, RenderOrigin, WorldRes, capture::simulation_step, snapped_origin};
use crate::config::{CRUISE, MAX_SPEED};
use crate::consist::Train;
use crate::core::Rng;
use crate::shots::{self, CameraMode, ShotPose, ShotState};
use crate::tod::TimeOfDay;
use crate::world::World;
use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;

#[derive(Resource)]
pub struct Ride {
    pub s_front: f32,
    pub speed: f32,
    pub time: f32,
    pub throttle: f32,
    pub director: bool,
    pub photo: bool,
    pub mode: CameraMode,
    pub mode_time: f32,
    pub look_yaw: f32,
    pub look_pitch: f32,
    /// The eye's exposure, 1 in daylight and up to [`EYE_OPEN`] after a stay in
    /// the dark of a tunnel.
    pub eye: f32,
    /// Camera depth in the bore, shared by every lighting pass.
    pub in_bore: f32,
    pub dazzle: f32,
    pub glare: f32,
    pub interior_lamps: f32,
}

/// Exposure multiplier of an eye used to the dark.
pub(super) const EYE_OPEN: f32 = 3.8;

impl Default for Ride {
    fn default() -> Self {
        Self {
            s_front: 0.0,
            speed: CRUISE,
            time: 0.0,
            throttle: 0.0,
            director: false,
            photo: std::env::var_os("GOLDEN_LINE_PHOTO").is_some(),
            mode: CameraMode::Drone,
            mode_time: 0.0,
            look_yaw: 0.0,
            look_pitch: 0.0,
            eye: 0.0,
            in_bore: 0.0,
            dazzle: 0.0,
            glare: 0.0,
            interior_lamps: 0.0,
        }
    }
}

#[derive(Resource)]
pub struct DirectorClock {
    pub timer: f32,
    pub rng: Rng,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    world: Res<WorldRes>,
    mut ride: ResMut<Ride>,
    mut tod: ResMut<TimeOfDay>,
    mut train: ResMut<Train>,
    mut shot: ResMut<ShotState>,
    mut director: ResMut<DirectorClock>,
    mut camera: Query<(&mut Transform, &mut Projection), With<CameraRig>>,
    mut origin: ResMut<RenderOrigin>,
) {
    let dt = simulation_step(time.delta_secs(), ride.time, *FREEZE);

    handle_keys(&world.0, &keys, &mut ride, &mut shot, &mut director);
    look(&mut ride, mouse.pressed(MouseButton::Left), motion.read());
    ride.speed = (ride.speed + ride.throttle * 7.5 * dt).clamp(0.0, MAX_SPEED);
    ride.time += dt;
    ride.mode_time += dt;
    ride.s_front += ride.speed * dt;
    tod.update(dt, 1.0);

    direct(&world.0, &mut ride, &mut shot, &mut director, dt);
    train.update(&world.0.track, ride.s_front, ride.time, ride.speed);
    let snapped = snapped_origin(train.vehicles[0].pose.position.z);
    if snapped != origin.0 {
        origin.0 = snapped;
    }

    let shot_pose = shots::pose(&world.0, &train, &ride, &mut shot, dt);

    adapt_eye(&world.0, &mut ride, &shot, &mut tod, &shot_pose, dt);
    if let Ok((mut transform, mut projection)) = camera.single_mut() {
        apply_lens(&mut transform, &mut projection, &ride, &shot_pose, origin.0);
    }
}

fn handle_keys(
    world: &World,
    keys: &ButtonInput<KeyCode>,
    ride: &mut Ride,
    shot: &mut ShotState,
    director: &mut DirectorClock,
) {
    if keys.just_pressed(KeyCode::KeyD) {
        ride.director = !ride.director;
        ride.photo = false;
        director.timer = 7.0;
        if !ride.director {
            ride.mode_time = 0.0;
        }
    }
    if !ride.director {
        if keys.just_pressed(KeyCode::KeyH) {
            ride.photo = !ride.photo;
        }
        if keys.just_pressed(KeyCode::Escape) {
            ride.photo = false;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            ride.mode = if ride.mode == CameraMode::Cab {
                CameraMode::Drone
            } else {
                CameraMode::Cab
            };
            enter_mode(world, ride, shot, director);
        }
        for (key, mode) in [
            (KeyCode::Digit1, CameraMode::Drone),
            (KeyCode::Digit2, CameraMode::Trackside),
            (KeyCode::Digit3, CameraMode::Bridge),
            (KeyCode::Digit4, CameraMode::Interior),
            (KeyCode::Digit5, CameraMode::Tunnel),
        ] {
            if keys.just_pressed(key) {
                ride.mode = mode;
                enter_mode(world, ride, shot, director);
            }
        }
        ride.throttle =
            (keys.pressed(KeyCode::KeyW) as i32 - keys.pressed(KeyCode::KeyS) as i32) as f32;
    } else {
        ride.throttle = 0.0;
    }
}

fn look<'a>(ride: &mut Ride, dragging: bool, motion: impl Iterator<Item = &'a MouseMotion>) {
    if dragging && !ride.director && !ride.photo {
        for event in motion {
            ride.look_yaw -= event.delta.x * 0.0023;
            ride.look_pitch = (ride.look_pitch - event.delta.y * 0.0021).clamp(-1.1, 1.1);
        }
    } else {
        motion.for_each(drop);
    }
    if ride.photo {
        ride.look_yaw = 0.0;
        ride.look_pitch = 0.0;
    }
}

fn direct(
    world: &World,
    ride: &mut Ride,
    shot: &mut ShotState,
    director: &mut DirectorClock,
    dt: f32,
) {
    if !ride.director {
        return;
    }
    director.timer -= dt;
    if director.timer > 0.0 {
        return;
    }
    let options = [
        CameraMode::Drone,
        CameraMode::Trackside,
        CameraMode::Bridge,
        CameraMode::Interior,
        CameraMode::Tunnel,
    ];
    let mut pick = ride.mode;
    for _ in 0..5 {
        let index = (director.rng.next_f32() * options.len() as f32).floor() as usize;
        let candidate = options[index.min(options.len() - 1)];
        if candidate != ride.mode && shots::persistent(world, ride, shot) {
            pick = candidate;
            break;
        }
    }
    ride.mode = pick;
    enter_mode(world, ride, shot, director);
    director.timer = director.rng.range(7.0, 10.0);
}

fn enter_mode(world: &World, ride: &mut Ride, shot: &mut ShotState, director: &mut DirectorClock) {
    ride.mode_time = 0.0;
    ride.look_yaw = 0.0;
    ride.look_pitch = 0.0;
    *shot = ShotState::default();
    shots::prepare(ride.mode, world, ride, shot);
    if ride.mode == CameraMode::Drone {
        director.timer = director.timer.max(7.0);
    }
}

fn adapt_eye(
    world: &World,
    ride: &mut Ride,
    shot: &ShotState,
    tod: &mut TimeOfDay,
    shot_pose: &ShotPose,
    dt: f32,
) {
    let (in_bore, dark) = shots::tunnel_light(world, shot_pose.position);
    ride.in_bore = in_bore;
    (ride.dazzle, ride.glare) = shot.exit_light(ride, tod.params.lamps);
    ride.interior_lamps = tod.params.lamps.max(in_bore * 0.9);
    if tod.wants_new_day() && in_bore > 0.9 {
        tod.new_day();
    }
    // The eye. Out of doors it opens wide in the dark of a bore and closes once
    // the camera is out in the sun; from a seat it settles on the lamp-lit
    // saloon and opens far less.
    let eye_target = if shot_pose.interior {
        (1.0 + in_bore * 2.2) * 1.06
    } else {
        1.0 + dark * (EYE_OPEN - 1.0)
    };
    if ride.eye <= 0.0 {
        ride.eye = eye_target;
    }
    let eye_tau = if eye_target > ride.eye { 1.3 } else { 0.62 };
    ride.eye += (eye_target - ride.eye) * (1.0 - (-dt / eye_tau).exp());
}

fn apply_lens(
    transform: &mut Transform,
    projection: &mut Projection,
    ride: &Ride,
    shot_pose: &ShotPose,
    origin: f32,
) {
    let render_pos = shot_pose.position - Vec3::Z * origin;
    let render_target = shot_pose.target - Vec3::Z * origin;
    *transform = Transform::from_translation(render_pos).looking_at(render_target, shot_pose.up);
    if !ride.director {
        transform.rotate_y(ride.look_yaw);
        transform.rotate_local_x(ride.look_pitch);
    }
    let aspect = match &*projection {
        Projection::Perspective(p) => p.aspect_ratio.max(0.2),
        _ => 16.0 / 9.0,
    };
    let vertical = 2.0 * ((shot_pose.fov.to_radians() / 2.0).tan() * (16.0 / 9.0) / aspect).atan();
    *projection = Projection::Perspective(PerspectiveProjection {
        fov: vertical,
        near: if ride.mode == CameraMode::Cab {
            0.06
        } else if shot_pose.interior {
            0.04
        } else if ride.mode == CameraMode::Tunnel {
            0.3
        } else {
            0.4
        },
        far: 16_000.0,
        ..default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SEED, START_Z};

    #[test]
    fn manual_controls_release_the_lens_and_throttle_to_the_director() {
        let world = World::new(SEED);
        let mut ride = Ride {
            s_front: world.track.s_of_z_at(START_Z),
            photo: false,
            ..default()
        };
        let mut director = DirectorClock {
            timer: 0.0,
            rng: Rng::new(1),
        };
        let mut shot = ShotState::default();
        let mut press = |ride: &mut Ride, buttons: &[KeyCode]| {
            let mut keys = ButtonInput::default();
            for &key in buttons {
                keys.press(key);
            }
            handle_keys(&world, &keys, ride, &mut shot, &mut director);
        };
        use KeyCode::*;
        for (key, mode) in [
            (Digit1, CameraMode::Drone),
            (Digit2, CameraMode::Trackside),
            (Digit3, CameraMode::Bridge),
            (Digit4, CameraMode::Interior),
            (Digit5, CameraMode::Tunnel),
            (KeyC, CameraMode::Cab),
            (KeyC, CameraMode::Drone),
        ] {
            ride.look_yaw = 0.25;
            ride.mode_time = 1.0;
            press(&mut ride, &[key, KeyW]);
            assert_eq!(ride.mode, mode);
            assert_eq!(
                (ride.look_yaw, ride.mode_time, ride.throttle),
                (0.0, 0.0, 1.0)
            );
        }
        let drag = [MouseMotion {
            delta: Vec2::new(200.0, 2000.0),
        }];
        look(&mut ride, false, drag.iter());
        assert_eq!((ride.look_yaw, ride.look_pitch), (0.0, 0.0));
        look(&mut ride, true, drag.iter());
        assert!((ride.look_yaw + 0.46).abs() < 1e-5);
        assert_eq!(ride.look_pitch, -1.1);
        look(
            &mut ride,
            true,
            [MouseMotion {
                delta: Vec2::new(0., -2200.),
            }]
            .iter(),
        );
        assert_eq!(ride.look_pitch, 1.1);
        press(&mut ride, &[KeyH, KeyS]);
        assert!(ride.photo);
        assert_eq!(ride.throttle, -1.0);
        look(&mut ride, true, drag.iter());
        assert_eq!((ride.look_yaw, ride.look_pitch), (0.0, 0.0));
        press(&mut ride, &[Escape]);
        assert!(!ride.photo);
        press(&mut ride, &[KeyD, KeyW, KeyC, KeyH]);
        assert!(ride.director);
        assert!(!ride.photo);
        assert_eq!(ride.mode, CameraMode::Drone);
        assert_eq!(ride.throttle, 0.0);
        ride.look_pitch = 0.2;
        ride.mode_time = 3.5;
        look(&mut ride, true, drag.iter());
        assert_eq!(ride.look_pitch, 0.2);
        press(&mut ride, &[KeyD]);
        assert!(!ride.director);
        assert_eq!(ride.mode_time, 0.0);
    }
}
