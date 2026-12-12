//! Station and settlement geometry driven by the town plan.
use crate::{mesh::MeshBuilder, world::World};
use bevy::prelude::*;

use crate::core::lin;
use crate::town::{Station, TownPlan};
pub(super) fn build(mb: &mut MeshBuilder, world: &World, z0: f32, z1: f32) {
    let terrain = &world.terrain;

    for feature in terrain.near((z0 + z1) / 2.0) {
        let Some(plan) = feature.town.as_ref() else {
            continue;
        };
        if plan.zc < z0 - 260.0 || plan.zc > z1 + 260.0 {
            continue;
        }

        platform(mb, world, &plan.station, z0, z1);
        buildings(mb, world, &plan.station, z0, z1);
        houses(mb, world, plan, z0, z1);
        landmarks(mb, world, plan, z0, z1);
    }
}

fn platform(mb: &mut MeshBuilder, world: &World, station: &Station, z0: f32, z1: f32) {
    let stone = lin(0x8c806f);
    let dark = lin(0x2b2622);
    let platform_from = (station.zc - station.platform_len / 2.0).max(z0);
    let platform_to = (station.zc + station.platform_len / 2.0).min(z1);
    if platform_to > platform_from {
        let d = station.side * (station.platform_inner + station.platform_outer) / 2.0;
        let zc = (platform_from + platform_to) / 2.0;
        let f = world.track.frame_at(world.track.s_of_z_at(zc));
        let length = (platform_to - platform_from) / 2.0;
        mb.add_box_rot(
            Vec3::new(f.x + f.sx * d, f.y + 0.55, f.z + f.sz * d),
            Vec3::new(
                (station.platform_outer - station.platform_inner) / 2.0,
                0.55,
                length,
            ),
            Quat::from_rotation_y(f.heading),
            stone,
        );
        // canopy posts along the platform
        let mut z = platform_from + 4.0;
        while z < platform_to {
            let f = world.track.frame_at(world.track.s_of_z_at(z));
            let p = Vec3::new(f.x + f.sx * d, f.y + 1.1, f.z + f.sz * d);
            mb.add_cylinder(p + Vec3::Y * 1.5, 0.07, 1.5, Vec3::Y, 5, dark);
            z += 15.5;
        }
    }
}

fn buildings(mb: &mut MeshBuilder, world: &World, station: &Station, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let cream = lin(0xb8a98c);
    let brick = lin(0x8d5545);
    let roof = lin(0x3c3436);
    let timber = lin(0x4a3a2a);
    let building_z = station.building_z;
    if building_z > z0 && building_z < z1 {
        let x = world.track.x_at(building_z) + station.building_d;
        let ground = terrain.height(x, building_z, false);
        mb.add_box(
            Vec3::new(x, ground + 3.2, building_z),
            Vec3::new(
                station.building_length / 2.0,
                2.8,
                station.building_depth / 2.0,
            ),
            cream,
        );
        mb.add_roof(
            Vec3::new(x, ground + 6.0, building_z),
            station.building_length / 2.0 + 0.3,
            station.building_depth / 2.0 + 0.3,
            2.4,
            Quat::from_rotation_y(0.0),
            roof,
        );
        mb.add_box(
            Vec3::new(x, ground + 7.6, building_z),
            Vec3::new(0.45, 1.8, 0.45),
            brick,
        );
    }
    for (d, z, kind) in [
        (station.water_tower_d, station.water_tower_z, 0u8),
        (station.signal_box_d, station.signal_box_z, 1u8),
    ] {
        if z < z0 || z > z1 {
            continue;
        }
        let x = world.track.x_at(z) + d;
        let ground = terrain.height(x, z, false);
        if kind == 0 {
            mb.add_cylinder(Vec3::new(x, ground + 3.0, z), 0.3, 3.0, Vec3::Y, 6, timber);
            mb.add_cylinder(Vec3::new(x, ground + 6.5, z), 2.2, 2.2, Vec3::Y, 8, timber);
            mb.add_cone(Vec3::new(x, ground + 8.7, z), 2.4, 1.5, 8, roof);
        } else {
            mb.add_box(
                Vec3::new(x, ground + 1.8, z),
                Vec3::new(2.0, 1.8, 2.2),
                brick,
            );
            mb.add_roof(
                Vec3::new(x, ground + 3.6, z),
                2.3,
                2.4,
                1.2,
                Quat::IDENTITY,
                roof,
            );
        }
    }
}

