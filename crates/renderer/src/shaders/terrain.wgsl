const KIND_PLAIN: u32 = 0u;
const KIND_WATER_TOP: u32 = 1u;
const KIND_WATER_SIDE: u32 = 2u;
const KIND_LAVA: u32 = 3u;
const KIND_PORTAL: u32 = 4u;
const KIND_PLANT: u32 = 5u;
const KIND_LEAVES: u32 = 6u;
const KIND_GATEWAY: u32 = 7u;
const KIND_FAR: u32 = 8u;

struct BlockVertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) shade: vec4<f32>,
    @location(4) light: vec4<f32>,
    @location(5) place: vec4<f32>,
};

struct Surface {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(perspective, centroid) color: vec4<f32>,
    @location(3) @interpolate(perspective, centroid) shade: vec4<f32>,
    @location(4) @interpolate(perspective, centroid) light: vec2<f32>,
    @location(5) @interpolate(flat) kind: u32,
    @location(6) @interpolate(flat) share: f32,
};

fn emit_surface(rel: vec3<f32>, uv: vec2<f32>, color: vec4<f32>, shade: vec4<f32>, light: vec2<f32>, kind: u32, share: f32) -> Surface {
    var out: Surface;
    out.clip = globals.view_proj * vec4<f32>(rel, 1.0);
    out.rel = rel;
    out.uv = uv;
    out.color = color;
    if (!EFFECTS) {
        out.color = vec4<f32>(color.rgb * shade.x * shade.y * lightmap(light.x, light.y), color.a);
    }
    out.shade = shade;
    out.light = light;
    out.kind = kind;
    out.share = share;
    return out;
}

fn wind(rel: vec3<f32>, weight: f32) -> vec3<f32> {
    if (!EFFECTS || weight <= 0.0 || globals.time.y < 0.5) {
        return vec3<f32>(0.0);
    }
    let p = world_xz(rel) * WAVE_UNIT;
    let t = globals.time.x;
    let gust = 0.55 + 0.45 * sin(dot(p, vec2<f32>(21.0, 13.0)) - t * 0.7) * sin(dot(p, vec2<f32>(-9.0, 17.0)) - t * 0.43);
    let force = weight * (0.10 + 0.22 * gust) * (1.0 + globals.weather.x * 0.9);
    let lean = 0.35 * gust + 0.5 * sin(dot(p, vec2<f32>(410.0, 330.0)) - t * 2.3) + 0.25 * sin(dot(p, vec2<f32>(-890.0, 1310.0)) + rel.y * 0.9 - t * 4.1);
    let cross_lean = 0.45 * sin(dot(p, vec2<f32>(-520.0, 470.0)) + rel.y * 0.6 - t * 1.9);
    return vec3<f32>(lean * 0.86 + cross_lean * 0.5, -abs(lean) * 0.22 * weight, lean * 0.5 - cross_lean * 0.86) * force;
}

fn block_position(in: BlockVertex, kind: u32) -> vec3<f32> {
    let rel = in.position + in.place.xyz;
    if (kind == KIND_PLANT || kind == KIND_LEAVES) {
        return rel + wind(rel, in.shade.z);
    }
    return rel;
}

@vertex
fn vs_block(in: BlockVertex) -> Surface {
    let code = u32(in.light.z * 255.0 + 0.5);
    var shade = in.shade;
    let far_wall = code >= KIND_FAR && is_wall(shade.x);
    if (far_wall || (code & (KIND_FAR - 1u)) == KIND_WATER_TOP) {
        shade.y = 1.0;
    }
    var out = emit_surface(block_position(in, code), in.uv, in.color, shade, in.light.xy, code, in.place.w);
    if (far_wall) {
        out.shade.y = 1.0 - 0.4 * in.shade.z / in.shade.y;
        out.shade.z = in.shade.z * 255.0;
        out.kind = code | (u32(in.light.w * 255.0 + 0.5) << 8u);
    }
    return out;
}

fn is_wall(face_shade: f32) -> bool {
    return face_shade > 0.55 && face_shade < 0.9;
}

fn surface_normal(rel: vec3<f32>) -> vec3<f32> {
    let n = normalize(cross(dpdx(rel), dpdy(rel)));
    return n * select(1.0, -1.0, dot(n, view_ray(rel).xyz) > 0.0);
}

