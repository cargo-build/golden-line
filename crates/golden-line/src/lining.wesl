// Light in the bore comes through the arched openings or from a local lamp.
import bevy_pbr::render::forward_io::{FragmentOutput, VertexOutput};
import bevy_pbr::render::mesh_view_bindings::view;

struct Light {
    sun: vec4<f32>,
    colour: vec4<f32>,
    sky: vec4<f32>,
    hemi: vec4<f32>,
    cab: vec4<f32>,
    head: vec4<f32>,
    eye: vec4<f32>,
};

@group(3) @binding(100) var<uniform> light: Light;
@group(3) @binding(101) var grain: texture_2d<f32>;
@group(3) @binding(102) var grain_sampler: sampler;
@group(3) @binding(103) var sheet: texture_2d<f32>;
@group(3) @binding(104) var sheet_sampler: sampler;
@group(3) @binding(105) var slopes: texture_2d<f32>;
@group(3) @binding(106) var slopes_sampler: sampler;

fn noise(p:vec2<f32>) -> vec4<f32> {
    return textureSample(grain,grain_sampler,p);
}

fn lean(n:vec3<f32>,s:vec2<f32>) -> vec3<f32> {
    let flat = abs(n.y) > 0.93;
    let t = normalize(select(vec3<f32>(n.z+1e-5,0.0,-n.x),vec3<f32>(1.0,0.0,0.0),flat));
    let b = select(cross(n,t),vec3<f32>(0.0,0.0,1.0),flat);
    return t*s.x + b*s.y;
}

fn mouth(d:f32, dir:f32, point:vec2<f32>, n:vec3<f32>, reflection:vec3<f32>, wet:f32, course:f32) -> vec2<f32> {
    let ray = normalize(vec3<f32>((vec2<f32>(0.0,3.6)-point)*0.8,dir*(d+2.5)));
    let near = 40.0/(d*d*1.6+40.0);
    let face = clamp(dot(n,ray)*0.85+0.22,0.0,1.0);
    let diffuse = (near*0.5+exp(-d*0.03)*0.0792)*face+exp(-d*0.14)*0.04;
    let glint = pow(max(dot(reflection,ray),0.0),18.0)*(wet*0.9+0.1);
    return vec2<f32>(diffuse,glint*course*(near*0.17+exp(-d*0.022)*0.1));
}

fn sunlight(d:f32, point:vec2<f32>) -> vec3<f32> {
    let run = d/max(light.sun.z,0.3);
    let p = point + light.sun.xy*run;
    let arch = 5.0-length(vec2<f32>(p.x,max(0.0,p.y-3.0)));
    let edge = run*0.02+0.16;
    return light.colour.rgb*(light.colour.w*0.3183099*light.sun.w*smoothstep(-edge,edge,arch)*exp(-d*0.06));
}

