@group(1) @binding(0) var shadow_map: texture_depth_2d_array;
@group(1) @binding(1) var shadow_compare: sampler_comparison;

struct Material {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    face: f32,
    occlusion: f32,
    sky: f32,
    block: f32,
    emissive: f32,
    foliage: f32,
};

fn shadow_tap(uv: vec2<f32>, layer: i32, depth: f32) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_compare, uv, layer, depth);
}

fn shadow_filter(uv: vec2<f32>, layer: i32, depth: f32) -> f32 {
    let size = vec2<f32>(textureDimensions(shadow_map));
    let texel = uv * size;
    let base = floor(texel + 0.5);
    let s = texel.x + 0.5 - base.x;
    let t = texel.y + 0.5 - base.y;
    let origin = base - 0.5;
    let weight_u = vec3<f32>(4.0 - 3.0 * s, 7.0, 1.0 + 3.0 * s);
    let weight_v = vec3<f32>(4.0 - 3.0 * t, 7.0, 1.0 + 3.0 * t);
    let u = (vec3<f32>((3.0 - 2.0 * s) / weight_u.x - 2.0, (3.0 + s) / 7.0, s / weight_u.z + 2.0) + origin.x) / size.x;
    let v = (vec3<f32>((3.0 - 2.0 * t) / weight_v.x - 2.0, (3.0 + t) / 7.0, t / weight_v.z + 2.0) + origin.y) / size.y;
    let low = vec3<f32>(shadow_tap(vec2<f32>(u.x, v.x), layer, depth), shadow_tap(vec2<f32>(u.y, v.x), layer, depth), shadow_tap(vec2<f32>(u.z, v.x), layer, depth));
    let mid = vec3<f32>(shadow_tap(vec2<f32>(u.x, v.y), layer, depth), shadow_tap(vec2<f32>(u.y, v.y), layer, depth), shadow_tap(vec2<f32>(u.z, v.y), layer, depth));
    let high = vec3<f32>(shadow_tap(vec2<f32>(u.x, v.z), layer, depth), shadow_tap(vec2<f32>(u.y, v.z), layer, depth), shadow_tap(vec2<f32>(u.z, v.z), layer, depth));
    return dot(vec3<f32>(dot(low, weight_u), dot(mid, weight_u), dot(high, weight_u)), weight_v) / 144.0;
}

fn cascade_at(rel: vec3<f32>, layer: i32) -> vec4<f32> {
    let clip = globals.cascades[layer] * vec4<f32>(rel, 1.0);
    let edge = max(max(abs(clip.x), abs(clip.y)), select(0.0, 2.0, clip.z < 0.0 || clip.z > 1.0));
    return vec4<f32>(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5, clip.z, edge);
}

fn direct_visibility(rel: vec3<f32>, normal: vec3<f32>, sky: f32) -> f32 {
    let open = smoothstep(0.80, 0.97, sky);
    if (globals.light_dir.w < 0.5) {
        return open;
    }
    let slope = 1.0 - clamp(dot(normal, globals.light_dir.xyz), 0.0, 1.0);
    var lit = 0.0;
    var weight = 1.0;
    for (var layer = 0; layer < 4; layer = layer + 1) {
        let texel = globals.cascade_texel[layer];
        let at = cascade_at(rel + normal * texel * (0.8 + 1.6 * slope), layer);
        if (at.w >= 0.98) {
            continue;
        }
        let share = 1.0 - smoothstep(0.82, 0.97, at.w);
        lit = lit + weight * share * shadow_filter(at.xy, layer, at.z);
        weight = weight * (1.0 - share);
        if (weight < 0.004) {
            break;
        }
    }
    return (lit + weight * open) * smoothstep(0.0, 0.2, sky);
}

fn shadow_point(rel: vec3<f32>) -> f32 {
    if (globals.light_dir.w < 0.5) {
        return 1.0;
    }
    for (var layer = 1; layer < 4; layer = layer + 1) {
        let at = cascade_at(rel, layer);
        if (at.w < 0.97) {
            return shadow_tap(at.xy, layer, at.z);
        }
    }
    return 1.0;
}

fn torch_light(level: f32) -> vec3<f32> {
    let reach = clamp(level, 0.0, 1.0);
    return mix(vec3<f32>(1.0, 0.50, 0.20), vec3<f32>(1.0, 0.78, 0.50), reach * reach) * (light_level(reach) * 1.45);
}

fn ambient_light(normal: vec3<f32>, sky: f32) -> vec3<f32> {
    let dome = mix(globals.ambient_down.rgb, globals.ambient_up.rgb, normal.y * 0.5 + 0.5) * light_level(sky);
    return dome + floor_light(dome);
}

