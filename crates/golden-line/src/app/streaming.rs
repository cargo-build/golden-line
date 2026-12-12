//! The resident world window. Each chunk has one anchor and one lifetime.
use super::{RenderOrigin, Ride, WorldRes, materials::WorldMaterials};
use crate::chunk::{self, ChunkData};
use crate::config::CHUNK_LEN;
use crate::world::World;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use std::collections::HashMap;

/// The ground strip of every loaded chunk, read by the crop's placement.
#[derive(Resource, Default)]
pub struct GroundGrids(pub Vec<(i32, std::sync::Arc<crate::chunk::GroundGrid>)>);

impl GroundGrids {
    pub fn insert(&mut self, index: i32, grid: std::sync::Arc<crate::chunk::GroundGrid>) {
        if self.0.iter().any(|(i, _)| *i == index) {
            return;
        }
        self.0.push((index, grid));
        self.0.sort_by_key(|(i, _)| *i);
    }

    pub fn at(&self, z: f32) -> Option<&crate::chunk::GroundGrid> {
        let index = (z / CHUNK_LEN).floor() as i32;
        self.0
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, grid)| grid.as_ref())
    }
}

#[derive(Resource, Default)]
pub(super) struct Chunks {
    loaded: HashMap<i32, Entity>,
    pending: HashMap<i32, Entity>,
}

impl Chunks {
    pub(super) fn ready_at(&self, z: f32) -> bool {
        let from = ((z - 600.0) / CHUNK_LEN).floor() as i32;
        let to = ((z + 1500.0) / CHUNK_LEN).floor() as i32;
        (from..=to).all(|i| self.loaded.contains_key(&i))
    }
}

#[derive(Component)]
pub(super) struct ChunkTask {
    index: i32,
    task: Task<ChunkData>,
}

#[derive(Component)]
pub(super) struct ChunkAnchor {
    z0: f32,
}

pub(super) fn prime(
    commands: &mut Commands,
    world: &World,
    meshes: &mut Assets<Mesh>,
    world_materials: &WorldMaterials,
    grounds: &mut GroundGrids,
    s_start: f32,
    origin_z: f32,
) {
    // The first few chunks synchronously, so the opening frame already has ground.
    let mut chunks = Chunks::default();
    let base = (world.track.z_of_s_at(s_start) / CHUNK_LEN).floor() as i32;
    for index in base - 1..=base + 1 {
        let z0 = index as f32 * CHUNK_LEN;
        let data = chunk::build(world, z0);
        grounds.insert(index, data.ground.clone());
        let entity = spawn_chunk(commands, meshes, world_materials, data, origin_z);
        chunks.loaded.insert(index, entity);
    }
    commands.insert_resource(chunks);
}

fn spawn_chunk(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &WorldMaterials,
    data: ChunkData,
    origin_z: f32,
) -> Entity {
    // Eviction and origin shifts must cover every surface of the same chunk.
    commands
        .spawn((
            ChunkAnchor { z0: data.z0 },
            Transform::from_xyz(0.0, 0.0, data.z0 - origin_z),
            Visibility::default(),
        ))
        .with_children(|chunk| {
            for part in data.telegraph {
                let mut entity = chunk.spawn((
                    Mesh3d(meshes.add(part.mesh)),
                    MeshMaterial3d(materials.opaque.clone()),
                    part.span,
                ));
                if part.span.is_wire() {
                    entity.insert(NotShadowCaster);
                }
            }
            for section in data.tunnel {
                materials.masonry.spawn(chunk, meshes, section);
            }
            chunk.spawn((
                Mesh3d(meshes.add(data.terrain)),
                MeshMaterial3d(materials.ground.clone()),
            ));
            chunk.spawn((
                Mesh3d(meshes.add(data.track)),
                MeshMaterial3d(materials.track.clone()),
                NotShadowCaster,
            ));
            chunk.spawn((
                Mesh3d(meshes.add(data.opaque)),
                MeshMaterial3d(materials.opaque.clone()),
            ));
            if let Some(leaves) = data.leaves {
                chunk.spawn((
                    Mesh3d(meshes.add(leaves)),
                    MeshMaterial3d(materials.leaves.clone()),
                ));
            }
            if let Some(grass) = data.grass {
                chunk.spawn((
                    Mesh3d(meshes.add(grass)),
                    MeshMaterial3d(materials.grass.clone()),
                    NotShadowCaster,
                ));
            }
            if let Some(water) = data.water {
                chunk.spawn((
                    Mesh3d(meshes.add(water)),
                    MeshMaterial3d(materials.water.clone()),
                    NotShadowCaster,
                ));
            }
        })
        .id()
}

