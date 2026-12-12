//! Mix the ground layers in order, then pack the weights for terrain and grass.
use super::{Biome, Field, GroundColor, Terrain};
use crate::config::OPENING_STRETCH;
use crate::core::{lerp, lin, mix3, saturate, smoothstep};
use crate::layout::SegmentType;
use crate::town::TownPlan;
use std::sync::LazyLock;

struct Palette {
    wheat_a: [f32; 3],
    wheat_b: [f32; 3],
    wheat_c: [f32; 3],
    pasture: [f32; 3],
    pasture_b: [f32; 3],
    stubble: [f32; 3],
    plough: [f32; 3],
    meadow: [f32; 3],
    beet: [f32; 3],
    beet_b: [f32; 3],
    verge: [f32; 3],
    dry: [f32; 3],
    soil: [f32; 3],
    forest: [f32; 3],
    forest_moss: [f32; 3],
    far_forest: [f32; 3],
    rock: [f32; 3],
    rock_warm: [f32; 3],
    sand: [f32; 3],
    mud: [f32; 3],
    sedge: [f32; 3],
    reed_bed: [f32; 3],
    road: [f32; 3],
    garden: [f32; 3],
    yard: [f32; 3],
    track_col: [f32; 3],
    cinder: [f32; 3],
    heath: [f32; 3],
}

// Decode the reference colours once for all vertices and ground probes.
static PALETTE: LazyLock<Palette> = LazyLock::new(|| Palette {
    wheat_a: lin(0xc49a44),
    wheat_b: lin(0xd9b862),
    wheat_c: lin(0xab8234),
    pasture: lin(0x566a26),
    pasture_b: lin(0x758032),
    stubble: lin(0xc2a268),
    plough: lin(0x5a4532),
    meadow: lin(0x817f36),
    beet: lin(0x45581f),
    beet_b: lin(0x5d6a24),
    verge: lin(0x77743a),
    dry: lin(0xa88f52),
    soil: lin(0x6f5a43),
    forest: lin(0x363018),
    forest_moss: lin(0x45431d),
    far_forest: lin(0x27321d),
    rock: lin(0x7b7065),
    rock_warm: lin(0x93806a),
    sand: lin(0x8f7b58),
    mud: lin(0x4f4330),
    sedge: lin(0x55501f),
    reed_bed: lin(0x6e5a2a),
    road: lin(0x93805f),
    garden: lin(0x6c7436),
    yard: lin(0x8a775a),
    track_col: lin(0xa08a66),
    cinder: lin(0x716452),
    heath: lin(0x6e5f3c),
});

#[derive(Default)]
struct Surface {
    color: [f32; 3],
    grass: f32,
    wheat: f32,
    forest_floor: f32,
    rock_cover: f32,
    road_cover: f32,
    cinder_cover: f32,
    shore: f32,
    rows: f32,
}

impl Terrain {
    /// Ground colour and cover weights at a point, the main input to the
    /// terrain's vertex colours.
    pub fn material_at(
        &self,
        x: f32,
        z: f32,
        h: f32,
        ny: f32,
        d: f32,
        biome: Biome,
    ) -> GroundColor {
        let ad = d.abs();
        let slope = (1.0 - ny * ny).max(0.0).sqrt() / ny.max(0.05);
        let n1 = self.noise.noise2(x / 37.0, z / 37.0);
        let n2 = self.noise.noise2(x / 9.5 + 40.0, z / 9.5);
        let fld = self.field_at(x, z);
        let kind = if biome.viaduct > 0.35 && (fld.kind == 3 || fld.kind == 2) {
            if fld.kind == 3 { 4 } else { 1 }
        } else {
            fld.kind
        };
        let far_open = smoothstep(900.0, 600.0, ad);
        let mut line_d = ad;
        if ad < 20.0 {
            let state = self.line_state_at(z);
            if state.tunnel || state.bridge {
                line_d = 100.0;
            }
        }

        let mut surface = Surface::field(&PALETTE, fld, kind);
        surface.margins(&PALETTE, fld, far_open, biome, slope, n1);
        surface.verge(&PALETTE, z, d, line_d, n1, n2);
        let forest_w = self.forest_at(x, z, h, slope, d, biome);
        surface.forest(&PALETTE, forest_w, line_d, ad, n2);
        let rocky = smoothstep(0.62, 0.95, slope + 0.1 * n1)
            .max(smoothstep(185.0, 235.0, h - self.track.y_at(z) + 30.0 * n1) * 0.9);
        if rocky > 0.0 {
            surface.rock(
                &PALETTE,
                rocky,
                saturate(0.5 + self.noise.noise2(x / 21.0, h / 6.0)),
            );
        }
        self.town_surface(&mut surface, x, z, d);
        if let Some(level) = self.water_level_at(x, z) {
            let wet = smoothstep(level + 1.9, level + 0.35, h);
            if wet > 0.0 {
                let sand = smoothstep(0.35, 0.7, self.noise.noise2(x / 53.0 + 7.0, z / 53.0)) * 0.5;
                surface.wetland(
                    &PALETTE,
                    wet,
                    n2,
                    sand,
                    smoothstep(level + 0.12, level - 1.6, h),
                );
            }
        }
        surface.cinders(&PALETTE, line_d, n2);
        // Patchy sun-bleached and damp areas keep big surfaces from reading as one flat tone.
        let shade = 1.0 + 0.13 * n1 + 0.07 * n2 + 0.08 * self.noise.noise2(x / 170.0, z / 170.0);

        surface.finish(shade, fld)
    }

