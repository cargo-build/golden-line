//! The manual-mode HUD: hour and weather, next station, speed and a short hint.
//! Ported from `src/ui/hud.js`; director and photo mode hide it.

use bevy::prelude::*;
use bevy::text::FontSize;

use crate::consist::TRAIN_LENGTH;
use crate::layout::SegmentType;
use crate::tod::TimeOfDay;
use crate::world::World;

const PLATFORM_HALF: f32 = 46.0;
const SHORTEST_LEG: f32 = 1000.0;

#[derive(Component)]
pub struct HudRoot;

#[derive(Component)]
pub struct HudTime;

#[derive(Component)]
pub struct HudPhase;

#[derive(Component)]
pub struct HudWeather;

#[derive(Component)]
pub struct HudStation;

#[derive(Component)]
pub struct HudDistance;

#[derive(Component)]
pub struct HudSpeed;

#[derive(Component)]
pub struct HudHint;

#[derive(Resource, Default)]
pub struct StationBoard {
    name: String,
    s: f32,
    leg: f32,
    before: f32,
    valid: bool,
}

pub fn clock_at(t: f32, night: f32) -> String {
    const CLOCK: [(f32, f32); 5] = [
        (0.0, 1103.0),
        (0.46, 1164.0),
        (0.6, 1184.0),
        (0.78, 1204.0),
        (1.0, 1226.0),
    ];
    let mut i = 0;
    while i < CLOCK.len() - 2 && t > CLOCK[i + 1].0 {
        i += 1;
    }
    let (t0, m0) = CLOCK[i];
    let (t1, m1) = CLOCK[i + 1];
    let minutes = (m0 + (m1 - m0) * ((t - t0) / (t1 - t0)).clamp(0.0, 1.0) + night * 0.26).floor()
        as i32
        % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

pub fn phase_at(t: f32, night: f32) -> &'static str {
    if night > 90.0 {
        "Night"
    } else if t < 0.36 {
        "Golden hour"
    } else if t < 0.56 {
        "Sunset"
    } else if t < 0.86 {
        "Dusk"
    } else {
        "Blue hour"
    }
}

pub fn weather_at(stars: f32, valley: f32) -> &'static str {
    if stars >= 0.45 {
        "High thin cloud, stars out"
    } else if stars >= 0.12 {
        "High thin cloud, first stars"
    } else if valley > 0.35 {
        "Clear, haze in the valley"
    } else {
        "Clear, high thin cloud"
    }
}

pub fn distance_text(metres: f32) -> String {
    if metres <= PLATFORM_HALF + 4.0 {
        "Passing now".to_string()
    } else if metres < 995.0 {
        format!("{} m", (metres / 10.0).round() * 10.0)
    } else {
        format!("{:.1} km", metres / 1000.0)
    }
}

pub fn next_station(world: &World, board: &mut StationBoard, s_front: f32) -> (String, f32, f32) {
    let left_behind = TRAIN_LENGTH + PLATFORM_HALF;
    if !board.valid || board.s - s_front < -left_behind || (s_front - board.before).abs() >= 150.0 {
        let z = world.track.z_of_s_at(s_front) - left_behind - 700.0;
        let mut seg = world.layout.next_of_type(SegmentType::Town, z);
        loop {
            let feature = world.terrain.feature(&seg);
            if let Some(plan) = &feature.town {
                let s = world.track.s_of_z_at(plan.zc);
                if s - s_front >= -left_behind {
                    board.name = plan.name.clone();
                    board.s = s;
                    board.leg = SHORTEST_LEG.max(s - s_front);
                    board.valid = true;
                    break;
                }
            }
            seg = world.layout.next_of_type(SegmentType::Town, seg.zc + 1.0);
        }
    }
    board.before = s_front;
    let distance = board.s - s_front;
    let progress = (1.0 - distance / board.leg.max(1.0)).clamp(0.0, 1.0);
    (board.name.clone(), distance, progress)
}

fn label(parent: &mut ChildSpawnerCommands, text: &str, size: f32, color: Color) -> Entity {
    parent
        .spawn((
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
        ))
        .id()
}

