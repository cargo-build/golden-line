//! Build the masonry along the track's arc rather than a straight chord.
use crate::{
    core::{hash_float, lin},
    mesh::MeshBuilder,
    world::World,
};
use bevy::prelude::*;

const HALF_WIDTH: f32 = 3.55;
const PIER_THICKNESS: f32 = 3.5;
const DECK_BOTTOM: f32 = -1.35;
const PARAPET: f32 = 0.85;

struct Viaduct<'a> {
    world: &'a World,
    stone: [f32; 3],
    dark: [f32; 3],
    soot: [f32; 3],
    radius: f32,
}

pub(super) fn build(
    mb: &mut MeshBuilder,
    world: &World,
    a: f32,
    b: f32,
    z0: f32,
    z1: f32,
    valley_level: f32,
) {
    let track = &world.track;
    let s_a = track.s_of_z_at(a);
    let s_b = track.s_of_z_at(b);
    let length = s_b - s_a;
    let bays = ((length / 21.4).round() as usize).max(3);
    let bay = length / bays as f32;

    let bridge = Viaduct {
        world,
        stone: lin(0xd8c6a8),
        dark: lin(0xa08d74),
        soot: lin(0x746452),
        radius: (bay - PIER_THICKNESS) * 0.5,
    };
    for i in 0..=bays {
        let s = s_a + i as f32 * bay;
        let z = track.frame_at(s).z;
        if (z0 - 30.0..=z1 + 30.0).contains(&z) {
            bridge.pier(mb, i, s, valley_level);
        }
    }
    for i in 0..bays {
        let start = s_a + i as f32 * bay;
        let end = start + bay;
        let mid = track.frame_at((start + end) * 0.5);
        if (z0 - 60.0..=z1 + 60.0).contains(&mid.z) {
            bridge.arch(mb, start, end);
        }
    }
    bridge.deck(mb, a.max(z0 - 20.0), b.min(z1 + 20.0));
    bridge.abutments(mb, s_a, s_b, z0, z1);
}

