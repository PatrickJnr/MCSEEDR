#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub color: [u8; 4],
    pub shade: [u8; 4],
    pub light: f32,
    pub glow: f32,
    pub kind: u8,
    pub water: [f32; 2],
    pub flow: [f32; 2],
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            uv: [0.0; 2],
            color: [255; 4],
            shade: [255, 255, 0, 0],
            light: 1.0,
            glow: 0.0,
            kind: 0,
            water: [0.0; 2],
            flow: [0.0; 2],
        }
    }
}
