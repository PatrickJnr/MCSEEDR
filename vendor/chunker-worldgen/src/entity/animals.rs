//! The animals of a new chunk (`ChunkGenerator.spawnOriginalMobs`, the `spawn` step): the loop of
//! `NaturalSpawner.spawnMobsForChunkGeneration`, the rules of `SpawnPlacements` and
//! `Mob.checkSpawnRules`, and the light they look at.
//!
//! The step comes after `light`, so the center chunk and its neighbours are decorated. Light is taken
//! as if all neighbours were lit; the game may ask before the light of a neighbour has arrived.

use std::sync::Arc;

use anyhow::{Context, Result};
use chunker_data::blocks::BlockState;
use chunker_data::spawns::{Placement, SpawnTables};
use chunker_data::{Identifier, McVersion};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::{Group, SpawnReason, add_with_passengers, finalize_spawn, new_entity};
use crate::biome::{BiomeId, BiomeRegistry};
use crate::block_set::StateSet;
use crate::chunk::HeightmapKind;
use crate::codec::{as_f64, as_i32, as_str};
use crate::feature::Region;
use crate::feature::registry::{BiomeSet, Parser};
use crate::math;
use crate::random::{AnyRandom, LegacyRandom, RandomSource, WorldgenRandom};
use crate::registry::WorldgenRegistries;
use crate::structure::geom::{BlockPos, Direction};

/// How many animals of an entry come together.
#[derive(Clone, Copy)]
enum Count {
    /// A plain number (from 26.3 on): no random draw.
    Fixed(i32),
    Between(i32, i32),
}

/// The predicate of an animal in `SpawnPlacements`, and what `getWalkTargetValue` favours.
#[derive(Clone)]
enum Rule {
    /// Light, and the block below is in the tag.
    On(Arc<StateSet>),
    Mooshroom(Arc<StateSet>),
    /// `PolarBear.checkPolarBearSpawnRules`: other blocks in the biomes with frozen oceans.
    PolarBear {
        ground: Arc<StateSet>,
        frozen: Arc<BiomeSet>,
        ice: Arc<StateSet>,
    },
    Turtle(Arc<StateSet>),
    Strider,
}

/// `MobSpawnSettings.SpawnerData` of the creature category.
struct Entry {
    id: Identifier,
    weight: i32,
    count: Count,
    /// Index in the spawn tables and predicate; `None` for a type without known rules.
    animal: Option<(usize, Rule)>,
}

/// The creature category of a biome.
#[derive(Default)]
struct Creatures {
    probability: f32,
    total_weight: i32,
    entries: Vec<Entry>,
}

pub struct Animals {
    tables: Arc<SpawnTables>,
    /// By biome id.
    creatures: Vec<Creatures>,
}

impl Animals {
    pub fn load(reg: &WorldgenRegistries, biomes: &BiomeRegistry) -> Result<Self> {
        let tables = SpawnTables::for_blocks(&reg.blocks);
        let mut rules: FxHashMap<Identifier, Option<(usize, Rule)>> = FxHashMap::default();
        let mut creatures = Vec::with_capacity(biomes.len());
        for i in 0..biomes.len() {
            let name = biomes.name(BiomeId(i as u16));
            let json = &biomes.data(BiomeId(i as u16)).json;
            let mut list = parse_creatures(json).with_context(|| format!("creatures of {name}"))?;
            for entry in &mut list.entries {
                if !rules.contains_key(&entry.id) {
                    let index = tables.index(entry.id.path());
                    let rule = rule(reg, biomes, entry.id.path())?;
                    rules.insert(entry.id.clone(), index.zip(rule));
                }
                entry.animal = rules[&entry.id].clone();
            }
            creatures.push(list);
        }
        Ok(Self { tables, creatures })
    }
}

