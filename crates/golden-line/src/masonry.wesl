// Textures store independent tone, mortar, grain and occlusion samples.
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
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

struct Surface {
    colour: vec3<f32>,
    slope: vec2<f32>,
    roughness: f32,
    horizon: f32,
    occlusion: f32,
    emission: vec3<f32>,
};

fn stone(uv:vec2<f32>, world:vec3<f32>, up:f32, s:vec4<f32>, wall:vec3<f32>) -> Surface {
    let kind = wall.z;
    let dressed = abs(kind-1.0)<0.5 || abs(kind-5.0)<0.5;
    let coping = abs(kind-2.0)<0.5;
    let pitched = abs(kind-4.0)<0.5;
    let rubble = abs(kind-7.0)<0.5;
    let size = select(vec2<f32>(0.25),vec2<f32>(0.19),dressed || coping);
    let st = uv*select(select(size,vec2<f32>(0.074,0.148),pitched),vec2<f32>(0.31),rubble);
    let a = textureSample(sheet,sheet_sampler,st);
    let b = textureSample(slopes,slopes_sampler,st);
    let tone = select(select(select(0.62,0.95,pitched),0.34,dressed),0.3,rubble);
    var c = mix(vec3<f32>(0.234551,0.223228,0.191202),vec3<f32>(0.274677,0.223228,0.168269),wall.x)*((a.r-0.5)*tone+1.0)*((a.b-0.5)*0.62+1.0);
    c *= vec3<f32>(1.0)+vec3<f32>(0.22,0.03,-0.2)*((b.z-0.5)*0.55);
    c *= mix(vec3<f32>(1.0),vec3<f32>(1.12,0.86,0.66),smoothstep(0.84,0.95,b.z)*0.6);
    c *= 1.0-0.36*smoothstep(0.82,0.95,a.r);
    let mortar = select(vec3<f32>(0.401978,0.376262,0.313989),vec3<f32>(0.102242,0.086500,0.051269),pitched || rubble);
    let amount = select(select(select(0.68,0.42,pitched),0.4,dressed),0.22,rubble);
    c = mix(c,mortar,a.g*amount)*mix(1.0,a.a,select(0.72,0.44,pitched || rubble))*select(1.0,1.3,dressed);
    let growth = noise(uv/vec2<f32>(4.0,2.0)+vec2<f32>(0.53,0.19)).g*0.68+noise(uv).g*0.32;
    c = select(c,mix(c*vec3<f32>(0.47,0.43,0.35),vec3<f32>(0.033105,0.035601,0.010330),smoothstep(0.5,0.67,growth)*0.85),rubble);
    let plane = vec2<f32>(world.x+world.z*0.71,world.y);
    let big = noise(plane/32.0).g;
    let mid = noise(plane/8.0+vec2<f32>(0.37,0.19)).g;
    let broad = noise((world.xz+vec2<f32>(world.y*0.31,0.0))/128.0).r;
    c *= (broad-0.5)*0.42+1.0;
    c = mix(c,c*vec3<f32>(0.55,0.52,0.5),smoothstep(0.52,0.76,big)*0.75);
    c = mix(c,vec3<f32>(0.450786,0.423268,0.313989),smoothstep(0.66,0.84,mid)*smoothstep(0.35,0.65,1.0-big)*0.42);

    let run = uv.x+world.x*0.13;
    let streak = noise(vec2<f32>(run/5.2,world.y/48.0)).g;
    let stain = noise(vec2<f32>(run/2.9+0.43,world.y/24.0)).b;
    let wash = noise(vec2<f32>(run/7.4+0.71,world.y/64.0)).g;
    let under = exp(-s.x*0.085)*step(kind,0.5);
    let pale = smoothstep(0.52,0.72,streak*0.65+stain*0.35)*under;
    let dark = smoothstep(0.5,0.7,wash*0.7+stain*0.3)*(under*0.8+0.22);
    c = mix(c*(1.0-0.51*dark),vec3<f32>(0.584078,0.558340,0.479320),pale*select(0.7,0.34,abs(kind-0.3)<0.1));
    c *= 1.0-exp(-s.x*1.9)*0.42*step(kind,0.5);

    let sod = noise(uv/8.0+vec2<f32>(0.13,0.57)).g*0.5+noise(uv/2.0).b*0.25
        +noise(uv/16.0+vec2<f32>(0.71,0.3)).r*0.36+a.g*0.2+smoothstep(0.5,0.75,big)*0.08;
    let course = smoothstep(0.9,0.97,fract(uv.y/0.62+noise(uv/8.0).g*0.35));
    let bank = c*0.62*vec3<f32>(0.97,0.99,1.0)*(1.0-course*0.4);
    let grass = mix(vec3<f32>(0.034340,0.035601,0.010330),vec3<f32>(0.177888,0.144128,0.036889),noise(uv).b);
    c = select(c,mix(bank,grass,smoothstep(0.55,0.8,sod)*0.95),pitched);

    let moss = noise((world.xz+world.y*0.5)/4.0).g*0.6+noise(world.xz+world.y).b*0.4;
    let cap = select(0.0,0.34,coping)+up*0.5;
    let foot = 1.0-smoothstep(0.3,4.5,s.y);
    let mask = smoothstep(0.66,0.84,moss+cap*0.2+foot*0.2+(1.0-smoothstep(0.1,1.2,s.x))*0.09);
    let cover = mask*max(max(cap,foot),(1.0-smoothstep(0.2,2.5,s.x))*0.45);
    c = mix(c,mix(vec3<f32>(0.034340,0.036889,0.014444),vec3<f32>(0.109462,0.097587,0.027321),moss),clamp(cover,0.0,0.8));
    c *= 1.0-0.266*up*smoothstep(0.4,0.7,mid);
    c = mix(c,vec3<f32>(0.012,0.011,0.01),clamp(s.w*(mid*0.7+0.5),0.0,0.9));
    let slope = (b.xy-0.5)*4.0*select(select(1.15,0.62,pitched),0.5,rubble);
    let reveal = abs(kind-5.0)<0.5;
    let glow = select(vec3<f32>(0.0),c*light.sky.rgb*(light.eye.x*0.05),reveal);
    return Surface(c*s.z,slope,0.94-dark*0.12,select(wall.y,100.0,reveal),s.z,glow);
}

