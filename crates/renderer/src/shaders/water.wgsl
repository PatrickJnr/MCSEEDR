@group(2) @binding(0) var scene_color: texture_2d<f32>;
@group(2) @binding(1) var scene_depth: texture_2d<f32>;
@group(2) @binding(2) var scene_soft: texture_2d<f32>;
@group(2) @binding(3) var mirror_color: texture_2d<f32>;

const WAVES = array<vec4<f32>, 5>(
    vec4<f32>(270.0, 210.0, 0.035, 1.815),
    vec4<f32>(420.0, 110.0, 0.028, 2.045),
    vec4<f32>(250.0, 560.0, 0.018, 2.430),
    vec4<f32>(760.0, -180.0, 0.012, 2.743),
    vec4<f32>(-310.0, 900.0, 0.008, 3.028),
);

struct WaterSurface {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(perspective, centroid) color: vec3<f32>,
    @location(3) @interpolate(perspective, centroid) info: vec4<f32>,
    @location(4) @interpolate(perspective, centroid) light: vec2<f32>,
    @location(5) @interpolate(flat) kind: u32,
    @location(6) @interpolate(flat) share: f32,
    @location(7) @interpolate(flat) flow: vec2<f32>,
};

fn swell(p: vec2<f32>) -> vec3<f32> {
    var waves = WAVES;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 5; i = i + 1) {
        let wave = waves[i];
        let phase = dot(p, wave.xy) * WAVE_UNIT - wave.w * globals.time.x;
        sum = sum + vec3<f32>(sin(phase), wave.xy * (WAVE_UNIT * cos(phase))) * wave.z;
    }
    return sum;
}

fn swell_scale(info: vec4<f32>, rel: vec3<f32>) -> f32 {
    let calm = mix(0.4, 1.0, clamp(info.z / 4.0, 0.0, 1.0)) * mix(1.0, 0.45, info.w) * mix(0.4, 1.0, info.y);
    let far_fade = 1.0 - smoothstep(72.0, 150.0, length(rel.xz - globals.camera.xz));
    return calm * globals.water.x * (1.0 + 0.8 * globals.weather.x) * far_fade;
}

@vertex
fn vs_water(in: BlockVertex) -> WaterSurface {
    var out: WaterSurface;
    let kind = u32(in.light.z * 255.0 + 0.5);
    var rel = in.position + in.place.xyz;
    let info = in.shade * vec4<f32>(1.0, 1.0, 16.0, 1.0);
    if ((kind & (KIND_FAR - 1u)) == KIND_WATER_TOP) {
        rel.y = rel.y + swell(world_xz(rel)).x * swell_scale(info, rel);
    }
    out.clip = globals.view_proj * vec4<f32>(rel, 1.0);
    out.rel = rel;
    out.uv = in.uv;
    out.color = in.color.rgb;
    out.info = info;
    out.light = in.light.xy;
    out.kind = kind;
    out.share = in.place.w;
    out.flow = vec2<f32>(0.0);
    if (in.light.w > 0.0) {
        let angle = (in.light.w * 255.0 - 1.0) * (2.0 * PI / 254.0);
        out.flow = vec2<f32>(cos(angle), sin(angle));
    }
    return out;
}

fn ripple_layer(p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, turn: vec2<f32>, size: f32, drift: vec2<f32>) -> vec3<f32> {
    let basis = mat2x2<f32>(turn.x, turn.y, -turn.y, turn.x);
    let s = textureSampleGrad(ripples, repeat_linear, (basis * p) / size + drift * globals.time.x, (basis * dx) / size, (basis * dy) / size);
    let repeated = min(length(dx), length(dy)) / size;
    let mean = s.xy * (1.0 - smoothstep(0.012, 0.045, repeated));
    return vec3<f32>(mean * basis, max(s.z - dot(mean, mean), 0.0));
}

