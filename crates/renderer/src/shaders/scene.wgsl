struct ScreenPoint {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_far(@builtin(vertex_index) index: u32) -> ScreenPoint {
    let p = screen_corner(index);
    return ScreenPoint(vec4<f32>(p, 0.0, 1.0), p);
}

fn tilted(direction: vec3<f32>) -> vec3<f32> {
    let c = cos(globals.depth.w);
    let s = sin(globals.depth.w);
    return vec3<f32>(direction.x, direction.y * c - direction.z * s, direction.y * s + direction.z * c);
}

fn celestial_texel(ray: vec3<f32>, center: vec3<f32>, half_size: f32, row: f32) -> vec3<f32> {
    let along = dot(ray, center);
    if (along <= 0.01) {
        return vec3<f32>(0.0);
    }
    let across = tilted(vec3<f32>(0.0, 0.0, 1.0));
    let onward = cross(across, center);
    let local = vec2<f32>(dot(ray, across), dot(ray, onward)) * (100.0 / along / half_size) * 0.5 + 0.5;
    if (min(local.x, local.y) < 0.0 || max(local.x, local.y) > 1.0) {
        return vec3<f32>(0.0);
    }
    let texel = local * 32.0;
    let width = vec2<f32>(32.0 * globals.forward.w * globals.screen.w * 100.0 / half_size);
    let at = clamp(snap_texel(texel, max(width, vec2<f32>(1e-4))), vec2<f32>(0.5), vec2<f32>(31.5));
    let size = vec2<f32>(textureDimensions(environment));
    let c = textureSampleLevel(environment, clamp_linear, (at + vec2<f32>(0.0, row * 32.0)) / size, 0.0);
    return c.rgb * c.a;
}

fn sunrise_fan(ray: vec3<f32>) -> f32 {
    let side = select(-1.0, 1.0, globals.sun.x > 0.0);
    let apex = vec3<f32>(side * 100.0, 0.0, 0.0);
    var nearest = 1e30;
    var weight = 0.0;
    for (var i = 0; i < 16; i = i + 1) {
        let a = f32(i) * PI / 8.0;
        let b = f32(i + 1) * PI / 8.0;
        let first = vec3<f32>(side * cos(a) * 120.0, cos(a) * 40.0, -side * sin(a) * 120.0) - apex;
        let second = vec3<f32>(side * cos(b) * 120.0, cos(b) * 40.0, -side * sin(b) * 120.0) - apex;
        let h = cross(ray, second);
        let scale = dot(first, h);
        if (abs(scale) > 1e-6) {
            let u = -dot(apex, h) / scale;
            let q = cross(-apex, first);
            let v = dot(ray, q) / scale;
            let t = dot(second, q) / scale;
            if (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0 && t < nearest) {
                nearest = t;
                weight = 1.0 - u - v;
            }
        }
    }
    return weight;
}

fn disc_fog(height: f32, radius: f32) -> f32 {
    let spherical = height + radius * (sqrt(262144.0 + height * height) - height) / 512.0;
    return clamp(spherical / max(globals.depth.z, 1.0), 0.0, 1.0);
}

fn end_colour(ray: vec3<f32>) -> vec3<f32> {
    let a = abs(ray);
    var uv = vec2<f32>(ray.x, ray.y) / max(a.z, 1e-4);
    if (a.y >= a.x && a.y >= a.z) {
        uv = vec2<f32>(ray.x, ray.z) / max(a.y, 1e-4);
    } else if (a.x >= a.z) {
        uv = vec2<f32>(ray.z, ray.y) / max(a.x, 1e-4);
    }
    var colour = textureSampleLevel(end_sky, repeat_linear, (uv * 0.5 + 0.5) * 16.0, 0.0).rgb * (40.0 / 255.0);
    if (globals.flash.x > 1e-5) {
        let sx = sin(globals.flash.y);
        let cx = cos(globals.flash.y);
        let sy = sin(globals.flash.z);
        let cy = cos(globals.flash.z);
        let along = dot(ray, vec3<f32>(sx * sy, cx, sx * cy));
        if (along > 0.05) {
            let local = vec2<f32>(dot(ray, vec3<f32>(cy, 0.0, -sy)), dot(ray, vec3<f32>(sy * cx, -sx, cy * cx))) * (100.0 / 60.0 / along);
            if (max(abs(local.x), abs(local.y)) < 1.0) {
                let at = vec2<f32>(160.0, 0.0) + clamp((local * 0.5 + 0.5) * 64.0, vec2<f32>(0.5), vec2<f32>(63.5));
                let glow = textureSampleLevel(environment, clamp_linear, at / vec2<f32>(textureDimensions(environment)), 0.0);
                colour = colour + glow.rgb * glow.a * globals.flash.x;
            }
        }
    }
    return colour;
}

fn vanilla_sky(ray: vec3<f32>) -> vec3<f32> {
    if (globals.sky_top.w == NETHER) {
        return globals.fog_color.rgb;
    }
    if (globals.sky_top.w == END) {
        return end_colour(ray);
    }
    var colour = globals.fog_color.rgb;
    if (ray.y > 0.0) {
        let radius = length(ray.xz) * 16.0 / ray.y;
        if (radius <= 512.0) {
            colour = mix(globals.sky_top.rgb, globals.fog_color.rgb, disc_fog(16.0, radius));
        }
    }
    if (globals.sunrise.a > 0.001) {
        colour = mix(colour, globals.sunrise.rgb, globals.sunrise.a * sunrise_fan(ray));
    }
    colour = colour + celestial_texel(ray, globals.sun.xyz, 30.0, 0.0) * globals.sun.w;
    colour = colour + celestial_texel(ray, globals.moon.xyz, 20.0, 1.0 + globals.flash.w) * globals.moon.w;
    if (globals.map_block.w > 0.5 && ray.y < 0.0) {
        let radius = length(ray.xz) * -4.0 / ray.y;
        if (radius <= 512.0) {
            colour = mix(vec3<f32>(0.0), globals.fog_color.rgb, disc_fog(4.0, radius));
        }
    }
    return colour;
}

@fragment
fn fs_sky(in: ScreenPoint) -> @location(0) vec4<f32> {
    let ray = screen_ray(in.ndc);
    if (!EFFECTS) {
        return vec4<f32>(select(vanilla_sky(ray), globals.fog_color.rgb, globals.fog_color.w > 0.5), 0.0);
    }
    if (globals.fog_color.w > 0.5) {
        return vec4<f32>(underwater_light(ray), 0.0);
    }
    var colour = sky_colour(ray);
    if (globals.sky_top.w == END) {
        return vec4<f32>(colour + to_linear(end_colour(ray)) * 1.6, 0.0);
    }
    if (globals.sky_top.w == OVERWORLD) {
        let clear = smoothstep(-0.03, 0.05, ray.y);
        let low = smoothstep(-0.02, 0.35, globals.sun.y);
        let sun = to_linear(celestial_texel(ray, globals.sun.xyz, 30.0, 0.0));
        colour = colour + sun * mix(vec3<f32>(9.0, 3.6, 1.2), vec3<f32>(13.0, 11.5, 9.0), low) * (globals.sun.w * clear * (1.0 - globals.up.w));
        let moon = to_linear(celestial_texel(ray, globals.moon.xyz, 20.0, 1.0 + globals.flash.w));
        colour = colour + moon * vec3<f32>(1.5, 1.7, 2.1) * (globals.moon.w * clear * (1.0 - 0.75 * smoothstep(-0.05, 0.2, globals.sun.y)));
    }
    return vec4<f32>(colour, 0.0);
}

struct Star {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
};

@vertex
fn vs_star(@location(0) corner: vec3<f32>, @location(1) seed: f32) -> Star {
    let angle = globals.map_ambient.w;
    let turned = vec3<f32>(corner.x, corner.y * cos(angle) - corner.z * sin(angle), corner.y * sin(angle) + corner.z * cos(angle));
    let direction = tilted(vec3<f32>(-turned.z, turned.y, turned.x) / 100.0);
    var out: Star;
    let ahead = dot(direction, globals.forward.xyz);
    let hidden = globals.map_block.w > 0.5 && direction.y < -0.0078;
    let across = vec2<f32>(dot(direction, globals.right.xyz) / globals.right.w, dot(direction, globals.up.xyz)) / globals.forward.w;
    out.clip = select(vec4<f32>(across, 0.0, ahead), vec4<f32>(2.0, 2.0, 0.0, 1.0), ahead <= 0.001 || hidden || is_ortho());
    let strength = globals.map_sky.w;
    out.color = vec3<f32>(strength * strength);
    if (EFFECTS) {
        let warm = fract(seed * 7.13);
        let twinkle = 0.75 + 0.25 * sin(globals.time.x * (1.5 + 3.0 * warm) + seed * 40.0);
        let height = smoothstep(0.0, 0.25, direction.y);
        out.color = mix(vec3<f32>(0.75, 0.86, 1.15), vec3<f32>(1.15, 0.92, 0.72), warm * warm) * (strength * strength * 3.4 * height * twinkle * (0.25 + fract(seed * 3.7)));
    }
    return out;
}

@fragment
fn fs_star(in: Star) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 0.0);
}