fn turf(uv:vec2<f32>, data:vec4<f32>) -> Surface {
    let bent = uv+(noise(uv/vec2<f32>(1.7,2.3)+vec2<f32>(0.07,0.41)).rg-0.5)*0.9;
    let broad = noise(uv/vec2<f32>(11.0,7.0)+vec2<f32>(0.17,0.53)).g;
    let mid = noise(uv/vec2<f32>(2.2,1.6)+vec2<f32>(0.31,0.77)).g;
    let thatch = noise(bent/vec2<f32>(0.62,0.78)).b;
    let tuft = noise(bent/0.8+vec2<f32>(0.63,0.11)).a;
    var c = mix(vec3<f32>(0.027321,0.016807,0.006995),vec3<f32>(0.201556,0.138432,0.036889),smoothstep(0.34,0.66,mid+(thatch-0.5)*0.5));
    c = mix(c,mix(vec3<f32>(0.011612,0.019382,0.005182),vec3<f32>(0.093059,0.116971,0.023153),thatch),smoothstep(0.47,0.6,broad+(mid-0.5)*0.45));
    c = mix(c,vec3<f32>(0.102242,0.035601,0.009721),smoothstep(0.6,0.72,noise(uv/vec2<f32>(6.0,4.0)+vec2<f32>(0.71,0.29)).g)*0.7);
    c *= ((thatch-0.5)*0.35+1.0)*(smoothstep(0.05,0.75,tuft)*0.75+0.5);
    let slope = (textureSample(slopes,slopes_sampler,bent/1.3).xy-0.5)*4.4;
    if (data.x+(mid-0.5)*1.5+(thatch-0.5)*0.5<=0.42) { discard; }
    return Surface(c,slope,0.97,data.y,1.0,vec3<f32>(0.0));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in,front);
    let normal = normalize(in.world_normal);
    let data = in.color;
    let mode = in.world_tangent.w;
    let world = in.world_position.xyz;
    let into = max(0.0,dot(normalize(world-view.world_position.xyz),light.sun.xyz));
    var material: Surface;
    if mode < 0.5 {
        material = stone(in.uv,world+vec3<f32>(0.0,0.0,light.eye.z),smoothstep(0.55,0.9,normal.y),data,in.world_tangent.xyz);
    } else if mode < 1.5 {
        material = turf(in.uv,data);
    } else if mode < 2.5 {
        let c = clamp(data.xyz,vec3<f32>(0.0),vec3<f32>(1.0));
        let glow = c*light.colour.rgb*((pow(into,3.0)*0.9+0.04)*clamp(in.uv.y,0.0,1.0)*light.sun.w);
        material = Surface(c,vec2<f32>(0.0),0.82,data.w,1.0,glow);
    } else {
        let tex = textureSample(sheet,sheet_sampler,in.uv);
        if tex.a < 0.45 { discard; }
        let green = mix(vec3<f32>(0.62,0.68,0.55),vec3<f32>(1.14,0.93,0.56),clamp(data.x,0.0,1.0));
        let c = tex.rgb*mix(green,vec3<f32>(1.75,0.76,0.32),clamp(data.x-1.0,0.0,1.0))*0.7;
        let glow = c*vec3<f32>(1.4,1.05,0.35)*light.colour.rgb*((pow(into,4.0)*0.75+0.02)*light.sun.w);
        material = Surface(c,vec2<f32>(0.0),0.78,data.y,1.0,glow);
    }
    let n = normalize(normal+lean(normal,material.slope));
    let sun = smoothstep(material.horizon-0.014,material.horizon+0.03,light.sky.w);
    pbr.directional_shadow_factor *= sun;
    pbr.material.base_color = vec4<f32>(material.colour,1.0);
    pbr.material.perceptual_roughness = material.roughness;
    pbr.N = n;
    pbr.world_normal = normal;
    pbr.diffuse_occlusion = vec3<f32>(material.occlusion);
    pbr.specular_occlusion = material.occlusion;
    let lighting = apply_pbr_lighting(pbr);
    let hemi = material.colour*light.hemi.rgb*(0.5*n.y*light.hemi.w*0.3183099*material.occlusion);
    let glow = material.emission*select(1.0,sun,mode>1.5);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr,vec4<f32>(lighting.rgb+hemi+glow,1.0));
    return out;
}
