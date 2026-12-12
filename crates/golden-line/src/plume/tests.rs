use super::*;
use crate::consist::Train;
use serde_json::Value;
use std::sync::Arc;

const FIXTURE: &str = include_str!("../../tests/fixtures/plume-sunset.json");

fn number(value: &Value) -> f64 {
    value.as_f64().expect("number")
}

fn numbers(values: &Value) -> Vec<f64> {
    values
        .as_array()
        .expect("array")
        .iter()
        .map(number)
        .collect()
}

fn rows(values: &Value) -> Vec<Vec<f64>> {
    values
        .as_array()
        .expect("array")
        .iter()
        .map(numbers)
        .collect()
}

/// The kinds in the reference's order, as its draw lists number them.
const KINDS: [Kind; 9] = [
    Kind::Core,
    Kind::Knuckle,
    Kind::Cock,
    Kind::Valve,
    Kind::Burst,
    Kind::Jet,
    Kind::Wisp,
    Kind::Swell,
    Kind::Mouth,
];

fn kind(index: f64) -> Kind {
    KINDS[index as usize]
}

fn kinds(values: &Value) -> Vec<Kind> {
    values
        .as_array()
        .expect("kinds")
        .iter()
        .map(|k| kind(number(k)))
        .collect()
}

fn state(section: &Value, stream: &str) -> u32 {
    u32::try_from(number(&section[stream]["state"]) as u64).expect("stream state")
}

/// A lens with the reference camera's axes, standing at `at`.
fn view(fixture: &Value, at: [f64; 3], cut: i64) -> View {
    let matrix = numbers(&fixture["camera"]["matrix"]);
    let axis = |first: usize| [matrix[first], matrix[first + 1], matrix[first + 2]];
    View {
        at,
        right: axis(0),
        up: axis(4),
        back: axis(8),
        drone: true,
        interior: false,
        tunnel: 0.0,
        cut,
    }
}

/// A puff as it was born, in the fixture's order.
fn birth(p: &Puff) -> Vec<f64> {
    vec![
        (p.kind as usize) as f64,
        p.birth,
        p.rot,
        p.spin,
        p.phase,
        p.rate,
        p.life,
        p.th,
        p.tv,
        p.buoy,
        p.r0,
        p.rg,
        p.tg,
        p.rl,
        p.offset[0],
        p.offset[1],
        p.offset[2],
        f64::from(p.variant),
        p.alpha,
        p.soot,
        f64::from(p.inside_at_birth),
        p.born[0],
        p.born[1],
        p.born[2],
        p.thrown[0],
        p.thrown[1],
        p.thrown[2],
        p.wind[0],
        p.wind[1],
    ]
}

/// The puffs of `kinds` born in `window` that the draw list shows, sorted by kind and instant.
fn born(plume: &Plume, kinds: &[Kind], window: [f64; 2]) -> Vec<Vec<f64>> {
    let mut rows: Vec<_> = plume
        .draw
        .iter()
        .map(|&slot| &plume.puffs[slot as usize])
        .filter(|p| kinds.contains(&p.kind) && p.birth >= window[0] && p.birth <= window[1])
        .map(birth)
        .collect();
    rows.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    rows
}

fn assert_births(name: &str, mine: &[Vec<f64>], theirs: &[Vec<f64>]) {
    assert_eq!(
        mine.len(),
        theirs.len(),
        "{name}: {} births against the reference's {}",
        mine.len(),
        theirs.len()
    );
    for (index, (got, want)) in mine.iter().zip(theirs).enumerate() {
        for (field, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(
                (g - w).abs() <= 1.0e-9f64.max(w.abs() * 1.0e-9),
                "{name} puff {index}, field {field}: {g} against the reference's {w}"
            );
        }
    }
}

/// One probe as the page read it: the plume evaluated at its time through its
/// lens, shaped and drawn.
fn read_probe(
    plume: &mut Plume,
    world: &World,
    consist: &Consist,
    lamps: f64,
    fixture: &Value,
    cut: i64,
    probe: &Value,
) -> Vec<Vec<f64>> {
    let view = view(
        fixture,
        numbers(&probe["lens"]).try_into().expect("three"),
        cut,
    );
    plume.evaluate(
        world,
        &Frame {
            dt: 0.0,
            time: number(&probe["at"]),
            s_front: number(&probe["sFront"]),
            speed: number(&probe["speed"]),
        },
        &view,
        consist,
        lamps,
    );
    plume.shade();
    plume.write(&view);
    born(
        plume,
        &kinds(&probe["kinds"]),
        [number(&probe["from"]), number(&probe["to"])],
    )
}

