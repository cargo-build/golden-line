//! The permanent way of one chunk, a port of the reference's
//! `structures/trackway.js`: a ragged ballast shoulder and two flat-bottomed
//! rails with fishplates, one mesh under its own material. `trackway.wesl` is
//! the reference's `track` material (`structures/materials.js`): broken stone
//! out of the surface sheets and the noise sheet, steel and rust by the part
//! of the rail, the low sun caught on upturned stone faces and on the crown.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::Image;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, StandardMaterial};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::chunk::Horizon;
use crate::config::{CHUNK_LEN, RAIL_CENTRE};
use crate::core::hash_float;
use crate::layout::SegmentType;
use crate::tod::Params;
use crate::track::Frame;
use crate::world::World;

const BALLAST_STEP: f32 = 1.25;
const RAIL_STEP: f32 = 2.5;
/// The reference lays its ballast grain afresh every 65 m of line.
const BALLAST_TILE: f32 = 65.0;
/// Distance between rail joints, where the fishplates sit.
const RAIL_JOINT: f32 = 18.3;

/// Parts of the way as the material knows them.
const BALLAST: f32 = 0.0;
const PLATE: f32 = 3.0;

const COLUMNS: usize = 12;
/// Ballast cross-section from toe to toe: metres out from the line, height under the rail head.
const SECTION: [[f32; 2]; COLUMNS] = [
    [-3.25, -0.87],
    [-2.74, -0.742],
    [-2.24, -0.5],
    [-1.82, -0.278],
    [-1.36, -0.222],
    [-0.45, -0.214],
    [0.45, -0.214],
    [1.36, -0.222],
    [1.82, -0.278],
    [2.24, -0.5],
    [2.74, -0.742],
    [3.25, -0.87],
];
const JITTER_D: [f32; COLUMNS] = [
    0.46, 0.34, 0.2, 0.1, 0.03, 0.0, 0.0, 0.03, 0.1, 0.2, 0.34, 0.46,
];
const JITTER_Y: [f32; COLUMNS] = [
    0.02, 0.075, 0.07, 0.035, 0.008, 0.006, 0.006, 0.008, 0.035, 0.07, 0.075, 0.02,
];

const PROFILE_ROWS: usize = 10;
/// Half the profile of a flat-bottomed rail: metres from the rail centre, metres under the running surface.
const PROFILE: [[f32; 2]; PROFILE_ROWS + 1] = [
    [0.0, 0.0],
    [0.021, -0.0012],
    [0.0315, -0.0052],
    [0.0362, -0.0135],
    [0.0362, -0.04],
    [0.021, -0.05],
    [0.0095, -0.059],
    [0.0085, -0.128],
    [0.022, -0.141],
    [0.068, -0.1495],
    [0.07, -0.159],
];

/// The ballast shoulder, the rails and the fishplates of the chunk from `z0`.
/// Each vertex carries its part of the way, the baked skyline toward the sun
/// and the tunnel depth in the colour slot; `uv` is metres along the rail from
/// the chunk's joint origin and metres out from the line; `uv_b` is the
/// direction a rail widened past a pixel leans along, and is zero for ballast.
pub fn build(world: &World, horizon: &Horizon, z0: f32) -> Mesh {
    let z1 = z0 + CHUNK_LEN;
    let columns = crate::chunk::columns();
    let spans: Vec<(f32, f32)> = world
        .layout
        .in_range(z0 - 200.0, z1 + 200.0)
        .iter()
        .filter(|segment| segment.kind == SegmentType::Tunnel)
        .map(|segment| {
            let feature = world.terrain.feature(segment);
            world.terrain.tunnel_span(&feature)
        })
        .collect();
    let skyline = |z: f32| [horizon.at(columns, 0.0, z), tunnel_depth(&spans, z)];
    let mut ribbon = Ribbon::default();
    ballast(&mut ribbon, world, &skyline, z0);
    rails(&mut ribbon, world, &skyline, z0);
    fishplates(&mut ribbon, world, &skyline, z0);
    ribbon.mesh()
}

