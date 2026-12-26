use mcseedr_core::{
    BiomeId, BiomeInfo, Dimension, Edition, Seed, StructureConfig, StructureKind, VersionEntry,
    WorldPos, for_edition,
};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uchar, c_uint};
use std::ptr::NonNull;
use std::sync::OnceLock;
use thiserror::Error;

mod search;

pub use search::{
    SeedSearchEvent, SeedSearchHandle, SeedSearchRequest, SeedSearchRow, SeedSearchSummary,
    run_seed_search, start_seed_search,
};

#[repr(C)]
struct RawGen {
    _private: [u8; 0],
}

#[repr(C)]
struct RawStrongholds {
    _private: [u8; 0],
}

#[allow(dead_code)]
unsafe extern "C" {
    fn mcseedr_mc_from_name(name: *const c_char) -> c_int;
    fn mcseedr_mc_name(mc: c_int) -> *const c_char;
    fn mcseedr_gen_create(mc: c_int, flags: c_uint, dim: c_int, seed: u64) -> *mut RawGen;
    fn mcseedr_gen_apply_seed(handle: *mut RawGen, dim: c_int, seed: u64) -> c_int;
    fn mcseedr_gen_destroy(handle: *mut RawGen);
    fn mcseedr_gen_biome_at(
        handle: *const RawGen,
        scale: c_int,
        x: c_int,
        y: c_int,
        z: c_int,
    ) -> c_int;
    fn mcseedr_gen_biomes(
        handle: *const RawGen,
        scale: c_int,
        x: c_int,
        y: c_int,
        z: c_int,
        sx: c_int,
        sy: c_int,
        sz: c_int,
        out: *mut c_int,
        out_len: usize,
    ) -> c_int;
    fn mcseedr_structure_config(
        stype: c_int,
        mc: c_int,
        region_size: *mut c_int,
        chunk_range: *mut c_int,
        dim: *mut c_int,
        salt: *mut c_int,
    ) -> c_int;
    fn mcseedr_structure_pos(
        stype: c_int,
        mc: c_int,
        seed: u64,
        reg_x: c_int,
        reg_z: c_int,
        x: *mut c_int,
        z: *mut c_int,
    ) -> c_int;
    fn mcseedr_structure_viable(
        handle: *mut RawGen,
        stype: c_int,
        block_x: c_int,
        block_z: c_int,
        flags: c_uint,
    ) -> c_int;
    fn mcseedr_estimate_spawn(handle: *mut RawGen, x: *mut c_int, z: *mut c_int) -> c_int;
    fn mcseedr_spawn(handle: *mut RawGen, x: *mut c_int, z: *mut c_int) -> c_int;
    fn mcseedr_is_slime_chunk(seed: u64, chunk_x: c_int, chunk_z: c_int) -> c_int;
    fn mcseedr_biome_name(mc: c_int, id: c_int) -> *const c_char;
    fn mcseedr_structure_name(stype: c_int) -> *const c_char;
    fn mcseedr_biome_color(id: c_int, r: *mut c_uchar, g: *mut c_uchar, b: *mut c_uchar) -> c_int;
    fn mcseedr_gen_approx_height(
        handle: *mut RawGen,
        x: c_int,
        z: c_int,
        w: c_int,
        h: c_int,
        out: *mut f32,
    ) -> c_int;
    fn mcseedr_strongholds_create(
        mc: c_int,
        seed: u64,
        x: *mut c_int,
        z: *mut c_int,
    ) -> *mut RawStrongholds;
    fn mcseedr_strongholds_next(
        handle: *mut RawStrongholds,
        generator: *const RawGen,
        x: *mut c_int,
        z: *mut c_int,
    ) -> c_int;
    fn mcseedr_strongholds_destroy(handle: *mut RawStrongholds);
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CubiomesError {
    #[error("version {0} has no Cubiomes table")]
    UnsupportedVersion(String),
    #[error("{0}")]
    InvalidArgument(String),
    #[error("Cubiomes call {0} failed with code {1}")]
    Ffi(&'static str, i32),
    #[error("generator allocation failed")]
    Allocation,
    #[error("strongholds need an Overworld generator for the same version and seed")]
    StrongholdContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GenFlags(pub u32);

impl GenFlags {
    pub const NONE: GenFlags = GenFlags(0);
    pub const LARGE_BIOMES: GenFlags = GenFlags(1);
    pub const NO_BETA_OCEAN: GenFlags = GenFlags(2);
    pub const FORCE_OCEAN_VARIANTS: GenFlags = GenFlags(4);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomeGrid {
    pub scale: i32,
    pub origin: GridPos,
    pub size: [usize; 3],
    pub ids: Vec<i32>,
}

impl BiomeGrid {
    pub fn get(&self, x: usize, y: usize, z: usize) -> Option<i32> {
        if x >= self.size[0] || y >= self.size[1] || z >= self.size[2] {
            return None;
        }
        let index = y * self.size[0] * self.size[2] + z * self.size[0] + x;
        self.ids.get(index).copied()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

fn c_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return "unknown".to_owned();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

pub fn mc_id_from_name(name: &str) -> Option<i32> {
    let c_name = CString::new(name).ok()?;
    let id = unsafe { mcseedr_mc_from_name(c_name.as_ptr()) };
    (id > 0).then_some(id)
}

pub fn mc_id_for_version(version: &VersionEntry) -> Option<i32> {
    version.backend_key.and_then(mc_id_from_name)
}

pub fn mc_name(mc: i32) -> String {
    c_string(unsafe { mcseedr_mc_name(mc) })
}

pub fn biome_name(version: &VersionEntry, biome: BiomeId) -> String {
    let Some(mc) = mc_id_for_version(version) else {
        return "unknown".to_owned();
    };
    c_string(unsafe { mcseedr_biome_name(mc, biome.raw()) })
}

pub fn biome_color(biome: BiomeId) -> [u8; 3] {
    let id = biome.raw();
    if !(0..=255).contains(&id) {
        return [128, 128, 128];
    }
    static COLORS: OnceLock<[[u8; 3]; 256]> = OnceLock::new();
    let colors = COLORS.get_or_init(|| {
        let mut table = [[128u8; 3]; 256];
        for (index, slot) in table.iter_mut().enumerate() {
            let mut r = 128u8;
            let mut g = 128u8;
            let mut b = 128u8;
            let ok = unsafe { mcseedr_biome_color(index as c_int, &mut r, &mut g, &mut b) };
            if ok != 0 {
                *slot = [r, g, b];
            }
        }
        table
    });
    colors[id as usize]
}

pub fn biome_color_by_name(name: &str) -> Option<[u8; 3]> {
    static COLORS: OnceLock<HashMap<String, [u8; 3]>> = OnceLock::new();
    let colors = COLORS.get_or_init(|| {
        let newest = for_edition(Edition::Java)
            .filter_map(mc_id_for_version)
            .max();
        let newest = newest.unwrap_or_default();
        (0..256)
            .rev()
            .map(|id| {
                let name = c_string(unsafe { mcseedr_biome_name(newest, id) });
                (name, biome_color(BiomeId(id)))
            })
            .collect()
    });
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    colors.get(name).copied()
}

pub fn biome_info(version: &VersionEntry, biome: BiomeId) -> BiomeInfo {
    BiomeInfo {
        id: biome.raw(),
        name: biome_name(version, biome),
        color: biome_color(biome),
    }
}

pub fn structure_cubiomes_name(stype: i32) -> String {
    c_string(unsafe { mcseedr_structure_name(stype) })
}

pub struct CubiomesGenerator {
    raw: NonNull<RawGen>,
    mc: i32,
    dimension: Dimension,
    seed: Seed,
    flags: u32,
}

struct StrongholdGenerator {
    mc: i32,
    seed: Seed,
    flags: u32,
}

unsafe impl Send for CubiomesGenerator {}

impl CubiomesGenerator {
    pub fn new(
        version: &VersionEntry,
        dimension: Dimension,
        seed: Seed,
        flags: GenFlags,
    ) -> Result<Self, CubiomesError> {
        let mc = mc_id_for_version(version)
            .ok_or_else(|| CubiomesError::UnsupportedVersion(version.id.to_owned()))?;
        Self::with_mc(mc, dimension, seed, flags)
    }

    pub fn with_mc(
        mc: i32,
        dimension: Dimension,
        seed: Seed,
        flags: GenFlags,
    ) -> Result<Self, CubiomesError> {
        let ptr = unsafe { mcseedr_gen_create(mc, flags.0, dimension.cubiomes_id(), seed.bits()) };
        let raw = NonNull::new(ptr).ok_or(CubiomesError::Allocation)?;
        Ok(Self {
            raw,
            mc,
            dimension,
            seed,
            flags: flags.0,
        })
    }

    pub const fn mc(&self) -> i32 {
        self.mc
    }

    pub const fn dimension(&self) -> Dimension {
        self.dimension
    }

    pub const fn seed(&self) -> Seed {
        self.seed
    }

    pub const fn flags(&self) -> u32 {
        self.flags
    }

    pub fn apply_seed(&mut self, seed: Seed) -> Result<(), CubiomesError> {
        let ok = unsafe {
            mcseedr_gen_apply_seed(self.raw.as_ptr(), self.dimension.cubiomes_id(), seed.bits())
        };
        if ok == 0 {
            return Err(CubiomesError::Ffi("mcseedr_gen_apply_seed", 0));
        }
        self.seed = seed;
        Ok(())
    }

    pub fn biome_at(&self, scale: i32, x: i32, y: i32, z: i32) -> Result<BiomeId, CubiomesError> {
        if scale <= 0 {
            return Err(CubiomesError::InvalidArgument(
                "scale must be positive".to_owned(),
            ));
        }
        let id = unsafe { mcseedr_gen_biome_at(self.raw.as_ptr(), scale, x, y, z) };
        Ok(BiomeId(id))
    }

    pub fn biomes(
        &self,
        scale: i32,
        origin: GridPos,
        size: [usize; 3],
    ) -> Result<BiomeGrid, CubiomesError> {
        if scale <= 0 {
            return Err(CubiomesError::InvalidArgument(
                "scale must be positive".to_owned(),
            ));
        }
        let sx = c_int::try_from(size[0])
            .map_err(|_| CubiomesError::InvalidArgument("grid width is too large".to_owned()))?;
        let sy = c_int::try_from(size[1])
            .map_err(|_| CubiomesError::InvalidArgument("grid height is too large".to_owned()))?;
        let sz = c_int::try_from(size[2])
            .map_err(|_| CubiomesError::InvalidArgument("grid depth is too large".to_owned()))?;
        if sx == 0 || sy == 0 || sz == 0 {
            return Err(CubiomesError::InvalidArgument(
                "grid dimensions must be positive".to_owned(),
            ));
        }
        let len = size[0]
            .checked_mul(size[1])
            .and_then(|v| v.checked_mul(size[2]))
            .ok_or_else(|| CubiomesError::InvalidArgument("grid size overflows".to_owned()))?;
        if len > 67_108_864 {
            return Err(CubiomesError::InvalidArgument(
                "grid is larger than 64 million cells".to_owned(),
            ));
        }
        let mut ids = vec![0i32; len];
        let code = unsafe {
            mcseedr_gen_biomes(
                self.raw.as_ptr(),
                scale,
                origin.x,
                origin.y,
                origin.z,
                sx,
                sy,
                sz,
                ids.as_mut_ptr(),
                ids.len(),
            )
        };
        if code != 0 {
            return Err(CubiomesError::Ffi("mcseedr_gen_biomes", code));
        }
        Ok(BiomeGrid {
            scale,
            origin,
            size,
            ids,
        })
    }

    pub fn approx_heights(
        &self,
        cell_x: i32,
        cell_z: i32,
        width: usize,
        height: usize,
    ) -> Result<Vec<f32>, CubiomesError> {
        let w = c_int::try_from(width)
            .map_err(|_| CubiomesError::InvalidArgument("relief width is too large".to_owned()))?;
        let h = c_int::try_from(height)
            .map_err(|_| CubiomesError::InvalidArgument("relief height is too large".to_owned()))?;
        let len = width
            .checked_mul(height)
            .ok_or_else(|| CubiomesError::InvalidArgument("relief size overflows".to_owned()))?;
        if len == 0 || len > 16_777_216 {
            return Err(CubiomesError::InvalidArgument(
                "relief grid must be between 1 and 16 million cells".to_owned(),
            ));
        }
        let mut heights = vec![0.0f32; len];
        let code = unsafe {
            mcseedr_gen_approx_height(
                self.raw.as_ptr(),
                cell_x,
                cell_z,
                w,
                h,
                heights.as_mut_ptr(),
            )
        };
        if code != 0 {
            return Err(CubiomesError::InvalidArgument(format!(
                "Cubiomes relief order is not available for {} {} (code {code})",
                self.dimension.id(),
                mc_name(self.mc)
            )));
        }
        Ok(heights)
    }

    pub fn structure_viable(
        &mut self,
        kind: StructureKind,
        block_x: i32,
        block_z: i32,
    ) -> Result<bool, CubiomesError> {
        let stype = kind.cubiomes_type().ok_or_else(|| {
            CubiomesError::InvalidArgument(format!(
                "{} is not a Cubiomes structure type",
                kind.label()
            ))
        })?;
        let viable =
            unsafe { mcseedr_structure_viable(self.raw.as_ptr(), stype, block_x, block_z, 0) };
        Ok(viable != 0)
    }

    pub fn estimate_spawn(&mut self) -> Result<WorldPos, CubiomesError> {
        let mut x = 0;
        let mut z = 0;
        let ok = unsafe { mcseedr_estimate_spawn(self.raw.as_ptr(), &mut x, &mut z) };
        if ok == 0 {
            return Err(CubiomesError::Ffi("mcseedr_estimate_spawn", 0));
        }
        Ok(WorldPos::new(x as i64, 0, z as i64))
    }

    pub fn spawn(&mut self) -> Result<WorldPos, CubiomesError> {
        let mut x = 0;
        let mut z = 0;
        let ok = unsafe { mcseedr_spawn(self.raw.as_ptr(), &mut x, &mut z) };
        if ok == 0 {
            return Err(CubiomesError::Ffi("mcseedr_spawn", 0));
        }
        Ok(WorldPos::new(x as i64, 0, z as i64))
    }

    pub fn start_strongholds(&mut self) -> Result<Strongholds, CubiomesError> {
        if self.dimension != Dimension::Overworld {
            return Err(CubiomesError::StrongholdContext);
        }
        let mut x = 0;
        let mut z = 0;
        let ptr = unsafe { mcseedr_strongholds_create(self.mc, self.seed.bits(), &mut x, &mut z) };
        let raw = NonNull::new(ptr).ok_or(CubiomesError::Allocation)?;
        Ok(Strongholds {
            raw,
            generator: StrongholdGenerator {
                mc: self.mc,
                seed: self.seed,
                flags: self.flags,
            },
            first_estimate: WorldPos::new(x as i64, 0, z as i64),
        })
    }
}

impl Drop for CubiomesGenerator {
    fn drop(&mut self) {
        unsafe { mcseedr_gen_destroy(self.raw.as_ptr()) };
    }
}

pub struct Strongholds {
    raw: NonNull<RawStrongholds>,
    generator: StrongholdGenerator,
    first_estimate: WorldPos,
}

unsafe impl Send for Strongholds {}

impl Strongholds {
    pub const fn first_estimate(&self) -> WorldPos {
        self.first_estimate
    }

    pub fn next(
        &mut self,
        generator: &CubiomesGenerator,
    ) -> Result<Option<WorldPos>, CubiomesError> {
        if generator.mc != self.generator.mc
            || generator.seed != self.generator.seed
            || generator.flags != self.generator.flags
            || generator.dimension != Dimension::Overworld
        {
            return Err(CubiomesError::StrongholdContext);
        }
        let mut x = 0;
        let mut z = 0;
        let ok = unsafe {
            mcseedr_strongholds_next(self.raw.as_ptr(), generator.raw.as_ptr(), &mut x, &mut z)
        };
        Ok((ok != 0).then(|| WorldPos::new(x as i64, 0, z as i64)))
    }
}

impl Drop for Strongholds {
    fn drop(&mut self) {
        unsafe { mcseedr_strongholds_destroy(self.raw.as_ptr()) };
    }
}

pub fn structure_config(
    version: &VersionEntry,
    kind: StructureKind,
) -> Result<Option<StructureConfig>, CubiomesError> {
    let mc = mc_id_for_version(version)
        .ok_or_else(|| CubiomesError::UnsupportedVersion(version.id.to_owned()))?;
    let Some(stype) = kind.cubiomes_type() else {
        return Ok(None);
    };
    let mut region_size = 0;
    let mut chunk_range = 0;
    let mut dim = 0;
    let mut salt = 0;
    let ok = unsafe {
        mcseedr_structure_config(
            stype,
            mc,
            &mut region_size,
            &mut chunk_range,
            &mut dim,
            &mut salt,
        )
    };
    if ok == 0 {
        return Ok(None);
    }
    let dimension = Dimension::ALL
        .into_iter()
        .find(|candidate| candidate.cubiomes_id() == dim)
        .ok_or_else(|| {
            CubiomesError::InvalidArgument(format!("unknown Cubiomes dimension {dim}"))
        })?;
    Ok(Some(StructureConfig {
        region_size,
        chunk_range,
        dimension,
        salt,
    }))
}

pub fn structure_pos(
    version: &VersionEntry,
    kind: StructureKind,
    seed: Seed,
    reg_x: i32,
    reg_z: i32,
) -> Result<Option<WorldPos>, CubiomesError> {
    let mc = mc_id_for_version(version)
        .ok_or_else(|| CubiomesError::UnsupportedVersion(version.id.to_owned()))?;
    let Some(stype) = kind.cubiomes_type() else {
        return Ok(None);
    };
    let mut x = 0;
    let mut z = 0;
    let ok = unsafe { mcseedr_structure_pos(stype, mc, seed.bits(), reg_x, reg_z, &mut x, &mut z) };
    Ok((ok != 0).then(|| WorldPos::new(x as i64, 0, z as i64)))
}

pub fn is_structure_supported(version: &VersionEntry, kind: StructureKind) -> bool {
    if kind.is_non_structure() || kind.is_world_spawn() {
        return false;
    }
    if kind == StructureKind::Stronghold {
        return version.edition == mcseedr_core::Edition::Java
            && version.backend_key.is_some()
            && version.id != "b1.7";
    }
    matches!(structure_config(version, kind), Ok(Some(_)))
}

pub fn shaded_relief_color(
    base: [u8; 3],
    heights: &[f32],
    width: usize,
    height: usize,
    x: usize,
    z: usize,
) -> [u8; 3] {
    let Some(cells) = width.checked_mul(height) else {
        return base;
    };
    if width == 0 || height == 0 || heights.len() < cells {
        return base;
    }
    let sample = |sx: isize, sz: isize| -> f32 {
        let cx = sx.clamp(0, width as isize - 1) as usize;
        let cz = sz.clamp(0, height as isize - 1) as usize;
        heights[cz * width + cx]
    };
    let center = sample(x as isize, z as isize);
    let west = sample(x as isize - 1, z as isize);
    let east = sample(x as isize + 1, z as isize);
    let north = sample(x as isize, z as isize - 1);
    let south = sample(x as isize, z as isize + 1);
    if ![center, west, east, north, south]
        .iter()
        .all(|value| value.is_finite())
    {
        return base;
    }
    let dx = (east - west) * 0.65;
    let dz = (south - north) * 0.85;
    let slope = (-(dx + dz) / 18.0).clamp(-0.45, 0.45);
    let shade = (0.88 + slope).clamp(0.52, 1.28);
    [
        (base[0] as f32 * shade).round().clamp(0.0, 255.0) as u8,
        (base[1] as f32 * shade).round().clamp(0.0, 255.0) as u8,
        (base[2] as f32 * shade).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn supported_structures(version: &VersionEntry) -> Vec<StructureKind> {
    StructureKind::ALL
        .into_iter()
        .filter(|kind| is_structure_supported(version, *kind))
        .collect()
}

pub fn is_slime_chunk(seed: Seed, chunk_x: i32, chunk_z: i32) -> bool {
    unsafe { mcseedr_is_slime_chunk(seed.bits(), chunk_x, chunk_z) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::{Edition, VERSIONS, find};

    fn entry(id: &str) -> &'static VersionEntry {
        find(Edition::Java, id).unwrap()
    }

    #[test]
    fn biome_names_lead_to_the_same_colors_as_ids() {
        assert_eq!(
            biome_color_by_name("minecraft:plains"),
            Some(biome_color(BiomeId(1)))
        );
        assert_eq!(
            biome_color_by_name("pale_garden"),
            Some(biome_color(BiomeId(186)))
        );
        assert_eq!(biome_color_by_name("minecraft:not_a_biome"), None);
    }

    #[test]
    fn seeds_can_be_searched_in_every_java_version() {
        for version in VERSIONS.iter().filter(|v| v.edition == Edition::Java) {
            assert!(mc_id_for_version(version).is_some(), "{}", version.id);
            let villages = is_structure_supported(version, StructureKind::Village);
            assert!(villages || version.id == "b1.7", "{}", version.id);
        }
    }

    #[test]
    fn newer_java_versions_have_cubiomes_tables_and_values() {
        let id = "1.19.2";
        {
            let version = entry(id);
            assert!(
                mc_id_for_version(version).is_some(),
                "missing table for {id}"
            );
            let generator = CubiomesGenerator::new(
                version,
                Dimension::Overworld,
                Seed::from_signed(12345),
                GenFlags::NONE,
            )
            .unwrap();
            let grid = generator
                .biomes(
                    4,
                    GridPos {
                        x: -64,
                        y: 63,
                        z: -64,
                    },
                    [32, 1, 32],
                )
                .unwrap();
            assert_eq!(grid.len(), 32 * 32);
            assert!(grid.ids.iter().all(|id| *id >= 0));
            let biome = generator.biome_at(4, 0, 63, 0).unwrap();
            assert!(biome.0 >= 0);
        }
    }

    fn java_slime_chunk(seed: u64, chunk_x: i32, chunk_z: i32) -> bool {
        let mut rnd = seed;
        rnd = rnd.wrapping_add((chunk_x.wrapping_mul(0x5ac0db) as i64) as u64);
        rnd =
            rnd.wrapping_add((chunk_x.wrapping_mul(chunk_x).wrapping_mul(0x4c1906) as i64) as u64);
        rnd = rnd.wrapping_add((chunk_z.wrapping_mul(0x5f24f) as i64) as u64);
        rnd = rnd
            .wrapping_add(((chunk_z.wrapping_mul(chunk_z) as i64) as u64).wrapping_mul(0x4307a7));
        rnd ^= 0x3ad8025f;
        let mask: u64 = (1u64 << 48) - 1;
        let mut state = (rnd ^ 0x5deece66d) & mask;
        state = state.wrapping_mul(0x5deece66d).wrapping_add(0xb) & mask;
        let value = (state >> 17) as i32;
        value % 10 == 0
    }

    #[test]
    fn reads_the_cubiomes_readme_example() {
        let generator = CubiomesGenerator::new(
            entry("1.19.2"),
            Dimension::Overworld,
            Seed::from_signed(262),
            GenFlags::NONE,
        )
        .unwrap();
        assert_eq!(generator.biome_at(1, 0, 63, 0).unwrap(), BiomeId(14));
        assert_eq!(biome_name(entry("1.19.2"), BiomeId(14)), "mushroom_fields");
        assert_eq!(biome_color(BiomeId(14)), [255, 0, 255]);
    }

    #[test]
    fn generates_a_biome_grid() {
        let generator = CubiomesGenerator::new(
            entry("1.19.2"),
            Dimension::Overworld,
            Seed::from_signed(12345),
            GenFlags::NONE,
        )
        .unwrap();
        let grid = generator
            .biomes(
                4,
                GridPos {
                    x: -256,
                    y: 63,
                    z: -256,
                },
                [128, 1, 128],
            )
            .unwrap();
        assert_eq!(grid.len(), 128 * 128);
        assert_eq!(grid.get(0, 0, 0), Some(grid.ids[0]));
        assert!(grid.ids.iter().all(|id| *id >= 0));
        assert!(grid.ids.iter().any(|id| *id != grid.ids[0]));
    }

    #[test]
    fn exposes_structure_configs_and_positions() {
        let version = entry("1.19.2");
        let config = structure_config(version, StructureKind::Village)
            .unwrap()
            .unwrap();
        assert_eq!(config.region_size, 34);
        assert_eq!(config.dimension, Dimension::Overworld);
        assert!(
            structure_config(version, StructureKind::Stronghold)
                .unwrap()
                .is_none()
        );
        let seed = Seed::from_signed(12345);
        let first = structure_pos(version, StructureKind::Village, seed, 0, 0).unwrap();
        let second = structure_pos(version, StructureKind::Village, seed, 0, 0).unwrap();
        assert_eq!(first, second);
        assert!(first.is_some());
    }

    #[test]
    fn end_cities_and_temples_need_their_ground() {
        use StructureKind::{DesertPyramid, EndCity, JungleTemple};
        let stands = |id: &str, kind: StructureKind, seed: i64, x: i32, z: i32| {
            let version = entry(id);
            let dimension = structure_config(version, kind).unwrap().unwrap().dimension;
            let seed = Seed::from_signed(seed);
            let generator = CubiomesGenerator::new(version, dimension, seed, GenFlags::NONE);
            generator.unwrap().structure_viable(kind, x, z).unwrap()
        };
        assert!(stands("1.18", EndCity, 11, 3600, 3600));
        assert!(!stands("1.18", EndCity, 11, 3920, 3584));
        assert!(!stands("1.18", EndCity, 11, 1968, 5168));
        assert!(stands("26.3", EndCity, 11, 1616, 112));
        assert!(stands("26.3", JungleTemple, 2, 4128, 2304));
        assert!(!stands("26.3", JungleTemple, 2, 3088, 2128));
        assert!(!stands("26.3", JungleTemple, 5, -368, 3808));
        assert!(stands("26.3", DesertPyramid, 11, 528, 128));
    }

    #[test]
    fn finds_spawn_strongholds_and_slime_chunks() {
        let version = entry("1.19.2");
        let seed = Seed::from_signed(3_055_141_959_546);
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE).unwrap();
        let spawn = generator.spawn().unwrap();
        assert!(spawn.x.abs() < 10_000);
        assert!(spawn.z.abs() < 10_000);
        let estimate = generator.estimate_spawn().unwrap();
        assert!(estimate.x.abs() < 10_000);
        let mut search = generator.start_strongholds().unwrap();
        let mut found = Vec::new();
        while let Some(position) = search.next(&generator).unwrap() {
            found.push(position);
            if found.len() == 12 {
                break;
            }
        }
        assert_eq!(found.len(), 12);
        let mut unique = found.clone();
        unique.sort_by_key(|pos| (pos.x, pos.z));
        unique.dedup();
        assert_eq!(unique.len(), 12);
        assert!(
            found
                .iter()
                .all(|pos| pos.x.abs() < 30_000_000 && pos.z.abs() < 30_000_000)
        );
        let mut slime_chunks = 0;
        for cx in -32..32 {
            for cz in -32..32 {
                let actual = is_slime_chunk(seed, cx, cz);
                assert_eq!(
                    actual,
                    java_slime_chunk(seed.bits(), cx, cz),
                    "slime mismatch at {cx},{cz}"
                );
                if actual {
                    slime_chunks += 1;
                }
            }
        }
        assert!(slime_chunks > 350 && slime_chunks < 470);
    }

    #[test]
    fn builds_approximate_relief_and_filters_version_structures() {
        let version = entry("1.21.4");
        let generator = CubiomesGenerator::new(
            version,
            Dimension::Overworld,
            Seed::from_signed(12345),
            GenFlags::NONE,
        )
        .unwrap();
        let heights = generator.approx_heights(0, 0, 32, 32).unwrap();
        assert_eq!(heights.len(), 32 * 32);
        assert!(heights.iter().all(|value| value.is_finite()));
        let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let high = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(high > low, "relief should not be flat");
        assert!(is_structure_supported(version, StructureKind::Village));
        assert!(is_structure_supported(
            version,
            StructureKind::TrialChambers
        ));
        assert!(!is_structure_supported(
            version,
            StructureKind::AbandonedCamp
        ));
        assert!(is_structure_supported(version, StructureKind::Mineshaft));
        assert!(!is_structure_supported(version, StructureKind::EndIsland));
        let old = supported_structures(entry("1.7"));
        assert!(old.contains(&StructureKind::Village));
        assert!(old.contains(&StructureKind::Stronghold));
        assert!(!old.contains(&StructureKind::TrialChambers));
        assert!(!old.contains(&StructureKind::TrailRuins));
        let newest = supported_structures(entry("26.3"));
        assert!(newest.contains(&StructureKind::AbandonedCamp));
        assert_eq!(
            structure_config(version, StructureKind::TrailRuins)
                .unwrap()
                .unwrap()
                .dimension,
            Dimension::Overworld
        );
        assert_eq!(
            structure_config(version, StructureKind::EndCity)
                .unwrap()
                .unwrap()
                .dimension,
            Dimension::End
        );
        let nether = CubiomesGenerator::new(
            version,
            Dimension::Nether,
            Seed::from_signed(12345),
            GenFlags::NONE,
        )
        .unwrap();
        assert!(nether.approx_heights(0, 0, 8, 8).is_err());
    }

    #[test]
    fn rejects_versions_without_a_cubiomes_table() {
        let version = find(Edition::Bedrock, "1.16").unwrap();
        assert_eq!(mc_id_for_version(version), None);
        let result = CubiomesGenerator::new(
            version,
            Dimension::Overworld,
            Seed::from_signed(1),
            GenFlags::NONE,
        );
        assert!(matches!(result, Err(CubiomesError::UnsupportedVersion(ref id)) if id == "1.16"));
    }

    #[test]
    fn bedrock_modern_biomes_match_the_java_profile() {
        let bedrock = find(Edition::Bedrock, "1.21").unwrap();
        let java = find(Edition::Java, "1.21.4").unwrap();
        let seed = Seed::parse(Edition::Bedrock, "dasboot").unwrap();
        let a =
            CubiomesGenerator::new(bedrock, Dimension::Overworld, seed, GenFlags::NONE).unwrap();
        let b = CubiomesGenerator::new(java, Dimension::Overworld, seed, GenFlags::NONE).unwrap();
        assert_eq!(a.mc(), b.mc());
        for (x, z) in [(0, 0), (5123, -997), (-12000, 6400)] {
            assert_eq!(
                a.biome_at(1, x, 63, z).unwrap(),
                b.biome_at(1, x, 63, z).unwrap()
            );
        }
        assert!(CubiomesGenerator::new(bedrock, Dimension::Nether, seed, GenFlags::NONE).is_ok());
    }
}
