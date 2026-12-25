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

fn turn_about(point: vec3<f32>, pivot: vec3<f32>, axis: vec3<f32>, angle: f32) -> vec3<f32> {
    let d = point - pivot;
    let c = cos(angle);
    return pivot + d * c + cross(axis, d) * sin(angle) + axis * (dot(axis, d) * (1.0 - c));
}

fn part_rotation(entity: vec4<f32>, params: vec4<f32>, t: f32) -> vec3<f32> {
    let role = i32(entity.x + 0.5);
    let phase = entity.y;
    let walk = params.x;
    let idle = params.z;
    let pulse = cos(t * params.y + phase);
    let bob = cos(t * params.y * 2.0 + phase);
    let s = sin(t * params.w + phase);
    let c = cos(t * params.w + phase);
    switch role {
        case 1: { return vec3<f32>(idle * 0.22 * sin(t * params.w * 1.7 + phase * 0.7) + walk * bob, idle * s, 0.0); }
        case 2: { return vec3<f32>(walk * bob, 0.0, idle * s); }
        case 3: { return vec3<f32>(walk * pulse, 0.0, 0.0); }
        case 4: { return vec3<f32>(walk * pulse, 0.0, idle * s); }
        case 5: { return vec3<f32>(0.0, 0.08 * idle * c, idle * c); }
        case 6: { return vec3<f32>(0.0, 0.0, idle * c); }
        case 7: { return vec3<f32>(idle * 0.35 * c, idle * s, 0.0); }
        case 8: { return vec3<f32>(idle * s, 0.0, idle * 0.55 * cos(t * params.w * 0.85 + phase * 1.3)); }
        case 9: { return vec3<f32>(0.0, 0.0, idle * s); }
        case 10: { return vec3<f32>(idle * 0.4 * s + walk * pulse, idle * 0.35 * s, 0.0); }
        case 11: { return vec3<f32>(idle * s, idle * 0.5 * c, idle * c); }
        case 12: { return vec3<f32>(idle * 0.65 * s, idle * c, 0.0); }
        default: { return vec3<f32>(0.0); }
    }
}

fn animated(point: vec3<f32>, code: f32, pivot: vec3<f32>, parent: vec3<f32>, entity: vec4<f32>, params: vec4<f32>) -> vec3<f32> {
    if (globals.time.y < 0.5) {
        return point;
    }
    let t = globals.time.x;
    let x = vec3<f32>(1.0, 0.0, 0.0);
    let z = vec3<f32>(0.0, 0.0, 1.0);
    if (entity.x > 0.5) {
        let turn = part_rotation(entity, params, t);
        let a = turn_about(point, pivot, x, turn.x);
        let b = turn_about(a, pivot, vec3<f32>(0.0, 1.0, 0.0), turn.y);
        return turn_about(b, pivot, z, turn.z);
    }
    let ticks = t * 20.0;
    let glide = radians(ticks * 7.448451);
    if (code > 21.5 && code < 22.5) {
        let peek = 0.3 * clamp(sin(t * 0.8) * 6.0, 0.0, 1.0);
        return point + vec3<f32>(0.0, (1.0 - sin((0.5 + peek) * PI)) * 0.5, 0.0);
    }
    if (code > 25.5 && code < 26.35) {
        let angle = select(-1.0, 1.0, code >= 26.2) * radians(cos(glide) * 16.0);
        let tip = abs(code - 26.1) < 0.05 || abs(code - 26.3) < 0.05;
        let moved = select(point, turn_about(point, parent, z, angle), tip);
        return turn_about(moved, pivot, z, angle);
    }
    if (code > 26.35 && code < 26.6) {
        let angle = radians(5.0 + cos(glide * 2.0) * 5.0);
        let moved = select(point, turn_about(point, parent, x, angle), code > 26.45);
        return turn_about(moved, pivot, x, angle);
    }
    if (code > 26.9 && code < 35.5) {
        return turn_about(point, pivot, x, -(0.2 * sin(ticks * 0.3 + code - 27.0) + 0.4));
    }
    if (code > 35.5 && code < 44.5) {
        let around = (code - 36.0) * PI * 0.25;
        return turn_about(point, pivot, vec3<f32>(-sin(around), 0.0, cos(around)), abs(sin(ticks * 0.2)) * PI * 0.25);
    }
    return point;
}
