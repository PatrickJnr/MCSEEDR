use mcseedr_core::{VoxelFluid, VoxelSource};
use std::collections::VecDeque;

pub(crate) const GRID: i32 = 48;
const CELLS: usize = (GRID * GRID) as usize;

pub(crate) struct LightVolume {
    min_y: i32,
    height: i32,
    opaque: Vec<bool>,
    sky: Vec<u8>,
    block: Vec<u8>,
}

impl LightVolume {
    pub(crate) fn build(
        sources: &[Option<&dyn VoxelSource>; 9],
        min_y: i32,
        max_y: i32,
        max_y_limit: Option<i32>,
    ) -> Self {
        let height = max_y.saturating_sub(min_y).max(0);
        let total = height as usize * CELLS;
        let mut opaque = vec![false; total];
        let mut emission = vec![0u8; total];
        let limit = max_y_limit.map(|value| value.min(max_y.saturating_sub(1)));
        for dz in -1..=1i32 {
            for dx in -1..=1i32 {
                let Some(source) = sources[((dz + 1) * 3 + (dx + 1)) as usize] else {
                    continue;
                };
                let base_x = (dx + 1) * 16;
                let base_z = (dz + 1) * 16;
                for y in min_y..max_y {
                    if limit.is_some_and(|value| y > value) {
                        break;
                    }
                    let y_offset = (y - min_y) as usize * CELLS;
                    for lz in 0..16 {
                        for lx in 0..16 {
                            let Some(block) = source.voxel(lx, y, lz) else {
                                continue;
                            };
                            if block.air {
                                continue;
                            }
                            let bx = base_x + lx;
                            let bz = base_z + lz;
                            let index = y_offset + (bz as usize) * 48 + bx as usize;
                            let lava = block.fluid == VoxelFluid::Lava;
                            let light_block = block.opaque || lava;
                            opaque[index] = light_block;
                            let value = block.emission.max(if lava { 15 } else { 0 });
                            emission[index] = value;
                        }
                    }
                }
            }
        }
        let mut sky = vec![0u8; total];
        let mut block = vec![0u8; total];
        let mut queue: VecDeque<u32> = VecDeque::new();
        for bz in 0..GRID {
            for bx in 0..GRID {
                for y in (min_y..max_y).rev() {
                    let index = ((y - min_y) as usize) * CELLS + (bz as usize) * 48 + bx as usize;
                    if opaque[index] {
                        break;
                    }
                    sky[index] = 15;
                    queue.push_back(index as u32);
                }
            }
        }
        while let Some(packed) = queue.pop_front() {
            let index = packed as usize;
            let level = sky[index];
            if level <= 1 {
                continue;
            }
            let next = level - 1;
            let y_offset = index / CELLS;
            let rem = index % CELLS;
            let bz = rem / 48;
            let bx = rem % 48;
            let mut visit = |nx: usize, ny: usize, nz: usize| {
                if ny >= height as usize {
                    return false;
                }
                let neighbor = ny * CELLS + nz * 48 + nx;
                if opaque[neighbor] || sky[neighbor] >= next {
                    return false;
                }
                sky[neighbor] = next;
                true
            };
            let mut pushed = false;
            if bx > 0 {
                pushed |= visit(bx - 1, y_offset, bz);
                if pushed {
                    queue.push_back((y_offset * CELLS + bz * 48 + bx - 1) as u32);
                    pushed = false;
                }
            }
            if bx + 1 < GRID as usize {
                pushed |= visit(bx + 1, y_offset, bz);
                if pushed {
                    queue.push_back((y_offset * CELLS + bz * 48 + bx + 1) as u32);
                    pushed = false;
                }
            }
            if bz > 0 {
                pushed |= visit(bx, y_offset, bz - 1);
                if pushed {
                    queue.push_back((y_offset * CELLS + (bz - 1) * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if bz + 1 < GRID as usize {
                pushed |= visit(bx, y_offset, bz + 1);
                if pushed {
                    queue.push_back((y_offset * CELLS + (bz + 1) * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if y_offset > 0 {
                pushed |= visit(bx, y_offset - 1, bz);
                if pushed {
                    queue.push_back(((y_offset - 1) * CELLS + bz * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if y_offset + 1 < height as usize {
                pushed |= visit(bx, y_offset + 1, bz);
                if pushed {
                    queue.push_back(((y_offset + 1) * CELLS + bz * 48 + bx) as u32);
                }
            }
        }
        queue.clear();
        for (index, &value) in emission.iter().enumerate() {
            if value > 0 {
                block[index] = value;
                queue.push_back(index as u32);
            }
        }
        while let Some(packed) = queue.pop_front() {
            let index = packed as usize;
            let level = block[index];
            if level <= 1 {
                continue;
            }
            let next = level - 1;
            let y_offset = index / CELLS;
            let rem = index % CELLS;
            let bz = rem / 48;
            let bx = rem % 48;
            let mut visit = |nx: usize, ny: usize, nz: usize| {
                if ny >= height as usize {
                    return false;
                }
                let neighbor = ny * CELLS + nz * 48 + nx;
                if opaque[neighbor] || block[neighbor] >= next {
                    return false;
                }
                block[neighbor] = next;
                true
            };
            let mut pushed = false;
            if bx > 0 {
                pushed |= visit(bx - 1, y_offset, bz);
                if pushed {
                    queue.push_back((y_offset * CELLS + bz * 48 + bx - 1) as u32);
                    pushed = false;
                }
            }
            if bx + 1 < GRID as usize {
                pushed |= visit(bx + 1, y_offset, bz);
                if pushed {
                    queue.push_back((y_offset * CELLS + bz * 48 + bx + 1) as u32);
                    pushed = false;
                }
            }
            if bz > 0 {
                pushed |= visit(bx, y_offset, bz - 1);
                if pushed {
                    queue.push_back((y_offset * CELLS + (bz - 1) * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if bz + 1 < GRID as usize {
                pushed |= visit(bx, y_offset, bz + 1);
                if pushed {
                    queue.push_back((y_offset * CELLS + (bz + 1) * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if y_offset > 0 {
                pushed |= visit(bx, y_offset - 1, bz);
                if pushed {
                    queue.push_back(((y_offset - 1) * CELLS + bz * 48 + bx) as u32);
                    pushed = false;
                }
            }
            if y_offset + 1 < height as usize {
                pushed |= visit(bx, y_offset + 1, bz);
                if pushed {
                    queue.push_back(((y_offset + 1) * CELLS + bz * 48 + bx) as u32);
                }
            }
        }
        Self {
            min_y,
            height,
            opaque,
            sky,
            block,
        }
    }

    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((y - self.min_y) as usize) * CELLS + ((z + 16) as usize) * 48 + (x + 16) as usize
    }

    #[inline]
    fn inside(&self, x: i32, y: i32, z: i32) -> bool {
        (-16..32).contains(&x)
            && (-16..32).contains(&z)
            && y >= self.min_y
            && y < self.min_y + self.height
    }

    pub(crate) fn opaque_at(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.inside(x, y, z) {
            return false;
        }
        self.opaque[self.index(x, y, z)]
    }

    pub(crate) fn levels(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if y >= self.min_y + self.height {
            return (15, 0);
        }
        if y < self.min_y || !self.inside(x, y, z) {
            return (0, 0);
        }
        let index = self.index(x, y, z);
        (self.sky[index], self.block[index])
    }
}