/// 0 outside, rising to 1 a few metres inside a tunnel.
fn tunnel_depth(spans: &[(f32, f32)], z: f32) -> f32 {
    spans
        .iter()
        .find(|&&(a, b)| z > a && z < b)
        .map_or(0.0, |&(a, b)| {
            crate::core::smoothstep(0.0, 13.0, (z - a).min(b - z))
        })
}

#[derive(Default)]
struct Ribbon {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    parts: Vec<[f32; 4]>,
    leans: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Ribbon {
    fn len(&self) -> u32 {
        self.positions.len() as u32
    }

    fn vertex(
        &mut self,
        position: Vec3,
        normal: Vec3,
        uv: [f32; 2],
        part: [f32; 4],
        lean: [f32; 2],
    ) {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.uvs.push(uv);
        self.parts.push(part);
        self.leans.push(lean);
    }

    /// A triangle wound so that its front face agrees with its vertex normals.
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        let point = |i: u32| Vec3::from_array(self.positions[i as usize]);
        let normal = |i: u32| Vec3::from_array(self.normals[i as usize]);
        let front = (point(b) - point(a))
            .cross(point(c) - point(a))
            .dot(normal(a) + normal(b) + normal(c))
            >= 0.0;
        let order = if front { [a, b, c] } else { [a, c, b] };
        self.indices.extend_from_slice(&order);
    }

    /// A quad round its edge.
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    fn mesh(self) -> Mesh {
        let count = self.positions.len();
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.parts);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.leans);
        // The tangent slot is written by the vertex stage, not the mesh.
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[0.0; 4]; count]);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

fn ballast(ribbon: &mut Ribbon, world: &World, skyline: &impl Fn(f32) -> [f32; 2], z0: f32) {
    let track = &world.track;
    let rows = (CHUNK_LEN / BALLAST_STEP).round() as usize + 1;
    let s_base = (track.s_of_z_at(z0) / BALLAST_TILE).floor() * BALLAST_TILE;
    let first = ribbon.len();
    let mut ring = [[0.0; 2]; COLUMNS];
    for row in 0..rows {
        let z = z0 + row as f32 * BALLAST_STEP;
        let f = track.frame_at(track.s_of_z_at(z));
        let s = track.s_of_z_at(z) - s_base;
        let [horizon, tunnel] = skyline(z);
        let absolute = (z / BALLAST_STEP).round() as i32;
        for (i, point) in SECTION.iter().enumerate() {
            ring[i] = [
                point[0] + (hash_float(absolute, i as i32, 71) - 0.5) * JITTER_D[i],
                point[1] + (hash_float(absolute, i as i32, 72) - 0.5) * JITTER_Y[i],
            ];
        }
        for i in 0..COLUMNS {
            let before = ring[i.saturating_sub(1)];
            let after = ring[(i + 1).min(COLUMNS - 1)];
            let (across, up) = (after[0] - before[0], after[1] - before[1]);
            let length = (across * across + up * up).sqrt();
            let (normal_d, normal_y) = if length == 0.0 {
                (-up, across)
            } else {
                (-up / length, across / length)
            };
            let [d, y] = ring[i];
            ribbon.vertex(
                Vec3::new(f.x + f.sx * d, f.y + y, z - z0 + f.sz * d),
                Vec3::new(f.sx * normal_d, normal_y, f.sz * normal_d),
                [s, d],
                [BALLAST, horizon, tunnel, 1.0],
                [0.0; 2],
            );
        }
    }
    for row in 0..rows - 1 {
        for i in 0..COLUMNS - 1 {
            let a = first + (row * COLUMNS + i) as u32;
            let b = a + COLUMNS as u32;
            ribbon.quad(a, b, b + 1, a + 1);
        }
    }
}

/// One face of the rail between two points of the half profile.
#[derive(Clone, Copy)]
struct Face {
    row: usize,
    a: [f32; 2],
    b: [f32; 2],
    /// The part of the way this face belongs to.
    kind: f32,
    na: [f32; 2],
    nb: [f32; 2],
}

fn unit(x: f32, y: f32) -> [f32; 2] {
    let length = (x * x + y * y).sqrt();
    [x / length, y / length]
}

