//! What the game asks of its tables when it puts animals into a new chunk (`SpawnPlacements`,
//! `NaturalSpawner`): size and placement of every entity type of the creature category, and per block
//! state which of them may stand on it, which of them fit into it and what they bump into.

use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, bail, ensure};

use crate::McVersion;
use crate::blocks::{BlockRegistry, BlockState};

/// `SpawnPlacementType`, as far as animals use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    OnGround,
    InLava,
    NoRestrictions,
}

/// An entity type of the creature category.
#[derive(Debug, Clone)]
pub struct Animal {
    pub name: Box<str>,
    pub width: f32,
    pub height: f32,
    pub placement: Placement,
    /// Its heightmap is `MOTION_BLOCKING` instead of `MOTION_BLOCKING_NO_LEAVES`.
    pub stands_on_leaves: bool,
}

/// One box of a collision shape: the lower corner, then the upper one.
pub type ShapeBox = [f64; 6];

/// What all states of one kind have in common; the masks have one bit per animal.
#[derive(Clone)]
struct Kind {
    ground: u64,
    space: u64,
    pathfindable: bool,
    shape: usize,
    reach: f32,
}

#[derive(Clone)]
pub struct SpawnTables {
    animals: Vec<Animal>,
    shapes: Vec<Vec<ShapeBox>>,
    kinds: Vec<Kind>,
    /// Per block state, the index of its kind.
    states: Vec<u16>,
}

macro_rules! embedded_spawns {
    ($dir:literal) => {{
        static TABLES: OnceLock<Arc<SpawnTables>> = OnceLock::new();
        TABLES
            .get_or_init(|| {
                Arc::new(
                    SpawnTables::parse(include_str!(concat!("../data/", $dir, "/spawns.txt")))
                        .expect("embedded spawn tables"),
                )
            })
            .clone()
    }};
}

impl SpawnTables {
    /// The embedded tables for a version.
    pub fn for_version(version: McVersion) -> Arc<SpawnTables> {
        match version {
            McVersion::V1_18_2 => embedded_spawns!("1.18.2"),
            McVersion::V1_19 | McVersion::V1_19_2 => embedded_spawns!("1.19"),
            McVersion::V1_19_3 => embedded_spawns!("1.19.3"),
            McVersion::V1_19_4 => embedded_spawns!("1.19.4"),
            McVersion::V1_20_1 => embedded_spawns!("1.20.1"),
            McVersion::V1_20_4 => embedded_spawns!("1.20.4"),
            McVersion::V1_20_6 => embedded_spawns!("1.20.6"),
            McVersion::V1_21_1 => embedded_spawns!("1.21.1"),
            McVersion::V1_21_3 => embedded_spawns!("1.21.3"),
            McVersion::V1_21_4 => embedded_spawns!("1.21.4"),
            McVersion::V1_21_5 => embedded_spawns!("1.21.5"),
            McVersion::V1_21_6 => embedded_spawns!("1.21.6"),
            McVersion::V1_21_7 => embedded_spawns!("1.21.7"),
            McVersion::V1_21_8 => embedded_spawns!("1.21.8"),
            McVersion::V1_21_9 => embedded_spawns!("1.21.9"),
            McVersion::V1_21_10 => embedded_spawns!("1.21.10"),
            McVersion::V1_21_11 => embedded_spawns!("1.21.11"),
            McVersion::V26_1 => embedded_spawns!("26.1"),
            McVersion::V26_2 => embedded_spawns!("26.2"),
            McVersion::V26_3 => embedded_spawns!("26.3"),
            McVersion::V26_4 | McVersion::V26_4_1 => embedded_spawns!("26.4"),
        }
    }

    /// The tables for a registry. A block copied from another one takes the rows of that one.
    pub fn for_blocks(blocks: &BlockRegistry) -> Arc<SpawnTables> {
        let mut tables = Self::for_version(blocks.version);
        if !blocks.copies().is_empty() {
            let rows = Arc::make_mut(&mut tables);
            let more = blocks.copies().iter().map(|state| rows.states[state.0 as usize]);
            let more: Vec<u16> = more.collect();
            rows.states.extend(more);
        }
        tables
    }

    /// Blocks of lines with an empty line between them: animals, collision shapes, kinds of states,
    /// kinds of blocks (`kind` or `kind*count` per run of states), and the kind of every block.
    fn parse(text: &str) -> Result<Self> {
        let parts: Vec<&str> = text.trim_end().split("\n\n").collect();
        let [animals, shapes, kinds, blocks, order] = parts[..] else {
            bail!("{} parts", parts.len());
        };
        let animals = animals.lines().filter(|l| !l.starts_with('#'));
        let animals = animals.map(parse_animal).collect::<Result<Vec<_>>>()?;
        ensure!(animals.len() <= 64, "{} animals", animals.len());
        let shapes = shapes.lines().map(parse_shape).collect::<Result<Vec<_>>>()?;
        let kinds = kinds.lines().map(parse_kind).collect::<Result<Vec<_>>>()?;
        ensure!(kinds.iter().all(|k| k.shape < shapes.len()), "unknown shape");
        let blocks: Vec<&str> = blocks.lines().collect();
        let mut states = Vec::new();
        for block in order.split_whitespace() {
            let runs = blocks.get(block.parse::<usize>()?).context("unknown block")?;
            for run in runs.split(' ') {
                let (kind, count) = run.split_once('*').unwrap_or((run, "1"));
                let kind: u16 = kind.parse()?;
                ensure!((kind as usize) < kinds.len(), "unknown kind {kind}");
                states.extend(std::iter::repeat_n(kind, count.parse()?));
            }
        }
        Ok(Self {
            animals,
            shapes,
            kinds,
            states,
        })
    }