struct CloudPixel {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_cloud(in: ScreenPoint, @builtin(sample_index) index: u32) -> CloudPixel {
    var shifts = array<vec2<f32>, 4>(vec2<f32>(-0.125, -0.375), vec2<f32>(0.375, -0.125), vec2<f32>(-0.375, 0.125), vec2<f32>(0.125, 0.375));
    let ndc = in.ndc + shifts[index] * vec2<f32>(2.0, -2.0) * globals.screen.zw;
    var origin = globals.camera.xyz;
    var ray = screen_ray(ndc);
    if (is_ortho()) {
        origin = world_at(vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5), 1.0);
        ray = globals.forward.xyz;
    }
    let hit = trace_clouds(origin, ray, 200);
    if (hit.distance < 0.0) {
        discard;
    }
    let at = origin + ray * max(hit.distance, globals.depth.x * 1.5);
    let clip = globals.view_proj * vec4<f32>(at, 1.0);
    return CloudPixel(cloud_shade(hit, ray), clamp(clip.z / clip.w, 0.0, 1.0));
}

struct Speck {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,
    @location(1) rel: vec3<f32>,
    @location(2) @interpolate(flat) look: vec4<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_speck(@builtin(vertex_index) index: u32, @location(0) place: vec4<f32>, @location(1) look: vec4<f32>, @location(2) color: vec4<f32>) -> Speck {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let c = cos(look.x);
    let s = sin(look.x);
    let flat_corner = (corner * 2.0 - 1.0) * place.w;
    let turned = vec2<f32>(flat_corner.x * c - flat_corner.y * s, flat_corner.x * s + flat_corner.y * c);
    let rel = place.xyz + globals.right.xyz * turned.x + globals.up.xyz * turned.y;
    return Speck(globals.view_proj * vec4<f32>(rel, 1.0), vec2<f32>(corner.x, 1.0 - corner.y), rel, look, color);
}

@fragment
fn fs_speck(in: Speck) -> @location(0) vec4<f32> {
    let texel = sprite_texel(tile_corner(u32(in.look.w)) + in.at * 16.0, dpdx(in.at) * 16.0, dpdy(in.at) * 16.0);
    let alpha = texel.a * in.color.a;
    if (alpha < 0.004) {
        discard;
    }
    let colour = texel.rgb * in.color.rgb;
    let block = min(in.look.z, 1.0);
    if (!EFFECTS) {
        return vec4<f32>(atmosphere(colour * lightmap(in.look.y, block), in.rel), alpha);
    }
    let m = Material(to_linear(colour), vec3<f32>(0.0, 1.0, 0.0), 1.0, 1.0, in.look.y, block, max(in.look.z - 1.0, 0.0), 1.0);
    return vec4<f32>(atmosphere(shade_surface(m, in.rel, in.clip.xy).rgb, in.rel), alpha);
}

struct Fall {
    @builtin(position) clip: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) rel: vec3<f32>,
    @location(2) @interpolate(flat) tone: vec4<f32>,
};