/// Every visible puff in draw order, against the
/// reference's `[kind, birth, age, x, y, z, radius, alpha, cell, drawAlpha, rot, life]`.
fn assert_view(name: &str, plume: &Plume, reference: &[Vec<f64>]) {
    let mine: Vec<&Puff> = plume
        .draw
        .iter()
        .map(|&slot| &plume.puffs[slot as usize])
        .collect();
    let theirs = reference;
    assert_eq!(
        mine.len(),
        theirs.len(),
        "{name}: {} puffs drawn against the reference's {}",
        mine.len(),
        theirs.len()
    );
    for (p, want) in mine.iter().zip(theirs) {
        assert_eq!(p.kind, kind(want[0]));
        // The turn of its card is a draw: the same puff, not its neighbour.
        assert!(
            (p.rot - want[10]).abs() < 1.0e-9 && (p.birth - want[1]).abs() < 1.0e-9,
            "{name}: another puff than the one born at {}",
            want[1]
        );
        let got = [
            p.age,
            p.at[0],
            p.at[1],
            p.at[2],
            p.radius,
            p.opacity,
            f64::from(p.variant),
            p.draw_alpha,
            p.life,
        ];
        let theirs = [
            want[2], want[3], want[4], want[5], want[6], want[7], want[8], want[9], want[11],
        ];
        for (field, (g, w)) in got.iter().zip(theirs).enumerate() {
            assert!(
                (g - w).abs() <= 1.0e-9f64.max(w.abs() * 1.0e-9),
                "{name}: the puff born at {} is read {got:?} against the reference's {theirs:?} (field {field})",
                p.birth
            );
        }
    }
}

/// The world, and the consist where the page froze it: every probe is read against it.
fn world_consist(fixture: &Value) -> (Arc<World>, Consist) {
    let world = World::new(crate::config::SEED);
    let take = &fixture["take"];
    let mut train = Train::new();
    train.update(
        &world.track,
        number(&take["finalS"]) as f32,
        number(&take["finalTime"]) as f32,
        number(&take["speed"]) as f32,
    );
    (world, Consist::of(&train))
}

#[test]
fn valves_and_tunnel_exit_match_the_running_emitters() {
    let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/plume-exit.json"))
        .expect("exit replay");
    let world = World::new(crate::config::SEED);
    let mut train = Train::new();
    let mut plume = Plume::new();
    let matrix = numbers(&fixture["matrix"]);
    let axis = |k: usize| [matrix[k], matrix[k + 1], matrix[k + 2]];
    let lens = View {
        at: numbers(&fixture["at"]).try_into().expect("eye"),
        right: axis(0),
        up: axis(4),
        back: axis(8),
        drone: false,
        interior: false,
        tunnel: 0.0,
        cut: 1,
    };
    let key = Vec3::from_array(std::array::from_fn(|i| number(&fixture["key"][i]) as f32));
    let mut frame = Frame {
        s_front: number(&fixture["exit"]) - 36.0,
        speed: 18.0,
        ..Default::default()
    };
    let mut step = 0;
    let mut field = field::Field::default();
    let mut pixels = vec![0; field::WIDTH * field::HEIGHT * 4];
    let mut cost = std::time::Duration::ZERO;
    for sample in fixture["samples"].as_array().expect("held frames") {
        let target = number(&sample["frame"]) as usize;
        while step <= target {
            if step > 0 {
                frame.dt = 1.0 / 60.0;
                frame.time += frame.dt;
                frame.s_front += frame.speed * frame.dt;
            }
            let start = std::time::Instant::now();
            plume.advance(&world, &frame);
            train.update(
                &world.track,
                frame.s_front as f32,
                frame.time as f32,
                frame.speed as f32,
            );
            plume.evaluate(&world, &frame, &lens, &Consist::of(&train), 0.0);
            plume.shade();
            plume.write(&lens);
            plume.illuminate(&world, key, &frame);
            field.project(
                &plume,
                &lens,
                (26.5_f32.to_radians() * 0.5).tan(),
                16.0 / 9.0,
                &mut pixels,
            );
            if step > 0 {
                cost += start.elapsed();
            }
            step += 1;
        }
        check_exit_sample(&plume, sample, target);
    }
    eprintln!(
        "Tunnel plume and consist CPU time per step: {:?}",
        cost / (step - 1) as u32
    );
}

fn check_exit_sample(plume: &Plume, sample: &Value, target: usize) {
    let mut counts = [0usize; 9];
    for &slot in &plume.draw {
        counts[plume.puffs[slot as usize].kind as usize] += 1;
    }
    let expected: [usize; 9] = std::array::from_fn(|i| number(&sample["counts"][i]) as usize);
    assert_eq!(counts, expected, "frame {target}");
    assert_eq!(plume.sprites(3072.0).count(), counts.iter().sum::<usize>());
    for row in rows(&sample["rows"]) {
        let index = row[0] as usize;
        let puff = &plume.puffs[plume.draw[index] as usize];
        assert_eq!(puff.kind, kind(row[1]), "frame {target}, draw {index}");
        assert!(
            (puff.birth - row[2]).abs() < 1e-8,
            "frame {target}, draw {index}"
        );
        assert_eq!(row.len(), 13);
        for (i, (value, &want)) in [
            puff.at[0],
            puff.at[1],
            puff.at[2],
            puff.radius,
            puff.draw_alpha,
            puff.sun,
            puff.belly,
            puff.tau,
            puff.tau_up,
            (puff.land * 31.0).round(),
        ]
        .into_iter()
        .zip(&row[3..])
        .enumerate()
        {
            let tolerance = if i < 5 { 1e-5 } else { 1e-3 };
            assert!(
                (value - want).abs() <= tolerance,
                "frame {target} {:?} field {i} {value} vs {want}",
                puff.kind
            );
        }
    }
}