/// `spawners.creature` and `creature_spawn_probability`; from 26.3 on the attributes
/// `gameplay/natural_mob_spawns` and `gameplay/creature_world_gen_spawn_probability`.
fn parse_creatures(json: &Value) -> Result<Creatures> {
    let attribute = |name: &str| json["attributes"].get(format!("minecraft:gameplay/{name}"));
    let spawns = attribute("natural_mob_spawns");
    let list = match spawns {
        Some(spawns) => &spawns.get("argument").unwrap_or(spawns)["spawns_by_category"]["creature"],
        None => &json["spawners"]["creature"],
    };
    let probability = json
        .get("creature_spawn_probability")
        .or(attribute("creature_world_gen_spawn_probability"))
        .map_or(Ok(0.1), as_f64)?;
    let mut creatures = Creatures {
        probability: probability as f32,
        ..Default::default()
    };
    for entry in list.as_array().into_iter().flatten() {
        let count = match entry.get("count") {
            Some(Value::Number(n)) => Count::Fixed(n.as_i64().context("count")? as i32),
            Some(c) => Count::Between(as_i32(&c["min_inclusive"])?, as_i32(&c["max_inclusive"])?),
            None => Count::Between(as_i32(&entry["minCount"])?, as_i32(&entry["maxCount"])?),
        };
        let weight = as_i32(&entry["weight"])?;
        creatures.total_weight += weight;
        creatures.entries.push(Entry {
            id: Identifier::parse(as_str(&entry["type"])?).context("entity type")?,
            weight,
            count,
            animal: None,
        });
    }
    Ok(creatures)
}

fn rule(reg: &WorldgenRegistries, biomes: &BiomeRegistry, animal: &str) -> Result<Option<Rule>> {
    let tag = |name: &str| reg.block_tag(&Identifier::vanilla(name));
    let own_ground = match animal {
        "chicken" | "cow" | "donkey" | "horse" | "llama" | "panda" | "pig" | "sheep" => {
            "animals_spawnable_on"
        }
        "armadillo" => "armadillo_spawnable_on",
        "camel" => "camels_spawnable_on",
        "fox" => "foxes_spawnable_on",
        "frog" => "frogs_spawnable_on",
        "goat" => "goats_spawnable_on",
        "parrot" => "parrots_spawnable_on",
        "rabbit" => "rabbits_spawnable_on",
        "wolf" => "wolves_spawnable_on",
        "mooshroom" => return Ok(Some(Rule::Mooshroom(tag("mooshrooms_spawnable_on")?))),
        "turtle" => return Ok(Some(Rule::Turtle(tag("sand")?))),
        "strider" => return Ok(Some(Rule::Strider)),
        "polar_bear" => {
            let (frozen, ice) = if reg.version() < McVersion::V1_19 {
                let oceans = ["minecraft:frozen_ocean", "minecraft:deep_frozen_ocean"];
                (oceans.into(), "polar_bears_spawnable_on_in_frozen_ocean")
            } else {
                let oceans = Value::from("#minecraft:polar_bears_spawn_on_alternate_blocks");
                (oceans, "polar_bears_spawnable_on_alternate")
            };
            return Ok(Some(Rule::PolarBear {
                ground: tag("animals_spawnable_on")?,
                frozen: Arc::new(Parser::new(reg, biomes).biome_set(&frozen)?),
                ice: tag(ice)?,
            }));
        }
        _ => return Ok(None),
    };
    Ok(Some(Rule::On(tag(own_ground)?)))
}

