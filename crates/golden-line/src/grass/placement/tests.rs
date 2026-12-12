use super::*;
use crate::grass::{Slot, Visible, geometry};
use bevy::ecs::system::SystemState;

#[test]
fn near_and_mid_fields_keep_the_reference_heights() {
    let lens = Lens::new(
        &Transform::default(),
        &Projection::default(),
        &Camera::default(),
        Vec3::new(0.0, 3.0, 0.0),
        0.0,
    );
    // At seed zero hash(4) = 0.15808155. A black sheet gives a 0.73 m
    // wheat base and 0.52 m meadow with the minimum 0.81 density factor.
    let noise = NoiseSheet(vec![0; 512 * 512 * 4]);
    for (ring_index, flat) in [(0, 10.0), (1, 30.0)] {
        let mut sample = Sample {
            cell: GroundCell {
                ground: 1.0,
                lateral: 16.0,
                wheat: 1.0,
                grass: 0.0,
                kind: 3,
                tint: 0.5,
                bare: 0.0,
                horizon: 0.0,
                albedo: [0.0; 3],
            },
            seed: 0,
            low_camera: 0.0,
            ring_index,
            px: 0.0,
            pz: -flat,
            flat,
            dist: flat,
            lateral: 16.0,
        };
        let (bucket, wheat) = sample.plant(&lens, &noise).expect("standing wheat");
        assert_eq!(bucket, ring_index * 3);
        assert_eq!(wheat.position, Vec3::new(0.0, 1.0, -flat));
        assert!((wheat.height - 0.685_071_9).abs() < 1e-6);
        sample.cell.wheat = 0.0;
        sample.cell.grass = 1.0;
        sample.cell.kind = 4;
        let (bucket, meadow) = sample.plant(&lens, &noise).expect("hay meadow");
        assert_eq!(bucket, ring_index * 3 + 1);
        assert!((meadow.height - 0.332_744_57).abs() < 1e-6);
    }
}

#[test]
fn slots_follow_their_clump_and_ring_across_cuts_and_rebases() {
    let mut world = World::new();
    let mut visible = Visible::default();
    for (bucket, (_, kind, ring)) in geometry::clumps().into_iter().enumerate().rev() {
        assert_eq!(bucket, (ring * 3 + kind) as usize);
        for index in (0..2).rev() {
            world.spawn((
                Slot { bucket, index },
                Transform::default(),
                Visibility::Hidden,
                MeshTag::default(),
            ));
        }
    }
    let mut state = SystemState::<crate::grass::Slots>::new(&mut world);
    for (counts, origin) in [
        ([2; 8], 0.0),
        ([0, 1, 0, 2, 1, 2, 0, 1], 1024.0),
        ([0; 8], 1024.0),
        ([1; 8], 2048.0),
    ] {
        visible.by_bucket = std::array::from_fn(|bucket| {
            (0..counts[bucket])
                .map(|index| Place {
                    position: Vec3::new(bucket as f32, index as f32, 2050.0),
                    height: 0.4 + index as f32,
                    kind: 1,
                    horizon: 0.15,
                    tint: 0.5,
                    verge: 0.0,
                    rnd: 0.25,
                    albedo: [50, 20, 10],
                })
                .collect()
        });
        visible.apply(&mut state.get_mut(&mut world).expect("slot query"), origin);
        for (slot, transform, visibility, tag) in world
            .query::<(&Slot, &Transform, &Visibility, &MeshTag)>()
            .iter(&world)
        {
            if let Some(place) = visible.by_bucket[slot.bucket].get(slot.index) {
                assert_eq!(*visibility, Visibility::Visible);
                assert_eq!(transform.translation, place.position - Vec3::Z * origin);
                assert_eq!(transform.scale, place.scale());
                assert_eq!(*tag, place.tag());
            } else {
                assert_eq!(*visibility, Visibility::Hidden);
            }
        }
    }
}
