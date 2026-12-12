//! Locate spans in the natural relief, then cut the railway formation.
use super::{Feature, LineState, Terrain};
use crate::config::{FORMATION, OPENING_STRETCH, PORTAL_HALF_W, TUNNEL_COVER};
use crate::core::{lerp, saturate, smoothstep};
use crate::layout::SegmentType;
impl Terrain {
    fn scan_span(zc: f32, max_reach: f32, test: impl Fn(f32) -> bool) -> (f32, f32) {
        let mut a = zc;
        let mut b = zc;
        while a > zc - max_reach && test(a - 1.0) {
            a -= 1.0;
        }
        while b < zc + max_reach && test(b + 1.0) {
            b += 1.0;
        }
        (a, b)
    }

    fn cached_span(&self, f: &Feature, compute: impl FnOnce() -> (f32, f32)) -> (f32, f32) {
        let mut span = f.span.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = *span {
            return s;
        }
        let s = compute();
        *span = Some(s);
        s
    }

    pub fn tunnel_span(&self, f: &Feature) -> (f32, f32) {
        self.cached_span(f, || {
            let ridge = f.ridge.as_ref().expect("ridge");
            let covered = |z: f32| {
                self.natural_raw(self.track.x_at(z), z, true) - self.track.y_at(z) > TUNNEL_COVER
            };
            Self::scan_span(ridge.zt.round(), ridge.half, covered)
        })
    }

    pub fn bridge_span(&self, f: &Feature) -> (f32, f32) {
        self.cached_span(f, || {
            let gap = if f.segment.kind == SegmentType::Viaduct {
                6.0
            } else {
                2.7
            };
            let hanging =
                |z: f32| self.track.y_at(z) - self.natural_raw(self.track.x_at(z), z, true) > gap;
            let nominal = if let Some(v) = &f.valley {
                v.zv
            } else if let Some(r) = &f.river {
                r.zr
            } else {
                f.segment.zc
            };
            let mut centre = nominal.round();
            for o in 0..90 {
                if hanging(centre) {
                    break;
                }
                if hanging(centre + o as f32) {
                    centre += o as f32;
                } else if hanging(centre - o as f32) {
                    centre -= o as f32;
                }
            }
            let reach = if f.segment.kind == SegmentType::Viaduct {
                340.0
            } else {
                70.0
            };
            Self::scan_span(centre, reach, hanging)
        })
    }

    pub fn line_state_at(&self, z: f32) -> LineState {
        for f in self.near(z) {
            if f.segment.kind == SegmentType::Tunnel {
                let (a, b) = self.tunnel_span(&f);
                if z > a && z < b {
                    return LineState {
                        tunnel: true,
                        bridge: false,
                        span: Some((a, b)),
                    };
                }
            } else if matches!(f.segment.kind, SegmentType::Viaduct | SegmentType::River) {
                let (a, b) = self.bridge_span(&f);
                if z > a && z < b {
                    return LineState {
                        tunnel: false,
                        bridge: true,
                        span: Some((a, b)),
                    };
                }
            }
        }
        LineState {
            tunnel: false,
            bridge: false,
            span: None,
        }
    }

    pub fn natural(&self, x: f32, z: f32, detail: bool) -> f32 {
        let mut h = self.natural_raw(x, z, detail);
        for f in self.near(z) {
            if f.segment.kind != SegmentType::Tunnel {
                continue;
            }
            let (a, b) = self.tunnel_span(&f);
            if z < a || z > b {
                continue;
            }
            let track_y = self.track.y_at(z);
            let ad = (x - self.track.x_at(z)).abs();
            if ad < 18.0 {
                let floor =
                    track_y + TUNNEL_COVER + 0.2 - 4.0 * smoothstep(PORTAL_HALF_W + 1.0, 18.0, ad);
                h = h.max(floor);
                let face = smoothstep(14.0, 0.0, z - a).max(smoothstep(14.0, 0.0, b - z))
                    * smoothstep(15.0, PORTAL_HALF_W, ad);
                if face > 0.0 {
                    h = lerp(h, h.min(track_y + TUNNEL_COVER + 1.2), face);
                }
            }
        }
        h
    }

    pub fn perpendicular_d(&self, x: f32, z: f32) -> f32 {
        let s = self.track.slope_x_at(z);
        (x - self.track.x_at(z)) / (1.0 + s * s).sqrt()
    }

    fn near_portal(&self, z: f32) -> f32 {
        for f in self.near(z) {
            if f.segment.kind != SegmentType::Tunnel {
                continue;
            }
            let (a, b) = self.tunnel_span(&f);
            let gap = if z <= a {
                a - z
            } else if z >= b {
                z - b
            } else {
                0.0
            };
            if gap < 110.0 {
                return smoothstep(110.0, 40.0, gap);
            }
        }
        0.0
    }

    /// Final ground height including cuttings and embankments.
    pub fn height(&self, x: f32, z: f32, detail: bool) -> f32 {
        let h = self.natural(x, z, detail);
        let rough = (x - self.track.x_at(z)).abs();
        if rough > 130.0 {
            return h;
        }
        let state = self.line_state_at(z);
        if state.tunnel || state.bridge {
            return h;
        }
        let ad = self.perpendicular_d(x, z).abs();
        let formation = self.track.y_at(z) + FORMATION;
        if ad <= 3.1 {
            return formation;
        }
        let diff = h - formation;
        let rock = self.near_portal(z);
        let mut width = 4.5f32.max(if diff > 0.0 {
            diff * lerp(1.35, 0.55, rock)
        } else {
            -diff * 1.55
        });
        if diff < 0.0 && x < self.track.x_at(z) {
            let o = OPENING_STRETCH;
            let ease = smoothstep(o.z0, o.z0 + 50.0, z) * smoothstep(o.z1, o.z1 - 50.0, z);
            if ease > 0.0 {
                width = lerp(width, width.max(-diff * 6.5).max(10.0), ease);
            }
        }
        let lin01 = saturate((ad - 3.1) / width);
        let t = lerp(lin01, lin01 * lin01 * (3.0 - 2.0 * lin01), 0.55);
        lerp(formation, h, t)
    }
}