impl Viaduct<'_> {
    fn point(&self, s: f32, d: f32, y: f32) -> Vec3 {
        let f = self.world.track.frame_at(s);
        Vec3::new(f.x + f.sx * d, y, f.z + f.sz * d)
    }

    fn pier(&self, mb: &mut MeshBuilder, i: usize, s: f32, valley_level: f32) {
        let terrain = &self.world.terrain;
        let f = self.world.track.frame_at(s);
        let z = f.z;
        let deck = f.y;
        let spring = deck - 2.55 - self.radius;
        let ground = terrain
            .height(f.x - f.sx * HALF_WIDTH, z, false)
            .min(terrain.height(f.x + f.sx * HALF_WIDTH, z, false))
            .min(terrain.height(f.x, z, false));
        let bottom = (ground - 2.2).min(spring - 2.5);
        if spring <= bottom {
            return;
        }
        let batter = (spring - bottom) / 25.0;
        // Every fifth pier is a buttress pier, broader and stepped, carried
        // up past the parapet into a refuge.
        let king = i % 5 == 2;
        let broad = if king { 1.42 } else { 1.0 };
        let half_s = (PIER_THICKNESS * 0.5 + batter) * broad;
        let half_d = HALF_WIDTH + batter * 1.1 + if king { 0.35 } else { 0.0 };
        let top_half_s = PIER_THICKNESS * 0.5 * broad;
        let top_half_d = HALF_WIDTH + 0.1 + if king { 0.3 } else { 0.0 };
        let top = spring;
        let tone = 0.88 + hash_float(i as i32, 3, 71) * 0.22;
        let color = [
            self.dark[0] * tone,
            self.dark[1] * tone,
            self.dark[2] * tone,
        ];
        // Four tapered corner posts make a battered shaft without a new mesh primitive.
        let p = |sgn_s: f32, sgn_d: f32, y: f32, half_s: f32, half_d: f32| {
            let g = self.world.track.frame_at(s + sgn_s * half_s);
            Vec3::new(g.x + g.sx * sgn_d * half_d, y, g.z + g.sz * sgn_d * half_d)
        };
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        for k in 0..4 {
            let (s0, d0) = corners[k];
            let (s1, d1) = corners[(k + 1) % 4];
            let a0 = p(s0, d0, bottom, half_s, half_d);
            let a1 = p(s1, d1, bottom, half_s, half_d);
            let b0 = p(s0, d0, top, top_half_s, top_half_d);
            let b1 = p(s1, d1, top, top_half_s, top_half_d);
            mb.quad(a0, a1, b1, b0, color);
        }

        self.pilasters(mb, s, [bottom, top], [half_d, top_half_d], king, color);
        if ground < valley_level + 6.0 {
            self.cutwaters(mb, s, bottom, spring, top_half_d, top_half_s);
        }
        // Impost course where the arch springs from the pier.
        mb.add_box_rot(
            self.point(s, 0.0, spring - 0.18),
            Vec3::new(top_half_d + 0.22, 0.20, top_half_s + 0.22),
            Quat::from_rotation_y(f.heading),
            self.dark,
        );

        // The king pier carries a refuge bay through the parapet.
        if king {
            let heading = f.heading;
            for side in [-1.0f32, 1.0] {
                let centre = self.point(s, side * (HALF_WIDTH + 0.92), PARAPET + 0.20);
                mb.add_box_rot(
                    centre,
                    Vec3::new(0.45, 0.60, 1.10),
                    Quat::from_rotation_y(heading),
                    self.stone,
                );
                let inset = [
                    self.point(s - 0.68, side * (HALF_WIDTH + 1.38), PARAPET - 0.22),
                    self.point(s + 0.68, side * (HALF_WIDTH + 1.38), PARAPET - 0.22),
                    self.point(s + 0.68, side * (HALF_WIDTH + 1.38), PARAPET + 0.58),
                    self.point(s - 0.68, side * (HALF_WIDTH + 1.38), PARAPET + 0.58),
                ];
                mb.quad(inset[0], inset[1], inset[2], inset[3], self.soot);
            }
        }
    }

    fn pilasters(
        &self,
        mb: &mut MeshBuilder,
        s: f32,
        [bottom, top]: [f32; 2],
        [half_d, top_half_d]: [f32; 2],
        king: bool,
        color: [f32; 3],
    ) {
        // Pilaster strips up both river faces give the shaft its vertical grain.
        for side in [-1.0f32, 1.0] {
            let strip = if king { 0.95 } else { 0.55 };
            let proud = if king { 0.34 } else { 0.17 };
            let db = side * (half_d + proud);
            let dt = side * (top_half_d + proud * 0.7);
            let fb = side * half_d;
            let ft = side * top_half_d;
            let sb = s - strip * 0.5;
            let se = s + strip * 0.5;
            let stb = s - strip * 0.4;
            let ste = s + strip * 0.4;
            mb.quad(
                self.point(sb, db, bottom),
                self.point(se, db, bottom),
                self.point(ste, dt, top),
                self.point(stb, dt, top),
                color,
            );
            mb.quad(
                self.point(sb, fb, bottom),
                self.point(sb, db, bottom),
                self.point(stb, dt, top),
                self.point(stb, ft, top),
                color,
            );
            mb.quad(
                self.point(se, db, bottom),
                self.point(se, fb, bottom),
                self.point(ste, ft, top),
                self.point(ste, dt, top),
                color,
            );
            mb.quad(
                self.point(stb, dt, top),
                self.point(ste, dt, top),
                self.point(ste, ft, top),
                self.point(stb, ft, top),
                self.dark,
            );
        }
    }

    fn cutwaters(
        &self,
        mb: &mut MeshBuilder,
        s: f32,
        bottom: f32,
        spring: f32,
        top_half_d: f32,
        top_half_s: f32,
    ) {
        let y_top = spring - 0.45;
        if y_top > bottom {
            for side in [-1.0f32, 1.0] {
                let face = side * top_half_d;
                let nose = side * (top_half_d + 1.65);
                let left = s - top_half_s;
                let right = s + top_half_s;
                mb.quad(
                    self.point(left, face, bottom),
                    self.point(s, nose, bottom),
                    self.point(s, nose, y_top),
                    self.point(left, face, y_top),
                    self.stone,
                );
                mb.quad(
                    self.point(s, nose, bottom),
                    self.point(right, face, bottom),
                    self.point(right, face, y_top),
                    self.point(s, nose, y_top),
                    self.stone,
                );
                mb.triangle(
                    self.point(left, face, y_top),
                    self.point(right, face, y_top),
                    self.point(s, nose, y_top),
                    self.stone,
                );
            }
        }
    }

    fn arch(&self, mb: &mut MeshBuilder, s0: f32, s1: f32) {
        let mid_s = (s0 + s1) * 0.5;
        let deck = self.world.track.frame_at(mid_s).y;
        let crown = deck - 2.55;
        let spring = crown - self.radius;
        let steps = 26;
        let mut prev: Option<[(Vec3, Vec3, Vec3, Vec3); 4]> = None;
        for k in 0..=steps {
            let u = k as f32 / steps as f32;
            let s = s0 + (s1 - s0) * u;
            let f = self.world.track.frame_at(s);
            let ds = s - mid_s;
            let arch = spring + (self.radius * self.radius - ds * ds).max(0.0).sqrt();
            let top = f.y + DECK_BOTTOM + 0.05;
            let arch = arch.min(top);
            let side = |d: f32, y: f32| Vec3::new(f.x + f.sx * d, y, f.z + f.sz * d);
            let entry = [
                (
                    side(-HALF_WIDTH, arch),
                    side(-HALF_WIDTH, top),
                    side(HALF_WIDTH, top),
                    side(HALF_WIDTH, arch),
                ),
                (
                    side(-HALF_WIDTH - 0.12, arch),
                    side(-HALF_WIDTH - 0.12, arch + 0.42),
                    side(-HALF_WIDTH, arch + 0.42),
                    side(-HALF_WIDTH, arch),
                ),
                (
                    side(HALF_WIDTH, arch),
                    side(HALF_WIDTH, arch + 0.42),
                    side(HALF_WIDTH + 0.12, arch + 0.42),
                    side(HALF_WIDTH + 0.12, arch),
                ),
                (
                    side(-HALF_WIDTH, arch - 0.06),
                    side(HALF_WIDTH, arch - 0.06),
                    side(HALF_WIDTH, arch),
                    side(-HALF_WIDTH, arch),
                ),
            ];
            if let Some(q) = prev {
                // Outer spandrel faces (the wall above the arch opening).
                mb.quad(q[0].0, q[0].1, entry[0].1, entry[0].0, self.stone);
                mb.quad(q[0].3, entry[0].3, entry[0].2, q[0].2, self.stone);
                // Voussoir rings: a proud band around the opening on each face.
                mb.quad(q[1].0, q[1].1, entry[1].1, entry[1].0, self.dark);
                mb.quad(q[1].3, entry[1].3, entry[1].2, q[1].2, self.dark);
                mb.quad(q[2].0, q[2].1, entry[2].1, entry[2].0, self.dark);
                mb.quad(q[2].3, entry[2].3, entry[2].2, q[2].2, self.dark);
                // Soffit under the arch.
                mb.quad(q[3].0, q[3].1, entry[3].1, entry[3].0, self.soot);
            }
            prev = Some(entry);
        }
    }

    fn deck(&self, mb: &mut MeshBuilder, from: f32, to: f32) {
        let track = &self.world.track;
        let step = 6.0;
        let mut z = from;
        while z < to {
            let zb = (z + step).min(to);
            let fa = self.world.track.frame_at(track.s_of_z_at(z));
            let fb = self.world.track.frame_at(track.s_of_z_at(zb));
            let pa = |d: f32, y: f32| Vec3::new(fa.x + fa.sx * d, fa.y + y, fa.z + fa.sz * d);
            let pb = |d: f32, y: f32| Vec3::new(fb.x + fb.sx * d, fb.y + y, fb.z + fb.sz * d);
            let top = DECK_BOTTOM + 0.05;
            // deck underside and outer faces
            mb.quad(
                pa(-HALF_WIDTH, top),
                pa(HALF_WIDTH, top),
                pb(HALF_WIDTH, top),
                pb(-HALF_WIDTH, top),
                self.dark,
            );
            for side in [-1.0f32, 1.0] {
                mb.quad(
                    pa(side * HALF_WIDTH, top),
                    pa(side * HALF_WIDTH, top - 0.55),
                    pb(side * HALF_WIDTH, top - 0.55),
                    pb(side * HALF_WIDTH, top),
                    self.stone,
                );
                mb.quad(
                    pa(side * (HALF_WIDTH + 0.35), -0.25),
                    pa(side * (HALF_WIDTH + 0.35), PARAPET),
                    pb(side * (HALF_WIDTH + 0.35), PARAPET),
                    pb(side * (HALF_WIDTH + 0.35), -0.25),
                    self.stone,
                );
                mb.quad(
                    pa(side * HALF_WIDTH, PARAPET),
                    pa(side * (HALF_WIDTH + 0.35), PARAPET),
                    pb(side * (HALF_WIDTH + 0.35), PARAPET),
                    pb(side * HALF_WIDTH, PARAPET),
                    self.dark,
                );
                // Corbelled course under the PARAPET, then its individual blocks.
                let course_out = side * (HALF_WIDTH + 0.58);
                mb.quad(
                    pa(side * HALF_WIDTH, PARAPET - 0.34),
                    pa(course_out, PARAPET - 0.34),
                    pb(course_out, PARAPET - 0.34),
                    pb(side * HALF_WIDTH, PARAPET - 0.34),
                    self.dark,
                );
                mb.quad(
                    pa(course_out, PARAPET - 0.34),
                    pa(course_out, PARAPET - 0.04),
                    pb(course_out, PARAPET - 0.04),
                    pb(course_out, PARAPET - 0.34),
                    self.stone,
                );
                mb.quad(
                    pa(side * HALF_WIDTH, PARAPET - 0.04),
                    pa(course_out, PARAPET - 0.04),
                    pb(course_out, PARAPET - 0.04),
                    pb(side * HALF_WIDTH, PARAPET - 0.04),
                    self.dark,
                );
                let corbels = 4;
                for k in 0..corbels {
                    let zc = z + (k as f32 + 0.5) * (zb - z) / corbels as f32;
                    let fc = self.world.track.frame_at(track.s_of_z_at(zc));
                    let centre = Vec3::new(
                        fc.x + fc.sx * side * (HALF_WIDTH + 0.42),
                        fc.y + PARAPET - 0.42,
                        fc.z + fc.sz * side * (HALF_WIDTH + 0.42),
                    );
                    mb.add_box_rot(
                        centre,
                        Vec3::new(0.26, 0.28, 0.22),
                        Quat::from_rotation_y(fc.heading),
                        self.dark,
                    );
                }
            }
            z = zb;
        }
    }

    fn abutments(&self, mb: &mut MeshBuilder, s_a: f32, s_b: f32, z0: f32, z1: f32) {
        let terrain = &self.world.terrain;
        for (end_s, dir) in [(s_a, -1.0f32), (s_b, 1.0)] {
            let f = self.world.track.frame_at(end_s + dir * 2.0);
            if f.z < z0 - 30.0 || f.z > z1 + 30.0 {
                continue;
            }
            let ground = terrain.height(f.x, f.z, false) - 1.5;
            let top = f.y - 0.35;
            if top > ground {
                mb.add_box_rot(
                    Vec3::new(f.x, (ground + top) * 0.5, f.z),
                    Vec3::new(HALF_WIDTH + 0.9, (top - ground) * 0.5, 3.0),
                    Quat::from_rotation_y(f.heading),
                    self.stone,
                );
            }
        }
    }
}