/// `NoiseBasedChunkGenerator.spawnOriginalMobs` for the center chunk.
pub fn spawn_original_mobs(region: &mut Region) {
    let env = region.env;
    if env.no_animals {
        return;
    }
    let animals = &env.mobs().animals;
    let (min_x, min_z) = (region.center_x << 4, region.center_z << 4);
    let corner = BlockPos::new(min_x, region.max_y(), min_z);
    let creatures = &animals.creatures[region.biome(corner).0 as usize];
    if creatures.total_weight == 0 {
        return;
    }
    // 26.3 reads the probability from the biome before the zoom.
    let probability = if env.version == McVersion::V26_3 {
        animals.creatures[region.noise_biome(corner).0 as usize].probability
    } else {
        creatures.probability
    };
    let mut random = WorldgenRandom::new(AnyRandom::Legacy(LegacyRandom::new(0)));
    random.set_decoration_seed(env.seed, min_x, min_z);
    let hop = |random: &mut WorldgenRandom| random.next_int_bounded(5) - random.next_int_bounded(5);
    while random.next_float() < probability {
        let mut pick = random.next_int_bounded(creatures.total_weight);
        let entry = creatures.entries.iter().find(|e| {
            pick -= e.weight;
            pick < 0
        });
        let Some(entry) = entry else {
            continue;
        };
        let count = match entry.count {
            Count::Fixed(n) => n,
            Count::Between(min, max) => min + random.next_int_bounded(1 + max - min),
        };
        let mut group = Group::default();
        let mut x = min_x + random.next_int_bounded(16);
        let mut z = min_z + random.next_int_bounded(16);
        let (start_x, start_z) = (x, z);
        for _ in 0..count {
            for _ in 0..4 {
                let mut placed = false;
                match place(region, entry, x, z) {
                    Try::Blocked => continue,
                    Try::Nowhere => {}
                    Try::At(at, rule) => {
                        let yaw = random.next_float() * 360.0;
                        if may_stay(region, rule, &at) {
                            let tag = new_entity(entry.id.as_str(), (at.x, at.y, at.z), yaw);
                            let tag = finalize_spawn(region, tag, SpawnReason::ChunkGeneration, &mut group);
                            add_with_passengers(region, tag);
                            placed = true;
                        }
                    }
                }
                x += hop(&mut random);
                z += hop(&mut random);
                while x < min_x || x >= min_x + 16 || z < min_z || z >= min_z + 16 {
                    x = start_x + hop(&mut random);
                    z = start_z + hop(&mut random);
                }
                if placed {
                    break;
                }
            }
        }
    }
}

/// One pass of the inner loop up to `type.create`.
enum Try<'e> {
    /// No good position: the pack moves on.
    Nowhere,
    /// Something is in the way or the rules say no: the next try is at the same position.
    Blocked,
    At(Spot, &'e Rule),
}

/// Where an animal stands, and its bounding box.
struct Spot {
    x: f64,
    y: f64,
    z: f64,
    low: [f64; 3],
    high: [f64; 3],
}

impl Spot {
    fn block(&self) -> BlockPos {
        BlockPos::new(math::floor(self.x), math::floor(self.y), math::floor(self.z))
    }
}

fn place<'e>(region: &mut Region, entry: &'e Entry, x: i32, z: i32) -> Try<'e> {
    let Some((index, rule)) = &entry.animal else {
        return Try::Nowhere;
    };
    let tables = &region.env.mobs().animals.tables;
    let animal = tables.animal(*index);
    let pos = top_non_colliding_pos(region, tables, *index, x, z);
    if !is_spawn_position_ok(region, tables, *index, pos) {
        return Try::Nowhere;
    }
    let width = animal.width as f64;
    let inside = |v: i32, center: i32| {
        let min = (center << 4) as f64;
        math::clamp_f64(v as f64, min + width, min + 16.0 - width)
    };
    let (x, y, z) = (inside(x, region.center_x), pos.y as f64, inside(z, region.center_z));
    let half = (animal.width / 2.0) as f64;
    let spot = Spot {
        x,
        y,
        z,
        low: [x - half, y, z - half],
        high: [x + half, y + animal.height as f64, z + half],
    };
    if collides(region, tables, &spot) || !follows_rule(region, rule, spot.block()) {
        return Try::Blocked;
    }
    Try::At(spot, rule)
}