@vertex
fn vs_fall(@builtin(vertex_index) index: u32, @location(0) foot: vec4<f32>, @location(1) span: vec4<f32>, @location(2) tone: vec4<f32>) -> Fall {
    let side = f32(index & 1u);
    let top = f32(index >> 1u);
    let rel = vec3<f32>(foot.x + span.x * (side * 2.0 - 1.0), mix(foot.y, foot.w, top), foot.z + span.y * (side * 2.0 - 1.0));
    var out: Fall;
    out.clip = globals.view_proj * vec4<f32>(rel, 1.0);
    out.texel = vec2<f32>((side + span.z) * 64.0, ((foot.y + foot.w - rel.y + globals.anchor.y) * 0.25 + span.w) * 256.0);
    out.rel = rel;
    out.tone = tone;
    return out;
}

@fragment
fn fs_fall(in: Fall) -> @location(0) vec4<f32> {
    let width = max(sqrt(dpdx(in.texel) * dpdx(in.texel) + dpdy(in.texel) * dpdy(in.texel)), vec2<f32>(1e-4));
    let snapped = snap_texel(in.texel, width);
    let tile = vec2<f32>(64.0, 256.0);
    let local = clamp(fract(snapped / tile) * tile, vec2<f32>(0.5), tile - 0.5);
    let at = local + vec2<f32>(32.0 + 64.0 * in.tone.z, 0.0);
    let texel = textureSampleLevel(environment, clamp_linear, at / vec2<f32>(textureDimensions(environment)), 0.0);
    let alpha = texel.a * in.tone.w;
    if (alpha < 0.003) {
        discard;
    }
    if (!EFFECTS) {
        return vec4<f32>(atmosphere(texel.rgb * lightmap(in.tone.x, in.tone.y), in.rel), alpha);
    }
    let light = (globals.ambient_up.rgb * 1.5 + globals.light_color.rgb * 0.5) * light_level(in.tone.x) + torch_light(in.tone.y) + 0.004;
    let colour = to_linear(mix(texel.rgb, vec3<f32>(luma(texel.rgb)), 0.35)) * light * 1.5;
    return vec4<f32>(atmosphere(colour, in.rel), alpha * mix(0.62, 1.0, in.tone.z));
}

