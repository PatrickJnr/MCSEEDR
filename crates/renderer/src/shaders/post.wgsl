@group(1) @binding(0) var depth_samples: texture_depth_multisampled_2d;
@group(1) @binding(1) var color_samples: texture_multisampled_2d<f32>;
@group(3) @binding(0) var source: texture_2d<f32>;
@group(3) @binding(1) var source_extra: texture_2d<f32>;

@fragment
fn fs_depth(in: ScreenPoint) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(depth_samples, vec2<i32>(in.clip.xy), 0), 0.0, 0.0, 1.0);
}

fn resolved(pixel: vec2<i32>) -> vec3<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 4; i = i + 1) {
        let c = textureLoad(color_samples, pixel, i).rgb;
        sum = sum + vec4<f32>(c, 1.0) * select(1.0, 1.0 / (1.0 + luma(c)), EFFECTS);
    }
    return sum.rgb / sum.a;
}

@fragment
fn fs_resolve(in: ScreenPoint) -> @location(0) vec4<f32> {
    return vec4<f32>(resolved(vec2<i32>(in.clip.xy)), 1.0);
}

@fragment
fn fs_mirror(in: ScreenPoint) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    let raw = textureLoad(depth_samples, pixel, 0);
    let away = view_ray(world_at(in.clip.xy * globals.screen.zw, max(raw, 1e-6))).w;
    return vec4<f32>(resolved(pixel), select(1.0 / max(away, 0.1), 0.0, raw <= 0.0));
}

@fragment
fn fs_mirror_down(in: ScreenPoint) -> @location(0) vec4<f32> {
    let uv = in.ndc * vec2<f32>(0.5, -0.5) + 0.5;
    let step = 0.75 / vec2<f32>(textureDimensions(source));
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 4; i = i + 1) {
        let corner = vec2<f32>(f32(i & 1) * 2.0 - 1.0, f32(i >> 1u) * 2.0 - 1.0);
        sum = sum + textureSampleLevel(source, clamp_linear, uv + corner * step, 0.0);
    }
    return sum * 0.25;
}

fn pixel_center(uv: vec2<f32>) -> vec2<f32> {
    return (floor(uv * globals.screen.xy) + 0.5) * globals.screen.zw;
}

fn plane_normal(uv: vec2<f32>, center: vec3<f32>, raw: f32) -> vec3<f32> {
    let step = globals.screen.zw;
    let east = raw_depth(uv + vec2<f32>(step.x, 0.0));
    let west = raw_depth(uv - vec2<f32>(step.x, 0.0));
    let north = raw_depth(uv - vec2<f32>(0.0, step.y));
    let south = raw_depth(uv + vec2<f32>(0.0, step.y));
    var across = world_at(uv + vec2<f32>(step.x, 0.0), max(east, 1e-6)) - center;
    if (abs(west - raw) < abs(east - raw)) {
        across = center - world_at(uv - vec2<f32>(step.x, 0.0), max(west, 1e-6));
    }
    var upward = world_at(uv - vec2<f32>(0.0, step.y), max(north, 1e-6)) - center;
    if (abs(south - raw) < abs(north - raw)) {
        upward = center - world_at(uv + vec2<f32>(0.0, step.y), max(south, 1e-6));
    }
    return normalize(cross(across, upward));
}

fn horizon_occlusion(uv: vec2<f32>, center: vec3<f32>, raw: f32, depth: f32, noise: f32) -> f32 {
    let to_eye = -view_ray(center).xyz;
    let normal = plane_normal(uv, center, raw);
    let reach = 1.35;
    let aspect = globals.right.w;
    let span = min(reach / (2.0 * globals.forward.w * select(depth, 1.0, is_ortho())), 0.14);
    if (span * globals.screen.y < 1.5) {
        return 1.0;
    }
    var open = 0.0;
    for (var slice = 0; slice < 2; slice = slice + 1) {
        let angle = (f32(slice) + noise) * PI * 0.5;
        let turn = vec2<f32>(cos(angle), sin(angle));
        let across = globals.right.xyz * turn.x + globals.up.xyz * turn.y;
        let level = across - to_eye * dot(across, to_eye);
        let axis = normalize(cross(level, to_eye));
        let flat_normal = normal - axis * dot(normal, axis);
        let size = max(length(flat_normal), 1e-4);
        let cosine = clamp(dot(flat_normal, to_eye) / size, 0.0, 1.0);
        let tilt = sign(dot(level, flat_normal)) * acos(cosine);
        for (var side = -1.0; side < 2.0; side = side + 2.0) {
            let floor_cosine = cos(tilt + side * PI * 0.5);
            var highest = floor_cosine;
            for (var i = 0; i < 4; i = i + 1) {
                let far = (f32(i) + 0.35 + fract(noise * 7.0 + f32(slice) * 0.5) * 0.6) / 4.0;
                let at = pixel_center(uv + vec2<f32>(turn.x / aspect, -turn.y) * (side * span * far * far + side * 1.2 * globals.screen.w));
                let other = raw_depth(at);
                if (other <= 0.0) {
                    continue;
                }
                let delta = world_at(at, other) - center;
                let away = max(length(delta), 1e-4);
                let fade = clamp(1.0 - (away / reach) * (away / reach), 0.0, 1.0);
                highest = max(highest, mix(floor_cosine, dot(delta, to_eye) / away, fade));
            }
            let horizon = tilt + clamp(side * acos(clamp(highest, -1.0, 1.0)) - tilt, -PI * 0.5, PI * 0.5);
            open = open + size * (cosine + 2.0 * horizon * sin(tilt) - cos(2.0 * horizon - tilt)) * 0.25;
        }
    }
    return clamp(open * 0.5, 0.0, 1.0);
}

