// Exterior paint and metal from train/materials.js.
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

struct PaintLight {
    direction: vec4<f32>, // sun direction, skyline visibility
    sun: vec4<f32>, // visible sunlight, intensity
    horizon_sun: vec4<f32>,
    horizon_away: vec4<f32>,
    mid: vec4<f32>,
    zenith: vec4<f32>,
    ground: vec4<f32>, // field bounce, fire flicker
    vehicle: vec4<f32>, // sky opening, lamp level, name row, seconds
    fog_seed: vec4<f32>,
}

@group(3) @binding(100) var<uniform> light: PaintLight;
@group(3) @binding(101) var grain: texture_2d<f32>;
@group(3) @binding(102) var grain_sampler: sampler;
@group(3) @binding(103) var decals: texture_2d<f32>;
@group(3) @binding(104) var decal_sampler: sampler;

fn noise_at(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(grain, grain_sampler, uv);
}

// Integrate a narrow painted stripe over the width of one pixel.
fn stripe(at: f32, width: f32, aa: f32) -> f32 {
    let area = min(at + aa * 0.5, width * 0.5) - max(at - aa * 0.5, -width * 0.5);
    return clamp(area / aa, 0.0, 1.0);
}

fn lining(panel: vec4<f32>) -> vec2<f32> {
    let size = abs(panel.zw);
    let radius = min(0.055, min(size.x, size.y) * 0.45);
    let q = abs(panel.xy) - size + radius;
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    let aa = max(fwidth(d), 0.00001);
    let double_line = max(stripe(d, 0.0115, aa), stripe(d + 0.028, 0.0048, aa));
    let gold = select(stripe(d, 0.0125, aa), double_line, panel.w < 0.0);
    let edge = select(clamp((d - 0.013) / aa + 0.5, 0.0, 1.0), 0.0, panel.w < 0.0);
    return vec2<f32>(gold, edge) * step(0.001, size.x);
}

