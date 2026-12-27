use flate2::read::{GzDecoder, ZlibDecoder};
use mcseedr_core::Dimension;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const SECTOR: u64 = 4096;
const MOST_BYTES: u64 = 16 << 20;
const OUTSIDE: u8 = 128;
pub const LZ4_MAGIC: &[u8] = b"LZ4Block";
const LZ4_HEAD: usize = 21;
const LAST_REGION: i32 = 58_594;

fn unpack(kind: u8, packed: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    match kind {
        1 => GzDecoder::new(packed)
            .take(MOST_BYTES + 1)
            .read_to_end(&mut bytes),
        2 => ZlibDecoder::new(packed)
            .take(MOST_BYTES + 1)
            .read_to_end(&mut bytes),
        3 => {
            bytes.extend_from_slice(packed);
            Ok(bytes.len())
        }
        4 => return unpack_lz4(packed),
        _ => return None,
    }
    .ok()?;
    (bytes.len() as u64 <= MOST_BYTES).then_some(bytes)
}

fn unpack_lz4(mut packed: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    while !packed.is_empty() {
        let head = packed.get(..LZ4_HEAD)?;
        let size = |at: usize| -> Option<usize> {
            let size = i32::from_le_bytes(head[at..at + 4].try_into().ok()?);
            usize::try_from(size).ok()
        };
        let (inside, outside) = (size(9)?, size(13)?);
        if !head.starts_with(LZ4_MAGIC) || (bytes.len() + outside) as u64 > MOST_BYTES {
            return None;
        }
        if outside == 0 {
            break;
        }
        let body = packed.get(LZ4_HEAD..LZ4_HEAD + inside)?;
        match head[8] & 0xF0 {
            0x10 => bytes.extend_from_slice(body),
            0x20 => bytes.extend(lz4_flex::block::decompress(body, outside).ok()?),
            _ => return None,
        }
        packed = &packed[LZ4_HEAD + inside..];
    }
    Some(bytes)
}

pub fn region_folder(world: &Path, dimension: Dimension, kind: &str) -> Option<PathBuf> {
    let (now, before) = match dimension {
        Dimension::Overworld => ("overworld", ""),
        Dimension::Nether => ("the_nether", "DIM-1"),
        Dimension::End => ("the_end", "DIM1"),
    };
    let now = world.join("dimensions").join("minecraft").join(now);
    [now, world.join(before)]
        .map(|folder| folder.join(kind))
        .into_iter()
        .find(|folder| folder.is_dir())
}

pub fn regions_in(folder: &Path) -> HashSet<[i32; 2]> {
    let place = |name: &str| {
        let mut parts = name.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
        let place: [i32; 2] = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
        let inside = |at: &i32| (-LAST_REGION..=LAST_REGION).contains(at);
        (parts.next().is_none() && place.iter().all(inside)).then_some(place)
    };
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.metadata().is_ok_and(|about| about.len() > SECTOR * 2))
        .filter_map(|entry| place(entry.file_name().to_str()?))
        .collect()
}

pub struct Region {
    folder: PathBuf,
    place: [i32; 2],
    file: File,
}

impl Region {
    pub fn open(folder: &Path, place: [i32; 2]) -> Option<Self> {
        let [x, z] = place;
        let file = File::open(folder.join(format!("r.{x}.{z}.mca"))).ok()?;
        let folder = folder.to_path_buf();
        Some(Self {
            folder,
            place,
            file,
        })
    }

    pub fn chunk(&mut self, index: u64) -> Option<Vec<u8>> {
        let mut entry = [0; 4];
        self.file.seek(SeekFrom::Start(index * 4)).ok()?;
        self.file.read_exact(&mut entry).ok()?;
        let entry = u32::from_be_bytes(entry);
        let (start, sectors) = (u64::from(entry >> 8), u64::from(entry & 255));
        if start < 2 || sectors == 0 {
            return None;
        }
        let mut head = [0; 5];
        self.file.seek(SeekFrom::Start(start * SECTOR)).ok()?;
        self.file.read_exact(&mut head).ok()?;
        let [a, b, c, d, kind] = head;
        let length = u64::from(u32::from_be_bytes([a, b, c, d])).checked_sub(1)?;
        let mut packed = Vec::new();
        if kind & OUTSIDE != 0 {
            let [x, z] = [index % 32, index / 32].map(|at| at as i32);
            let [x, z] = [self.place[0] * 32 + x, self.place[1] * 32 + z];
            let file = File::open(self.folder.join(format!("c.{x}.{z}.mcc"))).ok()?;
            file.take(MOST_BYTES).read_to_end(&mut packed).ok()?;
        } else {
            if length + 5 > sectors * SECTOR {
                return None;
            }
            packed.resize(length as usize, 0);
            self.file.read_exact(&mut packed).ok()?;
        }
        unpack(kind & !OUTSIDE, &packed)
    }
}