fn light_shafts(uv: vec2<f32>, raw: f32, noise: f32) -> f32 {
    if (globals.light_dir.w < 0.5 || globals.effects.z <= 0.0 || is_ortho()) {
        return 0.0;
    }
    let submerged = globals.fog_color.w > 0.5;
    let ray = screen_ray(uv_to_ndc(uv));
    let limit = select(170.0, 40.0, submerged);
    var reach = limit;
    if (raw > 0.0) {
        reach = min(view_ray(world_at(uv, raw)).w, limit);
    }
    let mu = dot(ray, globals.light_dir.xyz);
    let steps = 14;
    var sum = 0.0;
    var previous = 0.0;
    for (var i = 0; i < steps; i = i + 1) {
        let part = (f32(i) + noise) / f32(steps);
        let along = part * part * reach;
        let rel = globals.camera.xyz + ray * along;
        var lit = shadow_point(rel);
        if (submerged) {
            lit = lit * (0.25 + 3.0 * caustics(rel)) * exp(-along * 0.05);
        } else {
            lit = lit * exp(-max(rel.y - globals.anchor.w, 0.0) * 0.010);
        }
        sum = sum + lit * (along - previous);
        previous = along;
    }
    let scatter = 0.10 + 0.9 * pow(clamp(mu * 0.5 + 0.5, 0.0, 1.0), 5.0);
    return sum / limit * scatter;
}

@fragment
fn fs_half(in: ScreenPoint) -> @location(0) vec4<f32> {
    let uv = pixel_center(in.ndc * vec2<f32>(0.5, -0.5) + 0.5);
    let raw = raw_depth(uv);
    let noise = pixel_noise(in.clip.xy);
    let depth = linear_depth(raw);
    var occlusion = 1.0;
    if (raw > 0.0 && globals.effects.x > 0.0) {
        let open = horizon_occlusion(uv, world_at(uv, raw), raw, depth, noise);
        occlusion = mix(1.0, pow(open, 1.5), globals.effects.x * (1.0 - smoothstep(60.0, 120.0, depth)));
    }
    return vec4<f32>(occlusion, light_shafts(uv, raw, noise), depth, 1.0);
}

@fragment
fn fs_half_blur(in: ScreenPoint) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    let limit = vec2<i32>(textureDimensions(source)) - 1;
    let center = textureLoad(source, pixel, 0);
    var sum = vec3<f32>(0.0);
    for (var y = -2; y < 2; y = y + 1) {
        for (var x = -2; x < 2; x = x + 1) {
            let c = textureLoad(source, clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), limit), 0);
            let weight = 1.0 / (0.03 + abs(c.z - center.z) / max(center.z, 0.5));
            sum = sum + vec3<f32>(c.xy, 1.0) * weight;
        }
    }
    return vec4<f32>(sum.xy / sum.z, center.z, 1.0);
}

fn glow_source(c: vec3<f32>) -> vec3<f32> {
    let peak = max(c.r, max(c.g, c.b));
    let soft = clamp(peak - 0.85, 0.0, 0.6);
    let keep = max(soft * soft / 1.2, peak - 1.15) / max(peak, 1e-4);
    return min(c * max(keep, 0.0), vec3<f32>(24.0));
}

override BLOOM_FIRST: bool = false;

