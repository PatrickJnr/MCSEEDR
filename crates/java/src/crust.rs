use crate::{ChunkData, Java263Generator};
use anyhow::{Result, bail};
use chunker_data::blocks::BlockState;
use chunker_worldgen::Detail;
use chunker_worldgen::chunk::{HeightmapKind, ProtoChunk};

const TILE: i32 = 2;
const SIDE: i32 = TILE + 2;
const WIDE: usize = SIDE as usize * 16;
const DEPTH: i32 = 24;
const DAYLIGHT: usize = 14;
const SOIL: i32 = 4;
const BARE_ROCK: i32 = 16;

fn daylight(clear: &[u64]) -> Vec<u64> {
    let mut sky = [u64::MAX; WIDE];
    let mut lit = vec![0; clear.len()];
    for (row, cells) in clear.iter().enumerate().rev() {
        sky[row % WIDE] &= cells;
        lit[row] = sky[row % WIDE];
    }
    for _ in 0..DAYLIGHT {
        let last = lit.clone();
        let at = |row: Option<usize>| row.and_then(|row| last.get(row)).copied().unwrap_or(0);
        for (row, cells) in lit.iter_mut().enumerate() {
            let z = row % WIDE;
            let beside = at((z > 0).then(|| row - 1)) | at((z + 1 < WIDE).then_some(row + 1));
            let above = at(row.checked_sub(WIDE)) | at(Some(row + WIDE));
            let here = last[row] | last[row] << 1 | last[row] >> 1;
            *cells = (here | beside | above) & clear[row];
        }
    }
    lit
}

fn middle(chunks: Vec<ProtoChunk>) -> Vec<ProtoChunk> {
    let row = chunks.len().isqrt();
    let inner = |at: usize| (1..row - 1).contains(&at);
    let chunks = chunks.into_iter().enumerate();
    chunks
        .filter(|(at, _)| inner(at % row) && inner(at / row))
        .map(|(_, chunk)| chunk)
        .collect()
}

impl Java263Generator {
    pub fn far_chunks(&self, cx: i64, cz: i64) -> Result<Vec<ChunkData>> {
        const REACH: i64 = 100_000_000;
        if ![cx, cz].iter().all(|at| (-REACH..=REACH).contains(at)) {
            bail!("far chunks are outside the supported range");
        }
        let first = [cx, cz].map(|at| at as i32);
        let place = |at: i32| [first[0] - 1 + at % SIDE, first[1] - 1 + at / SIDE];
        let saved = (0..SIDE * SIDE).map(|at| self.saved_chunk(place(at), false));
        let saved: Vec<Option<ProtoChunk>> = saved.collect();
        let mut chunks: Vec<ProtoChunk> = if self.alone() || saved.iter().all(Option::is_some) {
            let saved = saved.into_iter().zip(0..);
            saved
                .map(|(chunk, at)| chunk.unwrap_or_else(|| self.empty_chunk(place(at))))
                .collect()
        } else {
            let made = self.crust_chunks(first).into_iter().zip(saved);
            made.map(|(made, saved)| saved.unwrap_or(made)).collect()
        };
        let [low, high] = self.shown_heights(&mut chunks);
        self.seal(&mut chunks, [low, high]);
        chunks
            .iter_mut()
            .map(|chunk| {
                let [x, z] = [chunk.x, chunk.z].map(i64::from);
                self.extract_chunk(chunk, x, z, [low, high - low])
            })
            .collect()
    }

    fn crust_chunks(&self, first: [i32; 2]) -> Vec<ProtoChunk> {
        let sites = self.sites(
            first.map(|at| (at - 2) * 16),
            first.map(|at| (at + TILE + 2) * 16 - 1),
        );
        let mut chunks = self.built_area(Detail::Surface, first[0], first[1], TILE);
        let features = if self.rocky(&mut chunks) {
            self.veins()
        } else {
            self.landmarks()
        };
        self.plant(&mut chunks, [first[0], first[1], TILE], &sites, features);
        middle(chunks)
    }

    fn rocky(&self, chunks: &mut [ProtoChunk]) -> bool {
        const SPAN: i32 = TILE * 16;
        const ROW: i32 = SPAN + 2;
        let rock = self.generator.settings.default_block;
        let mut column = |x: i32, z: i32| {
            let chunk = &mut chunks[((z / 16 + 1) * (TILE + 4) + x / 16 + 1) as usize];
            let top = chunk.height_at(HeightmapKind::OceanFloor, x % 16, z % 16);
            (top, chunk.get_block(x % 16, top, z % 16) == rock)
        };
        let tops: Vec<(i32, bool)> = (0..ROW * ROW)
            .map(|at| column(at % ROW + 15, at / ROW + 15))
            .collect();
        let stones = (0..SPAN * SPAN).map(|at| {
            let here = (at / SPAN + 1) * ROW + at % SPAN + 1;
            let (top, bare) = tops[here as usize];
            let beside = [here - 1, here + 1, here - ROW, here + ROW];
            let walls = beside.map(|at| (top - tops[at as usize].0 - SOIL).max(0));
            i32::from(bare) + walls.iter().sum::<i32>()
        });
        stones.sum::<i32>() >= BARE_ROCK
    }

