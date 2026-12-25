mod clip;
mod dress;
mod hooks;
mod parts;

pub use clip::Motion;
pub(crate) use clip::banner;
use clip::{Piece, moment};
pub(crate) use dress::DYES;

use crate::jvm::names::Names;
use crate::jvm::space::Grid;
use crate::jvm::{ClassId, Id, Value, Vm};
use crate::textures::{BlockTextures, Prop};
use mcseedr_core::{ActorFace, ActorFinish as Finish, ActorMesh};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

const OPEN_FUEL: u64 = 200_000_000;
const MEET_FUEL: u64 = 40_000_000;
const POSE_FUEL: u64 = 4_000_000;

const BOOTS: &[&str] = &[
    "CowVariants.bootstrap",
    "PigVariants.bootstrap",
    "ChickenVariants.bootstrap",
    "WolfVariants.bootstrap",
    "CatVariants.bootstrap",
    "CatVariant.bootstrap",
    "FrogVariants.bootstrap",
    "FrogVariant.bootstrap",
    "ZombieNautilusVariants.bootstrap",
    "PaintingVariants.bootstrap",
    "VillagerType.bootstrap",
    "VillagerProfession.bootstrap",
];

const WORN: [(&str, &str, &str); 16] = [
    ("head", "", "_helmet"),
    ("chest", "", "_chestplate"),
    ("legs", "", "_leggings"),
    ("feet", "", "_boots"),
    ("body", "horse", "_horse_armor"),
    ("body", "nautilus", "_nautilus_armor"),
    ("body", "llama", "_carpet"),
    ("body", "ghast", "_harness"),
    ("body", "wolf", "wolf_armor"),
    ("body", "sulfur_cube", "white_wool"),
    ("body", "sulfur_cube", "oak_planks"),
    ("body", "sulfur_cube", "packed_ice"),
    ("body", "sulfur_cube", "iron_block"),
    ("body", "sulfur_cube", "magma_block"),
    ("body", "sulfur_cube", "honeycomb_block"),
    ("body", "sulfur_cube", "tnt"),
];

const HELD: [&str; 16] = [
    "wooden_sword",
    "stone_sword",
    "iron_sword",
    "golden_sword",
    "diamond_sword",
    "netherite_sword",
    "stone_axe",
    "iron_axe",
    "golden_axe",
    "diamond_axe",
    "iron_shovel",
    "iron_spear",
    "bow",
    "crossbow",
    "trident",
    "mace",
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    sheet: Arc<str>,
    finish: Finish,
    tint: u32,
    bright: bool,
    flat: bool,
    scroll: [f32; 2],
    order: i32,
}

