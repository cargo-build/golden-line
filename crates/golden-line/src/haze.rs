//! Aerial perspective, a port of the reference's scene fog. The air between
//! the lens and every pixel of the depth buffer veils scene-linear light in
//! the colour of the sky behind it, before bloom and the film curve, so
//! distant land dissolves into the horizon and the valleys fill with mist.
//! It reads depth, so it is a view node rather than a fullscreen material.

use bevy::app::App;
use bevy::asset::{AssetServer, embedded_asset};
use bevy::core_pipeline::schedule::Core3dSystems;
use bevy::core_pipeline::{Core3d, FullscreenShader};
use bevy::ecs::component::Component;
use bevy::ecs::error::BevyError;
use bevy::ecs::query::With;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Query, Res, ResMut};
use bevy::post_process::bloom;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, Operations,
    PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    ShaderType, Specializer, SpecializerKey, TextureFormat, TextureSampleType, TextureView,
    TextureViewId, Variants,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::ShaderRef;

use crate::app::{CameraRig, RenderOrigin, WorldRes};
use crate::consist::Train;
use crate::core::lerp;
use crate::tod::TimeOfDay;

#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(bevy::render::RenderApp)]
pub struct Haze {
    /// The lens in true world space: position and the near plane.
    pub eye: Vec4,
    /// Camera axes; `w` is the tangent of the half field of view.
    pub right: Vec4,
    pub up: Vec4,
    /// `w`: how much air the shot sees, 1 in the open and thin in a bore.
    pub forward: Vec4,
    /// Toward the true sun; `w`: glow strength.
    pub sun: Vec4,
    /// The glow colour.
    pub glow: Vec4,
    /// Air toward the sun; `w`: its density per metre.
    pub fog_sun: Vec4,
    /// Air away from the sun; `w`: valley mist density.
    pub fog_away: Vec4,
    /// `x`: the height the valley mist pools above, `y`: its falloff.
    pub valley: Vec4,
    /// Nearest pair of portal centres, spring and radius, in world space.
    pub entrance: Vec4,
    pub exit: Vec4,
}