/// The sunset composition as the reference replays it:
/// the two streams as they stood at the reset, the births of its first moments
/// and of its first twelve frames, its own 180 frames, and at the end the
/// opening lens and the chase view. Every step is read again the way the page
/// read it, so that what one evaluation puts out, the other does too.
#[test]
fn sunset_take_matches_the_upstream_fixture() {
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
    let take = &fixture["take"];
    let (world, consist) = world_consist(&fixture);
    let lamps = number(&fixture["camera"]["lamps"]);
    let births = &take["births"];
    let (speed, dt, steps) = (
        number(&births["frame"]["speed"]),
        number(&take["dt"]),
        take["steps"].as_u64().expect("steps") as usize,
    );
    let (mut time, mut s) = (
        number(&births["frame"]["time"]),
        number(&births["frame"]["sFront"]),
    );
    let mut plume = Plume::with_streams(state(take, "main"), state(take, "swell"));
    plume.reset(
        &world,
        &Frame {
            dt: 0.0,
            time,
            s_front: s,
            speed,
        },
    );

    let mut cut = 0;
    for probe in births["probes"].as_array().expect("probes") {
        cut += 1;
        let theirs = rows(&probe["rows"]);
        let mine = read_probe(&mut plume, &world, &consist, lamps, &fixture, cut, probe);
        assert_births(&format!("the history, probe {cut}"), &mine, &theirs);
    }
    let frames = births["frames"].as_array().expect("frames");
    let probed = frames.len();
    for (index, probe) in frames.iter().enumerate() {
        time += dt;
        s += speed * dt;
        plume.advance(
            &world,
            &Frame {
                dt,
                time,
                s_front: s,
                speed,
            },
        );
        cut += 1;
        let theirs = rows(&probe["rows"]);
        let mine = read_probe(&mut plume, &world, &consist, lamps, &fixture, cut, probe);
        assert_births(&format!("frame {index}"), &mine, &theirs);
    }
    for _ in probed..steps {
        time += dt;
        s += speed * dt;
        plume.advance(
            &world,
            &Frame {
                dt,
                time,
                s_front: s,
                speed,
            },
        );
    }
    let frame = Frame {
        dt: 0.0,
        time,
        s_front: s,
        speed,
    };
    let at: [f64; 3] = numbers(&fixture["camera"]["true"])
        .try_into()
        .expect("three");

    // The opening lens: the drone rides 3.5 m up, so the aerial billows are not shown.
    let lens = view(&fixture, at, cut + 1);
    plume.evaluate(&world, &frame, &lens, &consist, lamps);
    plume.shade();
    plume.write(&lens);
    assert_view("the opening lens", &plume, &rows(&fixture["low"]));

    // The chase view, from 40 m higher, brings them in: as evaluate leaves them, and shaped.
    let lens = view(&fixture, [at[0], at[1] + 40.0, at[2]], cut + 2);
    plume.evaluate(&world, &frame, &lens, &consist, lamps);
    plume.write(&lens);
    assert_view(
        "the chase view before its spine",
        &plume,
        &rows(&fixture["high"]["raw"]),
    );
    plume.shade();
    plume.write(&lens);
    assert_view("the chase view", &plume, &rows(&fixture["high"]["puffs"]));
}

/// A crawl, where the cylinder cocks blow: the births the composition never has.
#[test]
fn crawl_births_match_the_upstream_fixture() {
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
    let crawl = &fixture["crawl"];
    let (world, consist) = world_consist(&fixture);
    let lamps = number(&fixture["camera"]["lamps"]);
    let births = &crawl["births"];
    let frame = &births["frame"];
    let mut plume = Plume::with_streams(state(crawl, "main"), state(crawl, "swell"));
    plume.reset(
        &world,
        &Frame {
            dt: 0.0,
            time: number(&frame["time"]),
            s_front: number(&frame["sFront"]),
            speed: number(&frame["speed"]),
        },
    );
    for (cut, probe) in births["probes"]
        .as_array()
        .expect("probes")
        .iter()
        .enumerate()
    {
        let theirs = rows(&probe["rows"]);
        let mine = read_probe(
            &mut plume,
            &world,
            &consist,
            lamps,
            &fixture,
            cut as i64 + 1,
            probe,
        );
        assert_births(&format!("the crawl, probe {cut}"), &mine, &theirs);
    }
}
