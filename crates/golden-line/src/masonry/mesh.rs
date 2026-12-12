//! Positions remain absolute until the batch is attached to its chunk anchor.
//! Auxiliary data passes through the same vertex stage as the ground.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finish {
    Wall,
    Dressed,
    Rock,
    Brick,
    Turf,
    Ivy,
    Straw,
}

#[derive(Component, Clone, Copy, Default)]
pub(crate) enum Sight {
    #[default]
    Always,
    Bank(f32, f32),
    FarEnd(f32),
}

pub(crate) struct Section {
    pub mesh: Mesh,
    pub finish: Finish,
    pub sight: Sight,
}

#[derive(Default)]
pub(crate) struct Surface {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    info: Vec<[f32; 4]>,
    detail: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Surface {
    pub fn vertex(&mut self, p: Vec3, n: Vec3, uv: Vec2, info: Vec4, detail: Vec4) -> u32 {
        let i = self.positions.len() as u32;
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.uv.push(uv.to_array());
        self.info.push(info.to_array());
        self.detail.push(detail.to_array());
        i
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        let point = |i: u32| Vec3::from_array(self.positions[i as usize]);
        let cross = (point(b) - point(a)).cross(point(c) - point(a));
        if cross.length_squared() <= 1e-16 {
            return;
        }
        if cross.dot(self.normals[a as usize].into()) >= 0. {
            self.indices.extend([a, b, c]);
        } else {
            self.indices.extend([a, c, b]);
        }
    }

    pub fn quad(
        &mut self,
        p: [Vec3; 4],
        n: [Vec3; 4],
        uv: [Vec2; 4],
        info: [Vec4; 4],
        detail: [Vec4; 4],
    ) {
        let [a, b, c, d] =
            std::array::from_fn(|i| self.vertex(p[i], n[i], uv[i], info[i], detail[i]));
        self.triangle(a, b, c);
        self.triangle(a, c, d);
    }

    pub fn emit(self, z0: f32, finish: Finish, parts: &mut Vec<Section>) {
        self.emit_visible(z0, finish, Sight::Always, parts);
    }

    pub fn emit_visible(mut self, z0: f32, finish: Finish, sight: Sight, parts: &mut Vec<Section>) {
        if self.indices.is_empty() {
            return;
        }
        for p in &mut self.positions {
            p[2] -= z0;
        }
        let count = self.positions.len();
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0_f32; 2]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.info)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.detail)
        .with_inserted_indices(Indices::U32(self.indices));
        parts.push(Section {
            mesh,
            finish,
            sight,
        });
    }
}
