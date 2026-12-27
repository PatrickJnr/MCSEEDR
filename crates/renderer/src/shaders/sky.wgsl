fn cloud_filled(cell: vec2<f32>) -> bool {
    let size = vec2<i32>(textureDimensions(cloud_mask));
    let c = vec2<i32>(cell);
    let wrapped = ((c % size) + size) % size;
    return textureLoad(cloud_mask, wrapped, 0).r > 0.5;
}

struct CloudHit {
    distance: f32,
    normal: vec3<f32>,
    height: f32,
};

fn trace_clouds(origin: vec3<f32>, ray: vec3<f32>, steps: i32) -> CloudHit {
    var hit = CloudHit(-1.0, vec3<f32>(0.0), 0.0);
    let low = globals.cloud_place.x - origin.y;
    let high = low + CLOUD_HEIGHT;
    var enter = 0.0;
    var leave = globals.cloud_place.w;
    if (abs(ray.y) > 1e-4) {
        let a = low / ray.y;
        let b = high / ray.y;
        enter = max(min(a, b), 0.0);
        leave = min(max(a, b), leave);
    } else if (low > 0.0 || high < 0.0) {
        return hit;
    }
    if (enter >= leave) {
        return hit;
    }
    let start = (origin.xz + ray.xz * enter + globals.cloud_place.yz) / CLOUD_CELL;
    let direction = ray.xz / CLOUD_CELL;
    var cell = floor(start);
    let ahead = vec2<f32>(select(-1.0, 1.0, direction.x > 0.0), select(-1.0, 1.0, direction.y > 0.0));
    let inverse = 1.0 / max(abs(direction), vec2<f32>(1e-6));
    var next = (select(start - cell, cell + 1.0 - start, direction > vec2<f32>(0.0))) * inverse;
    var travelled = 0.0;
    var normal = vec3<f32>(0.0, -sign(ray.y), 0.0);
    let limit = leave - enter;
    for (var i = 0; i < steps; i = i + 1) {
        if (cloud_filled(cell)) {
            hit.distance = enter + travelled;
            hit.normal = normal;
            hit.height = clamp((ray.y * hit.distance - low) / CLOUD_HEIGHT, 0.0, 1.0);
            return hit;
        }
        if (next.x < next.y) {
            travelled = next.x;
            next.x = next.x + inverse.x;
            cell.x = cell.x + ahead.x;
            normal = vec3<f32>(-ahead.x, 0.0, 0.0);
        } else {
            travelled = next.y;
            next.y = next.y + inverse.y;
            cell.y = cell.y + ahead.y;
            normal = vec3<f32>(0.0, 0.0, -ahead.y);
        }
        if (travelled > limit) {
            break;
        }
    }
    return hit;
}

fn cloud_shade(hit: CloudHit) -> vec4<f32> {
    let fade = 1.0 - clamp(hit.distance / globals.cloud_place.w, 0.0, 1.0);
    var shade = select(0.9, 0.8, abs(hit.normal.z) > 0.5);
    shade = select(shade, select(0.7, 1.0, hit.normal.y > 0.0), abs(hit.normal.y) > 0.5);
    return vec4<f32>(globals.cloud_color.rgb * shade, globals.cloud_color.a * fade);
}

const CLOUD_DENSITY: f32 = 0.7;

fn cloud_cover(at: vec2<f32>, level: f32) -> f32 {
    return textureSampleLevel(cloud_mask, repeat_linear, at / (CLOUD_CELL * vec2<f32>(textureDimensions(cloud_mask))), level).r;
}

fn cloud_face(face: vec2<f32>, lift: f32, level: f32) -> f32 {
    let under = smoothstep(-0.02, 0.10, lift);
    if (abs(face.x) + abs(face.y) < 0.5) {
        return mix(1.0, 0.86, under);
    }
    let facing = smoothstep(-0.5, 0.6, dot(face, globals.light_dir.xz));
    return mix(mix(mix(0.66, 0.92, facing), mix(0.76, 1.04, facing), under), 0.88, clamp(level, 0.0, 1.0));
}

