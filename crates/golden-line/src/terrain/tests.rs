use super::*;
use std::sync::Arc;

fn world() -> (Arc<crate::layout::Layout>, Arc<Track>, Terrain) {
    let layout = Arc::new(crate::layout::Layout::new(crate::config::SEED));
    let track = Arc::new(Track::new(layout.clone(), Noise::new(crate::config::SEED)));
    let terrain = Terrain::new(
        layout.clone(),
        track.clone(),
        Noise::new(crate::config::SEED),
    );
    (layout, track, terrain)
}

#[test]
fn heights_match_the_reference_world() {
    let (_layout, track, terrain) = world();
    // Values generated with the reference `createWorld(1927)`.
    let cases = [
        (1675.0, -2.746_797),
        (1800.0, -2.665_589),
        (2000.0, -1.747_112),
        (4000.0, -1.945_454),
    ];
    for (z, expected) in cases {
        let x = track.x_at(z);
        let h = terrain.height(x, z, true);
        assert!(
            (h - expected).abs() < 0.02,
            "height at {z}: {h} vs {expected}"
        );
    }
}

#[test]
fn opening_is_wheat_and_the_lake_has_water() {
    let (_layout, track, terrain) = world();
    let x = track.x_at(1675.0) + 30.0;
    let field = terrain.field_at(x, 1675.0);
    assert_eq!(field.kind, 0);
    assert!((field.tint - 0.28).abs() < 0.001);
    let lake = terrain.water_level_at(track.x_at(1690.0) + 200.0, 1690.0);
    assert!((lake.expect("water in the opening lake") - -5.411_413).abs() < 0.05);
}