    /// The number of an animal by its name without a namespace, as the methods below take it.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.animals.iter().position(|a| *a.name == *name)
    }

    pub fn animal(&self, index: usize) -> &Animal {
        &self.animals[index]
    }

    fn kind(&self, state: BlockState) -> &Kind {
        &self.kinds[self.states[state.0 as usize] as usize]
    }

    /// `BlockState.isValidSpawn`.
    pub fn is_valid_spawn(&self, state: BlockState, animal: usize) -> bool {
        self.kind(state).ground >> animal & 1 != 0
    }

    /// `NaturalSpawner.isValidEmptySpawnBlock`.
    pub fn is_valid_empty_spawn_block(&self, state: BlockState, animal: usize) -> bool {
        self.kind(state).space >> animal & 1 != 0
    }

    /// `BlockState.isPathfindable(PathComputationType.LAND)`.
    pub fn is_pathfindable(&self, state: BlockState) -> bool {
        self.kind(state).pathfindable
    }

    /// `getCollisionShape` without an entity, and how far the block's random offset moves it at most
    /// (`getMaxHorizontalOffset`; 0 for shapes that stay in place).
    pub fn collision(&self, state: BlockState) -> (&[ShapeBox], f32) {
        let kind = self.kind(state);
        (&self.shapes[kind.shape], kind.reach)
    }
}

fn parse_animal(line: &str) -> Result<Animal> {
    let fields: Vec<&str> = line.split(' ').collect();
    let [name, width, height, placement, heightmap] = fields[..] else {
        bail!("bad animal {line}");
    };
    Ok(Animal {
        name: name.into(),
        width: width.parse()?,
        height: height.parse()?,
        placement: match placement {
            "ON_GROUND" => Placement::OnGround,
            "IN_LAVA" => Placement::InLava,
            "NO_RESTRICTIONS" => Placement::NoRestrictions,
            other => bail!("unknown placement {other}"),
        },
        stands_on_leaves: match heightmap {
            "MOTION_BLOCKING" => true,
            "MOTION_BLOCKING_NO_LEAVES" => false,
            other => bail!("unknown heightmap {other}"),
        },
    })
}

fn parse_shape(line: &str) -> Result<Vec<ShapeBox>> {
    if line == "-" {
        return Ok(Vec::new());
    }
    line.split(';')
        .map(|part| {
            let edges = part.split(' ').map(str::parse).collect::<Result<Vec<f64>, _>>()?;
            edges.try_into().ok().with_context(|| format!("bad shape {line}"))
        })
        .collect()
}

fn parse_kind(line: &str) -> Result<Kind> {
    let fields: Vec<&str> = line.split(' ').collect();
    let [ground, space, pathfindable, shape, reach] = fields[..] else {
        bail!("bad kind {line}");
    };
    Ok(Kind {
        ground: u64::from_str_radix(ground, 16)?,
        space: u64::from_str_radix(space, 16)?,
        pathfindable: pathfindable == "1",
        shape: shape.parse()?,
        reach: reach.parse()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identifier;

    #[test]
    fn every_version_has_a_row_for_every_state() {
        for &version in McVersion::ALL {
            let tables = SpawnTables::for_version(version);
            let blocks = BlockRegistry::for_version(version);
            assert_eq!(tables.states.len(), blocks.state_count(), "{version:?}");
            let (more, _) = blocks.with_new_blocks(&[Identifier::vanilla("ebony_leaves")]);
            let ebony = more.parse_state_str("minecraft:ebony_leaves").unwrap();
            let parrot = tables.index("parrot").unwrap();
            assert!(SpawnTables::for_blocks(&more).is_valid_spawn(ebony, parrot));
            let state = |name: &str| blocks.parse_state_str(name).unwrap();
            let [cow, parrot, bear] = ["cow", "parrot", "polar_bear"].map(|a| tables.index(a).unwrap());
            let grass = state("minecraft:grass_block");
            assert!(tables.is_valid_spawn(grass, cow) && !tables.is_valid_empty_spawn_block(grass, cow));
            assert_eq!(tables.collision(grass), (&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]][..], 0.0));
            let leaves = state("minecraft:oak_leaves");
            assert!(tables.is_valid_spawn(leaves, parrot) && !tables.is_valid_spawn(leaves, cow));
            let ice = state("minecraft:ice");
            assert!(tables.is_valid_spawn(ice, bear) && !tables.is_valid_spawn(ice, cow));
            let water = state("minecraft:water");
            assert!(!tables.is_valid_empty_spawn_block(water, cow) && tables.collision(water).0.is_empty());
            assert!(tables.is_pathfindable(BlockState::AIR) && !tables.is_pathfindable(grass));
            assert_eq!(tables.collision(state("minecraft:bamboo")).1, 0.25);
            assert_eq!(tables.collision(state("minecraft:pointed_dripstone")).1, 0.125);
            assert_eq!(tables.animal(cow).width, 0.9);
        }
    }
}
