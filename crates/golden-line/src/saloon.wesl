// Coach-local analytic lighting, derived from train/materials.js.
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
@group(3) @binding(1) var<uniform> glow_kind: vec4<f32>;
@group(3) @binding(2) var noise: texture_2d<f32>;
@group(3) @binding(3) var noise_sampler: sampler;
@group(3) @binding(4) var atlas: texture_2d<f32>;
@group(3) @binding(5) var atlas_sampler: sampler;

struct Surface {
    @builtin(position) clip: vec4<f32>,
    @location(0) p: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) eye: vec3<f32>,
    @location(3) sun: vec3<f32>,
    @location(4) tint: vec3<f32>,
    @location(5) bake: vec4<f32>,
    @location(6) uv: vec2<f32>,
    @location(7) sr: vec2<f32>,
}

@vertex
fn vertex(input: Vertex, @location(8) bake: vec4<f32>, @location(9) sr: vec2<f32>) -> Surface {
    let model = mesh_functions::get_world_from_local(input.instance_index);
    let inverse_model = mesh_functions::get_local_from_world(input.instance_index);
    let world = model * vec4<f32>(input.position,1.0);
    let eye = inverse_model * vec4<f32>(view.world_position.xyz,1.0);
    let sun = inverse_model * vec4<f32>(light.direction.xyz,0.0);
    return Surface(position_world_to_clip(world.xyz),input.position,input.normal,eye.xyz,
        normalize(sun.xyz),input.color.rgb,bake,input.uv,sr);
}

const WARM = vec3<f32>(1.0,0.64,0.31);

fn bay(z:f32) -> f32 {
    return floor(z / 2.1 + 0.5) * 2.1;
}

fn rounded(q:vec2<f32>, size:vec2<f32>, radius:f32) -> f32 {
    let d = abs(q) - size + radius;
    return length(max(d,vec2<f32>(0.0))) + min(max(d.x,d.y),0.0) - radius;
}

fn chair_shadow(p:vec3<f32>, dir:vec3<f32>, z:f32, distance:f32) -> f32 {
    let t = (z - p.z) / select(-1.0,1.0,dir.z >= 0.0) / max(abs(dir.z),0.05);
    if t < 0.16 || t > distance || abs(z) > 7.4 { return 1.0; }
    let h = p + dir * t;
    let x = abs(h.x) - 0.86;
    let top = 2.4 - x*x*0.85;
    let edge = rounded(vec2<f32>(x,h.y - (top + 1.28)*0.5),vec2<f32>(0.315,(top - 1.28)*0.5),0.085);
    let blur = t * 0.006 + 0.006;
    return smoothstep(-blur,blur,edge);
}

// The film key swings 12 degrees toward the wall and stays at least 24 degrees high.
fn window_sun(p:vec3<f32>, sun:vec3<f32>) -> f32 {
    let swing = select(-1.0,1.0,sun.x >= 0.0) * select(-1.0,1.0,sun.z >= 0.0);
    let turn = sun.xz * 0.9781476 + vec2<f32>(sun.z,-sun.x) * (swing * 0.2079117);
    let dir = normalize(vec3<f32>(turn.x,max(sun.y,length(turn)*0.4452287),turn.y));
    let side = select(-1.0,1.0,dir.x >= 0.0);
    let sx = max(abs(dir.x),0.04);
    let t = max((1.356 - p.x * side) / sx,0.0);
    let q = p + dir*t;
    let z = q.z - bay(q.z);
    let blur = t * 0.0055 + 0.004;
    let pane = rounded(vec2<f32>(z,q.y - 2.378),vec2<f32>(0.748,0.336),0.1);
    let top = rounded(vec2<f32>(abs(z)-0.375,q.y-2.872),vec2<f32>(0.316,0.072),0.052);
    var amount = (1.0 - smoothstep(-blur,blur,min(pane,top))) * step(abs(q.z),7.1);
    amount *= max(smoothstep(-blur,blur,abs(z)-0.03),step(2.75,q.y));
    if amount < 0.001 { return 0.0; }

    let tc = (1.25 - p.x * side) / sx;
    if tc > 0.04 {
        let c = p + dir*tc;
        let cz = c.z - bay(c.z);
        let upper = pow(clamp((c.y-2.36)/0.62,0.0001,1.0),1.6)*0.17;
        let lower = pow(clamp((2.36-c.y)/0.3,0.0001,1.0),0.8)*0.082;
        let hem = 2.985 - abs(sin((cz+0.81)/1.62*9.424778))*0.062;
        amount *= smoothstep(-blur,blur,0.728-select(lower,upper,c.y > 2.36)-abs(cz))
            * smoothstep(-blur,blur,hem-c.y);
    }
    let ahead = select(-1.0,1.0,dir.z >= 0.0);
    let back = (floor((p.z-1.05)/2.1)+max(ahead,0.0))*2.1+1.05;
    amount *= chair_shadow(p,dir,back,t) * chair_shadow(p,dir,back+ahead*2.1,t);
    let tt = (1.975-p.y)/max(dir.y,0.05);
    if tt > 0.02 && tt < t {
        let h = p + dir*tt;
        let edge = rounded(vec2<f32>(abs(h.x)-0.89,h.z-bay(h.z)),vec2<f32>(0.42,0.29),0.09);
        amount *= smoothstep(-0.012,0.012,edge);
    }
    return amount;
}

