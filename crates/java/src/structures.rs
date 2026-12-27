use crate::{Java263Generator, StructureLocation, structure_family_matches};
use anyhow::{Result, bail};
use chunker_worldgen::chunk::HeightmapKind;
use chunker_worldgen::structure::StructureGenerator;
use chunker_worldgen::structure::placement::PlacementKind;
use mcseedr_core::StructureKind;
use std::collections::HashSet;

const CLEAR: i32 = 9;
const SITE_REACH: i32 = 8;
const GROUND_STEP: usize = 3;
const REACH: f64 = 100_000_000.0;
const MAX_RADIUS: f64 = 2_000_000.0;
const MAX_CELLS: i64 = 2_500_000;
const RING_MARGIN: i32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkArea {
    pub min: [i32; 2],
    pub max: [i32; 2],
}

impl ChunkArea {
    fn around(center: [f64; 2], radius: f64) -> Result<Self> {
        let middle = center.map(|value| (value / 16.0).floor());
        let reach = (radius / 16.0).ceil();
        if middle.iter().any(|value| value.abs() > REACH) || reach > MAX_RADIUS {
            bail!("structure search area is outside the supported range");
        }
        Ok(Self {
            min: middle.map(|value| value as i32 - reach as i32),
            max: middle.map(|value| value as i32 + reach as i32),
        })
    }

    fn holds(&self, (cx, cz): (i32, i32), margin: i32) -> bool {
        (self.min[0] - margin..=self.max[0] + margin).contains(&cx)
            && (self.min[1] - margin..=self.max[1] + margin).contains(&cz)
    }
}

impl Java263Generator {
    fn structures_of(
        &self,
        structures: &StructureGenerator,
        wanted: impl Fn(&str) -> bool,
    ) -> HashSet<usize> {
        let possible = self.generator.biome_source.possible_biomes();
        let known = structures.registry.structures.iter().enumerate();
        known
            .filter(|(_, structure)| wanted(structure.id.path()))
            .filter(|(_, structure)| structure.biomes.iter().any(|b| possible.contains(b)))
            .map(|(index, _)| index)
            .collect()
    }

    fn structure_chunks(
        &self,
        structures: &StructureGenerator,
        wanted: &HashSet<usize>,
        area: ChunkArea,
        confirmed: bool,
    ) -> Result<HashSet<(i32, i32)>> {
        let mut chunks = HashSet::new();
        let mut cells = 0i64;
        for (set_index, set) in structures.registry.sets.iter().enumerate() {
            if !set.structures.iter().any(|(one, _)| wanted.contains(one)) {
                continue;
            }
            match &set.placement.kind {
                PlacementKind::RandomSpread { spacing, .. } => {
                    let spacing = (*spacing).max(1);
                    let [min_x, min_z] = area.min.map(|edge| edge.div_euclid(spacing));
                    let [max_x, max_z] = area.max.map(|edge| edge.div_euclid(spacing));
                    cells += i64::from(max_x - min_x + 1) * i64::from(max_z - min_z + 1);
                    if cells > MAX_CELLS {
                        bail!("search area is too large; reduce the radius");
                    }
                    let places = (min_z..=max_z).flat_map(|z| (min_x..=max_x).map(move |x| (x, z)));
                    chunks.extend(places.filter_map(|(x, z)| {
                        let place = set.placement.potential_chunk(
                            structures.seed,
                            x * spacing,
                            z * spacing,
                        )?;
                        let real = !confirmed
                            || structures.is_structure_chunk(
                                &self.generator,
                                set_index,
                                place.0,
                                place.1,
                            );
                        real.then_some(place)
                    }));
                }
                PlacementKind::ConcentricRings { .. } => {
                    let rings = structures.ring_positions(&self.generator);
                    let places = rings.get(&set_index).into_iter().flatten().copied();
                    chunks.extend(places.filter(|place| area.holds(*place, RING_MARGIN)));
                }
            }
        }
        Ok(chunks)
    }