    fn town_surface(&self, surface: &mut Surface, x: f32, z: f32, d: f32) {
        for feature in self.near(z) {
            if feature.segment.kind != SegmentType::Town {
                continue;
            }
            let Some(plan) = &feature.town else {
                return;
            };
            let k = smoothstep(260.0, 190.0, (z - plan.zc).abs())
                * smoothstep(190.0, 135.0, (x - self.track.x_at(z)).abs());
            if k > 0.0 {
                let yard = smoothstep(-0.15, 0.35, self.noise.noise2(x / 14.0, z / 14.0));
                surface.town(&PALETTE, plan, z, d, k, yard);
                return;
            }
        }
    }
}

impl Surface {
    fn field(palette: &Palette, fld: Field, kind: u8) -> Self {
        // Stubble shows its rows plainly, plough furrows nearly as much, standing wheat only faintly.
        let rows = match kind {
            2 => 1.0,
            3 => 0.9,
            0 => 0.3,
            5 => 0.55,
            _ => 0.0,
        };

        let (mut grass, mut wheat) = (0.0, 0.0);
        let color = match kind {
            0 => {
                let t = (fld.tint - 0.5).abs() * 1.6;
                wheat = 1.0;
                mix3(
                    palette.wheat_a,
                    if fld.tint > 0.5 {
                        palette.wheat_b
                    } else {
                        palette.wheat_c
                    },
                    t,
                )
            }
            1 => {
                grass = 1.0;
                mix3(palette.pasture, palette.pasture_b, fld.tint)
            }
            2 => {
                wheat = 0.25;
                grass = 0.25;
                mix3(palette.stubble, palette.dry, fld.tint * 0.6)
            }
            3 => mix3(palette.plough, palette.soil, fld.tint * 0.7),
            5 => {
                grass = 1.0;
                mix3(palette.beet, palette.beet_b, fld.tint)
            }
            _ => {
                grass = 0.9;
                mix3(palette.meadow, palette.dry, fld.tint)
            }
        };

        Self {
            color,
            rows,
            grass,
            wheat,
            ..Self::default()
        }
    }

    fn margins(
        &mut self,
        palette: &Palette,
        fld: Field,
        far_open: f32,
        biome: Biome,
        slope: f32,
        n1: f32,
    ) {
        // Field margins and cart tracks.
        let margin = smoothstep(3.4, 1.4, fld.edge) * far_open;
        if margin > 0.0 {
            self.rows *= 1.0 - margin;
            let edge_col = if fld.track {
                palette.track_col
            } else {
                palette.verge
            };
            self.color = mix3(self.color, edge_col, margin);
            self.wheat *= 1.0 - margin;
            self.grass = lerp(self.grass, if fld.track { 0.0 } else { 1.0 }, margin);
            if fld.track {
                self.road_cover = margin * 0.8;
            }
        }

        // Outside the farmed belt the country turns to rough grass and heath.
        let wild = (1.0 - far_open)
            .max(smoothstep(0.16, 0.3, slope))
            .max(biome.tunnel)
            .max(biome.viaduct * smoothstep(0.1, 0.2, slope));
        if wild > 0.0 {
            let tmp = mix3(palette.meadow, palette.heath, saturate(0.5 + n1));
            self.color = mix3(self.color, tmp, wild);
            self.wheat *= 1.0 - wild;
            self.grass = lerp(self.grass, 0.8, wild);
            self.rows *= 1.0 - wild;
        }
    }

    fn verge(&mut self, palette: &Palette, z: f32, d: f32, line_d: f32, n1: f32, n2: f32) {
        let opening = z > OPENING_STRETCH.z0 && z < OPENING_STRETCH.z1;
        let verge_w = if opening {
            if d < 0.0 {
                smoothstep(5.5 + n1 * 0.7, 4.5, line_d)
            } else {
                smoothstep(11.0 + n1 * 2.0, 8.0, line_d)
            }
        } else {
            smoothstep(10.0 + n1 * 3.5, 6.0, line_d)
        };
        if verge_w > 0.0 {
            let tmp = mix3(palette.verge, palette.dry, saturate(0.55 + n2 * 0.8));
            self.color = mix3(self.color, tmp, verge_w);
            self.wheat *= 1.0 - verge_w;
            self.grass = lerp(self.grass, 1.0, verge_w);
            self.road_cover *= 1.0 - verge_w;
            self.rows *= 1.0 - verge_w;
        }
    }