fn cloud_light(at: vec3<f32>, ray: vec3<f32>) -> vec3<f32> {
    let l = globals.light_dir.xyz;
    var deep = 0.0;
    var walked = 0.0;
    for (var i = 0; i < 3; i = i + 1) {
        let next = 1.5 * exp2(f32(i) * 1.4);
        let inside = clamp((CLOUD_HEIGHT - at.y) / max(l.y, 0.05) - walked, 0.0, next);
        deep = deep + cloud_cover(at.xz + l.xz * (walked + inside * 0.5), 0.0) * inside;
        walked = walked + next;
    }
    let depth = deep * CLOUD_DENSITY;
    let height = clamp(at.y / CLOUD_HEIGHT, 0.0, 1.0);
    let mu = dot(ray, l);
    let ahead = clamp(mu, 0.0, 1.0);
    let crowd = cloud_cover(at.xz, 1.6);
    let leak = 1.0 - 0.75 * crowd;
    let front = 0.33 + 0.08 * mu * mu + 0.9 * pow(ahead, 14.0) + 2.4 * pow(ahead, 90.0);
    let seen = exp(-depth);
    let sun = globals.light_color.rgb * (seen * front + (0.04 + 0.22 * leak) * exp(-depth * 0.15) * (1.0 - seen));
    let dome = mix(globals.ambient_down.rgb * 1.1, globals.ambient_up.rgb, 0.3 + 0.55 * height) * (0.62 + 0.38 * leak);
    let level = normalize(vec2<f32>(dot(ray.xz, globals.sun.xz), abs(ray.x * globals.sun.z - ray.z * globals.sun.x) + 1e-4)).x * 0.5 + 0.5;
    let ember = to_linear(globals.sunrise.rgb) * (globals.sunrise.a * (0.12 + 0.88 * level * level) * mix(0.62, 0.3, height));
    let tone = to_linear(globals.cloud_color.rgb);
    let hue = mix(vec3<f32>(1.0), tone / max(max(tone.r, max(tone.g, tone.b)), 1e-3), 0.35);
    let lit = (hue * (sun + dome) + ember) * mix(1.0, 0.6, globals.weather.x);
    return mix(lit, sky_colour(ray) * mix(1.0, 1.1, height), globals.weather.x * 0.95);
}

struct CloudSum {
    colour: vec3<f32>,
    cover: f32,
    distance: f32,
};

fn march_clouds(origin: vec3<f32>, ray: vec3<f32>, stop: f32) -> CloudSum {
    var out = CloudSum(vec3<f32>(0.0), 0.0, -1.0);
    let low = globals.cloud_place.x - origin.y;
    var enter = 0.0;
    var leave = min(globals.cloud_place.w, stop);
    if (abs(ray.y) > 1e-4) {
        let a = low / ray.y;
        let b = (low + CLOUD_HEIGHT) / ray.y;
        enter = max(min(a, b), 0.0);
        leave = min(max(a, b), leave);
    } else if (low > 0.0 || low + CLOUD_HEIGHT < 0.0) {
        return out;
    }
    if (enter >= leave) {
        return out;
    }
    let base = vec3<f32>(origin.x + globals.cloud_place.y, -low, origin.z + globals.cloud_place.z);
    let start = (base.xz + ray.xz * enter) / CLOUD_CELL;
    let onward = ray.xz > vec2<f32>(0.0);
    let stride = CLOUD_CELL / max(abs(ray.xz), vec2<f32>(1e-5));
    let blur = 2.0 * globals.forward.w * globals.screen.w / (max(abs(ray.y), 0.02) * CLOUD_CELL);
    var cell = floor(start);
    var next = enter + select(start - cell, cell + 1.0 - start, onward) * stride;
    var face = vec2<f32>(0.0);
    var outside = true;
    var tone = 1.0;
    var t = enter;
    var through = 1.0;
    for (var i = 0; i < 112; i = i + 1) {
        let end = min(min(next.x, next.y), leave);
        let level = log2(max(t * blur, 1.0));
        let body = cloud_cover((cell + 0.5) * CLOUD_CELL, level) * CLOUD_DENSITY;
        if (body > 0.004) {
            if (outside) {
                tone = cloud_face(face, ray.y, level);
                outside = false;
            }
            if (out.distance < 0.0) {
                out.distance = t;
            }
            let kept = exp(-body * (end - t));
            let deep = 1.0 / body - (end - t) * kept / max(1.0 - kept, 1e-4);
            out.colour = out.colour + cloud_light(base + ray * (t + clamp(deep, 0.0, end - t)), ray) * (tone * through * (1.0 - kept));
            through = through * kept;
        } else {
            outside = true;
        }
        if (end >= leave || through < 0.015) {
            break;
        }
        t = end;
        if (next.x < next.y) {
            next.x = next.x + stride.x;
            cell.x = cell.x + select(-1.0, 1.0, onward.x);
            face = vec2<f32>(select(1.0, -1.0, onward.x), 0.0);
        } else {
            next.y = next.y + stride.y;
            cell.y = cell.y + select(-1.0, 1.0, onward.y);
            face = vec2<f32>(0.0, select(1.0, -1.0, onward.y));
        }
    }
    if (out.distance < 0.0) {
        return out;
    }
    let cover = 1.0 - through;
    let fade = 1.0 - clamp(out.distance / globals.cloud_place.w, 0.0, 1.0);
    let colour = mix(horizon_colour(ray), out.colour / max(cover, 1e-4), smoothstep(0.0, 0.55, fade));
    return CloudSum(colour, min(cover / 0.985, 1.0) * smoothstep(0.0, 0.3, fade), out.distance);
}