fn table_lamp(w:vec3<f32>, n:vec3<f32>) -> f32 {
    let d = dot(w,w);
    let l = w / sqrt(d+0.0001);
    let turned = clamp(dot(n,l)*0.65+0.35,0.0,1.0);
    let cone = smoothstep(0.38,0.62,l.y)*0.93+0.07;
    return turned*cone*2.6/(d*10.0+0.16) + turned*turned*0.085/(d*3.4+0.35);
}

fn pool(p:vec3<f32>, n:vec3<f32>) -> f32 {
    let z = clamp(bay(p.z),-6.3,6.3);
    let pillar = clamp(bay(p.z-1.05),-6.3,4.2)+1.05;
    let w = vec3<f32>(sign(p.x)*1.2,2.99,pillar)-p;
    let d = dot(w,w);
    let sconce = clamp(dot(n,w/sqrt(d+0.0001))*0.5+0.5,0.0,1.0)*0.5/(d*16.0+0.35);
    return table_lamp(vec3<f32>(1.16,2.305,z)-p,n) + table_lamp(vec3<f32>(-1.16,2.305,z)-p,n) + sconce;
}

fn sun_sky() -> vec3<f32> {
    return light.horizon_sun.rgb * (0.5/1.12) + light.mid.rgb * 0.4 + glow_kind.rgb * 0.2;
}

fn away_sky() -> vec3<f32> {
    return light.horizon_away.rgb * 0.45 + light.mid.rgb * 0.42 + light.zenith.rgb * 0.13;
}

fn indirect(bake:vec4<f32>, night:f32) -> vec3<f32> {
    let sky = (sun_sky()*bake.y + away_sky()*bake.w)*2.1*light.vehicle.x*(1.0-0.52*night);
    let lamp = WARM*bake.z*max(light.vehicle.y,0.07)*0.5*(1.0-0.79*night);
    let bounce = light.sun.rgb*vec3<f32>(1.0,0.62,0.46)*0.021;
    let fill = (sun_sky()+away_sky())*0.045*light.vehicle.x + vec3<f32>(0.012,0.008,0.006)*(1.0-0.55*night);
    return (sky+bounce+fill)*(bake.x*0.75+0.25) + lamp*(bake.x*0.5+0.5);
}

fn lamp_disc(w:vec3<f32>, r:vec3<f32>, radius:f32, rough:f32) -> f32 {
    let d = sqrt(max(dot(w,w),0.01));
    let angle = max(2.0*(1.0-dot(w/d,r)),0.0);
    let own = radius/d;
    let spread = own+rough*0.55;
    return exp(-angle/(spread*spread))*own*own/(spread*spread);
}

fn reflection(p:vec3<f32>, r:vec3<f32>, rough:f32) -> vec3<f32> {
    let wall = select(vec3<f32>(-1.31,1.28,-7.55),vec3<f32>(1.31,3.66,7.55),r>vec3<f32>(0.0));
    let distances = max((wall-p)*sign(r)/max(abs(r),vec3<f32>(0.00001)),vec3<f32>(0.0));
    let t = min(distances.x,min(distances.y,distances.z));
    let h = p+r*t;
    let blur = rough*(t+0.15)*0.9+0.012;
    let pane = smoothstep(-blur,blur,0.74-abs(h.z-bay(h.z))) * smoothstep(-blur,blur,h.y-2.06)
        * smoothstep(-blur,blur,2.96-h.y) * step(abs(h.z),7.1) * step(distances.x,t+0.001);
    let sky = mix(away_sky(),sun_sky(),step(0.0,h.x))*light.vehicle.x*(smoothstep(2.18,2.62,h.y)*0.72+0.28);
    let level = max(light.vehicle.y,0.16);
    let ambient = (sun_sky()+away_sky())*0.11*light.vehicle.x+WARM*level*0.2;
    var c = mix(vec3<f32>(0.17,0.05,0.024)*ambient,sky,pane);
    if distances.y <= t+0.001 {
        c = select(vec3<f32>(0.06,0.018,0.012),vec3<f32>(1.2,0.99,0.72),r.y>0.0)*ambient;
    }
    let table = vec3<f32>(sign(r.x)*1.14,2.34,clamp(bay(h.z),-6.3,6.3));
    let dome = vec3<f32>(0.0,3.66,clamp(bay(h.z-1.05),-8.4,6.3)+1.05);
    return c+WARM*(lamp_disc(table-p,r,0.085,rough)+0.8*lamp_disc(dome-p,r,0.12,rough))*(level*4.2+0.35);
}