struct Mote {
    @builtin(position) clip: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_mote(@builtin(vertex_index) index: u32, @builtin(instance_index) which: u32) -> Mote {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let seed = f32(which);
    let a = hash_cell(vec2<f32>(seed * 1.37, 17.0));
    let b = hash_cell(vec2<f32>(seed * 2.11, 53.0));
    let span = globals.mote_place.w;
    let t = globals.time.x;
    let sway = vec3<f32>(sin(t * (0.5 + a.x) + b.x * 40.0), sin(t * (0.4 + b.y) + a.y * 40.0) * 0.5, cos(t * (0.45 + a.y) + b.y * 40.0)) * 0.35;
    let wander = globals.mote_place.xyz * t * (0.6 + 0.8 * b.x);
    let home = vec3<f32>(a, b.x) * span + wander;
    let center = globals.camera.xyz + globals.anchor.xyz;
    let wrapped = (fract((home - center) / span) - 0.5) * span + sway;
    let distance = length(wrapped);
    let size = globals.mote_color.w * (0.6 + 0.8 * b.y);
    let rel = globals.camera.xyz + wrapped + (globals.right.xyz * corner.x + globals.up.xyz * corner.y) * size;
    var out: Mote;
    out.clip = globals.view_proj * vec4<f32>(rel, 1.0);
    out.corner = corner;
    let fade = smoothstep(0.3, 1.2, distance) * (1.0 - smoothstep(span * 0.32, span * 0.5, distance));
    out.color = vec4<f32>(globals.mote_color.rgb, fade);
    return out;
}

@fragment
fn fs_mote(in: Mote) -> @location(0) vec4<f32> {
    let edge = max(abs(in.corner.x), abs(in.corner.y));
    let shape = 1.0 - smoothstep(1.0 - max(fwidth(edge), 1e-3), 1.0, edge);
    let colour = select(in.color.rgb, to_linear(in.color.rgb), EFFECTS);
    return vec4<f32>(colour, in.color.a * shape * 0.85);
}

struct LinePoint {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) across: f32,
    @location(2) @interpolate(flat) width: f32,
};

