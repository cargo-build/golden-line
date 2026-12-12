// Exterior window rays in coach coordinates, derived from train/materials.js.
import bevy_pbr::render::forward_io::{Vertex,FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct Light {
    direction: vec4<f32>,
    sun: vec4<f32>,
    horizon_sun: vec4<f32>,
    horizon_away: vec4<f32>,
    mid: vec4<f32>,
    zenith: vec4<f32>,
    ground: vec4<f32>,
    vehicle: vec4<f32>,
    fog_seed: vec4<f32>,
}

@group(3) @binding(0) var<uniform> light: Light;
@group(3) @binding(1) var grain: texture_2d<f32>;
@group(3) @binding(2) var grain_sampler: sampler;
@group(3) @binding(3) var wood: texture_2d<f32>;
@group(3) @binding(4) var wood_sampler: sampler;
@group(3) @binding(5) var inlay: texture_2d<f32>;
@group(3) @binding(6) var inlay_sampler: sampler;
@group(3) @binding(7) var<uniform> clear_pane: u32;

struct Pane {
    @builtin(position) clip:vec4<f32>,
    @location(0) local:vec3<f32>,
    @location(1) world:vec3<f32>,
    @location(2) eye:vec3<f32>,
    @location(3) side:vec3<f32>,
    @location(4) up:vec3<f32>,
    @location(5) forward:vec3<f32>,
    @location(6) info:vec4<f32>,
}

@vertex
fn vertex(input:Vertex, @location(8) info:vec4<f32>) -> Pane {
    let model = mesh_functions::get_world_from_local(input.instance_index);
    let inverse_model = mesh_functions::get_local_from_world(input.instance_index);
    let world = model * vec4<f32>(input.position,1.0);
    let eye = inverse_model * vec4<f32>(view.world_position.xyz,1.0);
    return Pane(position_world_to_clip(world.xyz), input.position,world.xyz,eye.xyz,
        model[0].xyz,model[1].xyz,model[2].xyz,info);
}

fn noise_at(uv:vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(grain,grain_sampler,uv,0.0);
}

fn bay(z:f32) -> f32 {
    return z - floor(z / 2.1 + 0.5) * 2.1;
}

fn positive(t:f32) -> f32 {
    return select(40.0,t,t>0.0);
}

fn chair(p:vec3<f32>, d:vec3<f32>, z:f32) -> f32 {
    let t = (z - p.z) / d.z;
    let h = p + d * t;
    let x = abs(h.x);
    let top = cos((x - 0.86) * 4.6) * 0.1 + 2.31;
    return select(40.0,t,x > 0.5 && x < 1.23 && h.y < top && t > 0.0 && abs(z) < 7.4);
}

fn seat_side(p:vec3<f32>,d:vec3<f32>,x:f32) -> vec4<f32> {
    let t = (x - p.x) / d.x;
    let h = p + d * t;
    let a = abs(bay(h.z));
    let arm = smoothstep(0.475,0.56,a) * 0.1 + 1.84;
    let back = pow(smoothstep(0.75,0.99,a),0.6) * 0.46 + 1.93;
    let top = max(arm, back * step(0.752,a));
    let inside = a > 0.475 && a < 1.052 && h.y < top && h.y > 1.3 && t > 0.0 && abs(h.z) < 7.45;
    let under = top - h.y;
    let pipe = under < 0.017 || (abs(h.y - 1.9) < 0.007 && a < 0.8);
    let lace = a > 0.955 && under < 0.15;
    let stuffed = (smoothstep(0.0,0.09,under) * 0.4 + 0.68) * (smoothstep(1.4,2.35,h.y) * 0.55 + 0.55);
    var c = select(vec3<f32>(0.25,0.012,0.028) * stuffed,vec3<f32>(0.05,0.016,0.008),h.y < 1.42);
    c = select(c,vec3<f32>(0.4,0.22,0.045),pipe);
    c = select(c,vec3<f32>(0.74,0.68,0.54),lace);
    return vec4<f32>(c,select(40.0,t,inside));
}

const WARM = vec3<f32>(1.0,0.64,0.31);

fn lamp(c:vec3<f32>, p:vec3<f32>, d:vec3<f32>, x:f32, z:f32, hit:f32, power:f32, lit:vec3<f32>) -> vec3<f32> {
    let t = (x - p.x) / d.x;
    let h = p + d * t;
    let dz = h.z - z;
    let dy = h.y - 2.32;
    let visible = step(0.0,t) * step(t,hit + 0.02);
    let width = mix(0.112,0.054,clamp((dy + 0.07) / 0.14,0.0,1.0));
    let shade = (1.0 - smoothstep(-0.006,0.006,abs(dz) - width))
        * (1.0 - smoothstep(-0.006,0.006,abs(dy) - 0.07)) * visible;
    let stem = max(step(abs(dz),0.011) * step(dy,-0.07) * step(-0.31,dy),
        step(abs(dz),0.07) * step(dy,-0.29) * step(-0.318,dy)) * visible;
    let pleat = sin(dz / width * 17.0) * 0.09 + 1.0;
    let silk = vec3<f32>(1.0,0.62,0.27) * (power * 1.45 + 0.13) * pleat * (1.18 - dy * 3.2);
    let halo = exp(length(vec2<f32>(dz,dy + 0.05)) * -9.0) * visible * power * 0.24;
    let base = mix(c,vec3<f32>(0.5,0.3,0.09) * (lit * 1.4 + 0.05),stem);
    return mix(base + WARM * halo,silk,shade);
}

fn reflection(r:vec3<f32>) -> vec3<f32> {
    let turn = r.x / (abs(r.x) + abs(r.z) + 0.0001) + sign(r.z) * 0.7;
    let trees = noise_at(vec2<f32>(turn * 0.9,0.37)).g * 0.14
        + noise_at(vec2<f32>(turn * 3.3,0.71)).b * 0.06 - 0.075;
    let field = light.ground.rgb * (noise_at(vec2<f32>(turn * 0.55,r.y * 2.6)).r * 0.9 + 0.35);
    let forest = field * 0.28 + light.fog_seed.rgb * 0.045;
    let land = mix(forest,field,smoothstep(0.0,0.2,-r.y));
    let toward = clamp(dot(normalize(r.xz + vec2<f32>(0.0001,0.0)),normalize(light.direction.xz)) * 0.5 + 0.5,0.0,1.0);
    let horizon = mix(light.horizon_away.rgb,light.horizon_sun.rgb,pow(toward,3.2));
    let sky = mix(mix(horizon,light.mid.rgb,smoothstep(0.0,0.24,r.y)),light.zenith.rgb,smoothstep(0.12,0.85,r.y));
    return mix(land,sky,smoothstep(trees - 0.012,trees + 0.012,r.y));
}

// Looking out, trace the room along the mirrored ray. The clear pane only
// adds its reflection and dirt, leaving the fields visible through it.
fn inside_glass(p:vec3<f32>, d:vec3<f32>, room:vec3<f32>) -> vec4<f32> {
    let rim = pow(1.0-clamp(abs(d.x),0.0,1.0),5.0);
    let frame = abs(vec2<f32>(bay(p.z),p.y-2.51))-vec2<f32>(0.64,0.36);
    let edge = length(max(frame,vec2<f32>(0.0)))+min(max(frame.x,frame.y),0.0)-0.11;
    let blot = noise_at(p.zy*vec2<f32>(1.9,2.7)).g*1.5*(noise_at(p.zy*vec2<f32>(7.1,6.3)).b+0.45);
    let low = 1.0-smoothstep(2.04,2.46,p.y);
    let dirt = min(smoothstep(-0.19,0.005,edge)*blot*(low*0.9+0.55),1.0)*0.2;
    let night = smoothstep(0.4,0.95,light.vehicle.y)*light.vehicle.x;
    let mirror = rim*0.55+0.042+noise_at(p.zy*vec2<f32>(0.9,1.7)).g*0.012+night*0.062;
    let dust = (light.horizon_sun.rgb+light.mid.rgb)*0.15*light.vehicle.x+WARM*light.vehicle.y*0.035;
    let blue = (light.mid.rgb+light.zenith.rgb)*0.31;
    let alpha = clamp(mirror+dirt+night*0.2,0.001,0.9);
    // The mapped room is exposed for an exterior viewer. Only a faint image
    // of its lit lamps and cloth reaches a seated passenger after dark.
    let reflected = room * mix(1.0,0.055,night);
    return vec4<f32>((reflected*mirror+dust*dirt+blue*night*0.2)/alpha,alpha);
}

@fragment
fn fragment(input:Pane) -> FragmentOutput {
    let p = input.local;
    let incoming = normalize(p - input.eye);
    let inside = clear_pane == 1u && incoming.x * p.x > 0.0;
    let dir = select(incoming,incoming*vec3<f32>(-1.0,1.0,1.0),inside);
    let d = select(dir,vec3<f32>(0.0001),abs(dir) < vec3<f32>(0.0001));
    let side = sign(p.x);
    let win_z = input.info.x;
    let kind = input.info.y;
    let open = light.vehicle.x;
    let lamps = light.vehicle.y;
    // Round the interpolated ID before hashing to avoid speckles across the pane.
    let rnd = fract(sin(floor(input.info.z + 0.5) * 12.9898 + light.fog_seed.w * 78.233) * 43758.5453);
    let rnd2 = fract(rnd * 61.7);
    let dim = select(rnd2 * 0.4 + 0.88,0.42,rnd < 0.15);
    let power = lamps * dim;
    let day = (light.mid.rgb * 0.5 + light.horizon_sun.rgb * 0.28 + light.horizon_away.rgb * 0.28) * 0.27 * open;
    let far_t = positive((-1.31 * side - p.x) / d.x);
    let floor_t = positive((1.28 - p.y) / d.y);
    let ceil_t = positive((3.6 - p.y) / d.y);
    let end_t = positive((sign(d.z) * 7.55 - p.z) / d.z);
    let first = floor((p.z - 1.05) / 2.1) * 2.1 + 1.05;
    let next_z = first + select(0.0,2.1,d.z > 0.0);
    let chair_t = min(chair(p,d,next_z),chair(p,d,next_z + sign(d.z) * 2.1));
    let near_seat = seat_side(p,d,1.19 * side);
    let far_seat = seat_side(p,d,-0.52 * side);
    let t = min(min(far_t,floor_t), min(min(ceil_t,end_t),min(chair_t,min(near_seat.w,far_seat.w))));
    let h = p + d * t;
    let zr = bay(h.z);
    let delta = vec3<f32>(abs(h.x) - 1.14,h.y - 2.36,zr);
    let pool = 1.0 / (dot(delta,delta) * 2.4 + 0.62);
    let lit = day * (smoothstep(1.35,2.7,h.y) * 0.55 + 0.55)
        + vec3<f32>(1.0,0.78,0.45) * power * (smoothstep(1.4,3.4,h.y) * 0.7 + 0.45) * (pool * 0.78 + 0.74);

    let across = abs(zr) - 1.05;
    let art_uv = clamp(vec2<f32>(across * sign(zr) / 0.25 + 0.5,(2.8 - h.y) / 0.76),vec2<f32>(0.0),vec2<f32>(1.0));
    let art = textureSampleLevel(inlay,inlay_sampler,art_uv * vec2<f32>(0.25,0.75),1.5).rgb;
    let timber = textureSampleLevel(wood,wood_sampler,fract(h.zy / 1.25),1.5).rgb;
    var c = select(timber * 1.25,art,h.y > 2.04 && h.y < 2.8 && abs(across) < 0.125) * lit;
    if h.y > 2.06 && h.y < 2.96 && abs(zr) < 0.73 && abs(h.z) < 7.1 {
        let ridge = noise_at(vec2<f32>(h.z * 0.011 + d.z * 0.4,0.43)).r * 0.07 - 0.012;
        let sky = mix(mix(light.horizon_away.rgb,light.horizon_sun.rgb,step(0.0,-side)),light.mid.rgb,smoothstep(0.0,0.32,d.y));
        let land = mix(light.fog_seed.rgb * 0.34,light.ground.rgb * 0.75,1.0 - smoothstep(-0.2,-0.02,d.y));
        c = mix(land,sky,smoothstep(ridge - 0.006,ridge + 0.006,d.y)) * open * 0.52;
        c = select(c,vec3<f32>(0.34,0.17,0.03) * lit,abs(zr) > 0.66 - smoothstep(2.1,2.9,h.y) * 0.1);
        c = select(c,vec3<f32>(0.2,0.008,0.022) * lit,h.y > 2.88);
    }
    if end_t <= t { c = vec3<f32>(0.17,0.05,0.02) * lit; }
    if chair_t <= t {
        let lace = h.y > 2.14 && abs(abs(h.x) - 0.86) < 0.17;
        let tuft = sin(h.x * 52.0 + h.y * 40.0) * sin(h.x * 52.0 - h.y * 40.0) * 0.16 + 0.94;
        c = select(vec3<f32>(0.23,0.011,0.026) * tuft,vec3<f32>(0.74,0.68,0.54),lace) * lit;
    }
    if far_seat.w <= t { c = far_seat.rgb * lit; }
    if near_seat.w <= t { c = near_seat.rgb * lit * 1.12; }
    if floor_t <= t { c = vec3<f32>(0.06,0.014,0.012) * lit; }
    if ceil_t <= t {
        let dome = 1.0 - smoothstep(0.08,0.24,length(vec2<f32>(h.x,bay(h.z - 1.05))));
        c = vec3<f32>(0.78,0.64,0.45) * lit * 1.55 + WARM * dome * (power * 2.6 + 0.1);
    }
    let table_t = (2.0 - p.y) / d.y;
    let table = p + d * table_t;
    if table_t > 0.0 && table_t < t && abs(table.z - win_z) < 0.29 && abs(table.x) > 0.5 && abs(table.x) < 1.31 {
        c = vec3<f32>(0.82,0.76,0.62) * (lit * 1.55 + light.sun.rgb * max(light.direction.y,0.0) * 0.1);
    }
    c = lamp(c,p,d,-1.14 * side,win_z,t,power,lit);
    c = lamp(c,p,d,1.14 * side,win_z + sign(d.z) * 2.1,t,power,lit);
    c = lamp(c,p,d,1.14 * side,win_z,t,power,lit);
    let tc = (side * 1.285 - p.x) / d.x;
    let curtain = p + d * tc;
    let cz = curtain.z - win_z;
    let drop = 0.065 + 0.205 * smoothstep(2.34,2.96,curtain.y) + 0.095 * (1.0 - smoothstep(2.04,2.34,curtain.y));
    let folds = sin(cz * 88.0 + curtain.y * 4.0) * 0.28 + 0.76;
    if tc >= 0.0 && curtain.y > 2.0 && abs(cz) < 0.83 {
        if abs(cz) > 0.755 - drop { c = vec3<f32>(0.45,0.29,0.095) * folds * (day * 1.5 + WARM * power * 0.8); }
        if curtain.y > 2.975 - abs(sin((cz + 0.81) * 5.82)) * 0.06 {
            c = vec3<f32>(0.24,0.009,0.024) * folds * (day * 1.2 + WARM * power * 0.8);
        }
    }

    var out:FragmentOutput;
    if inside {
        out.color = inside_glass(p,d,c);
        return out;
    }
    let night = smoothstep(0.3,0.95,lamps);
    let wz = p.z - win_z;
    let blind_y = mix(3.05,2.62,step(0.64,rnd2) * ((rnd2 - 0.64) * 2.2 + 0.2));
    let blind = smoothstep(-0.006,0.006,p.y - blind_y);
    let high = smoothstep(2.02,2.95,p.y);
    let glow = vec3<f32>(1.0,0.76,0.4) * dim * dim * (high * 0.24 + 0.3)
        * mix(vec3<f32>(1.0),vec3<f32>(1.2,1.02,0.76),blind);
    let bars = 1.0 - min(smoothstep(0.012,0.019,abs(wz)),min(smoothstep(0.01,0.017,abs(p.y - 2.735)),
        smoothstep(0.008,0.014,abs(p.y - blind_y))));
    c = mix(c,c * 0.8 + glow,night) * (1.0 - bars * (night * 0.45 + 0.4));
    if kind > 0.5 {
        c = mix(vec3<f32>(0.2,0.062,0.026),vec3<f32>(0.34,0.15,0.05),step(abs(wz),0.1)) * lit
            + WARM * power * smoothstep(2.5,2.96,p.y) * 0.3 + glow * night * high * 0.6;
    }
    if kind > 1.5 {
        let oval = vec2<f32>(wz / 0.215,(p.y - 2.56) / 0.31);
        let radius = length(oval);
        let inner = 1.0 - smoothstep(0.62,0.66,radius);
        let frost = noise_at(p.zy * 2.7).b * 0.5 + 0.75;
        let petals = abs(sin(atan2(oval.x,oval.y) * 4.0)) * 0.62;
        let etch = (1.0 - smoothstep(0.0,0.05,abs(radius - petals))) * inner * 0.55;
        let lead = max(1.0 - smoothstep(0.026,0.052,abs(radius - 0.64)),(1.0 - inner)
            * (1.0 - smoothstep(0.006,0.012,min(abs(wz),abs(p.y - 2.56)))));
        let pane = (day * (smoothstep(-1.0,1.0,oval.y) * 0.34 + 0.07) + WARM * power * (0.34 - radius * 0.1))
            * frost * mix(0.8,1.12,inner) + (day + WARM * power * 0.4) * etch * 0.3;
        c = mix(pane,vec3<f32>(0.36,0.25,0.1) * (day * 0.75 + 0.012),lead);
    }

    let wob = noise_at(vec2<f32>(p.z * 0.31 + light.fog_seed.w,p.y * 0.47)).rg - 0.5;
    let n = normalize(input.side * side + input.up * wob.y * 0.035 + input.forward * wob.x * 0.05);
    let v = normalize(input.world - view.world_position.xyz);
    let r = reflect(v,n);
    let facing = clamp(abs(dot(v,n)),0.0,1.0);
    let fresnel = min(pow(1.0 - facing,3.4) * 0.86 + (1.0 - lamps * 0.65) * 0.17,
        mix(1.0,0.28,night)) + step(1.5,kind) * (1.0 - night) * 0.07;
    let glint = pow(max(dot(r,light.direction.xyz),0.0),700.0) * light.sun.rgb * (9.0 / max(0.05,light.sun.w));
    if clear_pane == 1u {
        out.color = vec4<f32>(reflection(r)*open,pow(1.0-facing,5.0)*0.86+0.13);
        return out;
    }
    out.color = vec4<f32>(mix(c,reflection(r) * open,fresnel) + glint,1.0);
    return out;
}
