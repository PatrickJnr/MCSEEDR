use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i64,
    pub z: i64,
}

impl ChunkPos {
    pub const fn new(x: i64, z: i64) -> Self {
        Self { x, z }
    }

    pub const fn from_block(x: i64, z: i64) -> Self {
        Self {
            x: x.div_euclid(16),
            z: z.div_euclid(16),
        }
    }

    pub const fn block_x(self) -> i64 {
        self.x.saturating_mul(16)
    }

    pub const fn block_z(self) -> i64 {
        self.z.saturating_mul(16)
    }

    pub const fn region(self, region_size: i64) -> (i64, i64) {
        let size = if region_size == 0 { 1 } else { region_size };
        (self.x.div_euclid(size), self.z.div_euclid(size))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WorldPos {
    pub x: i64,
    pub y: i64,
    pub z: i64,
}

impl WorldPos {
    pub const fn new(x: i64, y: i64, z: i64) -> Self {
        Self { x, y, z }
    }

    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::from_block(self.x, self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::{ChunkPos, WorldPos};

    #[test]
    fn handles_negative_coordinates() {
        assert_eq!(ChunkPos::from_block(-1, -17), ChunkPos::new(-1, -2));
        assert_eq!(ChunkPos::new(-1, -2).block_x(), -16);
        assert_eq!(ChunkPos::new(-1, -2).block_z(), -32);
        assert_eq!(WorldPos::new(-1, 64, -17).chunk(), ChunkPos::new(-1, -2));
        assert_eq!(ChunkPos::new(-33, 32).region(32), (-2, 1));
    }
}
