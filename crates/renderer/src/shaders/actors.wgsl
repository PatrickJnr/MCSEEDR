const LAMP: vec3<f32> = vec3<f32>(0.16169, 0.80845, -0.56592);
const ACTOR_CULLED: u32 = 1u;
const ACTOR_BRIGHT: u32 = 2u;
const ACTOR_GLOWS: u32 = 4u;
const ACTOR_WRAPS: u32 = 8u;
const ACTOR_FLAT: u32 = 16u;

@group(3) @binding(0) var<storage, read> bones: array<vec4<f32>>;

struct ActorVertex {
    @location(0) position: vec3<f32>,
    @location(1) part: u32,
    @location(2) uv: vec2<f32>,
    @location(3) face: vec4<f32>,
    @location(4) normal: vec4<f32>,
    @location(5) place: vec4<f32>,
    @location(6) turn: vec4<f32>,
    @location(7) pose: vec4<u32>,
    @location(8) sheet: vec4<f32>,
    @location(9) motion: vec4<f32>,
};

struct ActorSurface {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) texel: vec2<f32>,
    @location(2) @interpolate(flat) face: vec4<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) shade: vec4<f32>,
    @location(5) @interpolate(flat) light: vec2<f32>,
    @location(6) @interpolate(flat) fade: f32,
};

struct ActorCaster {
    @builtin(position) clip: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) face: vec4<f32>,
    @location(2) @interpolate(flat) fade: f32,
};

struct Posed {
    rel: vec3<f32>,
    normal: vec3<f32>,
    texel: vec2<f32>,
    face: vec4<f32>,
};

fn seen_bone(x: vec4<f32>, y: vec4<f32>, z: vec4<f32>) -> bool {
    return dot(x.xyz, x.xyz) + dot(y.xyz, y.xyz) + dot(z.xyz, z.xyz) > 0.0;
}

fn turned(point: vec3<f32>, turn: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(point.x * turn.x + point.z * turn.y, point.y, point.z * turn.x - point.x * turn.y);
}

fn posed(in: ActorVertex) -> Posed {
    let a = (in.pose.x + in.part) * 3u;
    let b = (in.pose.y + in.part) * 3u;
    let ax = bones[a];
    let ay = bones[a + 1u];
    let az = bones[a + 2u];
    let bx = bones[b];
    let by = bones[b + 1u];
    let bz = bones[b + 2u];
    let part = select(select(in.motion.x, 0.0, !seen_bone(bx, by, bz)), 1.0, !seen_bone(ax, ay, az));
    let x = mix(ax, bx, part);
    let y = mix(ay, by, part);
    let z = mix(az, bz, part);
    let at = vec4<f32>(in.position, 1.0);
    let n = in.normal.xyz;
    let raw = vec3<f32>(dot(cross(y.xyz, z.xyz), n), dot(cross(z.xyz, x.xyz), n), dot(cross(x.xyz, y.xyz), n));
    let facing = raw * select(1.0, -1.0, dot(x.xyz, cross(y.xyz, z.xyz)) < 0.0);
    var out: Posed;
    out.rel = turned(vec3<f32>(dot(x, at), dot(y, at), dot(z, at)), in.turn.xy) + in.place.xyz;
    out.normal = turned(facing / max(length(facing), 1e-9), in.turn.xy);
    if ((in.pose.w & ACTOR_WRAPS) != 0u) {
        out.texel = in.sheet.xy + (in.uv + in.motion.yz) * in.sheet.zw;
        out.face = vec4<f32>(in.sheet.xy, -in.sheet.zw);
    } else {
        out.texel = in.sheet.xy + in.uv * in.sheet.zw;
        out.face = vec4<f32>(in.sheet.xy + in.face.xy * in.sheet.zw, in.sheet.xy + in.face.zw * in.sheet.zw);
    }
    return out;
}

fn lamp_shade(normal: vec3<f32>) -> f32 {
    let second = vec3<f32>(-LAMP.x, select(LAMP.y, -LAMP.y, globals.sky_top.w == NETHER), -LAMP.z);
    return min(1.0, (max(dot(LAMP, normal), 0.0) + max(dot(second, normal), 0.0)) * 0.6 + 0.4);
}