fn bloom_tap(uv: vec2<f32>) -> vec4<f32> {
    let c = textureSampleLevel(source, clamp_linear, uv, 0.0).rgb;
    if (BLOOM_FIRST) {
        let bright = glow_source(c);
        let weight = 1.0 / (1.0 + luma(bright));
        return vec4<f32>(bright * weight, weight);
    }
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_bloom_down(in: ScreenPoint) -> @location(0) vec4<f32> {
    let uv = in.ndc * vec2<f32>(0.5, -0.5) + 0.5;
    let step = 1.0 / vec2<f32>(textureDimensions(source));
    var sum = vec4<f32>(0.0);
    for (var y = -1; y < 2; y = y + 1) {
        for (var x = -1; x < 2; x = x + 1) {
            let weight = f32(2 - abs(x)) * f32(2 - abs(y)) / 32.0;
            sum = sum + bloom_tap(uv + vec2<f32>(f32(x), f32(y)) * 2.0 * step) * weight;
        }
    }
    for (var i = 0; i < 4; i = i + 1) {
        let corner = vec2<f32>(f32(i & 1) * 2.0 - 1.0, f32(i >> 1u) * 2.0 - 1.0);
        sum = sum + bloom_tap(uv + corner * step) * 0.125;
    }
    return vec4<f32>(sum.rgb / sum.a, 1.0);
}

@fragment
fn fs_bloom_up(in: ScreenPoint) -> @location(0) vec4<f32> {
    let uv = in.ndc * vec2<f32>(0.5, -0.5) + 0.5;
    let step = 1.0 / vec2<f32>(textureDimensions(source));
    var sum = vec3<f32>(0.0);
    for (var y = -1; y < 2; y = y + 1) {
        for (var x = -1; x < 2; x = x + 1) {
            let weight = f32(2 - abs(x)) * f32(2 - abs(y)) / 16.0;
            sum = sum + textureSampleLevel(source, clamp_linear, uv + vec2<f32>(f32(x), f32(y)) * step, 0.0).rgb * weight;
        }
    }
    return vec4<f32>(sum, 1.0);
}

fn compress(c: vec3<f32>) -> vec3<f32> {
    let start = 0.74;
    let peak = max(c.r, max(c.g, c.b));
    if (peak < start) {
        return c;
    }
    let room = 1.0 - start;
    let shoulder = 1.0 - room * room / (max(c, vec3<f32>(start)) + room - start);
    let each = select(shoulder, c, c < vec3<f32>(start));
    let new_peak = max(each.r, max(each.g, each.b));
    let fade = 1.0 - 1.0 / (0.05 * (peak - new_peak) + 1.0);
    let even = mix(c * (new_peak / peak), vec3<f32>(new_peak), fade);
    let warmth = 1.0 - c.b / max(c.r, 1e-4);
    return mix(even, each, smoothstep(0.6, 0.9, warmth));
}

@fragment
fn fs_present(in: ScreenPoint) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    var colour = textureLoad(source, pixel, 0).rgb;
    if (!EFFECTS) {
        return vec4<f32>(clamp(colour, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    let uv = in.clip.xy * globals.screen.zw;
    if (globals.effects.z > 0.0) {
        let depth = linear_depth(textureLoad(scene_depth, pixel, 0).r);
        let shaft = soft_light(in.clip.xy, depth).y * globals.effects.z;
        let tone = select(vec3<f32>(1.0), underwater_light(vec3<f32>(0.0, 1.0, 0.0)) * 5.0, globals.fog_color.w > 0.5);
        colour = colour + globals.light_color.rgb * tone * shaft;
    }
    colour = colour + textureSampleLevel(source_extra, clamp_linear, uv, 0.0).rgb * globals.effects.y;
    let centered = in.ndc * vec2<f32>(0.62, 0.55);
    colour = colour * (1.0 - 0.16 * smoothstep(0.35, 1.1, length(centered)));
    let gray = luma(colour);
    colour = max(mix(vec3<f32>(gray), colour, 1.08), vec3<f32>(0.0));
    let display = to_gamma(compress(colour));
    let curved = mix(display, display * display * (3.0 - 2.0 * display), 0.16);
    let grain = (pixel_noise(in.clip.xy) - 0.5) / 255.0;
    return vec4<f32>(clamp(curved + grain, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

override BLIT_LINEAR: bool = false;

@fragment
fn fs_blit(in: ScreenPoint) -> @location(0) vec4<f32> {
    let uv = in.ndc * vec2<f32>(0.5, -0.5) + 0.5;
    let c = textureSampleLevel(source, clamp_linear, uv, 0.0).rgb;
    return vec4<f32>(select(c, to_linear(c), BLIT_LINEAR), 1.0);
}
