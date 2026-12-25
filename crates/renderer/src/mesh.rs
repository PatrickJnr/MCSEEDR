use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [u8; 4],
    pub uv: [f32; 2],
    pub anim: f32,
    pub light: f32,
    pub glow: f32,
    pub anim_pivot: [f32; 3],
    pub anim_parent: [f32; 3],
    pub anim_entity: [f32; 4],
    pub anim_params: [f32; 4],
    pub shade: [u8; 4],
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            color: [255; 4],
            light: 1.0,
            shade: [255, 255, 0, 0],
            ..Self::zeroed()
        }
    }
}