@vertex
fn vs_line(@builtin(vertex_index) index: u32, @location(0) start: vec4<f32>, @location(1) end: vec4<f32>, @location(2) color: vec4<f32>) -> LinePoint {
    var a = globals.view_proj * vec4<f32>(start.xyz, 1.0);
    var b = globals.view_proj * vec4<f32>(end.xyz, 1.0);
    let near = globals.depth.x;
    if (!is_ortho()) {
        if (a.w < near && b.w > near) {
            a = mix(a, b, (near - a.w) / (b.w - a.w));
        } else if (b.w < near && a.w > near) {
            b = mix(b, a, (near - b.w) / (a.w - b.w));
        }
    }
    let half_screen = globals.screen.xy * 0.5;
    let from_px = a.xy / max(a.w, 1e-5) * half_screen;
    let to_px = b.xy / max(b.w, 1e-5) * half_screen;
    let along = normalize(to_px - from_px + vec2<f32>(1e-5, 0.0));
    let side = f32(index & 1u) * 2.0 - 1.0;
    let forward = f32(index >> 1u);
    let width = start.w * 0.5 + 0.75;
    var clip = select(a, b, forward > 0.5);
    let shift = vec2<f32>(-along.y, along.x) * side * width + along * (forward * 2.0 - 1.0) * start.w * 0.5;
    clip = vec4<f32>(clip.xy + shift / half_screen * clip.w, clip.z * (1.0 + end.w), clip.w);
    if (!is_ortho() && max(a.w, b.w) <= near) {
        clip = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    }
    return LinePoint(clip, color, side * width, start.w * 0.5);
}

@fragment
fn fs_line(in: LinePoint) -> @location(0) vec4<f32> {
    let shape = clamp(in.width + 0.5 - abs(in.across), 0.0, 1.0);
    let colour = select(in.color.rgb, to_linear(in.color.rgb), EFFECTS);
    return vec4<f32>(colour, in.color.a * shape);
}

@fragment
fn fs_soften(in: ScreenPoint) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    let share = textureLoad(scene_color, pixel, 0).a;
    if (share < 0.004) {
        discard;
    }
    let depth = linear_depth(textureLoad(scene_depth, pixel, 0).r);
    let soft = soft_light(in.clip.xy, depth).x;
    return vec4<f32>(vec3<f32>(1.0 - share * (1.0 - soft)), 1.0);
}

fn soft_light(pixel: vec2<f32>, depth: f32) -> vec2<f32> {
    let size = vec2<i32>(textureDimensions(scene_soft));
    let at = pixel * 0.5 - 0.5;
    let base = floor(at);
    let part = at - base;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 4; i = i + 1) {
        let step = vec2<f32>(f32(i & 1), f32(i >> 1u));
        let c = textureLoad(scene_soft, clamp(vec2<i32>(base + step), vec2<i32>(0), size - 1), 0);
        let near = mix(1.0 - part, part, step);
        let weight = (near.x * near.y + 0.01) / (0.02 + abs(c.z - depth) / max(depth, 0.5));
        sum = sum + vec3<f32>(c.xy, 1.0) * weight;
    }
    return sum.xy / sum.z;
}