    fn structure_starts(
        &self,
        structures: &StructureGenerator,
        chunks: HashSet<(i32, i32)>,
        kind_of: impl Fn(usize) -> Option<StructureKind>,
    ) -> Vec<StructureLocation> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for (cx, cz) in chunks {
            let starts = self.starts.starts(structures, &self.generator, cx, cz);
            for start in starts.iter() {
                let Some(kind) = kind_of(start.structure) else {
                    continue;
                };
                let center = start.bbox.center();
                let id = structures.structure_id(start).to_string();
                if seen.insert((center.x, center.z, id.clone())) {
                    found.push(StructureLocation {
                        kind,
                        id,
                        x: i64::from(center.x),
                        y: i64::from(center.y),
                        z: i64::from(center.z),
                        distance: 0.0,
                    });
                }
            }
        }
        found
    }

    pub fn structures_in(&self, area: ChunkArea) -> Result<Vec<StructureLocation>> {
        let Some(structures) = &self.structures else {
            return Ok(Vec::new());
        };
        let registry = &structures.registry.structures;
        let kind_of = |path: &str| {
            StructureKind::ALL
                .into_iter()
                .find(|kind| structure_family_matches(*kind, path))
        };
        let wanted = self.structures_of(structures, |path| kind_of(path).is_some());
        let chunks = self.structure_chunks(structures, &wanted, area, true)?;
        let mut found = self.structure_starts(
            structures,
            chunks
                .into_iter()
                .filter(|chunk| area.holds(*chunk, 0))
                .collect(),
            |index| kind_of(registry[index].id.path()),
        );
        found.sort_by_key(|site| (site.z, site.x));
        Ok(found)
    }

    pub fn find_structures(
        &self,
        kind: StructureKind,
        center_x: f64,
        center_z: f64,
        radius: f64,
        min_distance: f64,
        limit: usize,
    ) -> Result<Vec<StructureLocation>> {
        let ring = [min_distance, radius];
        self.search(kind, [center_x, center_z], ring, limit, true)
    }

    pub fn structure_box(&self, kind: StructureKind, x: i64, z: i64) -> Option<[[i32; 3]; 2]> {
        let structures = self.structures.as_ref()?;
        let wanted = self.structures_of(structures, |path| structure_family_matches(kind, path));
        let [cx, cz] = [x, z].map(|side| i32::try_from(side >> 4).ok());
        let (cx, cz) = (cx?, cz?);
        (0..=SITE_REACH).find_map(|ring| {
            let side = -ring..=ring;
            let spots = side
                .clone()
                .flat_map(|dz| side.clone().map(move |dx| (dx, dz)));
            spots
                .filter(|(dx, dz)| dx.abs().max(dz.abs()) == ring)
                .find_map(|(dx, dz)| {
                    let starts = self
                        .starts
                        .starts(structures, &self.generator, cx + dx, cz + dz);
                    let start = starts.iter().find(|start| {
                        let center = start.bbox.center();
                        wanted.contains(&start.structure)
                            && (i64::from(center.x), i64::from(center.z)) == (x, z)
                    })?;
                    let mut boxes = start.pieces.iter().map(|piece| *piece.bbox());
                    let first = boxes.next()?;
                    let all = boxes.fold(first, |mut all, piece| {
                        all.encapsulate(&piece);
                        all
                    });
                    Some([
                        [all.min_x, all.min_y, all.min_z],
                        [all.max_x, all.max_y, all.max_z],
                    ])
                })
        })
    }

    pub fn stands_clear(&self, kind: StructureKind, [min, max]: [[i32; 3]; 2]) -> bool {
        let settles = matches!(
            kind,
            StructureKind::DesertPyramid | StructureKind::JungleTemple
        );
        if !settles && kind != StructureKind::RuinedPortal {
            return true;
        }
        let settings = &self.generator.settings.noise;
        let line = |axis: usize| {
            (min[axis]..max[axis])
                .step_by(GROUND_STEP)
                .chain([max[axis]])
        };
        let ground: Vec<i32> = line(2)
            .flat_map(|z| line(0).map(move |x| (x, z)))
            .filter_map(|(x, z)| {
                let kind = Some(HeightmapKind::OceanFloorWg);
                let noise = &self.generator.noise;
                noise
                    .iterate_column(x, z, settings.min_y, settings.height, kind, None)
                    .0
            })
            .collect();
        let Some(lowest) = ground.iter().min() else {
            return true;
        };
        let top = if settles {
            lowest + max[1] - min[1]
        } else {
            max[1]
        };
        let shown = ground.iter().filter(|ground| top - **ground >= CLEAR);
        shown.count() * 3 >= ground.len() * 2
    }

    pub fn find_structure_attempts(
        &self,
        kind: StructureKind,
        center_x: f64,
        center_z: f64,
        radius: f64,
        limit: usize,
    ) -> Result<Vec<StructureLocation>> {
        self.search(kind, [center_x, center_z], [0.0, radius], limit, false)
    }

    fn search(
        &self,
        kind: StructureKind,
        center: [f64; 2],
        [min_distance, radius]: [f64; 2],
        limit: usize,
        confirmed: bool,
    ) -> Result<Vec<StructureLocation>> {
        if let Some(note) = kind.non_structure_note() {
            bail!(note);
        }
        if [center[0], center[1], min_distance, radius]
            .iter()
            .any(|value| !value.is_finite())
        {
            bail!("structure search inputs must be finite numbers");
        }
        if limit == 0 || radius < 0.0 {
            return Ok(Vec::new());
        }
        let area = ChunkArea::around(center, radius)?;
        let mut sites = if kind.is_world_spawn() {
            let spawn = self.world_spawn()?;
            vec![StructureLocation {
                kind,
                id: "world_spawn".to_string(),
                x: i64::from(spawn.x),
                y: i64::from(spawn.y),
                z: i64::from(spawn.z),
                distance: 0.0,
            }]
        } else if let Some(structures) = &self.structures {
            let wanted =
                self.structures_of(structures, |path| structure_family_matches(kind, path));
            if wanted.is_empty() {
                bail!(
                    "the loaded jar has no {} structure for this dimension",
                    kind.label()
                );
            }
            let chunks = self.structure_chunks(structures, &wanted, area, confirmed)?;
            if confirmed {
                self.structure_starts(structures, chunks, |index| {
                    wanted.contains(&index).then_some(kind)
                })
            } else {
                let attempt = |(cx, cz): (i32, i32)| StructureLocation {
                    kind,
                    id: format!("minecraft:{}", kind.id()),
                    x: i64::from(cx) * 16 + 8,
                    y: 0,
                    z: i64::from(cz) * 16 + 8,
                    distance: 0.0,
                };
                chunks.into_iter().map(attempt).collect()
            }
        } else {
            Vec::new()
        };
        for site in &mut sites {
            site.distance = (site.x as f64 - center[0]).hypot(site.z as f64 - center[1]);
        }
        sites.retain(|site| (min_distance..=radius).contains(&site.distance));
        sites.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        sites.truncate(limit);
        Ok(sites)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Java263Data;
    use chunker_data::McVersion;
    use mcseedr_core::{Dimension, Edition, Seed, default_cache_dir};

    #[test]
    fn an_area_lists_the_same_structures_as_the_search() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let version = McVersion::parse("26.3").unwrap();
        let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let area = ChunkArea {
            min: [-64, -64],
            max: [63, 63],
        };
        let listed = generator.structures_in(area).unwrap();
        let mut compared = 0;
        for kind in [
            StructureKind::Village,
            StructureKind::Shipwreck,
            StructureKind::RuinedPortal,
        ] {
            let searched = generator
                .find_structures(kind, 0.0, 0.0, 1300.0, 0.0, 1000)
                .unwrap();
            for site in searched
                .iter()
                .filter(|site| site.x.abs() < 900 && site.z.abs() < 900)
            {
                compared += 1;
                let [min, max] = generator.structure_box(kind, site.x, site.z).unwrap();
                assert!(min[0] <= max[0] && min[2] <= max[2]);
                assert!((i64::from(min[0]) - site.x).abs() < 200, "{site:?} {min:?}");
                let same = listed
                    .iter()
                    .any(|other| (&other.id, other.x, other.z) == (&site.id, site.x, site.z));
                assert!(same, "{site:?} is missing");
            }
        }
        assert!(compared > 3, "{compared} structures compared");
        assert!(ChunkArea::around([1.0e12, 0.0], 10.0).is_err());
    }
}