/// `NaturalSpawner.getTopNonCollidingPos` with `SpawnPlacementType.adjustSpawnPosition`.
fn top_non_colliding_pos(region: &mut Region, tables: &SpawnTables, animal: usize, x: i32, z: i32) -> BlockPos {
    let kind = if tables.animal(animal).stands_on_leaves {
        HeightmapKind::MotionBlocking
    } else {
        HeightmapKind::MotionBlockingNoLeaves
    };
    let mut pos = BlockPos::new(x, region.height(kind, x, z), z);
    if region.env.has_ceiling {
        pos = pos.below();
        while !region.is_empty_block(pos) {
            pos = pos.below();
        }
        pos = pos.below();
        while region.is_empty_block(pos) && pos.y > region.min_y() {
            pos = pos.below();
        }
    }
    let on_ground = tables.animal(animal).placement == Placement::OnGround;
    if on_ground && tables.is_pathfindable(region.get(pos.below())) {
        pos.below()
    } else {
        pos
    }
}

/// `SpawnPlacements.isSpawnPositionOk`.
fn is_spawn_position_ok(region: &Region, tables: &SpawnTables, animal: usize, pos: BlockPos) -> bool {
    match tables.animal(animal).placement {
        Placement::NoRestrictions => true,
        Placement::InLava => region.flags(pos).is_lava_fluid(),
        Placement::OnGround => {
            let fits = |p: BlockPos| tables.is_valid_empty_spawn_block(region.get(p), animal);
            tables.is_valid_spawn(region.get(pos.below()), animal) && fits(pos) && fits(pos.above())
        }
    }
}

/// `!noCollision(box)` against blocks (`BlockCollisions`); the region has no entities.
fn collides(region: &Region, tables: &SpawnTables, spot: &Spot) -> bool {
    const EPSILON: f64 = 1e-7;
    let low = spot.low.map(|v| math::floor(v - EPSILON) - 1);
    let high = spot.high.map(|v| math::floor(v + EPSILON) + 1);
    for x in low[0]..=high[0] {
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                let at = [x, y, z];
                let borders = (0..3).filter(|&i| at[i] == low[i] || at[i] == high[i]).count();
                let (shape, reach) = tables.collision(region.get(BlockPos::new(x, y, z)));
                // Around the box, only faces are asked, and only shapes larger than a block.
                let large = || shape.iter().flatten().any(|v| !(0.0..=1.0).contains(v));
                if borders > 1 || borders == 1 && !large() {
                    continue;
                }
                let shift = offset(x, z, reach);
                let hit = |part: &[f64; 6]| {
                    (0..3).all(|i| {
                        let from = at[i] as f64 + shift[i] + part[i];
                        let to = at[i] as f64 + shift[i] + part[i + 3];
                        to.min(spot.high[i]) - from.max(spot.low[i]) > EPSILON
                    })
                };
                if shape.iter().any(hit) {
                    return true;
                }
            }
        }
    }
    false
}

/// `BlockState.getOffset` of `OffsetType.XZ`.
fn offset(x: i32, z: i32, reach: f32) -> [f64; 3] {
    if reach == 0.0 {
        return [0.0; 3];
    }
    let seed = math::get_seed(x, 0, z);
    let along = |bits: i64| {
        let v = ((bits & 15) as f32 / 15.0) as f64;
        math::clamp_f64((v - 0.5) * 0.5, -reach as f64, reach as f64)
    };
    [along(seed), 0.0, along(seed >> 8)]
}

/// `SpawnPlacements.checkSpawnRules`.
fn follows_rule(region: &mut Region, rule: &Rule, pos: BlockPos) -> bool {
    let ground = region.get(pos.below());
    let fits = match rule {
        Rule::On(blocks) | Rule::Mooshroom(blocks) => blocks.contains(ground),
        Rule::PolarBear { ground: land, frozen, ice } => {
            let blocks = if frozen.contains(region.biome(pos)) { ice } else { land };
            blocks.contains(ground)
        }
        Rule::Turtle(sand) => pos.y < region.env.sea_level + 4 && sand.contains(ground),
        Rule::Strider => {
            let mut above = pos.above();
            while region.flags(above).is_lava_fluid() {
                above = above.above();
            }
            return region.is_empty_block(above);
        }
    };
    fits && raw_brightness(region, pos, 0) > 8
}