pub fn setup_hud(mut commands: Commands, capture: Option<Res<crate::app::CaptureCamera>>) {
    let ink = Color::srgb(0.965, 0.925, 0.855);
    let gold = Color::srgb(0.851, 0.710, 0.431);
    let dim = Color::srgba(0.965, 0.925, 0.855, 0.78);
    let mut root = commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        HudRoot,
    ));
    if let Some(camera) = capture {
        root.insert(UiTargetCamera(camera.0));
    }
    root.with_children(|root| {
            // top left: the hour, the phase and the weather
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(28),
                    left: px(32),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn((
                    Text::new("18:23"),
                    TextFont {
                        font_size: FontSize::Px(38.0),
                        ..default()
                    },
                    TextColor(ink),
                    HudTime,
                ));
                p.spawn((
                    Text::new("GOLDEN HOUR"),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(gold),
                    HudPhase,
                ));
                p.spawn((
                    Text::new("Clear, haze in the valley"),
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(dim),
                    HudWeather,
                ));
            });

            // top right: the next station
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(30),
                    right: px(32),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    row_gap: px(3),
                    ..default()
                },
            ))
            .with_children(|p| {
                label(p, "NEXT STATION", 11.0, gold);
                p.spawn((
                    Text::new("Ashford"),
                    TextFont {
                        font_size: FontSize::Px(23.0),
                        ..default()
                    },
                    TextColor(ink),
                    HudStation,
                ));
                p.spawn((
                    Text::new("2.4 km"),
                    TextFont {
                        font_size: FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(dim),
                    HudDistance,
                ));
            });

            // bottom right: speed
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(30),
                    right: px(32),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Baseline,
                    column_gap: px(9),
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn((
                    Text::new("65"),
                    TextFont {
                        font_size: FontSize::Px(54.0),
                        ..default()
                    },
                    TextColor(ink),
                    HudSpeed,
                ));
                label(p, "km/h", 12.0, gold);
            });

            // bottom left: the way in
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(30),
                    left: px(32),
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn((
                    Text::new("C driver's cab  |  D director  |  1-5 cameras  |  drag to look  |  W / S speed  |  H photo mode  |  M sound"),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(dim),
                    HudHint,
                ));
            });
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn update_hud(
    world: Res<crate::app::WorldRes>,
    ride: Res<crate::app::Ride>,
    tod: Res<TimeOfDay>,
    mut board: ResMut<StationBoard>,
    mut time: Query<
        &mut Text,
        (
            With<HudTime>,
            Without<HudPhase>,
            Without<HudWeather>,
            Without<HudStation>,
            Without<HudDistance>,
            Without<HudSpeed>,
        ),
    >,
    mut phase: Query<
        &mut Text,
        (
            With<HudPhase>,
            Without<HudTime>,
            Without<HudWeather>,
            Without<HudStation>,
            Without<HudDistance>,
            Without<HudSpeed>,
        ),
    >,
    mut weather: Query<
        &mut Text,
        (
            With<HudWeather>,
            Without<HudTime>,
            Without<HudPhase>,
            Without<HudStation>,
            Without<HudDistance>,
            Without<HudSpeed>,
        ),
    >,
    mut station: Query<
        &mut Text,
        (
            With<HudStation>,
            Without<HudTime>,
            Without<HudPhase>,
            Without<HudWeather>,
            Without<HudDistance>,
            Without<HudSpeed>,
        ),
    >,
    mut distance: Query<
        &mut Text,
        (
            With<HudDistance>,
            Without<HudTime>,
            Without<HudPhase>,
            Without<HudWeather>,
            Without<HudStation>,
            Without<HudSpeed>,
        ),
    >,
    mut speed: Query<
        &mut Text,
        (
            With<HudSpeed>,
            Without<HudTime>,
            Without<HudPhase>,
            Without<HudWeather>,
            Without<HudStation>,
            Without<HudDistance>,
        ),
    >,
    mut root: Query<&mut Visibility, With<HudRoot>>,
) {
    let night = if tod.t >= 1.0 { ride.time } else { 0.0 };
    if let Ok(mut text) = time.single_mut() {
        text.0 = clock_at(tod.t, night);
    }
    if let Ok(mut text) = phase.single_mut() {
        text.0 = phase_at(tod.t, night).to_uppercase();
    }
    if let Ok(mut text) = weather.single_mut() {
        text.0 = weather_at(tod.params.stars, 0.4).to_string();
    }
    let (name, metres, _progress) = next_station(&world.0, &mut board, ride.s_front);
    if let Ok(mut text) = station.single_mut() {
        text.0 = name;
    }
    if let Ok(mut text) = distance.single_mut() {
        text.0 = distance_text(metres);
    }
    if let Ok(mut text) = speed.single_mut() {
        text.0 = format!("{}", (ride.speed * 3.6).round() as i32);
    }
    if let Ok(mut visibility) = root.single_mut() {
        *visibility = if ride.director || ride.photo {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
    }
}
