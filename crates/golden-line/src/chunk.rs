//! Assemble all surfaces of one deterministic chunk on a worker thread.

mod bridges;
mod grid;
mod land;
mod lineside;
mod planting;
mod town;
mod tunnel;
mod viaduct;
mod water;

use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::config::CHUNK_LEN;
pub(crate) use grid::{GroundCell, GroundGrid};
pub(crate) use land::{Horizon, columns};
pub(crate) use lineside::{LineMesh, Span};

pub struct ChunkData {
    pub z0: f32,
    /// The land under the ground material.
    pub terrain: Mesh,
    /// The ballast shoulder and the rails, under the track material.
    pub track: Mesh,
    pub tunnel: Vec<crate::masonry::Section>,
    pub telegraph: Vec<LineMesh>,
    pub opaque: Mesh,
    pub leaves: Option<Mesh>,
    pub grass: Option<Mesh>,
    pub water: Option<Mesh>,
    pub ground: std::sync::Arc<GroundGrid>,
}

pub fn build(world: &World, z0: f32) -> ChunkData {
    let z1 = z0 + CHUNK_LEN;
    let mut opaque = MeshBuilder::with_capacity(12_000);
    let mut leaves = MeshBuilder::with_capacity(6_000);
    let mut grass = MeshBuilder::with_capacity(24_000);
    let mut water = MeshBuilder::with_capacity(600);

    let exits = tunnel::exits(world, z0, z1);
    let (terrain, mut horizon) = land::build(world, z0, z1);
    horizon.open_cutting(world, &exits);
    let track = crate::trackway::build(world, &horizon, z0);
    lineside::add_sleepers(&mut opaque, world, z0, z1);
    let telegraph = lineside::telegraph(world, z0, z1);
    planting::add_trees(&mut opaque, &mut leaves, world, z0, z1, &exits);
    planting::add_cover(&mut grass, world, z0, z1);
    let ground = std::sync::Arc::new(grid::build(world, z0, &horizon, &terrain));
    bridges::build(&mut opaque, world, z0, z1);
    let tunnel = tunnel::build(world, z0, z1);
    town::build(&mut opaque, world, z0, z1);
    water::build(&mut water, world, z0, z1);

    let offset = Vec3::new(0.0, 0.0, -z0);
    opaque.translate(offset);
    let finish = |mut surface: MeshBuilder| {
        if surface.is_empty() {
            return None;
        }
        surface.translate(offset);
        Some(surface.build())
    };

    ChunkData {
        z0,
        terrain,
        track,
        tunnel,
        telegraph,
        opaque: opaque.build(),
        leaves: finish(leaves),
        grass: finish(grass),
        water: finish(water),
        ground,
    }
}