fn bell(at: f32, width: f32) -> f32 {
    let d = at / width;
    return exp(-d * d);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool,
    @location(8) surf: vec4<f32>, @location(9) panel: vec4<f32>,
    @location(10) p: vec3<f32>, @location(11) end_normal: f32) -> FragmentOutput {
    var input = pbr_input_from_standard_material(in, front);
    let n = normalize(in.world_normal);
    let eye = normalize(view.world_position.xyz - in.world_position.xyz);
    let r = reflect(-eye, n);
    let l = light.direction.xyz;
    let nv = clamp(dot(n,eye),0.0,1.0);
    let busy = length(fwidth(n));
    let open = light.vehicle.x;
    let lamps = light.vehicle.y;
    let exposed = open * open * open;
    let flat_face = step(surf.w, -0.5);
    let coach = step(panel.w, -0.0001);
    let roof = step(surf.w, -0.1) * step(-0.5, surf.w);
    let bands = noise_at(vec2<f32>(p.x * 1.15 + 0.21, p.z * 0.019)).r;
    let lines = lining(panel);
    // Negative U carries baked occlusion, U above 1.5 selects a coach name.
    let named = step(1.5, in.uv.x);
    let atlas = vec2<f32>(in.uv.x - named * 2.0, 1.0 - in.uv.y + named * light.vehicle.z);
    let decal = textureSample(decals, decal_sampler, atlas);
    let mark = decal.a * step(0.0, in.uv.x);
    let occluded = select(clamp(in.uv.y,0.0,1.0), 1.0, in.uv.x >= 0.0);
    let grime = noise_at(vec2<f32>(p.z * 0.23 + p.x * 0.13, p.y * 0.43 + p.x * 0.31));
    let streak = noise_at(vec2<f32>(p.z * 1.25 + p.x * 0.83, p.y * 0.085));
    let speck = noise_at(vec2<f32>(p.z * 2.9 + p.x * 1.7, p.y * 3.3 + p.x * 0.9)).b;
    let dust = clamp((1.0 - smoothstep(0.35,1.75,p.y)) * (grime.r * 0.9 + speck * 0.6)
        * (1.0 - surf.y * 0.6), 0.0, 1.0);
    let soot = smoothstep(2.9,3.58,p.y) * smoothstep(0.22,0.72,grime.g + speck * 0.4) * (1.0 - surf.y * 0.6);
    let grime_mask = smoothstep(0.42,0.72,grime.r);
    let oil = smoothstep(0.54,0.78,streak.g * 0.42 + grime.b * 0.66) * grime_mask
        * (1.0 - surf.y * 0.8) * (1.0 - coach * 0.65);

    var c = in.color.rgb * (1.0 + ((grime.g - 0.5) * 0.42 + (streak.b - 0.5)
        * (grime_mask * 0.15 + 0.06)) * (1.0 - surf.y * 0.85));
    c = mix(c,vec3<f32>(0.006),lines.y);
    c = mix(c,mix(vec3<f32>(0.24,0.12,0.027),vec3<f32>(0.72,0.36,0.055),coach),lines.x);
    c = mix(c,decal.rgb,mark);
    c = mix(c,vec3<f32>(0.0055,0.0042,0.0028),oil * 0.36);
    c = mix(c,vec3<f32>(0.05,0.033,0.019),dust * 0.58);
    c = mix(c,vec3<f32>(0.0052,0.005,0.0048),soot * 0.66 * (1.0 - coach)) * occluded;
    let rough = clamp(surf.x + ((grime.r - 0.5) * 0.24 + (streak.g - 0.5) * 0.08
        + (speck - 0.5) * 0.13) * (1.0 - surf.y * 0.8) + dust * 0.3 + soot * 0.24 - oil * 0.07
        + (bands - 0.5) * 0.55 * roof + smoothstep(0.16,1.05,busy) * 0.4,0.05,1.0);
    let lining_metal = mix(mix(0.22,0.55,coach),0.04,flat_face);
    let metal = mix(mix(surf.y,lining_metal,lines.x),mix(0.4,0.03,flat_face),mark);
    let skyward = smoothstep(-0.08,0.34,r.y);
    let end_face = smoothstep(0.93,0.985,abs(end_normal));
    let coat = max(0.0,surf.w) * (1.0 - lines.x) * (grime.b * 0.35 + 0.72) * (skyward * 0.76 + 0.24)
        * (1.0 - end_face * 0.65) * (1.0 - dust) * (1.0 - soot * 0.7)
        * (1.0 - smoothstep(0.14,0.72,busy)) * occluded;
    let spec = mix(mix(skyward * 0.3 + 0.1,1.0,clamp(metal * 2.0 + lines.x,0.0,1.0)),0.3,flat_face);
    let turn = r.x / (abs(r.x) + abs(r.z) + 0.0001) + sign(r.z) * 0.7;
    let ridge = noise_at(vec2<f32>(turn * 0.9,0.37)).g;
    let trees = ridge * 0.16 + noise_at(vec2<f32>(turn * 3.3,0.71)).b * 0.07 - 0.08;
    let skyline = smoothstep(trees - 0.045, trees + 0.045, r.y);
    let ao = open * (lamps * 0.75 + 1.0) * mix(1.0,mix(0.36,1.15,skyline),clamp(surf.y * 1.1,0.0,1.0)) * occluded;
    input.material.base_color = vec4<f32>(c,1.0);
    input.material.perceptual_roughness = mix(rough,mix(mix(0.42,0.34,coach),rough,flat_face),max(lines.x,mark));
    input.material.metallic = metal;
    input.material.clearcoat = coat;
    input.material.clearcoat_perceptual_roughness = 0.085 + streak.r * 0.09 + end_face * 0.22;
    input.material.reflectance = vec3<f32>(0.5 * sqrt(spec));
    input.directional_shadow_factor *= light.direction.w;
    input.diffuse_occlusion = vec3<f32>(ao);
    input.specular_occlusion = ao;

    // Suppress rim highlights on flat panels and on details narrower than a pixel.
    let into = smoothstep(-0.05,0.85,dot(-eye,l));
    let turned = smoothstep(-0.32,0.4,dot(n,l));
    let edge = pow(1.0 - nv,2.2) * (1.0 - smoothstep(0.12,0.62,nv));
    let upward = smoothstep(-0.45,0.35,n.y);
    let curl = busy / max(length(fwidth(in.world_position.xyz)),0.00001);
    let broad = (1.0 - smoothstep(8.0,22.0,curl)) * smoothstep(0.03,0.16,curl) * smoothstep(0.76,0.99,occluded);
    let rim_sun = light.sun.rgb * max(light.sun.w,4.6) / max(light.sun.w,0.05);
    let rim = rim_sun * into * turned * edge * upward * (streak.r * 0.42 + 0.8)
        * (1.0 - smoothstep(0.3,0.95,busy) * 0.92) * broad * (metal * 0.5 + 0.62)
        * mix(1.0,0.06,flat_face) * exposed * mix(1.0,smoothstep(0.34,0.66,bands) * 0.62 + 0.12,roof);

    let night = smoothstep(0.4,0.95,lamps) * open;
    let gloss = clamp(max(surf.w * 0.9,metal * 0.55) + 0.22,0.0,1.0) * (1.0 - rough * 0.75)
        * (1.0 - flat_face * 0.9) * (1.0 - smoothstep(0.86,0.99,n.y) * 0.8);
    let fres = pow(1.0 - nv,5.0) * 0.92 + 0.08;
    let ry = r.y - (ridge - 0.5) * 0.05;
    let band = bell(ry - 0.19,0.095) * 1.7 + bell(ry - 0.55,0.3) * 0.3;
    let eps = vec2<f32>(0.0001,0.0);
    let toward = clamp(dot(normalize(r.xz + eps),normalize(l.xz + eps)) * 0.5 + 0.5,0.0,1.0);
    let band_colour = mix(light.horizon_away.rgb,light.horizon_sun.rgb,pow(toward,3.0)) * 0.7 + light.mid.rgb * 0.3;
    let field = (vec3<f32>(0.6,0.42,0.16) * light.sun.rgb * 0.075 + light.ground.rgb * 0.35) * exposed;
    let reflected = band_colour * band * exposed + field * (1.0 - smoothstep(-0.36,0.1,ry)) * 2.3;
    let calm = 1.0 - smoothstep(0.18,0.85,busy) * 0.85;
    let sheen = reflected * gloss * (fres * 0.55 + 0.035) * mix(vec3<f32>(1.0),c * 1.4,metal)
        * (1.0 - metal * night * 0.75) * calm;
    let bounce = c * field * max(0.25 - n.y,0.0) * 1.3;
    let blue = light.mid.rgb * 0.65 + light.zenith.rgb * 0.35;
    let up = n.y * 0.5 + 0.5;
    let fill = (c * blue * (up * 2.4 + 0.5) + blue * (up * up * 0.03
        + pow(1.0 - nv,3.0) * (max(n.y,0.0) * 0.34 + 0.05)))
        * night * (1.0 - flat_face * 0.5) * (1.0 - metal * 0.82);
    let bright = smoothstep(0.55,0.9,metal) * pow(1.0 - nv,2.0) * (upward * 0.8 + 0.2) * (1.0 - night * 0.88) * calm;
    let outdoor = (rim * 1.7 + sheen + bounce + fill + band_colour * c * bright * open * 0.42) * occluded * occluded;

    let flame = noise_at(vec2<f32>(p.x * 1.9 + light.vehicle.w * 0.31, p.y * 2.6 - light.vehicle.w * 0.9)).g;
    let coals = vec3<f32>(surf.z * 0.5 * (smoothstep(0.2,0.8,flame) * 1.5 + 0.25));
    let washed = (c * 3.2 + 0.012) * max(surf.z,0.0);
    let fire = vec3<f32>(1.0,0.34,0.055) * select(washed,coals,surf.z > 3.0) * light.ground.w;
    let spill = (c * 1.7 + 0.03) * vec3<f32>(1.0,0.64,0.31) * max(-surf.z,0.0) * lamps;
    let colour = apply_pbr_lighting(input).rgb + fire + spill + outdoor;
    let cap = mix(mix(40.0,1.15,smoothstep(0.07,0.19,busy)),0.6,smoothstep(0.19,0.7,busy));
    let level = max(dot(colour,vec3<f32>(0.2126,0.7152,0.0722)),0.0001);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(input,vec4<f32>(colour * min(1.0,cap / level),1.0));
    return out;
}