pub(super) fn frame_telegraph(
    world: Res<WorldRes>,
    ride: Res<Ride>,
    shot: Res<crate::shots::ShotState>,
    mut parts: Query<(&chunk::Span, &mut Visibility)>,
) {
    let gap = shot.clear_poles(&world.0, &ride);
    for (span, mut visibility) in &mut parts {
        visibility.set_if_neq(if span.cleared(gap) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

pub(super) fn update_chunk_anchors(
    origin: Res<RenderOrigin>,
    mut anchors: Query<(&ChunkAnchor, &mut Transform)>,
) {
    if !origin.is_changed() {
        return;
    }
    for (anchor, mut transform) in &mut anchors {
        transform.translation.z = anchor.z0 - origin.0;
    }
}

pub(super) fn stream_chunks(
    mut commands: Commands,
    world: Res<WorldRes>,
    ride: Res<Ride>,
    mut chunks: ResMut<Chunks>,
    mut grounds: ResMut<GroundGrids>,
) {
    let z = world.0.track.z_of_s_at(ride.s_front);
    let from = ((z - 900.0) / CHUNK_LEN).floor() as i32;
    let to = ((z + 2000.0) / CHUNK_LEN).floor() as i32;
    let centre = (z / CHUNK_LEN).floor() as i32;
    let mut needed: Vec<_> = (from..=to)
        .filter(|i| !chunks.loaded.contains_key(i) && !chunks.pending.contains_key(i))
        .collect();
    needed.sort_by_key(|i| (i - centre).abs());
    for index in needed {
        let z0 = index as f32 * CHUNK_LEN;
        let world = world.0.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { chunk::build(&world, z0) });
        let entity = commands.spawn(ChunkTask { index, task }).id();
        chunks.pending.insert(index, entity);
    }
    let mut remove = Vec::new();
    for (index, entity) in &chunks.loaded {
        if *index < from - 5 || *index > to + 5 {
            commands.entity(*entity).despawn();
            remove.push(*index);
        }
    }
    for index in remove {
        chunks.loaded.remove(&index);
        grounds.0.retain(|(i, _)| *i != index);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn poll_chunks(
    mut commands: Commands,
    mut tasks: Query<(Entity, &mut ChunkTask)>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<WorldMaterials>,
    origin: Res<RenderOrigin>,
    mut chunks: ResMut<Chunks>,
    mut grounds: ResMut<GroundGrids>,
) {
    for (entity, mut task) in &mut tasks {
        if let Some(data) = check_ready(&mut task.task) {
            let index = task.index;
            grounds.insert(index, data.ground.clone());
            let chunk_entity =
                spawn_chunk(&mut commands, meshes.as_mut(), &materials, data, origin.0);
            chunks.loaded.insert(index, chunk_entity);
            chunks.pending.remove(&index);
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::snapped_origin;
    use super::*;
    use crate::config::ORIGIN_STEP;
    use std::sync::Arc;
    #[test]
    fn a_remote_tunnel_start_waits_for_both_sides_of_the_portal() {
        let mut chunks = Chunks::default();
        let z = 3221.0;
        for i in 13..=23 {
            if i != 16 {
                chunks.loaded.insert(i, Entity::PLACEHOLDER);
            }
        }
        assert!(!chunks.ready_at(z));
        chunks.loaded.insert(16, Entity::PLACEHOLDER);
        assert!(chunks.ready_at(z));
        assert!(!chunks.ready_at(1675.0));
    }

    #[test]
    fn crossing_an_origin_boundary_keeps_loaded_track_with_the_train() {
        let mut app = App::new();
        app.insert_resource(RenderOrigin(snapped_origin(2047.0)))
            .add_systems(Update, update_chunk_anchors);
        let id = app
            .world_mut()
            .spawn((ChunkAnchor { z0: 2000.0 }, Transform::default()))
            .id();
        for z in [2047.0, 2048.0, 3072.0, -0.5] {
            let origin = snapped_origin(z);
            assert!((0.0..ORIGIN_STEP).contains(&(z - origin)));
            app.world_mut().resource_mut::<RenderOrigin>().0 = origin;
            app.update();
            let anchor = app
                .world()
                .get::<Transform>(id)
                .expect("loaded track")
                .translation
                .z;
            assert_eq!(anchor + origin, 2000.0);
        }
    }

    #[test]
    fn evicting_a_chunk_removes_its_track_and_other_surfaces() {
        let mut app = App::new();
        let mut meshes = Assets::<Mesh>::default();
        let materials = WorldMaterials {
            masonry: default(),
            ground: default(),
            track: default(),
            opaque: default(),
            leaves: default(),
            grass: default(),
            water: default(),
        };
        let mesh = || Mesh::from(Cuboid::default());
        let chunk = ChunkData {
            telegraph: vec![],
            tunnel: vec![crate::masonry::Section {
                mesh: mesh(),
                finish: crate::masonry::Finish::Brick,
                sight: crate::masonry::Sight::FarEnd(3200.0),
            }],
            z0: 1600.0,
            terrain: mesh(),
            track: mesh(),
            opaque: mesh(),
            grass: Some(mesh()),
            leaves: Some(mesh()),
            water: Some(mesh()),
            ground: Arc::new(chunk::GroundGrid {
                z0: 1600.0,
                row_x: vec![],
                data: vec![],
            }),
        };
        let world = app.world_mut();
        let anchor = spawn_chunk(
            &mut world.commands(),
            &mut meshes,
            &materials,
            chunk,
            2048.0,
        );
        world.flush();
        let mut surfaces = world.query::<&Mesh3d>();
        assert_eq!(surfaces.iter(world).count(), 7);
        world.despawn(anchor);
        assert_eq!(surfaces.iter(world).count(), 0);
    }
}