fn tile_corner(tile: u32) -> vec2<f32> {
    return vec2<f32>(vec2<u32>(tile & 127u, tile >> 7u) * 32u + 8u);
}

fn block_sprite(at: vec2<f32>, tile: u32) -> vec4<f32> {
    return sprite_texel(tile_corner(tile) + fract(at) * 16.0, dpdx(at) * 16.0, dpdy(at) * 16.0);
}

fn far_colour(in: Surface) -> vec4<f32> {
    var seen = in;
    var at = in.rel.xz;
    let tiles = vec2<u32>(round(in.uv * 65535.0));
    var tile = tiles.x;
    if (is_wall(in.shade.x)) {
        at = vec2<f32>(select(in.rel.x, in.rel.z, in.shade.x < 0.7), -in.rel.y);
        let ao = max(in.shade.y, 0.6);
        if (EFFECTS) {
            seen.shade.y = ao;
        } else {
            seen.color = vec4<f32>(in.color.rgb * ao, in.color.a);
        }
        if (in.shade.z > f32(in.kind >> 8u) && tiles.y != 0u) {
            tile = tiles.y;
            if (EFFECTS) {
                seen.color = vec4<f32>(1.0);
            }
        }
    }
    seen.kind = in.kind & (KIND_FAR - 1u);
    return terrain_colour(seen, block_sprite(at, tile));
}

fn terrain_colour(in: Surface, texel: vec4<f32>) -> vec4<f32> {
    if (!EFFECTS) {
        return vec4<f32>(atmosphere(texel.rgb * in.color.rgb, in.rel), 0.0);
    }
    var m: Material;
    m.albedo = to_linear(texel.rgb * in.color.rgb);
    m.normal = surface_normal(in.rel);
    m.face = in.shade.x;
    m.occlusion = in.shade.y;
    m.sky = in.light.x;
    m.block = in.light.y;
    m.emissive = in.shade.w;
    m.foliage = 0.0;
    if (in.kind == KIND_PLANT) {
        m.foliage = 1.0;
        m.emissive = 0.0;
    } else if (in.kind == KIND_LEAVES) {
        m.foliage = 0.6;
    } else if (in.kind == KIND_LAVA) {
        m.emissive = 1.15;
    }
    let lit = shade_surface(m, in.rel, in.clip.xy);
    let air = air_between(in.rel);
    let clear = lit.rgb * air.through;
    let seen = clear + air.glow;
    let share = select(0.0, lit.a, globals.effects.x > 0.0);
    return vec4<f32>(seen, share * luma(clear) / max(luma(seen), 1e-4));
}

@fragment
fn fs_solid(in: Surface) -> @location(0) vec4<f32> {
    if (in.kind >= KIND_FAR) {
        return far_colour(in);
    }
    return terrain_colour(in, sprite(in.uv));
}

struct Cutout {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) mask: u32,
};

fn cut_out(in: Surface, texel: vec4<f32>, limit: f32) -> Cutout {
    let edge = max(fwidth(texel.a), 1e-4);
    let coverage = clamp((texel.a - limit) / edge + 0.5, 0.0, 1.0);
    let mask = cover_mask(coverage, in.clip.xy) & share_mask(in.share, in.clip.xy);
    if (mask == 0u) {
        discard;
    }
    return Cutout(terrain_colour(in, texel), mask);
}

@fragment
fn fs_fading(in: Surface) -> Cutout {
    let mask = share_mask(in.share, in.clip.xy);
    if (mask == 0u) {
        discard;
    }
    if (in.kind >= KIND_FAR) {
        return Cutout(far_colour(in), mask);
    }
    return Cutout(terrain_colour(in, sprite(in.uv)), mask);
}

@fragment
fn fs_cutout(in: Surface) -> Cutout {
    return cut_out(in, sprite(in.uv), 0.5);
}

