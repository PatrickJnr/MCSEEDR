@group(1) @binding(0) var<uniform> cascade_view: mat4x4<f32>;

struct Caster {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_cast_block(in: BlockVertex) -> Caster {
    let kind = u32(in.light.z * 255.0 + 0.5);
    return Caster(cascade_view * vec4<f32>(block_position(in, kind), 1.0), in.uv);
}

@vertex
fn vs_cast_actor(in: ActorVertex) -> Caster {
    let point = animated(in.position, in.code.x, in.pivot, in.parent, in.entity, in.params);
    return Caster(cascade_view * vec4<f32>(point + in.place.xyz, 1.0), in.uv);
}

@fragment
fn fs_cast(in: Caster) {
    if (sprite(in.uv).a < 0.5) {
        discard;
    }
}
