struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    cascades: array<mat4x4<f32>, 4>,
    cascade_texel: vec4<f32>,
    mirror: mat4x4<f32>,
    mirror_place: vec4<f32>,
    camera: vec4<f32>,
    forward: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    anchor: vec4<f32>,
    screen: vec4<f32>,
    depth: vec4<f32>,
    time: vec4<f32>,
    sky_top: vec4<f32>,
    fog_color: vec4<f32>,
    fog_range: vec4<f32>,
    sunrise: vec4<f32>,
    sun: vec4<f32>,
    moon: vec4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient_up: vec4<f32>,
    ambient_down: vec4<f32>,
    map_ambient: vec4<f32>,
    map_sky: vec4<f32>,
    map_block: vec4<f32>,
    cloud_color: vec4<f32>,
    cloud_place: vec4<f32>,
    flash: vec4<f32>,
    water_tint: vec4<f32>,
    water_fog: vec4<f32>,
    water: vec4<f32>,
    weather: vec4<f32>,
    effects: vec4<f32>,
    past: mat4x4<f32>,
    steady: vec4<f32>,
};

override EFFECTS: bool = true;

const PI: f32 = 3.14159265;
const OVERWORLD: f32 = 0.0;
const NETHER: f32 = 1.0;
const END: f32 = 2.0;
const CLOUD_CELL: f32 = 12.0;
const CLOUD_HEIGHT: f32 = 4.0;
const WAVE_UNIT: f32 = 0.00153398079;

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var environment: texture_2d<f32>;
@group(0) @binding(3) var end_sky: texture_2d<f32>;
@group(0) @binding(4) var end_portal: texture_2d<f32>;
@group(0) @binding(5) var cloud_mask: texture_2d<f32>;
@group(0) @binding(6) var ripples: texture_2d<f32>;
@group(0) @binding(7) var sprite_sampler: sampler;
@group(0) @binding(8) var repeat_linear: sampler;
@group(0) @binding(9) var clamp_linear: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return c * (c * (c * 0.305306011 + 0.682171111) + 0.012522878);
}

fn to_gamma(c: vec3<f32>) -> vec3<f32> {
    return max(1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(0.416666667)) - 0.055, vec3<f32>(0.0));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn pixel_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn grain(pixel: vec2<f32>) -> f32 {
    var at = fract(pixel.xyx * 0.1031);
    at = at + dot(at, at.yzx + 33.33);
    return fract((at.x + at.y) * at.z);
}

fn rolling_noise(pixel: vec2<f32>) -> f32 {
    return fract(pixel_noise(pixel) + globals.time.w);
}

fn hash_cell(p: vec2<f32>) -> vec2<f32> {
    let r = fract(p.xyx * vec3<f32>(0.1031, 0.1030, 0.0973));
    let s = r + dot(r, r.yzx + 33.33);
    return fract((s.xx + s.yz) * s.zy);
}

fn soft_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let along = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), p - cell);
    let low = mix(hash_cell(cell).x, hash_cell(cell + vec2<f32>(1.0, 0.0)).x, along.x);
    let high = mix(hash_cell(cell + vec2<f32>(0.0, 1.0)).x, hash_cell(cell + 1.0).x, along.x);
    return mix(low, high, along.y);
}

fn light_curve(level: f32) -> f32 {
    return level / (4.0 - 3.0 * level);
}

fn lift(color: vec3<f32>) -> vec3<f32> {
    let peak = max(max(color.r, max(color.g, color.b)), 1e-4);
    let rest = 1.0 - peak;
    let lifted = (1.0 - rest * rest * rest * rest) / peak;
    return color * (1.0 + (lifted - 1.0) * globals.ambient_up.w);
}

fn light_level(level: f32) -> f32 {
    let curved = light_curve(clamp(level, 0.0, 1.0));
    let rest = 1.0 - curved;
    return pow(mix(curved, 1.0 - rest * rest * rest * rest, globals.ambient_up.w), 2.2);
}

