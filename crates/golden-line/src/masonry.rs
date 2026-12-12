//! Stonework receives the sun and its cascades. Inside the bore the
//! only light comes from the two mouths, oil lamps and the engine.
mod mesh;
pub(crate) use mesh::{Finish, Section, Sight, Surface};

use crate::{
    app::{CameraRig, RenderOrigin, Ride, simulate},
    consist::{LOCO_ANCHORS, Train},
    core::smoothstep,
    tod::TimeOfDay,
};
use bevy::{
    asset::embedded_asset,
    light::NotShadowCaster,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

pub(crate) type Stone = ExtendedMaterial<StandardMaterial, Weather>;
pub(crate) type Lining = ExtendedMaterial<StandardMaterial, Bore>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct Weather {
    #[uniform(100)]
    pub light: Light,
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub sheet: Handle<Image>,
    #[texture(105)]
    #[sampler(106)]
    pub slopes: Handle<Image>,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct Bore {
    #[uniform(100)]
    pub light: Light,
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub brick: Handle<Image>,
    #[texture(105)]
    #[sampler(106)]
    pub slopes: Handle<Image>,
}

#[derive(Clone, ShaderType, Default)]
pub(crate) struct Light {
    sun: Vec4,
    colour: Vec4,
    sky: Vec4,
    hemi: Vec4,
    cab: Vec4,
    head: Vec4,
    eye: Vec4,
}

impl MaterialExtension for Weather {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/ground_vertex.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/masonry.wesl".into()
    }
}
impl MaterialExtension for Bore {
    fn vertex_shader() -> ShaderRef {
        "embedded://golden_line/ground_vertex.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/lining.wesl".into()
    }
}

#[derive(Clone, Default)]
pub(crate) struct Palette {
    pub wall: Handle<Stone>,
    pub dressed: Handle<Stone>,
    pub rock: Handle<Stone>,
    pub turf: Handle<Stone>,
    pub ivy: Handle<Stone>,
    pub straw: Handle<Stone>,
    pub brick: Handle<Lining>,
}

impl Palette {
    pub fn spawn(
        &self,
        parent: &mut ChildSpawnerCommands,
        meshes: &mut Assets<Mesh>,
        part: Section,
    ) {
        let mut entity = parent.spawn(Mesh3d(meshes.add(part.mesh)));
        if !matches!(part.sight, Sight::Always) {
            entity.insert((part.sight, NotShadowCaster));
        }
        let handle = match part.finish {
            Finish::Wall => &self.wall,
            Finish::Dressed => &self.dressed,
            Finish::Rock => &self.rock,
            Finish::Ivy => &self.ivy,
            Finish::Straw => &self.straw,
            Finish::Turf => &self.turf,
            Finish::Brick => {
                entity.insert(MeshMaterial3d(self.brick.clone()));
                return;
            }
        };
        entity.insert(MeshMaterial3d(handle.clone()));
    }
}

fn update(
    ride: Res<Ride>,
    origin: Res<RenderOrigin>,
    train: Res<Train>,
    tod: Res<TimeOfDay>,
    mut stone: ResMut<Assets<Stone>>,
    mut lining: ResMut<Assets<Lining>>,
) {
    let p = &tod.params;
    let sky = Vec3::from_array(p.fog_away).lerp(p.fog_sun.into(), 0.55) * 0.9
        + Vec3::from_array(p.sky_horizon_sun) * 0.22;
    let land = crate::ground::uniforms(p, ride.time, origin.0);
    let engine = train.vehicles[0].pose;
    let at = |point: [f64; 3]| {
        engine.transform_point(Vec3::from_array(point.map(|v| v as f32))) - Vec3::Z * origin.0
    };
    let light = Light {
        sun: land.sun_dir,
        colour: Vec3::from_array(p.sun_color).extend(p.sun_intensity),
        sky: sky.extend(land.sun_tan.x),
        hemi: land.hemi,
        cab: at(LOCO_ANCHORS.cab_glow).extend(engine.position.z - origin.0),
        head: at(LOCO_ANCHORS.headlamp).extend(p.lamps),
        eye: Vec4::new(
            smoothstep(0., 0.06, ride.in_bore),
            1.2 * (1. - 0.86 * p.lamps) / (1. + ride.dazzle),
            origin.0,
            0.,
        ),
    };
    for (_, m) in stone.iter_mut() {
        m.extension.light = light.clone();
    }
    for (_, m) in lining.iter_mut() {
        m.extension.light = light.clone();
    }
}

fn visibility(
    origin: Res<RenderOrigin>,
    camera: Query<&Transform, With<CameraRig>>,
    mut sections: Query<(&Sight, &mut Visibility)>,
) {
    let Ok(transform) = camera.single() else {
        return;
    };
    let eye = transform.translation.z + origin.0;
    for (sight, mut visibility) in &mut sections {
        let visible = match *sight {
            Sight::Always => true,
            Sight::Bank(z, out) => (-60.0..650.0).contains(&((eye - z) * out)),
            Sight::FarEnd(exit) => (1.0..700.0).contains(&(eye - exit)),
        };
        visibility.set_if_neq(if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(crate) struct MasonryPlugin;
impl Plugin for MasonryPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "masonry.wesl");
        embedded_asset!(app, "src/", "lining.wesl");
        app.add_plugins((
            MaterialPlugin::<Stone>::default(),
            MaterialPlugin::<Lining>::default(),
        ))
        .add_systems(Update, (update, visibility).after(simulate));
    }
}