/// Both sides of the half profile with outward normals, the crown rounded.
/// `inner` is the sign of the local x of the gauge face of this rail.
fn rail_faces(inner: f32) -> Vec<Face> {
    let mut faces = Vec::with_capacity(2 * PROFILE_ROWS);
    for sign in [1.0, -1.0] {
        for row in 0..PROFILE_ROWS {
            let a = [PROFILE[row][0] * sign, PROFILE[row][1]];
            let b = [PROFILE[row + 1][0] * sign, PROFILE[row + 1][1]];
            // The whole rounded crown is worn bright; the gauge face is polished by the
            // flanges, the outer face weathered; the thin web is always in the shade of the head.
            let kind = if row < 3 {
                1.0
            } else if row == 3 {
                if sign == inner { 4.0 } else { 5.0 }
            } else if row <= 6 {
                6.0
            } else {
                2.0
            };
            let (across, up) = (b[0] - a[0], b[1] - a[1]);
            let mut normal = unit(-up, across);
            if normal[0] * sign < 0.0 || (normal[0].abs() < 1e-6 && normal[1] < 0.0) {
                normal = [-normal[0], -normal[1]];
            }
            if row == 0 {
                normal[1] = normal[1].abs();
            }
            faces.push(Face {
                row,
                a,
                b,
                kind,
                na: normal,
                nb: normal,
            });
        }
    }
    // Round the crown: average normals across the first three faces of each side.
    let flat: Vec<[f32; 2]> = faces.iter().map(|face| face.na).collect();
    for (i, face) in faces.iter_mut().enumerate() {
        let row = i % PROFILE_ROWS;
        if row > 2 {
            continue;
        }
        let toward = |u: [f32; 2], v: [f32; 2]| unit(u[0] + v[0], u[1] + v[1]);
        let own = flat[i];
        let previous = if row == 0 { [0.0, 1.0] } else { flat[i - 1] };
        face.na = if row == 0 {
            [0.0, 1.0]
        } else {
            toward(own, previous)
        };
        face.nb = if row < 2 {
            toward(own, flat[i + 1])
        } else {
            own
        };
    }
    faces
}

fn rails(ribbon: &mut Ribbon, world: &World, skyline: &impl Fn(f32) -> [f32; 2], z0: f32) {
    let track = &world.track;
    let rows = (CHUNK_LEN / RAIL_STEP).round() as usize + 1;
    let s0 = track.s_of_z_at(z0);
    let s_joint = (s0 / RAIL_JOINT).floor() * RAIL_JOINT;
    let line: Vec<(Frame, f32, [f32; 2])> = (0..rows)
        .map(|row| {
            let z = z0 + row as f32 * RAIL_STEP;
            let s = track.s_of_z_at(z);
            (track.frame_at(s), s - s_joint, skyline(z))
        })
        .collect();
    for (centre, inner) in [(-RAIL_CENTRE, 1.0), (RAIL_CENTRE, -1.0)] {
        for face in rail_faces(inner) {
            let first = ribbon.len();
            for (f, s, [horizon, tunnel]) in &line {
                for (end, (point, normal)) in [(face.a, face.na), (face.b, face.nb)]
                    .into_iter()
                    .enumerate()
                {
                    let d = centre + point[0];
                    ribbon.vertex(
                        Vec3::new(f.x + f.sx * d, f.y + point[1], f.z - z0 + f.sz * d),
                        Vec3::new(f.sx * normal[0], normal[1], f.sz * normal[0]),
                        [*s, (face.row + end) as f32 * 0.03],
                        [face.kind, *horizon, *tunnel, 1.0],
                        [f.sx * point[0], f.sz * point[0]],
                    );
                }
            }
            for row in 0..rows - 1 {
                let a = first + (row * 2) as u32;
                ribbon.quad(a, a + 2, a + 3, a + 1);
            }
        }
    }
}

