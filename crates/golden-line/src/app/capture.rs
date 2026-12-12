//! Capture clock and readback after the visible chunks have reached the GPU.
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use super::{Ride, WorldRes, streaming::Chunks};

pub(super) fn offscreen() -> bool {
    std::env::var_os("GOLDEN_LINE_SHOT").is_some()
        && std::env::var_os("GOLDEN_LINE_WINDOW").is_none()
}

#[derive(Resource)]
pub struct CaptureCamera(pub Entity);

#[derive(Resource)]
pub(super) struct CaptureTarget(pub Handle<Image>);

#[derive(Resource)]
pub(super) struct CapturePlan {
    path: Option<String>,
    after: f32,
    target: Option<Handle<Image>>,
    timer: f32,
    ready_frames: u8,
}

pub(crate) static FREEZE: std::sync::LazyLock<Option<f32>> = std::sync::LazyLock::new(|| {
    std::env::var("GOLDEN_LINE_FREEZE")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|at: &f32| at.is_finite())
});

pub(super) fn simulation_step(delta: f32, elapsed: f32, freeze: Option<f32>) -> f32 {
    let dt = delta.min(0.05);
    // A held take is composed at 60 Hz. Group three ticks per render so
    // slow GPU readback cannot change the number of simulation steps.
    freeze.map_or(dt, |at| {
        if dt > 0.0 {
            let next = ((elapsed * 20.0).round() + 1.0) / 20.0;
            (next.min(at) - elapsed).max(0.0)
        } else {
            0.0
        }
    })
}

pub(super) fn setup_capture(mut commands: Commands, target: Option<Res<CaptureTarget>>) {
    let path = std::env::var("GOLDEN_LINE_SHOT").ok();
    info!("capture path: {path:?}");
    commands.insert_resource(CapturePlan {
        path,
        after: std::env::var("GOLDEN_LINE_CAPTURE_AFTER")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15.0),
        target: target.map(|target| target.0.clone()),
        timer: 0.0,
        ready_frames: 0,
    });
}

pub(super) fn debug_capture(
    time: Res<Time>,
    ride: Res<Ride>,
    chunks: Res<Chunks>,
    world: Res<WorldRes>,
    mut plan: ResMut<CapturePlan>,
    mut commands: Commands,
) {
    if plan.path.is_none() {
        return;
    }
    plan.timer += time.delta_secs();
    if !chunks.ready_at(world.0.track.z_of_s_at(ride.s_front)) {
        plan.ready_frames = 0;
        return;
    }
    // Mesh extraction, preparation and queueing follow the main-world spawn.
    plan.ready_frames = plan.ready_frames.saturating_add(1);
    if plan.ready_frames < 4 || plan.timer <= plan.after || FREEZE.is_some_and(|at| ride.time < at)
    {
        return;
    }
    let Some(path) = plan.path.take() else { return };
    info!("Capture at {:.3} s, front {:.2} m", ride.time, ride.s_front);
    let screenshot = match plan.target.take() {
        Some(target) => Screenshot::image(target),
        None => Screenshot::primary_window(),
    };
    // GPU readback can outlive an arbitrary delay on a busy adapter.
    let mut save = save_to_disk(path);
    commands.spawn(screenshot).observe(
        move |event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            save(event);
            exit.write(AppExit::Success);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_ride_stops_on_the_requested_frame() {
        let mut elapsed = 0.0;
        for _ in 0..90 {
            elapsed += simulation_step(0.047, elapsed, Some(3.0));
        }
        assert_eq!(elapsed, 3.0);
        assert_eq!(simulation_step(0.25, elapsed, None), 0.05);
    }
}