fn lamps(l:vec4<f32>, world:vec3<f32>, tint:vec3<f32>) -> vec3<f32> {
    let side = fract(floor(l.x/36.0)*0.5)*4.0-1.0;
    let offset = (fract(l.x/36.0)-0.5)*36.0;
    let on = select(1.0,0.0, side < 0.0 && l.y+offset < 100.0);
    let p = vec3<f32>(l.z-side*4.72,l.w-2.55,offset);
    let r = dot(p,p);
    let oil = (tint+0.012)*vec3<f32>(1.0,0.5,0.17)*(on*0.3/(r*r*0.35+r*0.5+0.32));
    let delta = world-light.cab.xyz;
    let d = dot(delta,delta);
    let fire = (tint+0.01)*vec3<f32>(1.0,0.36,0.09)*(3.6/(d*d*0.06+d+5.0));
    let reflected = (tint+0.016)*vec3<f32>(1.0,0.52,0.24)*(1.5/(d*0.035+3.0)*smoothstep(-1.0,3.6,l.z));
    let head = world-light.head.xyz;
    let reach = max(0.0,head.z);
    let spread = length(head.xy)/(reach*0.42+2.4);
    let power = (1.0-smoothstep(0.2,1.1,spread))*smoothstep(0.5,5.0,reach)*exp(-reach*0.05);
    let beam = tint*vec3<f32>(1.0,0.78,0.48)*(power*(light.head.w*0.6+0.34));
    let engine = light.cab.w-world.z;
    return oil+select(vec3<f32>(0.0),fire+reflected+beam,engine > -l.x-4.0 && engine < l.y+4.0);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let l = in.color;
    let part = i32(round(in.world_tangent.x));
    let uv = in.uv;
    let world = in.world_position.xyz;
    let a = textureSample(sheet,sheet_sampler,uv*0.5);
    let b = textureSample(slopes,slopes_sampler,uv*0.5);
    let big = noise(uv/vec2<f32>(16.0,8.0)).g;
    let seep = noise(uv/vec2<f32>(6.2,46.0)+vec2<f32>(0.21,0.4)).g;
    let rill = noise(uv/vec2<f32>(2.6,34.0)+vec2<f32>(0.62,0.11)).g;
    let blotch = noise(uv/vec2<f32>(11.0,17.0)+vec2<f32>(0.37,0.71)).r;
    var c = vec3<f32>(0.090842,0.054480,0.042311)*((a.r-0.5)*1.05+1.0)*((a.b-0.5)*0.55+1.0);
    c = mix(c,vec3<f32>(0.095307,0.080220,0.063010),a.g*0.42)*mix(1.0,a.a,0.9);
    c *= mix(vec3<f32>(1.0),vec3<f32>(1.5,0.92,0.55),smoothstep(0.55,0.78,blotch)*0.7);
    let soot = clamp(smoothstep(2.6,7.4,l.w)*0.58+smoothstep(0.42,0.72,big)*0.5+(1.0-smoothstep(-0.6,0.5,l.w))*0.4,0.0,0.9);
    c = mix(c,vec3<f32>(0.019,0.017,0.015),soot);
    let grime = noise(uv/vec2<f32>(3.4,5.2)+vec2<f32>(0.19,0.83)).g*0.7+noise(uv/vec2<f32>(1.3,1.9)).g*0.3;
    c *= 1.0-smoothstep(0.43,0.68,grime)*0.55;
    let wet = smoothstep(0.54,0.72,seep*0.72+rill*0.28);
    let lime = smoothstep(0.56,0.8,1.0-blotch)*smoothstep(0.35,0.65,1.0-big)*(1.0-wet);
    c = mix(c,vec3<f32>(0.158961,0.138432,0.107023),lime*0.22)*(1.0-wet*0.55);
    let joint = smoothstep(0.43,0.49,abs(fract(uv.y/0.52)-0.5));
    let dressed = vec3<f32>(0.155926,0.132868,0.102242)*((a.b-0.5)*0.7+1.0)*((blotch-0.5)*0.9+1.0)
         *(1.0-joint*0.62*light.eye.x)*(1.0-soot*0.55)*(1.0-wet*0.35);
    c = select(c,mix(c,dressed,0.8),part==1 || part==6);
    c = select(c,vec3<f32>(0.045186,0.035601,0.027321)*(noise(uv).a*0.9+noise(uv/4.0).g*0.9+0.1),part==2);
    let tone = fract(sin(floor(uv.y/10.0)*12.9898)*43758.5453)*0.62+0.62;
    let ash = smoothstep(0.46,0.7,noise(world.xz/2.0).g);
    let flag = mix(vec3<f32>(0.080220,0.088656,0.102242)*tone,vec3<f32>(0.019382,0.018500,0.016807),ash*0.55)*(noise(world.xz).b*0.45+0.76)*(big*0.5+0.72);
    c = select(c,flag,part==7);
    c = select(c,vec3<f32>(0.018500,0.015209,0.013702),part==3);
    c = select(c,c*0.18,part==4);

    let nw = normalize(in.world_normal);
    let bend = lean(nw,(b.xy-0.5)*2.6*select(select(1.0,0.3,part==2),0.0,part==7));
    let n = normalize(nw+bend);
    let reflection = reflect(normalize(world-view.world_position.xyz),normalize(nw+bend*0.35));
    let course = (smoothstep(0.25,0.8,a.r)*0.8+0.35)*(1.0-a.g);
    let out_d = max(l.y,0.0);
    let daylight = mouth(out_d,1.0,l.zw,n,reflection,wet,course)
        +mouth(max(l.x,0.0),-1.0,l.zw,n,reflection,wet,course)*0.45;
    var lit = c*(light.sky.rgb*daylight.x+vec3<f32>(0.0088,0.0092,0.011));
    lit += light.sky.rgb*daylight.y*select(0.16,0.5,part==3);
    let glint = pow(max(dot(reflection,light.sun.xyz),0.0),24.0)*(wet*0.85+0.15);
    lit += sunlight(out_d,l.zw)*(c*max(dot(n,light.sun.xyz),0.0)*0.5+glint*0.03);
    let eye_z = view.world_position.z-world.z;
    let yards = select(select(min(l.x,l.y),l.x,eye_z < -l.x),l.y,eye_z > l.y);
    let deep = smoothstep(0.6,6.5,yards);
    let ghost = ((a.r-0.5)*0.55+1.0)*(a.a*0.22+0.82)*(blotch*0.9+0.55)
        *select(1.0,1.25,part==1)*mix(1.3,0.45,smoothstep(2.0,30.0,yards));
    let cold = vec3<f32>(0.0068,0.0105,0.0172)*(ghost*deep*light.eye.y);
    lit = mix(lit*mix(vec3<f32>(0.8),vec3<f32>(0.075,0.09,0.12),deep)+cold,lit,light.eye.x);
    lit += lamps(l,world,c);
    lit = select(lit,vec3<f32>(1.0,0.5,0.13)*(0.7-(l.w-2.47)*1.6),part==5);
    var out: FragmentOutput;
    out.color = vec4<f32>(lit,1.0);
    return out;
}