#[derive(Debug, Clone)]
pub(crate) enum Shot {
    Model {
        tree: usize,
        bones: Vec<Grid>,
        look: Look,
        gear: bool,
    },
    Shape {
        mesh: Arc<ActorMesh>,
        look: Look,
    },
    Block {
        block: Arc<str>,
        grid: Grid,
    },
    Item {
        item: Arc<str>,
        place: Arc<str>,
        grid: Grid,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum Thing {
    Block(Arc<str>),
    Item(Arc<str>, Arc<str>),
}

pub(crate) struct Shape {
    owner: Id,
    look: Look,
    points: Vec<([f32; 3], [f32; 2])>,
}

#[derive(Default)]
pub(crate) struct Stage {
    named: FxHashMap<Id, (Arc<str>, Value)>,
    holders: FxHashMap<Id, Value>,
    providers: Vec<(Arc<str>, Value)>,
    tokens: FxHashMap<(&'static str, Arc<str>), Value>,
    stacks: FxHashMap<Id, Arc<str>>,
    shown: FxHashMap<Id, Thing>,
    consumers: FxHashMap<Id, Value>,
    trees: Vec<parts::Tree>,
    owners: FxHashMap<Id, (usize, usize)>,
    worn: Vec<(Arc<str>, Value)>,
    using: Option<Arc<str>>,
    shapes: Vec<Shape>,
    sprites: Vec<Arc<str>>,
    tools: FxHashMap<&'static str, Value>,
    shots: Vec<Shot>,
    glyphs: Vec<f32>,
    gear: Option<Look>,
    stack: ClassId,
    order: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Style {
    Submit,
    State,
    Entity,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Moment {
    pub ticks: f32,
    pub walk: f32,
    pub speed: f32,
    pub turn: [f32; 2],
}

struct Actor {
    entity: Value,
    renderer: Value,
    worn: Vec<(Arc<str>, Value)>,
}

type Sheets = Vec<(Arc<str>, u32)>;
type Props = FxHashMap<(Arc<str>, Arc<str>), Arc<[Prop]>>;

pub struct Zoo {
    vm: Vm,
    style: Style,
    context: Value,
    collector: Value,
    camera: Value,
    kinds: Vec<(Arc<str>, Value, Value)>,
    items: Vec<String>,
    renderers: FxHashMap<Arc<str>, (Value, Range<usize>)>,
    gear: FxHashMap<Arc<str>, Sheets>,
    props: Props,
    limit: usize,
}

pub fn read_look(look: &str) -> (&str, Vec<(&str, &str)>) {
    let (kind, rest) = look.split_once('[').unwrap_or((look, ""));
    let traits = rest.trim_end_matches(']').split(',');
    (
        kind,
        traits.filter_map(|part| part.split_once('=')).collect(),
    )
}

impl Zoo {
    pub fn open(jar: &Path) -> Option<Self> {
        let archive = zip::ZipArchive::new(std::fs::File::open(jar).ok()?).ok()?;
        let files: Vec<String> = archive
            .file_names()
            .flatten()
            .map(|name| name.into_owned())
            .collect();
        let homes = ["assets/minecraft/items/", "assets/minecraft/models/item/"];
        let item = |file: &String| {
            let name = homes.iter().find_map(|home| file.strip_prefix(home))?;
            Some(name.strip_suffix(".json")?.to_string())
        };
        let mut items: Vec<String> = files.iter().filter_map(item).collect();
        items.sort();
        items.dedup();
        let archive = RefCell::new(archive);
        let source = move |name: &str| {
            let mut archive = archive.borrow_mut();
            let mut file = archive.by_name(name).ok()?;
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut data).ok()?;
            Some(data)
        };
        let about: serde_json::Value = serde_json::from_slice(&source("version.json")?).ok()?;
        let names = Names::open(about["id"].as_str()?, files.iter().map(String::as_str))?;
        let mut vm = Vm::new(names, Box::new(source));
        vm.refuel(OPEN_FUEL);
        vm.freeze("Blocks", "block");
        vm.freeze("Items", "item");
        vm.freeze("DataComponents", "component");
        vm.freeze("BuiltinRegistries", "registry");
        hooks::install(&mut vm);
        vm.stage.stack = vm.home("PoseStack")?;
        let eye = vm.build("Camera.<init>", &[]);
        let north = [180.0, 0.0].map(Value::Float);
        let _ = vm.ask(eye, "Camera.setRotation", &north);
        let facing = vm.fetch(eye, "Camera.rotation");
        vm.stage.tools.insert("Quaternionf", facing);
        let roots = vm.run_static("LayerDefinitions.createRoots", &[]).ok()?;
        let models = vm.make("EntityModelSet");
        vm.store(models, "EntityModelSet.roots", roots);
        let context = vm.make("EntityRendererProvider$Context");
        vm.store(context, "EntityRendererProvider$Context.modelSet", models);
        let boots = vm.make("BootstrapContext");
        for key in BOOTS {
            let _ = vm.run_static(key, &[boots]);
        }
        let providers = vm.fixed("EntityRenderers.PROVIDERS");
        let mut providers = vm.entries(providers);
        if providers.is_empty() {
            let registry = vm.make("WritableRegistry");
            let _ = vm.run_static("EntityRenderers.bootstrap", &[registry]);
            let known = dress::registered(&mut vm, "EntityType");
            for (name, provider) in std::mem::take(&mut vm.stage.providers) {
                let kind = known.iter().find(|(own, _)| *own == name);
                providers.extend(kind.map(|(_, kind)| (*kind, provider)));
            }
        }
        let mut kinds = Vec::new();
        for (kind, provider) in providers {
            if let Some((name, _)) = vm.stage.named.get(&kind.id()) {
                kinds.push((name.clone(), kind, provider));
            }
        }
        kinds.sort_by(|a, b| a.0.cmp(&b.0));
        let style = if vm.knows("EntityRenderer.submit", 4) {
            Style::Submit
        } else if vm.knows("EntityRenderer.render", 4) {
            Style::State
        } else {
            Style::Entity
        };
        let collector = match style {
            Style::Submit => vm.make("SubmitNodeCollector"),
            _ => vm.make("MultiBufferSource"),
        };
        let camera = vm.make("CameraRenderState");
        Some(Self {
            vm,
            style,
            context,
            collector,
            camera,
            kinds,
            items,
            renderers: FxHashMap::default(),
            gear: FxHashMap::default(),
            props: FxHashMap::default(),
            limit: 0,
        })
    }

    pub fn kinds(&self) -> impl Iterator<Item = &str> {
        self.kinds.iter().map(|(name, ..)| &**name)
    }

    fn born(&mut self, name: &str) -> Option<(Value, Value)> {
        let (name, kind, provider) = self
            .kinds
            .iter()
            .find(|(known, ..)| **known == *name)?
            .clone();
        self.vm.refuel(MEET_FUEL);
        if !self.renderers.contains_key(&name) {
            let first = self.vm.stage.trees.len();
            let renderer = self.vm.apply(provider.id(), &[self.context]).ok()?;
            let trees = first..self.vm.stage.trees.len();
            self.vm.note_rest(trees.clone());
            self.renderers.insert(name.clone(), (renderer, trees));
        }
        let (renderer, trees) = self.renderers.get(&name)?.clone();
        self.vm.relax(trees);
        let factory = self.vm.fetch(kind, "EntityType.factory");
        let entity = self.vm.apply(factory.id(), &[kind, Value::NULL]).ok()?;
        let stands = !dress::swims(&mut self.vm, entity) && !self.vm.belongs(entity, "Bee");
        self.vm
            .store(entity, "Entity.onGround", Value::Int(stands.into()));
        self.vm.store(entity, "Entity.id", Value::Int(1));
        Some((renderer, entity))
    }

    pub fn lives(&mut self, kind: &str) -> bool {
        let entity = self.born(kind).map(|(_, entity)| entity);
        entity.is_some_and(|entity| self.vm.belongs(entity, "Mob"))
    }

    fn posed(&mut self, look: &str, motion: Motion, textures: &BlockTextures) -> Vec<Piece> {
        let actor = self.meet(look);
        let shots = actor.and_then(|actor| self.shots(&actor, &moment(motion, 4)));
        let shots = shots.into_iter().flat_map(|(shots, _)| shots);
        shots.flat_map(|shot| self.pieces(shot, textures)).collect()
    }

    pub fn traits(
        &mut self,
        kind: &str,
        textures: &BlockTextures,
    ) -> Vec<(&'static str, Vec<String>)> {
        self.tidy();
        let Some((_, entity)) = self.born(kind) else {
            return Vec::new();
        };
        let flag = || vec!["false".to_string(), "true".to_string()];
        let mut found = dress::traits(&mut self.vm, entity);
        for name in ["saddle", "baby"] {
            if found.iter().all(|(known, _)| *known != name) {
                found.push((name, flag()));
            }
        }
        let gear = WORN.map(|(slot, wearer, ending)| {
            let fits = self.items.iter().filter(|item| {
                let whole = ending.starts_with('_') || *item == ending;
                kind.contains(wearer) && item.ends_with(ending) && whole
            });
            (slot, fits.cloned().collect::<Vec<_>>())
        });
        let held = HELD.map(str::to_string).into_iter();
        let held: Vec<String> = held.filter(|item| self.items.contains(item)).collect();
        let plain = self.posed(kind, Motion::Still, textures);
        let raised = format!("{kind}[aggressive=true]");
        let raised = self.posed(&raised, Motion::Still, textures);
        let mut shows = |choice: &str| {
            let look = format!("{kind}[{choice}]");
            let pose = self.posed(&look, Motion::Still, textures);
            pose != plain && pose != raised || choice == "aggressive=true" && pose != plain
        };
        found.retain(|(name, choices)| choices[0] != "false" || shows(&format!("{name}=true")));
        for (slot, fits) in std::iter::once(("mainhand", held)).chain(gear) {
            let Some(item) = fits.first() else {
                continue;
            };
            let choice = format!("{slot}={item}");
            if !shows(&choice) && !shows(&format!("aggressive=true,{choice}")) {
                continue;
            }
            match found.iter_mut().find(|(known, _)| *known == slot) {
                Some((_, known)) => known.extend(fits),
                None => found.push((slot, fits)),
            }
        }
        if self.posed(kind, Motion::Walk, textures) != plain {
            found.push(("walking", flag()));
        }
        found
    }

    fn meet(&mut self, look: &str) -> Option<Actor> {
        let (kind, traits) = read_look(look);
        let (renderer, entity) = self.born(kind)?;
        Some(Actor {
            entity,
            renderer,
            worn: dress::wear(&mut self.vm, entity, &traits),
        })
    }

    fn shots(&mut self, actor: &Actor, moment: &Moment) -> Option<(Vec<Shot>, [f32; 3])> {
        let (entity, renderer) = (actor.entity, actor.renderer);
        let vm = &mut self.vm;
        vm.refuel(POSE_FUEL);
        vm.stage.worn.clone_from(&actor.worn);
        vm.stage.order = 0;
        vm.stage.consumers.clear();
        dress::wind(vm, entity, moment);
        let part = Value::Float(moment.ticks.fract());
        let stack = vm.build("PoseStack.<init>", &[]);
        let shown = [entity, part];
        let light = vm.ask(renderer, "EntityRenderer.getPackedLightCoords", &shown);
        let light = light.unwrap_or(Value::Int(0));
        let offset = "EntityRenderer.getRenderOffset";
        let (done, offset) = match self.style {
            Style::Entity => {
                let offset = vm.ask(renderer, offset, &shown);
                let still = Value::Float(0.0);
                let given = [entity, still, part, stack, self.collector, light];
                (vm.ask(renderer, "EntityRenderer.render", &given), offset)
            }
            _ => {
                let state = vm.ask(renderer, "EntityRenderer.createRenderState", &shown);
                let state = state.ok()?;
                let offset = vm.ask(renderer, offset, &[state]);
                let (draw, last) = match self.style {
                    Style::Submit => ("EntityRenderer.submit", self.camera),
                    _ => ("EntityRenderer.render", light),
                };
                let given = [state, stack, self.collector, last];
                (vm.ask(renderer, draw, &given), offset)
            }
        };
        let mut shots = std::mem::take(&mut vm.stage.shots);
        for shape in std::mem::take(&mut vm.stage.shapes) {
            shots.extend(shape.shots(&vm.stage.sprites));
        }
        done.ok()?;
        let offset = offset.unwrap_or(Value::NULL);
        let offset = ["Vec3.x", "Vec3.y", "Vec3.z"].map(|axis| vm.fetch(offset, axis).float());
        Some((shots, offset))
    }
}

impl Shape {
    fn shots(self, sprites: &[Arc<str>]) -> Vec<Shot> {
        let whole = !matches!(&*self.look.sheet, "" | "null");
        let mut sheets: Vec<(Arc<str>, Vec<ActorFace>)> = Vec::new();
        for points in self.points.as_chunks::<4>().0 {
            let low = points.iter().fold(f32::MAX, |low, (_, uv)| low.min(uv[0]));
            let at = if whole {
                0
            } else {
                (low * 0.5 + 0.001) as usize
            };
            let sheet = if whole {
                Some(&self.look.sheet)
            } else {
                sprites.get(at)
            };
            let Some(sheet) = sheet else {
                continue;
            };
            let face = ActorFace {
                part: 0,
                corners: std::array::from_fn(|corner| points[corner].0),
                uv: std::array::from_fn(|corner| {
                    let [u, v] = points[corner].1;
                    [u - 2.0 * at as f32, v]
                }),
            };
            match sheets.iter_mut().find(|(known, _)| known == sheet) {
                Some((_, faces)) => faces.push(face),
                None => sheets.push((sheet.clone(), vec![face])),
            }
        }
        let shots = sheets.into_iter().map(|(sheet, faces)| Shot::Shape {
            mesh: Arc::new(ActorMesh { parts: 1, faces }),
            look: Look {
                sheet,
                ..self.look.clone()
            },
        });
        shots.collect()
    }
}