fn rain_rings(p: vec2<f32>) -> vec2<f32> {
    var slope = vec2<f32>(0.0);
    for (var layer = 0; layer < 2; layer = layer + 1) {
        let q = p * 1.35 + f32(layer) * vec2<f32>(0.37, 0.61);
        let cell = floor(q);
        let beat = globals.time.x * 1.7 + hash_cell(cell + f32(layer) * 91.0).x * 7.0;
        let random = hash_cell(cell + floor(beat) * vec2<f32>(3.1, 7.7));
        let age = fract(beat);
        let away = fract(q) - 0.28 - random * 0.44;
        let distance = length(away);
        let ring = (distance - age * 0.34) * 34.0;
        slope = slope + away / max(distance, 1e-3) * (sin(ring) * exp(-ring * ring * 0.22) * (1.0 - age) * 0.5);
    }
    return slope;
}

fn raw_depth(uv: vec2<f32>) -> f32 {
    let limit = vec2<i32>(globals.screen.xy) - 1;
    return textureLoad(scene_depth, clamp(vec2<i32>(uv * globals.screen.xy), vec2<i32>(0), limit), 0).r;
}

fn mirror_uv(point: vec3<f32>) -> vec2<f32> {
    let clip = globals.mirror * vec4<f32>(point, 1.0);
    let uv = vec2<f32>(clip.x, -clip.y) / max(clip.w, 1e-3) * 0.5 + 0.5;
    return clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
}

fn mirror_image(rel: vec3<f32>, ray: vec3<f32>, distance: f32, spread: f32) -> vec3<f32> {
    let foot = vec3<f32>(rel.x, globals.mirror_place.x, rel.z);
    var reach = 0.0;
    for (var i = 0; i < 3; i = i + 1) {
        let near = textureSampleLevel(mirror_color, clamp_linear, mirror_uv(foot + ray * reach), 1.0).a;
        reach = max(1.0 / max(near, 2e-4) - distance, 0.05);
    }
    let away = select(reach + distance, 1.0, is_ortho());
    let blur = 2.0 * spread * reach / away * f32(textureDimensions(mirror_color).y) / (2.0 * globals.forward.w);
    return textureSampleLevel(mirror_color, clamp_linear, mirror_uv(foot + ray * reach), log2(max(blur, 1.0))).rgb;
}

fn open_sky(origin: vec3<f32>, ray: vec3<f32>) -> vec3<f32> {
    let up = normalize(vec3<f32>(ray.x, max(ray.y, 0.015), ray.z));
    let colour = sky_colour(up);
    if (globals.sky_top.w != OVERWORLD || globals.cloud_color.a <= 0.0) {
        return colour;
    }
    let away = max(globals.cloud_place.x - origin.y, 0.0) / up.y;
    let at = (origin.xz + up.xz * away + globals.cloud_place.yz) / (CLOUD_CELL * vec2<f32>(textureDimensions(cloud_mask)));
    let cover = textureSampleLevel(cloud_mask, repeat_linear, at, 0.8).r;
    let fade = 1.0 - clamp(away / globals.cloud_place.w, 0.0, 1.0);
    let under = vec3<f32>(origin.x + up.x * away + globals.cloud_place.y, 0.8, origin.z + up.z * away + globals.cloud_place.z);
    return mix(colour, cloud_light(under, up), clamp(cover * smoothstep(0.0, 0.5, fade), 0.0, 1.0));
}

fn glint(normal: vec3<f32>, ray: vec3<f32>, roughness: f32) -> f32 {
    let l = globals.light_dir.xyz;
    let half_way = normalize(l - ray);
    let ndh = clamp(dot(normal, half_way), 0.0, 1.0);
    let ndl = clamp(dot(normal, l), 0.0, 1.0);
    let ndv = clamp(-dot(normal, ray), 0.02, 1.0);
    let a2 = max(roughness * roughness, 2e-5);
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    let fresnel = 0.02 + 0.98 * pow(1.0 - clamp(dot(half_way, l), 0.0, 1.0), 5.0);
    return min(a2 / (PI * d * d) * fresnel * ndl / (4.0 * ndv * max(ndl, 0.05)), 60.0);
}