fn fishplates(ribbon: &mut Ribbon, world: &World, skyline: &impl Fn(f32) -> [f32; 2], z0: f32) {
    let track = &world.track;
    let s0 = track.s_of_z_at(z0);
    let s1 = track.s_of_z_at(z0 + CHUNK_LEN);
    let mut joint = (s0 / RAIL_JOINT).ceil() as i32;
    while joint as f32 * RAIL_JOINT < s1 {
        let s = joint as f32 * RAIL_JOINT;
        let z = track.z_of_s_at(s);
        let f = track.frame_at(s);
        let [horizon, tunnel] = skyline(z);
        let turn = Quat::from_rotation_y(f.heading);
        let at = |lateral: f32, y: f32, along: f32| {
            Vec3::new(f.x, f.y, z - z0) + turn * Vec3::new(lateral, y, along)
        };
        for centre in [-RAIL_CENTRE, RAIL_CENTRE] {
            for side in [-1.0, 1.0] {
                let part = [PLATE, horizon, tunnel, 1.0];
                let uv = [s, centre];
                // The plate itself, then its four bolts.
                box_at(
                    ribbon,
                    at(centre + side * 0.0185, -0.0945, 0.0),
                    Vec3::new(0.0085, 0.035, 0.23),
                    turn,
                    part,
                    uv,
                );
                for dz in [-0.165, -0.062, 0.062, 0.165] {
                    box_at(
                        ribbon,
                        at(centre + side * 0.033, -0.094, dz),
                        Vec3::new(0.008, 0.015, 0.015),
                        turn,
                        part,
                        uv,
                    );
                }
            }
        }
        joint += 1;
    }
}

fn box_at(ribbon: &mut Ribbon, centre: Vec3, half: Vec3, turn: Quat, part: [f32; 4], uv: [f32; 2]) {
    for corners in crate::mesh::box_faces(centre, half, turn) {
        let [a, b, _, d] = corners;
        let normal = (b - a).cross(d - a).normalize();
        let first = ribbon.len();
        for position in corners {
            ribbon.vertex(position, normal, uv, part, [0.0; 2]);
        }
        ribbon.quad(first, first + 1, first + 2, first + 3);
    }
}

/// The permanent way under its own material: a standard surface plus this extension.
pub type TrackMaterial = ExtendedMaterial<StandardMaterial, TrackExtension>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct TrackExtension {
    #[uniform(100)]
    pub uniforms: TrackUniforms,
    /// The noise sheet, four independent channels.
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
    /// Ballast layer of the surface albedo sheet: tone, joint, grain, cavity.
    #[texture(103)]
    #[sampler(104)]
    pub albedo: Handle<Image>,
    /// Ballast layer of the surface slope sheet: slopes, hue, height.
    #[texture(105)]
    #[sampler(106)]
    pub slopes: Handle<Image>,
}

#[derive(Clone, ShaderType)]
pub struct TrackUniforms {
    /// Toward the true sun; `w`: sun visible.
    pub sun_dir: Vec4,
    /// Tangent of the true elevation, the ground fill, time, render origin.
    pub sun_tan: Vec4,
    /// Hemisphere sky less its ground; `w`: hemisphere intensity.
    pub hemi: Vec4,
    /// The sky at the horizon toward the sun.
    pub horizon_sun: Vec4,
}

impl MaterialExtension for TrackExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/trackway_vertex.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/trackway.wesl".into()
    }
}

pub fn track_material(
    p: &Params,
    noise: Handle<Image>,
    albedo: Handle<Image>,
    slopes: Handle<Image>,
) -> TrackMaterial {
    TrackMaterial {
        base: StandardMaterial {
            perceptual_roughness: 1.0,
            metallic: 0.0,
            cull_mode: None,
            ..default()
        },
        extension: TrackExtension {
            uniforms: TrackUniforms::of(&crate::ground::uniforms(p, 0.0, 0.0), p),
            noise,
            albedo,
            slopes,
        },
    }
}

impl TrackUniforms {
    /// The sun and sky the land reads, and the horizon the rail crown reflects.
    pub fn of(land: &crate::ground::GroundUniforms, p: &Params) -> Self {
        Self {
            sun_dir: land.sun_dir,
            sun_tan: land.sun_tan,
            hemi: land.hemi,
            horizon_sun: Vec4::new(
                p.sky_horizon_sun[0] * 1.12,
                p.sky_horizon_sun[1] * 1.12,
                p.sky_horizon_sun[2] * 1.12,
                0.0,
            ),
        }
    }
}