fn openings(world: &crate::world::World, eye_z: f32) -> [Vec4; 2] {
    let nearest = world
        .terrain
        .near(eye_z)
        .into_iter()
        .filter(|f| f.segment.kind == crate::layout::SegmentType::Tunnel)
        .map(|f| world.terrain.tunnel_span(&f))
        .min_by(|&(a, b), &(c, d)| {
            let gap = |lo: f32, hi: f32| (lo - eye_z).max(eye_z - hi).max(0.0);
            gap(a, b).total_cmp(&gap(c, d))
        });
    let Some((a, b)) = nearest else {
        return [Vec4::ZERO; 2];
    };
    [a, b].map(|z| {
        Vec4::new(
            world.track.x_at(z),
            world.track.y_at(z) + crate::config::TUNNEL_SPRING,
            z,
            crate::config::TUNNEL_HALF_W,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn update(
    time: Res<Time>,
    tod: Res<TimeOfDay>,
    ride: Res<crate::app::Ride>,
    world: Res<WorldRes>,
    train: Res<Train>,
    origin: Res<RenderOrigin>,
    camera: Query<(&Transform, &Projection, &Camera), With<CameraRig>>,
    mut mist: ResMut<Mist>,
    mut hazes: Query<&mut Haze, With<CameraRig>>,
) {
    let Ok(((transform, projection, camera), mut haze)) = camera
        .single()
        .and_then(|camera| hazes.single_mut().map(|haze| (camera, haze)))
    else {
        return;
    };
    let Projection::Perspective(lens) = projection else {
        return;
    };
    // The mist pools about a valley floor below the line, following it slowly.
    let floor = world.0.track.y_at(train.vehicles[0].pose.position.z) - 33.0;
    let valley_base = match mist.valley_base {
        None => floor,
        Some(base) => lerp(base, floor, 1.0 - (-time.delta_secs() * 0.4).exp()),
    };
    mist.valley_base = Some(valley_base);

    let p = &tod.params;
    let eye = transform.translation + Vec3::Z * origin.0;
    let (r, u, f) = (transform.right(), transform.up(), transform.back());
    let (aspect, _) = camera
        .computed
        .target_info
        .as_ref()
        .map_or((16.0 / 9.0, 1080.0), |target| {
            let (w, h) = (target.physical_size.x, target.physical_size.y.max(1));
            (w as f32 / h as f32, h as f32)
        });
    let tan_v = (lens.fov * 0.5).tan();
    let sun = crate::sky::sun_direction(p.sun_elevation);
    haze.eye = Vec4::new(eye.x, eye.y, eye.z, lens.near);
    haze.right = Vec4::new(r.x, r.y, r.z, tan_v * aspect);
    haze.up = Vec4::new(u.x, u.y, u.z, tan_v);
    haze.forward = Vec4::new(-f.x, -f.y, -f.z, 1.0);
    haze.sun = Vec4::new(sun.x, sun.y, sun.z, p.glow);
    haze.glow = Vec4::new(p.sky_glow[0], p.sky_glow[1], p.sky_glow[2], 0.0);
    haze.fog_sun = Vec4::new(p.fog_sun[0], p.fog_sun[1], p.fog_sun[2], p.fog_density);
    haze.fog_away = Vec4::new(
        p.fog_away[0],
        p.fog_away[1],
        p.fog_away[2],
        p.valley_density,
    );
    haze.valley = Vec4::new(valley_base, 1.0 / 19.0, 0.0, 0.0);
    haze.forward.w = 1.0 - ride.in_bore * 0.9;
    [haze.entrance, haze.exit] = openings(&world.0, eye.z);
}

#[derive(Resource, Default)]
struct Mist {
    valley_base: Option<f32>,
}

#[derive(Resource)]
struct HazePipeline {
    /// The depth binding of a plain target, then of a multisampled one.
    layouts: [BindGroupLayoutDescriptor; 2],
    source_sampler: Sampler,
    variants: Variants<RenderPipeline, HazeSpecializer>,
}

/// Each variant reads the depth with the shape its target wrote it in.
struct HazeSpecializer {
    layouts: [BindGroupLayoutDescriptor; 2],
}

#[derive(PartialEq, Eq, Hash, Clone, Copy, SpecializerKey)]
struct HazeKey {
    target_format: TextureFormat,
    multisampled: bool,
}

impl Specializer<RenderPipeline> for HazeSpecializer {
    type Key = HazeKey;

    fn specialize(
        &self,
        key: Self::Key,
        descriptor: &mut RenderPipelineDescriptor,
    ) -> Result<Self::Key, BevyError> {
        descriptor.layout = vec![self.layouts[usize::from(key.multisampled)].clone()];
        let fragment = descriptor.fragment_mut()?;
        fragment.set_target(
            0,
            ColorTargetState {
                format: key.target_format,
                blend: None,
                write_mask: ColorWrites::ALL,
            },
        );
        fragment.shader_defs = if key.multisampled {
            vec!["MULTISAMPLED".into()]
        } else {
            vec![]
        };
        Ok(key)
    }
}

#[derive(Component)]
struct HazePipelineId(CachedRenderPipelineId);

/// The bind groups for both main textures: the pass cannot know which of the
/// two is the source until it runs. Each also names the depth it was built for.
#[derive(Component)]
struct HazeBindGroups {
    multisampled: bool,
    a: (TextureViewId, TextureViewId, BindGroup),
    b: (TextureViewId, TextureViewId, BindGroup),
}

impl HazeBindGroups {
    fn current(
        &self,
        main: &TextureView,
        other: &TextureView,
        depth: &TextureView,
        multisampled: bool,
    ) -> bool {
        self.multisampled == multisampled
            && self.a.0 == main.id()
            && self.a.1 == depth.id()
            && self.b.0 == other.id()
            && self.b.1 == depth.id()
    }

    fn get(&self, source: &TextureView) -> Option<&BindGroup> {
        let groups = [(self.a.0, &self.a.2), (self.b.0, &self.b.2)];
        groups
            .iter()
            .find(|(id, _)| *id == source.id())
            .map(|(_, group)| *group)
    }
}

fn init_pipeline(
    mut commands: Commands,
    render_device: Res<RenderDevice>,
    asset_server: Res<AssetServer>,
    fullscreen_shader: Res<FullscreenShader>,
) {
    let layout = |depth| {
        BindGroupLayoutDescriptor::new(
            "haze_bind_group_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                    uniform_buffer::<Haze>(true),
                    depth,
                ),
            ),
        )
    };
    let layouts = [
        layout(texture_depth_2d()),
        layout(texture_depth_2d_multisampled()),
    ];
    let shader = match Haze::fragment_shader() {
        ShaderRef::Handle(handle) => handle,
        ShaderRef::Path(path) => asset_server.load(path),
        ShaderRef::Default => unreachable!("the aerial perspective names its shader"),
    };
    let descriptor = RenderPipelineDescriptor {
        label: Some("haze_pipeline".into()),
        layout: vec![layouts[0].clone()],
        vertex: fullscreen_shader.to_vertex_state(),
        fragment: Some(FragmentState {
            shader,
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    };
    commands.insert_resource(HazePipeline {
        layouts: layouts.clone(),
        source_sampler: render_device.create_sampler(&SamplerDescriptor::default()),
        variants: Variants::new(HazeSpecializer { layouts }, descriptor),
    });
}

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipeline: ResMut<HazePipeline>,
    views: Query<(Entity, &ExtractedView, &Msaa, Option<&Haze>), With<ExtractedCamera>>,
) {
    for (entity, view, msaa, haze) in &views {
        if haze.is_none() {
            commands.entity(entity).remove::<HazePipelineId>();
            continue;
        }
        let key = HazeKey {
            target_format: view.target_format,
            multisampled: *msaa != Msaa::Off,
        };
        match pipeline.variants.specialize(&pipeline_cache, key) {
            Ok(id) => {
                commands.entity(entity).insert(HazePipelineId(id));
            }
            Err(error) => error_once!("aerial perspective pipeline: {error}"),
        }
    }
}

#[allow(clippy::type_complexity)]
fn prepare_bind_groups(
    mut commands: Commands,
    pipeline: Option<Res<HazePipeline>>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<Haze>>,
    render_device: Res<RenderDevice>,
    mut views: Query<(
        Entity,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &Msaa,
        Option<&Haze>,
        Option<&mut HazeBindGroups>,
    )>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(uniforms) = uniforms.uniforms().binding() else {
        return;
    };
    for (entity, target, depth, msaa, haze, groups) in &mut views {
        if haze.is_none() {
            commands.entity(entity).remove::<HazeBindGroups>();
            continue;
        }
        let Some(depth) = depth.attachment.depth_stencil_views().depth_only_view() else {
            continue;
        };
        let (main, other) = (target.main_texture_view(), target.main_texture_other_view());
        let multisampled = *msaa != Msaa::Off;
        if groups
            .as_deref()
            .is_some_and(|groups| groups.current(main, other, depth, multisampled))
        {
            continue;
        }
        let layout =
            pipeline_cache.get_bind_group_layout(&pipeline.layouts[usize::from(multisampled)]);
        let make = |source: &TextureView| {
            render_device.create_bind_group(
                "haze_bind_group",
                &layout,
                &BindGroupEntries::sequential((
                    source,
                    &pipeline.source_sampler,
                    uniforms.clone(),
                    depth,
                )),
            )
        };
        commands.entity(entity).insert(HazeBindGroups {
            multisampled,
            a: (main.id(), depth.id(), make(main)),
            b: (other.id(), depth.id(), make(other)),
        });
    }
}

fn aerial_perspective(
    view: ViewQuery<(
        &ViewTarget,
        &DynamicUniformIndex<Haze>,
        &HazeBindGroups,
        &HazePipelineId,
    )>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (target, index, groups, pipeline_id) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else {
        return;
    };
    let post = target.post_process_write();
    let Some(bind_group) = groups.get(post.source) else {
        return;
    };
    let descriptor = RenderPassDescriptor {
        label: Some("aerial_perspective"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        ..default()
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&descriptor);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}

impl Haze {
    fn fragment_shader() -> ShaderRef {
        "embedded://golden_line/haze.wesl".into()
    }
}

pub struct HazePlugin;

impl Plugin for HazePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "src/", "haze.wesl");
        bevy::shader::load_shader_library!(app, "aerial.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Haze>::default(),
            UniformComponentPlugin::<Haze>::default(),
        ))
        .init_resource::<Mist>()
        .add_systems(Update, update.after(crate::app::simulate));

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(
                Render,
                (
                    prepare_pipelines.in_set(RenderSystems::Prepare),
                    prepare_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core3d,
                aerial_perspective
                    .in_set(Core3dSystems::PostProcess)
                    .before(bloom::bloom),
            );
    }
}