fn cloud_shadow(rel: vec3<f32>) -> f32 {
    let strength = globals.cloud_color.w * globals.light_color.w;
    let rise = globals.cloud_place.x - rel.y;
    if (strength <= 0.0 || rise <= 0.0) {
        return 1.0;
    }
    let l = globals.light_dir.xyz;
    let at = rel.xz + l.xz * (rise / max(l.y, 0.2)) + globals.cloud_place.yz;
    let uv = at / (CLOUD_CELL * vec2<f32>(textureDimensions(cloud_mask)));
    let cover = textureSampleLevel(cloud_mask, repeat_linear, uv, 0.9).r;
    return 1.0 - cover * strength;
}

fn horizon_colour(ray: vec3<f32>) -> vec3<f32> {
    let level = vec3<f32>(ray.x, 0.0, ray.z);
    let flat_ray = level / max(length(level), 1e-4);
    return sky_colour(normalize(vec3<f32>(flat_ray.x, clamp(ray.y, 0.0, 1.0), flat_ray.z)));
}

fn sky_colour(ray: vec3<f32>) -> vec3<f32> {
    if (globals.sky_top.w == NETHER) {
        return to_linear(globals.fog_color.rgb);
    }
    if (globals.sky_top.w == END) {
        return to_linear(globals.fog_color.rgb) * 0.6 + to_linear(end_colour(ray)) * 1.6;
    }
    let overcast = globals.weather.x * 0.92;
    let edge = to_linear(globals.fog_color.rgb);
    let horizon = mix(edge, vec3<f32>(luma(edge)), overcast);
    let top = to_linear(globals.sky_top.rgb);
    let zenith = mix(top * vec3<f32>(0.78, 0.88, 1.0), vec3<f32>(luma(top)), overcast);
    let height = clamp(ray.y, 0.0, 1.0);
    let haze = exp(-height * 5.2);
    var colour = mix(zenith, horizon, haze);
    colour = colour + vec3<f32>(0.0045, 0.0085, 0.019) * (globals.moon.w * mix(0.7, 2.2, haze));
    let sun = globals.sun.xyz;
    let mu = dot(ray, sun);
    let azimuth = dot(normalize(ray.xz + vec2<f32>(1e-5, 0.0)), normalize(sun.xz + vec2<f32>(1e-5, 0.0)));
    let dusk = globals.sunrise.a;
    if (dusk > 0.001) {
        let warm = to_linear(globals.sunrise.rgb);
        let toward = clamp(azimuth * 0.5 + 0.5, 0.0, 1.0);
        let low = exp(-height * 7.5);
        let mid = exp(-abs(height - 0.16) * 7.0);
        colour = mix(colour, warm * vec3<f32>(1.35, 1.0, 0.85), dusk * low * toward * toward);
        colour = colour + vec3<f32>(0.34, 0.08, 0.16) * (dusk * mid * toward * 0.45);
        colour = colour + vec3<f32>(0.10, 0.05, 0.14) * (dusk * mid * (1.0 - toward) * 0.5);
    }
    let glow = clamp(mu, 0.0, 1.0);
    let halo = pow(glow, 6.0) * 0.10 + pow(glow, 40.0) * 0.22 + pow(glow, 320.0) * 0.55;
    colour = colour + globals.sun.w * vec3<f32>(1.0, 0.80, 0.55) * halo * mix(0.7, 1.35, haze);
    let moon_glow = clamp(dot(ray, globals.moon.xyz), 0.0, 1.0);
    colour = colour + vec3<f32>(0.30, 0.42, 0.72) * (globals.moon.w * (pow(moon_glow, 24.0) * 0.05 + pow(moon_glow, 300.0) * 0.18));
    if (globals.weather.x > 0.01) {
        colour = colour * mix(vec3<f32>(1.0), vec3<f32>(1.18, 1.25, 1.33) * storm_deck(ray), globals.weather.x);
    }
    return colour;
}