const PORTAL_COLORS = array<vec3<f32>, 16>(
    vec3<f32>(0.022087, 0.098399, 0.110818),
    vec3<f32>(0.011892, 0.095924, 0.089485),
    vec3<f32>(0.027636, 0.101689, 0.100326),
    vec3<f32>(0.046564, 0.109883, 0.114838),
    vec3<f32>(0.064901, 0.117696, 0.097189),
    vec3<f32>(0.063761, 0.086895, 0.123646),
    vec3<f32>(0.084817, 0.111994, 0.166380),
    vec3<f32>(0.097489, 0.154120, 0.091064),
    vec3<f32>(0.106152, 0.131144, 0.195191),
    vec3<f32>(0.097721, 0.110188, 0.187229),
    vec3<f32>(0.133516, 0.138278, 0.148582),
    vec3<f32>(0.070006, 0.243332, 0.235792),
    vec3<f32>(0.196766, 0.142899, 0.214696),
    vec3<f32>(0.047281, 0.315338, 0.321970),
    vec3<f32>(0.204675, 0.390010, 0.302066),
    vec3<f32>(0.080955, 0.314821, 0.661491),
);

fn portal_colour(pixel: vec2<f32>, layers: i32) -> vec3<f32> {
    var colors = PORTAL_COLORS;
    let screen = vec2<f32>(pixel.x * globals.screen.z, 1.0 - pixel.y * globals.screen.w);
    var color = textureSampleLevel(end_sky, repeat_linear, screen, 0.0).rgb * colors[0];
    for (var i = 0; i < layers; i = i + 1) {
        let layer = f32(i + 1);
        let moved = screen * 0.5 + 0.25 + vec2<f32>(17.0 / layer, (2.0 + layer / 1.5) * globals.time.z * 1.5);
        let angle = radians((layer * layer * 4321.0 + layer * 9.0) * 2.0);
        let scale = (4.5 - layer / 4.0) * 2.0;
        let c = cos(angle);
        let s = sin(angle);
        let uv = scale * vec2<f32>(moved.x * c - moved.y * s, moved.x * s + moved.y * c);
        color = color + textureSampleLevel(end_portal, repeat_linear, uv, 0.0).rgb * colors[i];
    }
    return color;
}

@fragment
fn fs_translucent(in: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (in.kind == KIND_PORTAL || in.kind == KIND_GATEWAY) {
        let deep = portal_colour(in.clip.xy, select(15, 16, in.kind == KIND_GATEWAY));
        if (!EFFECTS) {
            return vec4<f32>(atmosphere(deep, in.rel), share_size(in.share));
        }
        return vec4<f32>(atmosphere(to_linear(deep) * 3.2, in.rel), share_size(in.share));
    }
    var texel = sprite(in.uv);
    if (in.kind >= KIND_FAR) {
        texel = block_sprite(in.rel.xz, u32(round(in.uv.x * 65535.0)));
    }
    let alpha = texel.a * in.color.a * share_size(in.share);
    let kind = in.kind & (KIND_FAR - 1u);
    let watery = kind == KIND_WATER_TOP || kind == KIND_WATER_SIDE;
    if (alpha < 0.004 || !(front || watery)) {
        discard;
    }
    if (!EFFECTS) {
        return vec4<f32>(atmosphere(texel.rgb * in.color.rgb, in.rel), alpha);
    }
    var m: Material;
    m.albedo = to_linear(texel.rgb * in.color.rgb);
    m.normal = surface_normal(in.rel);
    m.face = in.shade.x;
    m.occlusion = in.shade.y;
    m.sky = in.light.x;
    m.block = in.light.y;
    m.emissive = in.shade.w;
    m.foliage = 0.35;
    let lit = shade_surface(m, in.rel, in.clip.xy).rgb;
    let ray = view_ray(in.rel).xyz;
    let grazing = 1.0 - clamp(-dot(ray, m.normal), 0.0, 1.0);
    let sheen = (0.03 + 0.55 * pow(grazing, 5.0)) * light_level(in.light.x) * share_size(in.share);
    let mirror = reflect(ray, m.normal);
    let sky = sky_colour(normalize(vec3<f32>(mirror.x, abs(mirror.y) + 0.02, mirror.z)));
    let cover = clamp(alpha + sheen, 0.0, 1.0);
    let mixed = (lit * alpha + sky * sheen) / max(alpha + sheen, 1e-3);
    return vec4<f32>(atmosphere(mixed, in.rel), cover);
}
