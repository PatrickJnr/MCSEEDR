use mcseedr_core::{Cell, TRAIT_FULL_BRIGHT, VoxelSource};
use std::collections::HashMap;

const BLOCK_FACTOR: f32 = 1.4;
const GRID: usize = 48;
const LAYER: usize = GRID * GRID;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lightmap {
    pub ambient: [f32; 3],
    pub sky: [f32; 3],
    pub block_tint: [f32; 3],
    pub brightness: f32,
}

impl Default for Lightmap {
    fn default() -> Self {
        Self {
            ambient: [10.0 / 255.0; 3],
            sky: [1.0; 3],
            block_tint: [1.0, 216.0 / 255.0, 140.0 / 255.0],
            brightness: 0.5,
        }
    }
}

impl Lightmap {
    pub fn color(&self, sky: f32, block: f32) -> [f32; 3] {
        let curve = |level: f32| level / (4.0 - 3.0 * level);
        let warmth = 0.9 * (2.0 * block - 1.0).powi(2);
        let (sky, lamp) = (curve(sky), curve(block) * BLOCK_FACTOR);
        let raw: [f32; 3] = std::array::from_fn(|channel| {
            let tint = self.block_tint[channel];
            (self.ambient[channel]
                + self.sky[channel] * sky
                + (tint + (1.0 - tint) * warmth) * lamp)
                .clamp(0.0, 1.0)
        });
        let peak = raw.into_iter().fold(1e-4, f32::max);
        let lifted = (1.0 - (1.0 - peak).powi(4)) / peak;
        raw.map(|value| value * (1.0 + (lifted - 1.0) * self.brightness))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnLight {
    lowest: i32,
    levels: Vec<u8>,
}

impl ColumnLight {
    pub fn at(&self, [x, y, z]: [i32; 3]) -> [u8; 2] {
        let Ok(row) = usize::try_from(y - self.lowest) else {
            return [0; 2];
        };
        let column = z.rem_euclid(16) * 16 + x.rem_euclid(16);
        let level = self.levels.get(row * 256 + column as usize);
        level.map_or([15, 0], |level| [level >> 4, level & 15])
    }
}

pub(crate) struct LightVolume {
    min_y: i32,
    height: usize,
    loaded: [bool; 9],
    palette: Vec<Cell>,
    cells: Vec<u16>,
    sky: Vec<u8>,
    block: Vec<u8>,
}

struct Medium {
    loss: Vec<u8>,
    walls: Vec<u8>,
}

impl LightVolume {
    pub(crate) fn build(
        sources: &[Option<&dyn VoxelSource>; 9],
        min_y: i32,
        max_y: i32,
        limit: Option<i32>,
    ) -> Self {
        let top = sources
            .iter()
            .flatten()
            .map(|source| source.top_y())
            .max()
            .unwrap_or(min_y)
            .min(limit.unwrap_or(i32::MAX))
            .min(max_y - 1);
        let height = (top - min_y + 2).max(1) as usize;
        let mut volume = Self {
            min_y,
            height,
            loaded: sources.map(|source| source.is_some()),
            palette: vec![Cell::AIR],
            cells: vec![0; height * LAYER],
            sky: vec![0; height * LAYER],
            block: vec![0; height * LAYER],
        };
        volume.fill(sources, height - 1);
        let medium = Medium {
            loss: volume
                .palette
                .iter()
                .map(|cell| cell.traits.dampening.max(1))
                .collect(),
            walls: volume
                .palette
                .iter()
                .map(|cell| {
                    if cell.traits.dampening < 15 {
                        cell.traits.occlusion
                    } else {
                        0
                    }
                })
                .collect(),
        };
        volume.spread_sky(&medium);
        volume.spread_block(&medium);
        volume
    }

    fn fill(&mut self, sources: &[Option<&dyn VoxelSource>; 9], rows: usize) {
        let mut known = HashMap::from([(Cell::AIR, 0u16)]);
        let palette = &mut self.palette;
        let mut index_of = |cell: Cell| {
            *known.entry(cell).or_insert_with(|| {
                palette.push(cell);
                (palette.len() - 1) as u16
            })
        };
        for (slot, source) in sources.iter().enumerate() {
            let Some(source) = source else {
                continue;
            };
            let base = slot / 3 * 16 * GRID + slot % 3 * 16;
            if let Some((blocks, cells)) = source.cell_palette() {
                let remap: Vec<u16> = cells.into_iter().map(&mut index_of).collect();
                for (row, layer) in blocks.as_chunks::<256>().0.iter().take(rows).enumerate() {
                    for (z, line) in layer.as_chunks::<16>().0.iter().enumerate() {
                        let start = row * LAYER + base + z * GRID;
                        for (target, block) in self.cells[start..start + 16].iter_mut().zip(line) {
                            *target = remap.get(*block as usize).copied().unwrap_or(0);
                        }
                    }
                }
                continue;
            }
            for row in 0..rows {
                for z in 0..16 {
                    for x in 0..16 {
                        let y = self.min_y + row as i32;
                        if let Some(cell) = source.cell(x as i32, y, z as i32) {
                            self.cells[row * LAYER + base + z * GRID + x] = index_of(cell);
                        }
                    }
                }
            }
        }
    }

    fn spread_sky(&mut self, medium: &Medium) {
        let mut open = vec![0usize; LAYER];
        for (column, open) in open.iter_mut().enumerate() {
            let mut row = self.height;
            let mut wall_above = false;
            while row > 0 {
                let index = (row - 1) * LAYER + column;
                let cell = self.cells[index] as usize;
                if self.palette[cell].traits.dampening != 0
                    || wall_above
                    || medium.walls[cell] & 1 << 2 != 0
                {
                    break;
                }
                self.sky[index] = 15;
                wall_above = medium.walls[cell] & 1 << 3 != 0;
                row -= 1;
            }
            *open = row;
        }
        let mut buckets: [Vec<u32>; 16] = Default::default();
        for column in 0..LAYER {
            let (x, z) = (column % GRID, column / GRID);
            let bottom = open[column];
            let mut end = bottom + 1;
            for (inside, neighbor) in [
                (x > 0, column.wrapping_sub(1)),
                (x + 1 < GRID, column + 1),
                (z > 0, column.wrapping_sub(GRID)),
                (z + 1 < GRID, column + GRID),
            ] {
                if inside {
                    end = end.max(open[neighbor]);
                }
            }
            for row in bottom..end.min(self.height) {
                buckets[15].push((row * LAYER + column) as u32);
            }
        }
        flood(&mut self.sky, &self.cells, medium, buckets);
    }

    fn spread_block(&mut self, medium: &Medium) {
        if self.palette.iter().all(|cell| cell.emission == 0) {
            return;
        }
        let mut buckets: [Vec<u32>; 16] = Default::default();
        for (index, cell) in self.cells.iter().enumerate() {
            let emission = self.palette[*cell as usize].emission.min(15);
            if emission > 0 {
                self.block[index] = emission;
                buckets[emission as usize].push(index as u32);
            }
        }
        flood(&mut self.block, &self.cells, medium, buckets);
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let row = y - self.min_y;
        ((-16..32).contains(&x) && (-16..32).contains(&z) && (0..self.height as i32).contains(&row))
            .then(|| row as usize * LAYER + (z + 16) as usize * GRID + (x + 16) as usize)
    }

    pub(crate) fn top(&self) -> i32 {
        self.min_y + self.height as i32 - 1
    }

    pub(crate) fn loaded(&self, x: i32, z: i32) -> bool {
        (-16..32).contains(&x)
            && (-16..32).contains(&z)
            && self.loaded[((z + 16) / 16 * 3 + (x + 16) / 16) as usize]
    }

    pub(crate) fn any(&self, wanted: impl Fn(&Cell) -> bool) -> bool {
        self.palette.iter().any(wanted)
    }

    pub(crate) fn cell(&self, [x, y, z]: [i32; 3]) -> &Cell {
        self.index(x, y, z).map_or(&Cell::AIR, |index| {
            &self.palette[self.cells[index] as usize]
        })
    }

    pub(crate) fn columns(&self) -> ColumnLight {
        let layer = |y: i32| {
            (0..256).map(move |column| {
                let (sky, block) = self.levels([column % 16, y, column / 16]);
                sky << 4 | block
            })
        };
        let is_all = |y: &i32, wanted: u8| layer(*y).all(|level| level == wanted);
        let end = self.top() + 1;
        let lowest = (self.min_y..end).find(|y| !is_all(y, 0)).unwrap_or(end);
        let top = (lowest..end).rfind(|y| !is_all(y, 0xf0));
        ColumnLight {
            lowest,
            levels: (lowest..top.map_or(lowest, |top| top + 1))
                .flat_map(layer)
                .collect(),
        }
    }

    pub(crate) fn levels(&self, [x, y, z]: [i32; 3]) -> (u8, u8) {
        match self.index(x, y, z) {
            Some(index) if self.palette[self.cells[index] as usize].has(TRAIT_FULL_BRIGHT) => {
                (15, 15)
            }
            Some(index) => (self.sky[index], self.block[index]),
            None if y > self.top() => (15, 0),
            None => (0, 0),
        }
    }
}

fn flood(levels: &mut [u8], cells: &[u16], medium: &Medium, mut buckets: [Vec<u32>; 16]) {
    for level in (2..16u8).rev() {
        for index in std::mem::take(&mut buckets[level as usize]) {
            let index = index as usize;
            if levels[index] != level {
                continue;
            }
            let walls = medium.walls[cells[index] as usize];
            let (x, z) = (index % GRID, index / GRID % GRID);
            for (face, inside, neighbor) in [
                (0, x + 1 < GRID, index + 1),
                (1, x > 0, index.wrapping_sub(1)),
                (2, index + LAYER < levels.len(), index + LAYER),
                (3, index >= LAYER, index.wrapping_sub(LAYER)),
                (4, z + 1 < GRID, index + GRID),
                (5, z > 0, index.wrapping_sub(GRID)),
            ] {
                if !inside {
                    continue;
                }
                let cell = cells[neighbor] as usize;
                let next = level.saturating_sub(medium.loss[cell]);
                if next <= levels[neighbor]
                    || walls & 1 << face != 0
                    || medium.walls[cell] & 1 << (face ^ 1) != 0
                {
                    continue;
                }
                levels[neighbor] = next;
                if next > 1 {
                    buckets[next as usize].push(neighbor as u32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::{BlockTraits, VoxelBlock, VoxelFluid};

    struct Room(HashMap<[i32; 3], VoxelBlock>);

    impl VoxelSource for Room {
        fn chunk_origin(&self) -> (i64, i64) {
            (0, 0)
        }
        fn min_y(&self) -> i32 {
            0
        }
        fn height(&self) -> i32 {
            24
        }
        fn voxel(&self, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
            Some(self.0.get(&[x, y, z]).copied().unwrap_or(VoxelBlock::air()))
        }
    }

    fn volume(blocks: HashMap<[i32; 3], VoxelBlock>) -> LightVolume {
        let room = Room(blocks);
        LightVolume::build(
            &[None, None, None, None, Some(&room), None, None, None, None],
            0,
            24,
            None,
        )
    }

    #[test]
    fn lightmap_follows_the_jar_curve() {
        let day = Lightmap::default();
        assert_eq!(day.color(1.0, 0.0), [1.0; 3]);
        let cave = day.color(0.0, 0.0);
        assert!(cave.iter().all(|value| (0.09..0.1).contains(value)));
        let torch = day.color(0.0, 12.0 / 15.0);
        assert!(torch[0] > torch[1] && torch[1] > torch[2]);
        assert!(day.color(0.0, 1.0)[2] > 0.95);
    }

    #[test]
    fn damping_and_half_walls_shape_the_light() {
        let stone = VoxelBlock::untextured([128; 3], true, true, VoxelFluid::None);
        let water = VoxelBlock::untextured([0, 0, 255], false, false, VoxelFluid::Water);
        let slab = VoxelBlock {
            traits: BlockTraits {
                occlusion: 1 << 3,
                ..BlockTraits::cube(false)
            },
            ..VoxelBlock::untextured([128; 3], false, false, VoxelFluid::None)
        };
        let mut lamp = stone;
        lamp.emission = 15;
        let mut blocks = HashMap::new();
        for x in 0..16 {
            for z in 0..16 {
                blocks.insert([x, 0, z], stone);
                blocks.insert([x, 9, z], slab);
                if x != 0 && x != 15 && z != 0 && z != 15 {
                    for y in 12..16 {
                        blocks.insert([x, y, z], water);
                    }
                }
            }
        }
        blocks.insert([8, 4, 8], lamp);
        let light = volume(blocks);
        assert_eq!(light.levels([8, 20, 8]), (15, 0));
        assert_eq!(light.levels([8, 15, 8]).0, 14);
        assert_eq!(light.levels([8, 13, 8]).0, 12);
        assert_eq!(light.levels([8, 9, 8]).0, 8);
        assert_eq!(light.levels([8, 8, 8]).0, 7);
        assert_eq!(light.levels([8, 4, 8]).1, 15);
        assert_eq!(light.levels([8, 6, 8]).1, 13);
        assert_eq!(light.levels([8, 8, 8]).1, 11);
        assert_eq!(light.levels([8, 9, 8]).1, 0);
        assert_eq!(light.levels([8, 0, 8]), (0, 0));
        let columns = light.columns();
        assert_eq!(columns.levels.len(), 256 * 15);
        for y in -3..30 {
            for column in 0..256 {
                let (sky, block) = light.levels([column % 16, y, column / 16]);
                let at = [column % 16 - 32, y, column / 16 + 48];
                assert_eq!(columns.at(at), [sky, block], "{at:?}");
            }
        }
        assert!(light.loaded(3, 3) && !light.loaded(-1, 3));
    }
}