fn storm_deck(ray: vec3<f32>) -> f32 {
    let at = globals.cloud_place.yz / 3000.0 + ray.xz / (max(ray.y, 0.0) + 0.22) * 0.09;
    let broad = textureSampleLevel(cloud_mask, repeat_linear, at, 4.0).r;
    let fine = textureSampleLevel(cloud_mask, repeat_linear, at.yx * 2.7 + 0.37, 3.6).r;
    return 1.12 - (0.6 * broad + 0.35 * fine) * smoothstep(-0.02, 0.35, ray.y) * 0.6;
}

fn phase(mu: f32) -> f32 {
    return 0.55 + 0.45 * mu * mu + 1.6 * pow(clamp(mu, 0.0, 1.0), 10.0);
}

fn underwater_light(ray: vec3<f32>) -> vec3<f32> {
    let base = to_linear(globals.water_fog.rgb) * 0.4 + water_body(to_linear(globals.water_tint.rgb)) * 0.32;
    let up = clamp(ray.y * 0.5 + 0.5, 0.0, 1.0);
    let light = globals.ambient_up.rgb * 1.6 + globals.light_color.rgb * 0.55;
    return base * light * mix(0.35, 1.25, up * up);
}

fn water_body(tint: vec3<f32>) -> vec3<f32> {
    return mix(tint, luma(tint) * vec3<f32>(0.5, 1.2, 1.5), 0.6);
}

fn water_absorption() -> vec3<f32> {
    let tint = clamp(to_linear(globals.water_tint.rgb), vec3<f32>(0.02), vec3<f32>(0.98));
    return -log(tint) * 0.030 + vec3<f32>(0.012, 0.005, 0.004);
}

struct Air {
    through: vec3<f32>,
    glow: vec3<f32>,
};

fn haze_between(eye_y: f32, end_y: f32) -> f32 {
    let near = max(eye_y - globals.anchor.w, 0.0) * 0.012;
    let gap = max(end_y - globals.anchor.w, 0.0) * 0.012 - near;
    if (abs(gap) < 0.01) {
        return exp(-near);
    }
    return exp(-near) * (1.0 - exp(-gap)) / gap;
}

fn air_between(rel: vec3<f32>) -> Air {
    let ray = view_ray(rel);
    if (!EFFECTS) {
        let fog = vanilla_fog(rel);
        return Air(vec3<f32>(1.0 - fog), globals.fog_color.rgb * fog);
    }
    if (is_ortho()) {
        return Air(vec3<f32>(1.0), vec3<f32>(0.0));
    }
    if (globals.fog_color.w > 0.5) {
        if (rel.y > globals.anchor.w + 0.02) {
            return Air(vec3<f32>(1.0), vec3<f32>(0.0));
        }
        let veil = exp(-ray.w / max(globals.fog_range.y * 0.7, 4.0));
        let through = exp(-water_absorption() * ray.w) * veil;
        return Air(through, underwater_light(ray.xyz) * (1.0 - through));
    }
    let edge = vanilla_fog(rel);
    let near = 1.0 - edge * edge * (3.0 - 2.0 * edge);
    if (globals.sky_top.w != OVERWORLD) {
        let through = near * exp(-ray.w * globals.weather.w);
        return Air(vec3<f32>(through), sky_colour(ray.xyz) * (1.0 - through));
    }
    let thickness = mix(0.12, 1.0, haze_between(globals.camera.y, rel.y));
    let deep = max(ray.w - 24.0, 0.0) * globals.weather.w * thickness;
    let through = exp(-deep * mix(vec3<f32>(0.52, 0.80, 1.36), vec3<f32>(1.0), globals.weather.x)) * near;
    return Air(through, horizon_colour(ray.xyz) * (1.0 - through));
}

fn atmosphere(colour: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    let air = air_between(rel);
    return colour * air.through + air.glow;
}
