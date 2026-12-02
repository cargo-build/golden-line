//! A small synthesised soundtrack: wind, rolling rumble and rail joints. The
//! upstream builds a full Web Audio graph; this keeps one generated loop.

use std::sync::Arc;

use bevy::audio::{AudioPlayer, AudioSink, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::core::Rng;

const TAU: f32 = std::f32::consts::TAU;

const SAMPLE_RATE: u32 = 44_100;
const SECONDS: u32 = 6;

#[derive(Resource, Default)]
pub struct SoundState {
    pub started: bool,
    pub muted: bool,
}

pub fn setup(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let bytes = synth_track();
    let source = sources.add(AudioSource {
        bytes: Arc::from(bytes),
    });
    commands.spawn((
        AudioPlayer(source),
        PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.22))
            .muted(),
        SoundTrack,
    ));
    commands.insert_resource(SoundState {
        started: false,
        muted: true,
    });
}

#[derive(Component)]
pub struct SoundTrack;

pub fn handle(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut state: ResMut<SoundState>,
    mut sinks: Query<&mut AudioSink, With<SoundTrack>>,
) {
    let interacted =
        keys.get_just_pressed().next().is_some() || mouse.just_pressed(MouseButton::Left);
    if interacted && !state.started {
        state.started = true;
        state.muted = false;
        for mut sink in &mut sinks {
            sink.unmute();
        }
    }
    if keys.just_pressed(KeyCode::KeyM) {
        state.muted = !state.muted;
        for mut sink in &mut sinks {
            if state.muted {
                sink.mute();
            } else {
                sink.unmute();
            }
        }
    }
}

fn synth_track() -> Vec<u8> {
    let frames = SAMPLE_RATE as usize * SECONDS as usize;
    let mut samples = Vec::with_capacity(frames * 2);
    let mut rng = Rng::new(0x51_9e_7a);
    let mut low = 0.0f32;
    let mut mid = 0.0f32;
    for i in 0..frames {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white = rng.range(-1.0, 1.0);
        low = low * 0.985 + white * 0.015;
        mid = mid * 0.92 + white * 0.08;
        let swell = 0.45 + 0.25 * (t * 0.31 * TAU).sin() + 0.12 * (t * 0.93 * TAU).sin();
        let wind = (low * 18.0 + mid * 0.8) * swell;
        let rumble = 0.055 * (t * TAU * 39.0).sin() + 0.03 * (t * TAU * 63.0).sin();
        let joint = t % 0.94;
        let clack = if joint < 0.035 {
            let env = (1.0 - joint / 0.035).powi(3);
            env * 0.35 * (mid * 2.2 + rng.range(-0.2, 0.2))
        } else {
            0.0
        };
        let pan = (t * 0.17 * TAU).sin() * 0.25;
        let left = (wind + rumble + clack) * (1.0 - pan);
        let right = (wind + rumble * 0.9 + clack) * (1.0 + pan);
        let fade = if t < 0.05 {
            t / 0.05
        } else if t > SECONDS as f32 - 0.05 {
            (SECONDS as f32 - t) / 0.05
        } else {
            1.0
        };
        for channel in [left * fade, right * fade] {
            let value = (channel.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            samples.extend_from_slice(&value.to_le_bytes());
        }
    }
    let data_len = samples.len() as u32;
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&samples);
    wav
}