fn exit_fresnel(cosine: f32) -> f32 {
    let sine = 1.7769 * (1.0 - cosine * cosine);
    if (sine >= 1.0) {
        return 1.0;
    }
    let bent = sqrt(1.0 - sine);
    let across = (1.333 * cosine - bent) / (1.333 * cosine + bent);
    let along = (cosine - 1.333 * bent) / (cosine + 1.333 * bent);
    return (across * across + along * along) * 0.5;
}

fn wash(p: vec2<f32>, away: f32, open: f32) -> f32 {
    let t = globals.time.x;
    let bubbles = soft_noise(p * 4.3 + vec2<f32>(t * 0.13, -t * 0.09));
    let bend = soft_noise(p * 0.55 + vec2<f32>(-t * 0.03, t * 0.04));
    let edge = 0.16 + 0.34 * bend + 0.10 * sin(t * 0.9 + bend * 9.0);
    let rim = smoothstep(-0.12, 0.12, edge - away + (bubbles - 0.5) * 0.5);
    let beat = fract((away + t * 0.28) / 1.9 + bend * 1.1);
    let line = smoothstep(0.0, 0.05, beat) * (1.0 - smoothstep(0.08, 0.22, beat));
    let torn = smoothstep(0.42, 0.62, bubbles * 0.55 + bend * 0.45);
    return max(rim * (0.35 + 0.4 * bubbles), line * torn * 0.55 * clamp(1.0 - away / 3.4, 0.0, 1.0)) * open;
}

fn rapids(p: vec2<f32>, flow: vec2<f32>) -> f32 {
    let along = vec2<f32>(dot(p, flow) - globals.time.x * 1.6, dot(p, vec2<f32>(-flow.y, flow.x)));
    return smoothstep(0.55, 0.85, soft_noise(along * vec2<f32>(0.9, 3.7))) * 0.4;
}

