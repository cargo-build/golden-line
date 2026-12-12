use super::*;
use crate::{
    config::{CHUNK_LEN, SEED},
    masonry::Sight,
};
use bevy::mesh::VertexAttributeValues;

fn positions(mesh: &Mesh) -> &[[f32; 3]] {
    let Some(VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("missing masonry positions")
    };
    p
}

fn covers(tri: [Vec2; 3], point: Vec2) -> bool {
    let [a, b, c] = tri.map(|p| p - point);
    let edges = [a.perp_dot(b), b.perp_dot(c), c.perp_dot(a)];
    edges.iter().all(|d| *d >= -1e-5) || edges.iter().all(|d| *d <= 1e-5)
}

#[test]
fn portal_faces_seal_the_terrain_cut_and_leave_the_arch_open() {
    let world = World::new(SEED);
    let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.);
    let (a, b) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
    for (z, out) in [(a, -1.), (b, 1.)] {
        let face = Portal::new(&world, z, out, seg.seed);
        let mut stones = stone::Masonry::new(&face);
        stones.arch();
        stones.dress();
        let mut parts = vec![];
        stones.finish(z, &mut parts);
        let wall = &parts
            .iter()
            .find(|p| p.finish == Finish::Wall)
            .expect("facade")
            .mesh;
        let points = positions(wall);
        let offset = face.pos(Vec3::Z * FRONT).xy();
        let mut triangles = Vec::new();
        let indices = wall
            .indices()
            .expect("portal indices")
            .iter()
            .collect::<Vec<_>>();
        let (faces, rest) = indices.as_chunks::<3>();
        assert!(rest.is_empty());
        for ids in faces {
            let p = ids.map(|i| Vec3::from_array(points[i]));
            if !p.iter().all(|q| (q.z - out * FRONT).abs() < 0.001) {
                continue;
            }
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            assert!(n.z * out > 0.);
            triangles.push(p.map(|q| q.xy() - offset));
        }
        for y in -2..=41 {
            for x in -36..=36 {
                let p = Vec2::new(x as f32, y as f32) * 0.25;
                let radius = p.x.hypot((p.y - SPRING).max(0.));
                if (radius - R).abs() < 0.05 {
                    continue;
                }
                assert_eq!(
                    triangles.iter().any(|&tri| covers(tri, p)),
                    radius > R,
                    "portal {z} at {p:?}"
                );
            }
        }
    }
}

#[test]
fn the_sunny_lane_keeps_the_far_bank_trees() {
    let exits = [3189.];
    assert!(in_glade(&exits, 3220., 22., false, 0.5));
    assert!(in_glade(&exits, 3290., 60., false, 0.5));
    assert!(!in_glade(&exits, 3220., -22., false, 0.5));
    assert!(!in_glade(&exits, 3220., 60., false, 0.5));
    assert!(in_glade(&exits, 3220., -10., true, 0.5));
    assert!(!in_glade(&exits, 3180., 10., false, 0.5));
}

#[test]
fn one_lining_spans_both_openings_with_the_floor_under_the_ballast() {
    let world = World::new(SEED);
    let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.);
    let (entry, exit) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
    let z0 = ((entry + exit) * 0.5 / CHUNK_LEN).floor() * CHUNK_LEN;
    let mut parts = Vec::new();
    bore::build(&world, entry, exit, z0, &mut parts);
    assert_eq!(parts.len(), 2);
    assert!(matches!(parts[1].sight,Sight::FarEnd(z) if z==exit));
    let lining = &parts[0].mesh;
    let mut bounds = (f32::INFINITY, f32::NEG_INFINITY);
    for p in positions(lining) {
        let [x, y, z] = *p;
        let z = z + z0;
        let u = x - world.track.x_at(z);
        let v = y - world.track.y_at(z);
        assert!(u.is_finite() && v.is_finite());
        if u.abs() < 2.8 {
            assert!(v < -0.95 || v > 6.8, "unexpected obstruction {p:?}");
        }
        bounds = (bounds.0.min(z), bounds.1.max(z));
    }
    assert!(bounds.0 < entry && bounds.1 > exit);
}

#[test]
fn wing_surfaces_match_the_coping_and_support_planting() {
    let world = World::new(SEED);
    let seg = world.layout.next_of_type(SegmentType::Tunnel, 0.);
    let (_, exit) = world.terrain.tunnel_span(&world.terrain.feature(&seg));
    let face = Portal::new(&world, exit, 1., seg.seed);
    for s in SIDES {
        let wing = wings::Wing::new(&face, s);
        for w in [0.02, 6.4, 13.2, wing.end()] {
            let (foot, _) = wing.at(w, 0.);
            let (top, n) = wing.at(w, 1.);
            assert!((foot.x - s * 3.38).abs() < 0.001);
            assert!(top.x * s >= foot.x * s && top.y >= foot.y);
            assert!(top.y <= wings::coping(w) + 0.25);
            assert!(n.is_normalized() && n.y >= 0.);
        }
    }
}