fn crystal(p:vec3<f32>, v:vec3<f32>, n:vec3<f32>, sunlit:f32) -> vec4<f32> {
    let nv = clamp(abs(dot(n,v)),0.0,1.0);
    let rim = pow(1.0-nv,2.2);
    let seen = reflection(p,reflect(-v,n),0.03);
    let eps = vec2<f32>(0.00001,0.0);
    let across = dot(normalize(n.xz+eps),normalize(vec2<f32>(-v.z,v.x)+eps));
    let lines = (1.0-smoothstep(0.015,0.07,abs(across-0.62)) + 0.65*(1.0-smoothstep(0.008,0.035,abs(across+0.78))))
        *(1.0-smoothstep(0.25,0.75,abs(n.y)));
    let edge = 1.0-smoothstep(0.08,0.42,nv);
    let shine = sun_sky()*1.5+WARM*max(light.vehicle.y,0.16)*0.9;
    let amber = light.sun.rgb*sunlit*0.06*(rim+0.15);
    let alpha = clamp(rim*0.66+0.075+lines*0.7+edge*0.26,0.0,0.94);
    return vec4<f32>(seen*(rim*0.8+0.3)+shine*lines*0.95+sun_sky()*edge*0.3+amber,alpha);
}

fn grain(uv:vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(noise,noise_sampler,fract(uv),0.0).rgb;
}

struct Finish {
    color:vec3<f32>,
    rough:f32,
    f0:vec3<f32>,
    caught:vec3<f32>,
    gain:f32,
    fill:f32,
    lean:f32,
}

fn finish(s:Surface, k:u32, n:vec3<f32>, texel:vec3<f32>) -> Finish {
    let p = s.p;
    let weave = grain(vec2<f32>(p.x+p.z,p.y+p.z*0.5)*5.3).b;
    let nap = grain(vec2<f32>((p.z+p.x*0.7)*1.9,p.y*1.9+p.x)).g;
    let figure = grain(p.zy*1.7+p.x*0.9).g;
    var f = Finish(s.tint,s.sr.x,vec3<f32>(s.sr.y),vec3<f32>(0.0),1.0,1.0,0.42);
    switch k {
        case 0u: {
            f.color *= texel;
            f.rough = max(figure*0.13+0.17,smoothstep(0.7,0.93,abs(n.z))*0.62);
            f.caught = vec3<f32>(0.022,0.008,0.003);
            f.gain = 1.8;
        }
        case 1u: {
            f.color *= texel;
            f.rough = figure*0.1+0.15;
            f.caught = vec3<f32>(0.01,0.004,0.002);
            f.gain = 1.4;
        }
        case 2u: {
            f.color = texel*(weave*0.4+0.8);
            f.rough = 1.0;
            f.caught = vec3<f32>(0.07,0.042,0.019);
            f.gain = 3.4;
            f.fill = 1.35;
        }
        case 3u: {
            f.color *= (weave*0.5+0.75)*(nap*0.66+0.68);
            f.rough = 0.86;
            f.caught = vec3<f32>(0.066,0.041,0.024);
            f.gain = 1.75;
            f.fill = 3.4;
        }
        case 4u: {
            f.f0 = s.tint;
            f.lean = 0.16;
        }
        case 5u: {
            f.color *= nap*0.12+0.94;
            f.caught = vec3<f32>(0.058,0.033,0.013);
            f.gain = 1.5;
            f.lean = 0.7;
            f.fill = 0.74;
        }
        case 6u: {
            f.color *= texel;
            f.gain = 1.2;
        }
        default: {}
    }
    return f;
}