@fragment
fn fs_water(in: WaterSurface) -> @location(0) vec4<f32> {
    let texel = clamp(select(sprite(in.uv), vec4<f32>(0.72), in.kind >= KIND_FAR), vec4<f32>(0.5), vec4<f32>(1.0));
    let p = world_xz(in.rel);
    let dx = dpdx(p);
    let dy = dpdy(p);
    let slab = surface_normal(in.rel);
    let share = share_of(in.share);
    let turn = rolling_noise(in.clip.xy);
    if (turn < share.x || turn >= share.y) {
        discard;
    }
    let view = view_ray(in.rel);
    let ray = view.xyz;
    let top = (in.kind & (KIND_FAR - 1u)) == KIND_WATER_TOP;
    let from_below = top && slab.y < 0.0;
    let current = clamp(length(in.flow), 0.0, 1.0);
    let drift = p - in.flow * globals.time.x * select(0.0, 1.1, top);
    let patches = textureSampleLevel(ripples, repeat_linear, p / 230.0 + vec2<f32>(0.0011, 0.0017) * globals.time.x, 2.0).rg;
    let breeze = clamp(0.8 + (patches.x + patches.y) * 3.0, 0.45, 1.25);
    let detail = globals.water.y * mix(breeze, 1.3, current);
    let fine = ripple_layer(drift, dx, dy, vec2<f32>(0.7986, 0.6018), 5.3, vec2<f32>(-0.016, 0.021));
    let mid = ripple_layer(drift, dx, dy, vec2<f32>(1.0, 0.0), 13.0, vec2<f32>(0.013, 0.009));
    let broad = ripple_layer(drift, dx, dy, vec2<f32>(0.9397, -0.342), 41.0, vec2<f32>(0.005, -0.004));
    let vast = ripple_layer(drift, dx, dy, vec2<f32>(0.4695, 0.8829), 127.0, vec2<f32>(0.0017, 0.0011));
    let far = 0.45 * smoothstep(0.08, 0.7, min(length(dx), length(dy)));
    var slope = (fine.xy * 0.28 + mid.xy * 0.5) * detail + broad.xy * 0.45 + vast.xy * far;
    var variance = (fine.z * 0.08 + mid.z * 0.25) * detail * detail + broad.z * 0.2 + vast.z * far * far;
    if (globals.weather.x > 0.01 && in.light.x > 0.9) {
        slope = slope + rain_rings(p) * globals.weather.x * (1.0 - smoothstep(12.0, 40.0, view.w));
        variance = variance + 0.004 * globals.weather.x;
    }
    var normal = slab;
    var level = slab;
    var rush = current;
    if (top) {
        let up = slab * select(1.0, -1.0, from_below);
        let steep = smoothstep(0.03, 0.3, 1.0 - up.y);
        rush = current * mix(0.3, 1.0, steep);
        slope = slope + swell(p).yz * swell_scale(in.info, in.rel);
        level = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), up, steep));
        normal = normalize(level + vec3<f32>(-slope.x, 0.0, -slope.y));
    } else {
        let streak = (texel.r - 0.7) * 0.5;
        normal = normalize(slab + vec3<f32>(slope.x + streak, slope.y * 0.5, slope.y + streak) * 0.6);
    }
    let sky_gate = light_level(in.light.x);
    let uv = in.clip.xy * globals.screen.zw;
    let behind = world_at(uv, max(raw_depth(uv), 1e-6));
    let straight = max(view_ray(behind).w - view.w, 0.0);
    let moved = globals.view_proj * vec4<f32>(behind + (normal - level) * min(straight * 0.25, 0.9), 1.0);
    var seen_uv = clamp(vec2<f32>(moved.x, -moved.y) / max(moved.w, 1e-3) * 0.5 + 0.5, vec2<f32>(0.001), vec2<f32>(0.999));
    var raw = raw_depth(seen_uv);
    if (raw > in.clip.z) {
        seen_uv = uv;
        raw = raw_depth(uv);
    }
    let scene = textureSampleLevel(scene_color, clamp_linear, seen_uv, 0.0).rgb;
    if (from_below) {
        let down = -normal;
        let reflect_share = exit_fresnel(clamp(dot(ray, normal), 0.0, 1.0));
        var colour = underwater_light(reflect(ray, down)) * reflect_share;
        if (reflect_share < 0.999) {
            let bent = refract(ray, down, 1.333);
            var outside = open_sky(in.rel, bent) * sky_gate;
            outside = outside + globals.light_color.rgb * (globals.light_dir.w * 14.0 * smoothstep(0.985, 0.999, dot(bent, globals.light_dir.xyz)) * sky_gate);
            if (raw > 0.0) {
                outside = scene;
            }
            colour = colour + outside * (1.0 - reflect_share);
        }
        colour = colour * (1.0 + (texel.r - 0.72) * 1.6 * (1.0 - smoothstep(16.0, 64.0, view.w)));
        return vec4<f32>(atmosphere(colour, in.rel), 0.0);
    }
    let sigma = water_absorption() * 2.4;
    let bed = world_at(seen_uv, max(raw, 1e-6));
    var path = select(400.0, distance(bed, in.rel), raw > 0.0);
    var drop = max(in.rel.y - bed.y, 0.0);
    if (!top) {
        path = min(path, 1.3);
        drop = 0.0;
    }
    let sun_seen = select(0.0, direct_visibility(in.rel, slab, in.light.x) * cloud_shadow(in.rel), luma(globals.light_color.rgb) > 0.0);
    let beam = globals.light_color.rgb * sun_seen;
    let dome = globals.ambient_up.rgb * sky_gate;
    let torch = torch_light(in.light.y);
    let faint = floor_light(dome);
    var under = scene * exp(-sigma * (path + drop * 0.7 + select(0.0, 1.7, top)));
    if (raw > 0.0 && top) {
        let web = caustics(bed) - 0.12;
        under = under * (1.0 + web * 0.9 * sun_seen * clamp(globals.light_dir.y * 1.6, 0.0, 1.0) * exp(-drop * 0.16) * smoothstep(0.0, 0.8, drop) * min(globals.water.y, 1.0) * (1.0 - globals.weather.x));
    }
    let tint = to_linear(in.color);
    let body = water_body(tint);
    let toward = clamp(dot(ray, globals.light_dir.xyz), 0.0, 1.0);
    let scatter_light = dome * 0.85 + beam * (0.24 + 0.4 * pow(toward, 4.0)) + torch * 0.6 + faint;
    let near = 1.0 - smoothstep(24.0, 96.0, view.w);
    let deep = max(body * 0.5, vec3<f32>(0.01));
    let grain = 1.0 + (texel.r - 0.72) * 3.6 * near;
    let veil = deep * (1.0 - exp(-(path + 0.4) * 0.075 * grain / deep));
    let crest = clamp(slope.x * globals.light_dir.x + slope.y * globals.light_dir.z + 0.04, 0.0, 0.25);
    under = under + scatter_light * (veil + body * crest * 0.45);
    let white = (dome + beam * 0.7 + torch + faint) * vec3<f32>(0.86, 0.94, 0.98);
    let streaks = smoothstep(0.5, 0.95, texel.r);
    under = mix(under, white * mix(body * 1.4 + 0.05, vec3<f32>(0.8), 0.12 + 0.6 * streaks), rush * 0.72);
    let facing = clamp(-dot(ray, normal), 0.0, 1.0);
    let roughness = sqrt(clamp(variance * 2.0 + 0.0004 + rush * 0.12, 0.0, 0.25));
    let fresnel = (0.02 + (max(1.0 - roughness, 0.02) - 0.02) * pow(1.0 - facing, 5.0)) * (1.0 - 0.6 * rush);
    var mirrored = reflect(ray, normal);
    if (top) {
        mirrored = normalize(vec3<f32>(mirrored.x, max(abs(mirrored.y), abs(ray.y) * 0.8) + 0.004, mirrored.z));
    }
    let level_gap = abs(in.rel.y - globals.mirror_place.x);
    let mirror_share = select(0.0, globals.mirror_place.y * (1.0 - smoothstep(0.4, 1.2, level_gap)), top);
    var reflection = vec3<f32>(0.0);
    if (mirror_share < 1.0) {
        reflection = (open_sky(in.rel, mirrored) * sky_gate + faint * 0.2) * (1.0 - mirror_share);
    }
    if (mirror_share > 0.0) {
        reflection = reflection + mirror_image(in.rel, mirrored, view.w, sqrt(variance)) * mirror_share;
    }
    var colour = mix(under, reflection, fresnel);
    if (sun_seen > 0.0) {
        let sparkle = ripple_layer(drift, dx, dy, vec2<f32>(0.5, 0.866), 1.7, vec2<f32>(0.06, -0.05));
        let facet = normalize(normal + vec3<f32>(-sparkle.x, 0.0, -sparkle.y) * detail);
        let polish = sqrt((variance + sparkle.z * detail * detail) * 2.0 + 0.0009 + rush * 0.08);
        colour = colour + beam * glint(facet, ray, polish);
    }
    var foam = 0.0;
    if (top) {
        let width = clamp(sqrt(dx * dx + dy * dy) * 16.0, vec2<f32>(1e-5), vec2<f32>(1.0));
        let at = snap_texel(p * 16.0, width) / 16.0;
        if (in.info.w * in.info.y > 0.0) {
            foam = wash(at, (1.0 - in.info.w) * 4.0, in.info.y);
        }
        if (current > 0.0) {
            foam = max(foam, rapids(at, in.flow) * current);
        }
    }
    colour = colour * (1.0 + (texel.r - 0.72) * 0.30 * near);
    colour = mix(colour, white, clamp(foam * globals.water.z, 0.0, 0.8));
    return vec4<f32>(atmosphere(colour, in.rel), 0.0);
}