@vertex
fn vs_actor(in: ActorVertex) -> ActorSurface {
    let at = posed(in);
    let flags = in.pose.w;
    let glows = (flags & ACTOR_GLOWS) != 0u;
    let bright = (flags & ACTOR_BRIGHT) != 0u;
    let even = glows || (flags & ACTOR_FLAT) != 0u;
    let shade = vec4<f32>(select(lamp_shade(at.normal), 1.0, even), 1.0, 0.0, select(0.0, 0.6, bright));
    let light = vec2<f32>(in.turn.z, select(in.turn.w, 1.0, bright && !EFFECTS));
    let seen = emit_surface(at.rel, at.texel, unpack4x8unorm(in.pose.z), shade, light, KIND_PLAIN, in.place.w);
    var out: ActorSurface;
    out.clip = seen.clip;
    out.clip.z = out.clip.z + in.motion.w * select(seen.clip.z * 2e-5, 0.004 / (globals.depth.y - globals.depth.x), is_ortho());
    if ((flags & ACTOR_CULLED) != 0u && dot(at.normal, view_ray(at.rel).xyz) > 0.0) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    out.rel = at.rel;
    out.texel = at.texel;
    out.face = at.face;
    out.color = seen.color;
    out.shade = shade;
    out.light = light;
    out.fade = in.place.w;
    return out;
}

fn actor_texel(texel: vec2<f32>, face: vec4<f32>) -> vec4<f32> {
    let raw_dx = dpdx(texel);
    let raw_dy = dpdy(texel);
    let size = vec2<f32>(textureDimensions(atlas));
    let shrink = min(1.0, 3.99 / max(max(length(raw_dx), length(raw_dy)), 1e-5));
    let dx = raw_dx * shrink;
    let dy = raw_dy * shrink;
    let width = max(sqrt(dx * dx + dy * dy), vec2<f32>(1e-5));
    var at = snap_texel(texel, width);
    if (face.z < 0.0) {
        at = face.xy - fract((at - face.xy) / -face.zw) * face.zw;
    } else {
        let middle = (face.xy + face.zw) * 0.5;
        let half = max((face.zw - face.xy) * 0.5 - max(width * 0.5, vec2<f32>(0.5)), vec2<f32>(0.0));
        at = clamp(at, middle - half, middle + half);
    }
    return textureSampleGrad(atlas, sprite_sampler, at / size, dx / size, dy / size);
}

fn actor_surface(in: ActorSurface) -> Surface {
    return Surface(in.clip, in.rel, in.texel, in.color, in.shade, in.light, KIND_PLAIN, round(in.fade * 4095.0));
}

@fragment
fn fs_actor(in: ActorSurface) -> Cutout {
    let texel = actor_texel(in.texel, in.face);
    return cut_out(actor_surface(in), texel, 0.3);
}

@fragment
fn fs_actor_blend(in: ActorSurface) -> @location(0) vec4<f32> {
    let texel = actor_texel(in.texel, in.face);
    let alpha = texel.a * in.color.a;
    if (alpha < 0.1) {
        discard;
    }
    let shade = luma(texel.rgb * in.color.rgb);
    let cover = select(alpha, mix(1.0 - pow(1.0 - alpha, 2.2), alpha, shade), EFFECTS);
    return vec4<f32>(terrain_colour(actor_surface(in), texel).rgb, cover * in.fade);
}

@fragment
fn fs_actor_glow(in: ActorSurface) -> @location(0) vec4<f32> {
    let texel = actor_texel(in.texel, in.face);
    let color = texel.rgb * in.color.rgb;
    let alpha = texel.a * in.color.a * in.fade;
    if (!EFFECTS) {
        return vec4<f32>(color * alpha * (1.0 - vanilla_fog(in.rel)), 0.0);
    }
    return vec4<f32>(to_linear(color) * air_between(in.rel).through * (alpha * 1.8), 0.0);
}

@vertex
fn vs_cast_actor(in: ActorVertex) -> ActorCaster {
    let at = posed(in);
    return ActorCaster(cascade_view * vec4<f32>(at.rel, 1.0), at.texel, at.face, in.place.w);
}

@fragment
fn fs_cast_actor(in: ActorCaster) {
    if (actor_texel(in.texel, in.face).a * in.fade < 0.4) {
        discard;
    }
}