/// `Mob.checkSpawnRules` (`getWalkTargetValue` is not negative) and `checkSpawnObstruction`.
fn may_stay(region: &mut Region, rule: &Rule, spot: &Spot) -> bool {
    let pos = spot.block();
    let ground = region.block_of(pos.below());
    let favoured = match rule {
        Rule::Strider => return true,
        Rule::Turtle(_) => true,
        Rule::Mooshroom(_) => ground == region.env.b.mycelium,
        Rule::On(_) | Rule::PolarBear { .. } => ground == region.env.b.grass_block,
    };
    // `getPathfindingCostFromLightLevels` without ambient light.
    if !favoured && raw_brightness(region, pos, 0) < 12 {
        return false;
    }
    let cells = |i: usize| math::floor(spot.low[i])..math::ceil(spot.high[i]);
    !cells(0).any(|x| {
        cells(1).any(|y| cells(2).any(|z| region.flags(BlockPos::new(x, y, z)).has_fluid()))
    })
}

/// `getRawBrightness(pos, 0)`: the brighter of sky and block light. Follows the ways light can take
/// to `pos` backwards, shortest first, until no source further away could be brighter. Results below
/// `least` are only sure to be below it.
pub(crate) fn raw_brightness(region: &Region, pos: BlockPos, least: i32) -> i32 {
    let env = region.env;
    let mut sky_bottoms = FxHashMap::default();
    let mut waiting: [Vec<BlockPos>; 15] = Default::default();
    let mut seen = FxHashSet::default();
    let mut best = 0;
    waiting[0].push(pos);
    for loss in 0..15 {
        if 15 - (loss as i32) < least.max(best + 1) {
            break;
        }
        while let Some(p) = waiting[loss].pop() {
            if !seen.insert(p) {
                continue;
            }
            let state = region.get(p);
            let flags = env.blocks.flags(state);
            let in_sky = env.has_skylight && {
                let bottom = sky_bottoms.entry((p.x, p.z));
                p.y >= *bottom.or_insert_with(|| sky_bottom(region, p.x, p.z))
            };
            let own = if in_sky { 15 } else { flags.light_emission() as i32 };
            best = best.max(own - loss as i32);
            let next = loss + flags.light_dampening().max(1) as usize;
            if next >= waiting.len() {
                continue;
            }
            for direction in Direction::ALL {
                let from = p.relative(direction, 1);
                if !shape_occludes(region, state, direction, region.get(from)) {
                    waiting[next].push(from);
                }
            }
        }
    }
    best
}

/// `ChunkSkyLightSources.getLowestSourceY`: the lowest block of a column in full sky light.
fn sky_bottom(region: &Region, x: i32, z: i32) -> i32 {
    let mut pos = BlockPos::new(x, region.free_above(x, z), z);
    let mut state = BlockState::AIR;
    while pos.y > region.min_y() {
        let below = region.get(pos.below());
        if region.env.blocks.flags(below).light_dampening() != 0
            || shape_occludes(region, state, Direction::Down, below)
        {
            break;
        }
        state = below;
        pos = pos.below();
    }
    pos.y
}

/// `LightEngine.shapeOccludes` for a face that one of the two blocks covers alone. Whole blocks have
/// no shape for light: their dampening stops it.
fn shape_occludes(region: &Region, state: BlockState, direction: Direction, neighbor: BlockState) -> bool {
    let covers = |state: BlockState, side: i32| {
        let flags = region.env.blocks.flags(state);
        flags.can_occlude() && !flags.is_solid_render() && flags.face_occlusion_full(side as usize)
    };
    covers(state, direction.data_3d()) || covers(neighbor, direction.data_3d() ^ 1)
}