    fn shown_heights(&self, chunks: &mut [ProtoChunk]) -> [i32; 2] {
        let (mut low, mut high) = (i32::MAX, i32::MIN);
        for chunk in chunks {
            for (x, z) in (0..256).map(|at| (at % 16, at / 16)) {
                low = low.min(chunk.height_at(HeightmapKind::OceanFloor, x, z));
                high = high.max(chunk.height_at(HeightmapKind::WorldSurface, x, z));
            }
        }
        [
            ((low - DEPTH) & !15).max(self.min_y),
            ((high + 17) & !15).min(self.min_y + self.height),
        ]
    }

    fn seal(&self, chunks: &mut [ProtoChunk], [low, high]: [i32; 2]) {
        let registry = &self.data.registries.blocks;
        let rock = self.generator.settings.default_block;
        let bare = low + i32::from(!self.alone());
        for chunk in chunks.iter_mut() {
            for (x, z) in (0..256).map(|at| (at % 16, at / 16)) {
                let empty = |y: &i32| registry.flags(chunk.get_block(x, *y, z)).is_air();
                let floor = (low..high).find(|y| !empty(y)).unwrap_or(bare);
                for y in low..floor {
                    chunk.set_block_raw(x, y, z, rock);
                }
            }
        }
        let place = |row: usize| {
            let z = (row % WIDE) as i32;
            (low + (row / WIDE) as i32, z & 15, z / 16 * SIDE)
        };
        let solid = |state: BlockState| registry.flags(state).is_solid_render();
        let rows = (high - low) as usize * WIDE;
        let clear: Vec<u64> = (0..rows)
            .map(|row| {
                let (y, z, line) = place(row);
                (0..WIDE as i32).fold(0, |cells, x| {
                    let state = chunks[(line + x / 16) as usize].get_block(x & 15, y, z);
                    cells | u64::from(!solid(state)) << x
                })
            })
            .collect();
        for (row, (clear, lit)) in clear.iter().zip(daylight(&clear)).enumerate() {
            let mut dark = clear & !lit;
            let (y, z, line) = place(row);
            while dark != 0 {
                let x = dark.trailing_zeros() as i32;
                chunks[(line + x / 16) as usize].set_block_raw(x & 15, y, z, rock);
                dark &= dark - 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Java263Data;
    use chunker_data::McVersion;
    use mcseedr_core::{Dimension, Edition, Seed, default_cache_dir};

    #[test]
    fn daylight_goes_fourteen_blocks_into_a_tunnel() {
        const HIGH: usize = 40;
        let mut clear = vec![0; HIGH * WIDE];
        clear[30 * WIDE..].fill(u64::MAX);
        for row in 10..30 {
            clear[row * WIDE + 8] = 1 << 5;
        }
        clear[10 * WIDE + 8] = 0x00FF_FFFF_FFFF_FFE0;
        let lit = daylight(&clear);
        assert_eq!(lit[20 * WIDE + 8], 1 << 5);
        assert_eq!(lit[10 * WIDE + 8], ((1 << 15) - 1) << 5);
        assert_eq!(lit[10 * WIDE + 9], 0);
        assert_eq!(lit[35 * WIDE], u64::MAX);
    }

    #[test]
    fn far_chunks_show_what_finished_chunks_show_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        for (cx, cz) in [(92, -105), (107, -131), (-44, -191), (117, -121)] {
            let far = generator.far_chunks(i64::from(cx), i64::from(cz)).unwrap();
            let near = generator.decorated_area(cx, cz, TILE);
            let again = generator.far_chunks(i64::from(cx), i64::from(cz)).unwrap();
            let (mut seen, mut wrong) = (0, 0);
            for (at, chunk) in far.iter().enumerate().chain(again.iter().enumerate()) {
                let [x, z] = [at as i32 % SIDE, at as i32 / SIDE];
                if ![x, z].iter().all(|at| (1..=TILE).contains(at)) {
                    continue;
                }
                let real = &near[((z + 1) * (TILE + 4) + x + 1) as usize];
                assert_eq!(
                    [real.x, real.z].map(i64::from),
                    [chunk.position.x, chunk.position.z]
                );
                for (x, z) in (0..256).map(|at| (at % 16, at / 16)) {
                    for y in (chunk.min_y..chunk.min_y + chunk.height).rev() {
                        let state = real.get_block(x, y, z);
                        let registry = &generator.data.registries.blocks;
                        let shown = &chunk.block_at(x, y, z).unwrap().name;
                        wrong += usize::from(registry.name_of(state).to_string() != *shown);
                        seen += 1;
                        if registry.flags(state).is_solid_render() {
                            break;
                        }
                    }
                }
            }
            assert!(wrong * 5000 < seen, "{wrong} of {seen} blocks at {cx} {cz}");
        }
    }
}