fn floor_light(dome: vec3<f32>) -> vec3<f32> {
    let light = to_linear(lift(globals.map_ambient.rgb));
    let gray = mix(light, vec3<f32>(luma(light)), 0.45);
    if (globals.map_ambient.g > 0.55) {
        return gray * (0.9 * clamp(1.0 - luma(dome) * 1.8, 0.0, 1.0));
    }
    return gray * select(select(1.5, 2.4, globals.sky_top.w == NETHER), 1.35, globals.sky_top.w == END);
}

fn caustics(rel: vec3<f32>) -> f32 {
    let p = world_xz(rel) + globals.light_dir.xz * rel.y;
    let t = globals.time.x;
    let a = textureSampleLevel(ripples, repeat_linear, p / 13.0 + vec2<f32>(t * 0.021, t * 0.013), 1.0).rg;
    let b = textureSampleLevel(ripples, repeat_linear, p.yx / 9.0 - vec2<f32>(t * 0.017, t * 0.024), 1.0).rg;
    let bend = length(a - b);
    return pow(1.0 - clamp(bend * 5.0, 0.0, 1.0), 3.0);
}

fn shade_surface(m: Material, rel: vec3<f32>, pixel: vec2<f32>) -> vec4<f32> {
    let ray = view_ray(rel).xyz;
    let l = globals.light_dir.xyz;
    let normal = normalize(mix(m.normal, vec3<f32>(0.0, 1.0, 0.0), m.foliage * 0.55));
    let facing = dot(normal, l);
    var visible = 0.0;
    let clear = cloud_shadow(rel);
    if (m.sky > 0.01 && luma(globals.light_color.rgb) > 0.0) {
        visible = direct_visibility(rel, m.normal, m.sky) * clear;
    }
    let wrap = clamp(mix(facing, facing * 0.62 + 0.38, m.foliage), 0.0, 1.0);
    let through = m.foliage * (clamp(-facing, 0.0, 1.0) * 0.35 + pow(clamp(dot(ray, l), 0.0, 1.0), 5.0) * 0.9);
    var beam = globals.light_color.rgb * visible * mix(1.0, m.occlusion, 0.35);
    let corner = m.occlusion * m.occlusion;
    let filled = vec3<f32>(corner) / (1.0 - 0.85 * m.albedo * (1.0 - corner));
    var ambient = ambient_light(normal, m.sky) * filled * mix(m.face, 1.0, 0.25);
    let ground = globals.light_color.rgb * mix(vec3<f32>(0.2), m.albedo, 0.75) * (l.y * (0.5 - 0.5 * normal.y));
    ambient = ambient + ground * mix(filled, vec3<f32>(1.0), 0.35) * (0.8 * light_level(m.sky) * clear);
    let veiled = globals.light_color.rgb * ((1.0 - clear) * 0.2 * (0.6 + 0.4 * normal.y) * light_level(m.sky));
    ambient = mix(ambient, vec3<f32>(luma(ambient)), (1.0 - clear) * 0.65) + veiled * filled;
    if (globals.fog_color.w > 0.5) {
        let kept = exp(-water_absorption() * max(globals.anchor.w - rel.y, 0.0));
        beam = beam * kept * (0.55 + 2.4 * caustics(rel) * clamp(facing, 0.0, 1.0));
        ambient = ambient * kept;
    }
    let torch = torch_light(m.block) * mix(corner, 1.0, 0.25) * mix(m.face, 1.0, 0.4);
    let wet = globals.weather.z * smoothstep(0.85, 0.97, m.sky) * clamp(m.normal.y, 0.0, 1.0) * (1.0 - m.foliage);
    let albedo = m.albedo * mix(1.0, 0.55, wet);
    var direct = albedo * (beam * (wrap + through) + torch);
    if (wet > 0.01) {
        let puddle = textureSampleLevel(ripples, repeat_linear, world_xz(rel) / 23.0, 2.0).rg;
        let gloss = wet * smoothstep(-0.02, 0.05, puddle.x + puddle.y);
        let mirror = reflect(ray, normalize(vec3<f32>(puddle.x * 0.25, 1.0, puddle.y * 0.25)));
        let edge = 0.03 + 0.22 * pow(1.0 - clamp(-ray.y, 0.0, 1.0), 5.0);
        direct = direct + sky_colour(vec3<f32>(mirror.x, abs(mirror.y), mirror.z)) * (gloss * edge);
    }
    let bright = smoothstep(0.10, 0.55, max(m.albedo.r, max(m.albedo.g, m.albedo.b)));
    direct = direct + m.albedo * (m.emissive * (0.5 + 1.5 * bright));
    let soft = albedo * ambient;
    let total = soft + direct;
    return vec4<f32>(total, clamp(luma(soft) / max(luma(total), 1e-4), 0.0, 1.0));
}