fn houses(mb: &mut MeshBuilder, world: &World, plan: &TownPlan, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let cream = lin(0xb8a98c);
    let brick = lin(0x8d5545);
    let roof = lin(0x3c3436);
    let stone = lin(0x8c806f);
    for house in &plan.houses {
        if house.z < z0 || house.z > z1 {
            continue;
        }
        let x = world.track.x_at(house.z) + house.d;
        let ground = terrain.height(x, house.z, false);
        let wall = if house.variant % 3 == 0 {
            brick
        } else if house.variant % 3 == 1 {
            cream
        } else {
            stone
        };
        let w = 4.2 * house.scale;
        let l = 5.2 * house.scale;
        let h = 3.4 * house.scale;
        mb.add_box_rot(
            Vec3::new(x, ground + h / 2.0, house.z),
            Vec3::new(w, h / 2.0, l),
            Quat::from_rotation_y(house.yaw),
            wall,
        );
        mb.add_roof(
            Vec3::new(x, ground + h, house.z),
            w + 0.35,
            l + 0.35,
            2.2 * house.scale,
            Quat::from_rotation_y(house.yaw),
            roof,
        );
        mb.add_box_rot(
            Vec3::new(x + w * 0.45, ground + h + 1.8, house.z),
            Vec3::new(0.25, 0.7, 0.25),
            Quat::from_rotation_y(house.yaw),
            brick,
        );
    }
}

fn landmarks(mb: &mut MeshBuilder, world: &World, plan: &TownPlan, z0: f32, z1: f32) {
    let terrain = &world.terrain;
    let roof = lin(0x3c3436);
    let stone = lin(0x8c806f);
    let dark = lin(0x2b2622);
    if plan.church.z > z0 && plan.church.z < z1 {
        let x = world.track.x_at(plan.church.z) + plan.church.d;
        let ground = terrain.height(x, plan.church.z, false);
        mb.add_box_rot(
            Vec3::new(x, ground + 3.0, plan.church.z),
            Vec3::new(4.0, 3.0, 7.0),
            Quat::from_rotation_y(plan.church.yaw),
            stone,
        );
        mb.add_roof(
            Vec3::new(x, ground + 6.0, plan.church.z),
            4.3,
            7.3,
            2.6,
            Quat::from_rotation_y(plan.church.yaw),
            roof,
        );
        mb.add_box_rot(
            Vec3::new(x, ground + 6.0, plan.church.z + 8.0),
            Vec3::new(1.6, 6.0, 1.6),
            Quat::from_rotation_y(plan.church.yaw),
            stone,
        );
        mb.add_cone(
            Vec3::new(x, ground + 12.0, plan.church.z + 8.0),
            1.9,
            5.5,
            6,
            dark,
        );
    }
    for lamp in &plan.lamps {
        if lamp.z < z0 || lamp.z > z1 {
            continue;
        }
        let x = world.track.x_at(lamp.z) + lamp.d;
        let ground = terrain.height(x, lamp.z, false);
        mb.add_cylinder(
            Vec3::new(x, ground + 1.8, lamp.z),
            0.05,
            1.8,
            Vec3::Y,
            5,
            dark,
        );
        mb.add_box(
            Vec3::new(x, ground + 3.7, lamp.z),
            Vec3::new(0.18, 0.22, 0.18),
            lin(0xe8c98a),
        );
    }
}