fn direct(s:Surface, f:Finish, n:vec3<f32>, k:u32, sunlit:f32) -> vec3<f32> {
    let p = s.p;
    let threads = grain(vec2<f32>(p.x+p.z,p.y+p.z*0.45)*11.0).b;
    let pile = grain(vec2<f32>((p.z+p.x*0.8)*2.4,p.y*3.1)).g;
    var caught = f.caught*clamp(threads*0.9+pile*1.1-0.02,0.35,1.6);
    if k==3u || k==5u {
        let lie = pow(max(dot(n,s.sun),0.0),3.0)*0.8+0.5;
        caught *= clamp(s.tint.r/select(0.6,0.168,k==3u),0.08,1.35)*lie;
    }
    let tilted = normalize(n+s.sun*smoothstep(0.55,0.95,n.y)*f.lean);
    let diffuse = (f.color*(1.0+sunlit*(f.gain-1.0))+caught*sunlit)*select(1.0,0.0,k==4u);
    let v = normalize(s.eye-p);
    let half_ray = normalize(v+s.sun);
    let nl = max(dot(tilted,s.sun),0.0);
    let nv = max(dot(tilted,v),0.0);
    let nh = max(dot(tilted,half_ray),0.0);
    let alpha = max(f.rough*f.rough,0.01);
    let a2 = alpha*alpha;
    let denom = nh*nh*(a2-1.0)+1.0;
    let visibility = 0.5/max(0.0001,nl*sqrt(nv*nv*(1.0-a2)+a2)+nv*sqrt(nl*nl*(1.0-a2)+a2));
    let fresnel = f.f0+(vec3<f32>(1.0)-f.f0)*pow(1.0-clamp(dot(v,half_ray),0.0,1.0),5.0);
    let specular = fresnel*visibility*a2/(denom*denom);
    return (diffuse+specular)*light.sun.rgb*sunlit*nl/3.141593;
}

fn shade(s:Surface, n:vec3<f32>, v:vec3<f32>, k:u32, f:Finish, sunlit:f32) -> vec3<f32> {
    let grazing = 1.0-clamp(dot(n,v),0.0,1.0);
    let night = smoothstep(0.35,0.9,light.vehicle.y);
    let ambient = indirect(s.bake,night);
    let metal = k==4u;
    var color = f.color*ambient*select(mix(f.fill,1.0,night),0.17,metal);
    color += direct(s,f,n,k,sunlit);
    let warm = WARM*pool(s.p,n)*night;
    color += f.color*warm*select(select(1.05,2.94,k==3u),0.22,metal)*(s.bake.x*0.7+0.3);
    if k==3u {
        let sheen = f.color*1.55+vec3<f32>(0.022,0.006,0.009)*clamp(s.tint.r*9.0-0.5,0.0,1.0);
        color += sheen*(ambient*(pow(grazing,2.2)*1.5+0.04)+warm*grazing*grazing*0.5);
        color += light.sun.rgb*sunlit*pow(grazing,3.0)*vec3<f32>(1.0,0.7,0.5)*0.03;
    } else if k!=2u && k!=6u {
        let fresnel = f.f0+(vec3<f32>(1.0)-f.f0)*pow(grazing,5.0)*select(0.8,1.0,metal);
        color += reflection(s.p,reflect(-v,n),f.rough)*fresnel*(s.bake.x*0.65+0.35)*select(1.0,1.15,k<2u);
    }
    let under = max(-n.y,0.0)*(smoothstep(-1.31,1.31,s.p.x)*0.55+0.45);
    return color+f.color*light.sun.rgb*vec3<f32>(1.0,0.5,0.38)*under*0.034;
}

@fragment
fn fragment(s:Surface, @builtin(front_facing) front:bool) -> FragmentOutput {
    let k = u32(glow_kind.w);
    if !front && k!=5u && k!=6u && k!=7u { discard; }
    let n = normalize(select(-s.normal,s.normal,front));
    let v = normalize(s.eye-s.p);
    let sunlit = window_sun(s.p,s.sun);
    var out: FragmentOutput;
    if k==8u {
        out.color = crystal(s.p,v,n,sunlit);
    } else if k==7u {
        let pleat = sin(s.uv.x*188.49556)*0.14*s.sr.y+1.0;
        let strength = s.sr.x*(max(light.vehicle.y,0.15)*0.62+0.09);
        let silk = light.sun.rgb*(0.55/3.141593)*max(dot(n,s.sun),0.0);
        out.color = vec4<f32>(s.tint*pleat*(silk+strength+0.055),1.0);
    } else {
        let uv = select(s.uv,s.p.xz/0.64+vec2<f32>(0.5,0.0),k==2u);
        let texel = textureSampleLevel(atlas,atlas_sampler,fract(vec2<f32>(uv.x,1.0-uv.y)),0.0);
        if k==6u && texel.a<=0.5 { discard; }
        let f = finish(s,k,n,texel.rgb);
        out.color = vec4<f32>(shade(s,n,v,k,f,sunlit),1.0);
    }
    return out;
}
