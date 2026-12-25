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

fn cloud_shade(hit: CloudHit, ray: vec3<f32>) -> vec4<f32> {
    let fade = 1.0 - clamp(hit.distance / globals.cloud_place.w, 0.0, 1.0);
    if (!EFFECTS) {
        var shade = select(0.9, 0.8, abs(hit.normal.z) > 0.5);
        shade = select(shade, select(0.7, 1.0, hit.normal.y > 0.0), abs(hit.normal.y) > 0.5);
        return vec4<f32>(globals.cloud_color.rgb * shade, globals.cloud_color.a * fade);
    }
    let tone = to_linear(globals.cloud_color.rgb);
    let hue = mix(vec3<f32>(1.0), tone / max(max(tone.r, max(tone.g, tone.b)), 1e-3), 0.35);
    let base = hue * mix(1.0, 0.45, globals.weather.x);
    let facing = clamp(dot(hit.normal, globals.light_dir.xyz) * 0.6 + 0.4, 0.0, 1.0);
    let toward = max(dot(ray, globals.light_dir.xyz), 0.0);
    let glow = pow(toward, 6.0) * 0.5 + pow(toward, 48.0) * 1.6;
    let body = mix(0.72, 1.0, hit.height) * mix(0.8, 1.0, hit.normal.y * 0.5 + 0.5);
    let ambient = mix(globals.ambient_down.rgb, globals.ambient_up.rgb, 0.75) * 1.7;
    let clear = base * (ambient * body + globals.light_color.rgb * (facing * 0.66 + glow));
    let lit = mix(clear, luma(clear) * vec3<f32>(0.94, 0.99, 1.06), globals.weather.x * 0.9);
    let far_fade = smoothstep(0.0, 0.45, fade);
    return vec4<f32>(mix(horizon_colour(ray), lit, far_fade), globals.cloud_color.a * smoothstep(0.0, 0.3, fade) * 1.08);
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
        return to_linear(globals.fog_color.rgb) * 0.6;
    }
    let overcast = globals.weather.x * 0.65;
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
    return colour;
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
    return -log(tint) * 0.085 + vec3<f32>(0.030, 0.012, 0.010);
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
        let veil = exp(-ray.w / max(globals.fog_range.y * 0.45, 4.0));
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
    let through = near * exp(-max(ray.w - 24.0, 0.0) * globals.weather.w * thickness);
    return Air(vec3<f32>(through), horizon_colour(ray.xyz) * (1.0 - through));
}

fn atmosphere(colour: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    let air = air_between(rel);
    return colour * air.through + air.glow;
}
