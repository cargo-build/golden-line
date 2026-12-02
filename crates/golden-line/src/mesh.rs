//! A small CPU mesh builder for the procedural world.
//!
//! Everything static shares one vertex-coloured material, so the terrain, the
//! permanent way, trees and buildings are merged into a single mesh per chunk.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;

#[derive(Default)]
pub struct MeshBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

fn shade(color: [f32; 3], k: f32) -> [f32; 3] {
    [color[0] * k, color[1] * k, color[2] * k]
}

impl MeshBuilder {
    pub fn with_capacity(verts: usize) -> Self {
        Self {
            positions: Vec::with_capacity(verts),
            normals: Vec::with_capacity(verts),
            colors: Vec::with_capacity(verts),
            indices: Vec::with_capacity(verts * 2),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn vertex(&mut self, position: Vec3, normal: Vec3, color: [f32; 3]) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.colors.push([color[0], color[1], color[2], 1.0]);
        index
    }

    pub fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 3]) {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let ia = self.vertex(a, normal, color);
        let ib = self.vertex(b, normal, color);
        let ic = self.vertex(c, normal, color);
        self.indices.extend_from_slice(&[ia, ib, ic]);
    }

    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 3]) {
        let normal = (b - a).cross(d - a).normalize_or_zero();
        let ia = self.vertex(a, normal, color);
        let ib = self.vertex(b, normal, color);
        let ic = self.vertex(c, normal, color);
        let id = self.vertex(d, normal, color);
        self.indices.extend_from_slice(&[ia, ib, ic, ia, ic, id]);
    }

    pub fn triangle_n(&mut self, a: Vec3, b: Vec3, c: Vec3, normal: Vec3, color: [f32; 3]) {
        let ia = self.vertex(a, normal, color);
        let ib = self.vertex(b, normal, color);
        let ic = self.vertex(c, normal, color);
        self.indices.extend_from_slice(&[ia, ib, ic]);
    }

    pub fn quad_n(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, normal: Vec3, color: [f32; 3]) {
        let ia = self.vertex(a, normal, color);
        let ib = self.vertex(b, normal, color);
        let ic = self.vertex(c, normal, color);
        let id = self.vertex(d, normal, color);
        self.indices.extend_from_slice(&[ia, ib, ic, ia, ic, id]);
    }

    pub fn add_box(&mut self, center: Vec3, half: Vec3, color: [f32; 3]) {
        self.add_box_rot(center, half, Quat::IDENTITY, color);
    }

    pub fn add_box_rot(&mut self, center: Vec3, half: Vec3, rotation: Quat, color: [f32; 3]) {
        let x = rotation * Vec3::X * half.x;
        let y = rotation * Vec3::Y * half.y;
        let z = rotation * Vec3::Z * half.z;
        let p = |a: f32, b: f32, c: f32| center + x * a + y * b + z * c;
        // +X, -X, +Y, -Y, +Z, -Z
        self.quad(
            p(1.0, -1.0, -1.0),
            p(1.0, 1.0, -1.0),
            p(1.0, 1.0, 1.0),
            p(1.0, -1.0, 1.0),
            color,
        );
        self.quad(
            p(-1.0, 1.0, -1.0),
            p(-1.0, -1.0, -1.0),
            p(-1.0, -1.0, 1.0),
            p(-1.0, 1.0, 1.0),
            color,
        );
        self.quad(
            p(-1.0, 1.0, -1.0),
            p(-1.0, 1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(1.0, 1.0, -1.0),
            color,
        );
        self.quad(
            p(-1.0, -1.0, 1.0),
            p(-1.0, -1.0, -1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, -1.0, 1.0),
            color,
        );
        self.quad(
            p(-1.0, -1.0, 1.0),
            p(1.0, -1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
            color,
        );
        self.quad(
            p(1.0, -1.0, -1.0),
            p(-1.0, -1.0, -1.0),
            p(-1.0, 1.0, -1.0),
            p(1.0, 1.0, -1.0),
            color,
        );
    }

    /// A cylinder around `axis`, centred at `center`, extending `half_len`
    /// either way. Side only: adequate for poles, trunks and wheels.
    #[allow(clippy::too_many_arguments)]
    pub fn add_cylinder(
        &mut self,
        center: Vec3,
        radius: f32,
        half_len: f32,
        axis: Vec3,
        segments: usize,
        color: [f32; 3],
    ) {
        let axis = axis.normalize_or_zero();
        let helper = if axis.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = axis.cross(helper).normalize_or_zero();
        let v = axis.cross(u);
        let a = center - axis * half_len;
        let b = center + axis * half_len;
        for i in 0..segments {
            let t0 = i as f32 / segments as f32 * std::f32::consts::TAU;
            let t1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let p0 = a + (u * t0.cos() + v * t0.sin()) * radius;
            let p1 = a + (u * t1.cos() + v * t1.sin()) * radius;
            let p2 = b + (u * t1.cos() + v * t1.sin()) * radius;
            let p3 = b + (u * t0.cos() + v * t0.sin()) * radius;
            let n0 = (u * t0.cos() + v * t0.sin()).normalize_or_zero();
            let n1 = (u * t1.cos() + v * t1.sin()).normalize_or_zero();
            self.quad_n(p0, p1, p2, p3, (n0 + n1).normalize_or_zero(), color);
        }
    }

    /// A cone: base circle at `base` in the XZ plane, apex `height` above.
    pub fn add_cone(
        &mut self,
        base: Vec3,
        radius: f32,
        height: f32,
        segments: usize,
        color: [f32; 3],
    ) {
        let apex = base + Vec3::Y * height;
        for i in 0..segments {
            let t0 = i as f32 / segments as f32 * std::f32::consts::TAU;
            let t1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let p0 = base + Vec3::new(t0.cos() * radius, 0.0, t0.sin() * radius);
            let p1 = base + Vec3::new(t1.cos() * radius, 0.0, t1.sin() * radius);
            self.triangle(p0, p1, apex, color);
            self.triangle(p1, p0, base, shade(color, 0.6));
        }
    }

    /// A gabled roof whose ridge runs along local Z.
    pub fn add_roof(
        &mut self,
        center: Vec3,
        half_width: f32,
        half_len: f32,
        height: f32,
        rotation: Quat,
        color: [f32; 3],
    ) {
        let x = rotation * Vec3::X * half_width;
        let y = rotation * Vec3::Y * height;
        let z = rotation * Vec3::Z * half_len;
        let c = center;
        let eave_l0 = c - x - z;
        let eave_l1 = c - x + z;
        let eave_r0 = c + x - z;
        let eave_r1 = c + x + z;
        let ridge0 = c - z + y;
        let ridge1 = c + z + y;
        self.quad(eave_l0, ridge0, ridge1, eave_l1, color);
        self.quad(eave_r1, ridge1, ridge0, eave_r0, color);
        // gable ends
        self.triangle(eave_l0, eave_r0, ridge0, shade(color, 0.75));
        self.triangle(eave_r1, eave_l1, ridge1, shade(color, 0.75));
    }

    /// A low-poly sphere, used for broadleaf canopies and coal heaps.
    pub fn add_sphere(
        &mut self,
        center: Vec3,
        radius: f32,
        rings: usize,
        segments: usize,
        color: [f32; 3],
    ) {
        for r in 0..rings {
            let p0 = r as f32 / rings as f32 * std::f32::consts::PI;
            let p1 = (r + 1) as f32 / rings as f32 * std::f32::consts::PI;
            for s in 0..segments {
                let t0 = s as f32 / segments as f32 * std::f32::consts::TAU;
                let t1 = (s + 1) as f32 / segments as f32 * std::f32::consts::TAU;
                let v = |phi: f32, theta: f32| {
                    center
                        + Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin())
                            * radius
                };
                let a = v(p0, t0);
                let b = v(p0, t1);
                let c = v(p1, t1);
                let d = v(p1, t0);
                let n = (a - center).normalize_or_zero();
                self.quad_n(a, b, c, d, n, color);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn quad4(
        &mut self,
        a: Vec3,
        b: Vec3,
        c: Vec3,
        d: Vec3,
        na: Vec3,
        nb: Vec3,
        nc: Vec3,
        nd: Vec3,
        color: [f32; 3],
    ) {
        let ia = self.vertex(a, na, color);
        let ib = self.vertex(b, nb, color);
        let ic = self.vertex(c, nc, color);
        let id = self.vertex(d, nd, color);
        self.indices.extend_from_slice(&[ia, ib, ic, ia, ic, id]);
    }

    pub fn add_index_triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    pub fn translate(&mut self, offset: Vec3) {
        for p in &mut self.positions {
            p[0] += offset.x;
            p[1] += offset.y;
            p[2] += offset.z;
        }
    }

    pub fn build(&self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors.clone());
        mesh.insert_indices(Indices::U32(self.indices.clone()));
        mesh
    }
}
