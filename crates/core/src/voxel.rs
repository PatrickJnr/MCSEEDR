#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoxelFluid {
    None,
    Water,
    Lava,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoxelBlock {
    pub color: [u8; 3],
    pub air: bool,
    pub opaque: bool,
    pub full_cube: bool,
    pub fluid: VoxelFluid,
}

pub trait VoxelSource {
    fn chunk_origin(&self) -> (i64, i64);
    fn min_y(&self) -> i32;
    fn height(&self) -> i32;
    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock>;
}