pub struct TrackwayPlugin;

impl Plugin for TrackwayPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "trackway.wesl");
        embedded_asset!(app, "src/", "trackway_vertex.wesl");
        app.add_plugins(MaterialPlugin::<TrackMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fishplate_follows_the_rail_on_a_curve() {
        let mut ribbon = Ribbon::default();
        let turn = Quat::from_rotation_y(0.35);
        let centre = Vec3::new(1.0, -0.1, 120.0);
        let half = Vec3::new(0.0085, 0.035, 0.23);
        box_at(
            &mut ribbon,
            centre,
            half,
            turn,
            [PLATE, 0.0, 0.0, 1.0],
            [0.0; 2],
        );
        for (point, normal) in ribbon.positions.iter().zip(&ribbon.normals) {
            let offset = Vec3::from_array(*point) - centre;
            let local = turn.inverse() * offset;
            assert!(local.abs().abs_diff_eq(half, 1e-5));
            assert!(Vec3::from_array(*normal).dot(offset) > 0.0);
        }
    }

    #[test]
    fn ballast_meets_across_chunk_boundaries() {
        let world = World::new(crate::config::SEED);
        let mut a = Ribbon::default();
        let mut b = Ribbon::default();
        let boundary = 1800.0;
        ballast(&mut a, &world, &|_| [0.0; 2], boundary - CHUNK_LEN);
        ballast(&mut b, &world, &|_| [0.0; 2], boundary);
        for i in 0..COLUMNS {
            let j = a.positions.len() - COLUMNS + i;
            let end = Vec3::from_array(a.positions[j]) - Vec3::Z * CHUNK_LEN;
            assert!(end.abs_diff_eq(Vec3::from_array(b.positions[i]), 2e-5));
            assert_eq!(a.normals[j], b.normals[i]);
            let ds = a.uvs[j][0] - b.uvs[i][0];
            assert!((ds - ds.round()).abs() < 1e-4);
        }
    }

    /// The rail's faces know their parts: the crown worn bright, the gauge face polished,
    /// the outer face weathered, the web dark.
    #[test]
    fn rail_faces_carry_their_parts() {
        let left = rail_faces(1.0);
        assert_eq!(left.len(), 2 * PROFILE_ROWS);
        let kinds: Vec<f32> = left.iter().map(|face| face.kind).collect();
        assert_eq!(
            kinds,
            [
                1.0, 1.0, 1.0, 4.0, 6.0, 6.0, 6.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 5.0, 6.0, 6.0,
                6.0, 2.0, 2.0, 2.0
            ]
        );
        // Every face points away from the rail's centre line.
        for face in &left {
            let mid = [(face.a[0] + face.b[0]) * 0.5, (face.a[1] + face.b[1]) * 0.5];
            assert!(
                face.na[0] * mid[0] >= 0.0,
                "face {} of {:?}",
                face.row,
                face.na
            );
        }
        // The crown is rounded: its first face points straight up.
        assert_eq!(left[0].na, [0.0, 1.0]);
    }

    /// A ribbon quad faces the way its normals do, whichever order its corners come in.
    #[test]
    fn quads_agree_with_their_normals() {
        for order in [[0u32, 1, 2, 3], [3, 2, 1, 0], [1, 0, 3, 2], [2, 3, 0, 1]] {
            let mut ribbon = Ribbon::default();
            let p = [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z];
            for i in order {
                ribbon.vertex(p[i as usize], Vec3::Y, [0.0; 2], [0.0; 4], [0.0; 2]);
            }
            ribbon.quad(0, 1, 2, 3);
            let indices: Vec<u32> = ribbon.indices.clone();
            let corners: Vec<Vec3> = ribbon
                .positions
                .iter()
                .map(|p| Vec3::new(p[0], p[1], p[2]))
                .collect();
            let (a, b, c) = (
                corners[indices[0] as usize],
                corners[indices[1] as usize],
                corners[indices[2] as usize],
            );
            assert!(((b - a).cross(c - a)).y > 0.0, "{order:?}");
        }
    }
}