fn lightmap(sky: f32, block: f32) -> vec3<f32> {
    let centered = 2.0 * block - 1.0;
    let tint = mix(globals.map_block.rgb, vec3<f32>(1.0), 0.9 * centered * centered);
    let raw = globals.map_ambient.rgb + globals.map_sky.rgb * light_curve(sky) + tint * light_curve(block) * 1.4;
    return lift(clamp(raw, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn is_ortho() -> bool {
    return globals.camera.w > 0.5;
}

fn view_ray(rel: vec3<f32>) -> vec4<f32> {
    let delta = rel - globals.camera.xyz;
    if (is_ortho()) {
        return vec4<f32>(globals.forward.xyz, dot(delta, globals.forward.xyz));
    }
    let distance = max(length(delta), 1e-4);
    return vec4<f32>(delta / distance, distance);
}

fn screen_ray(shifted: vec2<f32>) -> vec3<f32> {
    let ndc = shifted - globals.steady.xy;
    if (is_ortho()) {
        let level = normalize(vec3<f32>(globals.forward.x + 1e-4, 0.0, globals.forward.z));
        return normalize(level + vec3<f32>(0.0, ndc.y * 0.7 + 0.45, 0.0));
    }
    let tangent = globals.forward.w;
    return normalize(globals.forward.xyz + globals.right.xyz * (ndc.x * globals.right.w * tangent) + globals.up.xyz * (ndc.y * tangent));
}

fn uv_to_ndc(uv: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

fn world_at(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let world = globals.inv_view_proj * vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    return world.xyz / world.w;
}

fn linear_depth(depth: f32) -> f32 {
    if (is_ortho()) {
        return globals.depth.x + (1.0 - depth) * (globals.depth.y - globals.depth.x);
    }
    return globals.depth.x * globals.depth.y / (globals.depth.x + depth * (globals.depth.y - globals.depth.x));
}

fn ramp(value: f32, start: f32, end: f32) -> f32 {
    return clamp((value - start) / max(end - start, 1e-3), 0.0, 1.0);
}

fn vanilla_fog(rel: vec3<f32>) -> f32 {
    let delta = rel - globals.camera.xyz;
    let ray = view_ray(rel);
    let cylinder = select(max(length(delta.xz), abs(delta.y)), ray.w, is_ortho());
    return max(ramp(ray.w, globals.fog_range.x, globals.fog_range.y), ramp(cylinder, globals.fog_range.z, globals.fog_range.w));
}

fn world_xz(rel: vec3<f32>) -> vec2<f32> {
    return rel.xz + globals.anchor.xz;
}

fn snap_texel(texel: vec2<f32>, width: vec2<f32>) -> vec2<f32> {
    let center = round(texel) - 0.5;
    return center + clamp((texel - center - 0.5) / width + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
}

fn sprite(uv: vec2<f32>) -> vec4<f32> {
    let texel = uv * vec2<f32>(textureDimensions(atlas));
    return sprite_texel(texel, dpdx(texel), dpdy(texel));
}

fn sprite_texel(texel: vec2<f32>, raw_dx: vec2<f32>, raw_dy: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(atlas));
    let longest = max(max(length(raw_dx), length(raw_dy)), 1e-5);
    let shrink = min(select(1.0, 0.8, EFFECTS), 14.0 / longest);
    let dx = raw_dx * shrink;
    let dy = raw_dy * shrink;
    let width = max(sqrt(dx * dx + dy * dy), vec2<f32>(1e-5));
    return textureSampleGrad(atlas, sprite_sampler, snap_texel(texel, width) / size, dx / size, dy / size);
}

fn cover_mask(coverage: f32, pixel: vec2<f32>) -> u32 {
    let count = u32(clamp(floor(coverage * 4.0 + rolling_noise(pixel)), 0.0, 4.0));
    return 0xfu >> (4u - count);
}

fn share_of(place: f32) -> vec2<f32> {
    let start = floor(place / 4096.0);
    return vec2<f32>(start, place - start * 4096.0) / 4095.0;
}

fn share_size(place: f32) -> f32 {
    let share = share_of(place);
    return share.y - share.x;
}

fn share_mask(place: f32, pixel: vec2<f32>) -> u32 {
    let share = share_of(place);
    return cover_mask(share.y, pixel) & ~cover_mask(share.x, pixel);
}

fn screen_corner(index: u32) -> vec2<f32> {
    return vec2<f32>(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
}