    fn forest(&mut self, palette: &Palette, forest_w: f32, line_d: f32, ad: f32, n2: f32) {
        if forest_w > 0.05 {
            let k = smoothstep(0.15, 0.6, forest_w) * smoothstep(7.0, 11.0, line_d);
            let mut tmp = mix3(palette.forest, palette.forest_moss, saturate(0.5 + n2));
            // Distant woodland is painted as canopy, because the individual trees thin out.
            tmp = mix3(tmp, palette.far_forest, smoothstep(350.0, 800.0, ad));
            self.color = mix3(self.color, tmp, k);
            self.forest_floor = k;
            self.wheat *= 1.0 - k;
            self.grass *= 1.0 - k * 0.65;
            self.rows *= 1.0 - k;
        }
    }

    fn rock(&mut self, palette: &Palette, rocky: f32, warmth: f32) {
        let tmp = mix3(palette.rock, palette.rock_warm, warmth);
        self.color = mix3(self.color, tmp, rocky);
        self.rock_cover = rocky;
        self.grass *= 1.0 - rocky;
        self.wheat *= 1.0 - rocky;
        self.forest_floor *= 1.0 - rocky * 0.7;
        self.rows *= 1.0 - rocky;
    }

    fn town(&mut self, palette: &Palette, plan: &TownPlan, z: f32, d: f32, k: f32, yard: f32) {
        let tmp = mix3(palette.garden, palette.yard, yard);
        self.color = mix3(self.color, tmp, k);
        self.wheat *= 1.0 - k;
        self.forest_floor *= 1.0 - k;
        self.grass = lerp(self.grass, 0.7, k);
        self.rows *= 1.0 - k;
        let mut road_in = 0.0f32;
        for s in &plan.streets {
            if z > s.z0 && z < s.z1 {
                road_in = road_in.max(smoothstep(
                    s.width / 2.0 + 0.9,
                    s.width / 2.0 - 0.3,
                    (d - s.d).abs(),
                ));
            }
        }
        for l in &plan.lanes {
            if d > l.d0.min(l.d1) && d < l.d0.max(l.d1) {
                road_in = road_in.max(smoothstep(
                    l.width / 2.0 + 0.9,
                    l.width / 2.0 - 0.3,
                    (z - l.z).abs(),
                ));
            }
        }
        if road_in > 0.0 {
            self.color = mix3(self.color, palette.road, road_in);
            self.road_cover = self.road_cover.max(road_in);
            self.grass *= 1.0 - road_in;
        }
    }

    fn wetland(&mut self, palette: &Palette, wet: f32, n2: f32, sand: f32, mud: f32) {
        let mut tmp = mix3(palette.sedge, palette.reed_bed, saturate(0.5 + n2 * 1.4));
        tmp = mix3(tmp, palette.sand, sand);
        tmp = mix3(tmp, palette.mud, mud);
        self.color = mix3(self.color, tmp, wet);
        self.shore = wet;
        self.grass *= 1.0 - wet;
        self.wheat *= 1.0 - wet;
        self.forest_floor *= 1.0 - wet;
        self.rows *= 1.0 - wet;
    }

    fn cinders(&mut self, palette: &Palette, line_d: f32, n2: f32) {
        // Cinders and spilled ballast right beside the track.
        let cinder_w = smoothstep(4.7, 3.25, line_d + n2 * 0.75);
        if cinder_w > 0.0 {
            self.color = mix3(self.color, palette.cinder, cinder_w);
            self.cinder_cover = cinder_w;
            self.grass *= 1.0 - cinder_w;
            self.wheat *= 1.0 - cinder_w;
            self.rows *= 1.0 - cinder_w;
        }
    }

    fn finish(self, shade: f32, fld: Field) -> GroundColor {
        // The headland: round the edge of a field the drill has turned and run the other way.
        let direction = if fld.id > 0 || fld.id < -3 {
            if fld.edge < 10.0 {
                1.0 - fld.row
            } else {
                fld.row
            }
        } else {
            fld.row
        };
        GroundColor {
            color: [
                self.color[0] * shade,
                self.color[1] * shade,
                self.color[2] * shade,
            ],
            weights: [self.grass, self.wheat, self.forest_floor, self.rock_cover],
            extra: [self.cinder_cover, self.shore, self.road_cover],
            field: [self.rows, direction],
        }
    }
}
