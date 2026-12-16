//! Deterministic town plan, ported from `src/world/town.js`.
//!
//! Coordinates are `(d, z)`: `d` is the lateral offset from the line and
//! `x = X(z) + d`. Pure data, shared by terrain, planting and structures.

use crate::core::{Rng, hash32};
use crate::layout::Segment;

pub const HOUSE_VARIANTS: usize = 6;

#[derive(Clone, Debug)]
pub struct House {
    pub d: f32,
    pub z: f32,
    pub radius: f32,
    pub variant: usize,
    pub yaw: f32,
    pub scale: f32,
}

#[derive(Clone, Debug)]
pub struct Street {
    pub d: f32,
    pub z0: f32,
    pub z1: f32,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub struct Lane {
    pub z: f32,
    pub d0: f32,
    pub d1: f32,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub struct Lamp {
    pub d: f32,
    pub z: f32,
}

#[derive(Clone, Debug)]
pub struct Station {
    pub side: f32,
    /// World `z` of the station's centre.
    pub zc: f32,
    pub platform_len: f32,
    pub platform_inner: f32,
    pub platform_outer: f32,
    pub building_d: f32,
    pub building_z: f32,
    pub building_length: f32,
    pub building_depth: f32,
    pub water_tower_d: f32,
    pub water_tower_z: f32,
    pub signal_box_d: f32,
    pub signal_box_z: f32,
    pub crossing_z: f32,
}

#[derive(Clone, Debug)]
pub struct Church {
    pub d: f32,
    pub z: f32,
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub struct TownPlan {
    pub name: String,
    /// World `z` of the town's centre.
    pub zc: f32,
    pub station: Station,
    pub streets: Vec<Street>,
    pub lanes: Vec<Lane>,
    pub church: Church,
    pub houses: Vec<House>,
    pub lamps: Vec<Lamp>,
}

pub fn plan_town(seg: &Segment) -> TownPlan {
    let town = seg.town.clone().expect("town segment");
    let mut r = Rng::new(hash32(seg.seed as i32, 99, 0));
    let zc = town.z;
    let side = seg.side;
    let station = Station {
        side,
        zc,
        platform_len: 92.0,
        platform_inner: 2.35,
        platform_outer: 7.6,
        building_d: side * 12.4,
        building_z: zc - 6.0,
        building_length: 24.0,
        building_depth: 7.5,
        water_tower_d: -side * 8.5,
        water_tower_z: zc + 58.0,
        signal_box_d: -side * 7.2,
        signal_box_z: zc - 66.0,
        crossing_z: zc + 118.0,
    };
    let streets = vec![
        Street {
            d: side * 30.0,
            z0: zc - 170.0,
            z1: zc + 170.0,
            width: 6.5,
        },
        Street {
            d: side * 68.0,
            z0: zc - 130.0,
            z1: zc + 120.0,
            width: 5.5,
        },
        Street {
            d: -side * 34.0,
            z0: zc - 90.0,
            z1: zc + 130.0,
            width: 4.5,
        },
    ];
    let lanes = vec![
        Lane {
            z: station.crossing_z,
            d0: -side * 90.0,
            d1: side * 120.0,
            width: 5.0,
        },
        Lane {
            z: zc - 74.0,
            d0: side * 22.0,
            d1: side * 110.0,
            width: 4.5,
        },
    ];
    let church = Church {
        d: side * (94.0 + r.range(-6.0, 8.0)),
        z: zc + r.range(-52.0, 24.0),
        yaw: r.range(-0.2, 0.2),
    };

    let mut houses: Vec<House> = Vec::new();
    for s in &streets {
        let mut z = s.z0 + 6.0;
        while z < s.z1 {
            for face in [-1.0f32, 1.0] {
                if !r.chance(0.82) {
                    continue;
                }
                let variant = r.int(0, HOUSE_VARIANTS as i32 - 1) as usize;
                let radius = if variant >= 4 { 7.2 } else { 5.6 };
                let d = s.d + face * (s.width / 2.0 + r.range(5.2, 8.2));
                let hz = z + r.range(-2.0, 2.0);
                if clash(&station, &streets, &lanes, &church, &houses, d, hz, radius) {
                    continue;
                }
                houses.push(House {
                    d,
                    z: hz,
                    radius,
                    variant,
                    yaw: (if face > 0.0 {
                        -std::f32::consts::FRAC_PI_2
                    } else {
                        std::f32::consts::FRAC_PI_2
                    }) + r.range(-0.08, 0.08),
                    scale: r.range(0.9, 1.12),
                });
            }
            z += r.range(11.0, 16.0);
        }
    }
    for _ in 0..40 {
        let d = (if r.chance(0.75) { side } else { -side }) * r.range(40.0, 165.0);
        let z = zc + r.range(-210.0, 210.0);
        let variant = r.int(0, HOUSE_VARIANTS as i32 - 1) as usize;
        let radius = 7.0;
        if clash(&station, &streets, &lanes, &church, &houses, d, z, radius) {
            continue;
        }
        houses.push(House {
            d,
            z,
            radius,
            variant,
            yaw: r.range(0.0, std::f32::consts::TAU),
            scale: r.range(0.85, 1.05),
        });
    }

    let mut lamps = Vec::new();
    let mut z = zc - station.platform_len / 2.0 + 8.0;
    while z <= zc + station.platform_len / 2.0 - 6.0 {
        lamps.push(Lamp { d: side * 6.4, z });
        z += 15.5;
    }
    for s in &streets {
        let mut z = s.z0 + 10.0;
        while z < s.z1 {
            lamps.push(Lamp {
                d: s.d + s.width / 2.0 + 0.6,
                z: z + r.range(-3.0, 3.0),
            });
            z += 34.0;
        }
    }

    TownPlan {
        name: town.name,
        zc,
        station,
        streets,
        lanes,
        church,
        houses,
        lamps,
    }
}

#[allow(clippy::too_many_arguments)]
fn clash(
    station: &Station,
    streets: &[Street],
    lanes: &[Lane],
    church: &Church,
    houses: &[House],
    d: f32,
    z: f32,
    rad: f32,
) -> bool {
    if (d - station.building_d).abs() < 14.0 && (z - station.building_z).abs() < 24.0 {
        return true;
    }
    if ((d - church.d).powi(2) + (z - church.z).powi(2)).sqrt() < rad + 17.0 {
        return true;
    }
    for l in lanes {
        if (z - l.z).abs() < l.width / 2.0 + rad * 0.8 && d * l.d1.signum() > -90.0 {
            return true;
        }
    }
    for s in streets {
        if (d - s.d).abs() < s.width / 2.0 + 3.2 && z > s.z0 - 4.0 && z < s.z1 + 4.0 {
            return true;
        }
    }
    for h in houses {
        if ((d - h.d).powi(2) + (z - h.z).powi(2)).sqrt() < rad + h.radius + 1.2 {
            return true;
        }
    }
    d.abs() < 14.0
}
