use super::dress::AIM;
use super::parts::HIDDEN;
use super::{Look, Moment, Sheets, Shot, Zoo, read_look};
use crate::jvm::space::{Grid, UNIT, moved, place, product, sized, turned};
use crate::jvm::{Id, Value};
use crate::textures::{BlockTextures, Prop};
use mcseedr_core::{ActorBox, ActorClip, ActorFinish, ActorLayer, ActorMesh, Bone, DYE_COLORS};
use std::f32::consts::{PI, TAU};
use std::ops::Range;
use std::sync::Arc;

const FADE: usize = 12;
const TICKS: f32 = 20.0;
const ROOM: usize = 200_000;
const LEATHER: u32 = 0xffa0_6540;
const TURN: usize = 126;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Still,
    Idle,
    Walk,
}

#[derive(PartialEq)]
pub(super) struct Piece {
    mesh: Arc<ActorMesh>,
    sheet: [u32; 4],
    finish: ActorFinish,
    bright: bool,
    flat: bool,
    scroll: [f32; 2],
    order: i32,
    loose: bool,
    bones: Vec<Grid>,
    tint: [f32; 4],
}

struct Track {
    first: Piece,
    scroll: [f32; 2],
    frames: Vec<(Vec<Grid>, [f32; 4])>,
}

fn channels(tint: u32) -> [f32; 4] {
    let [alpha, red, green, blue] = tint.to_be_bytes().map(f32::from);
    [red, green, blue, alpha]
}

fn rows(grid: Grid) -> Bone {
    std::array::from_fn(|row| std::array::from_fn(|column| grid[column * 4 + row]))
}

fn between<const N: usize>(from: [f32; N], to: [f32; N], part: f32) -> [f32; N] {
    std::array::from_fn(|at| from[at] + (to[at] - from[at]) * part)
}

fn glance(tick: f32) -> [f32; 2] {
    let turn = |start: f32, stop: f32| {
        let part = ((tick - start) / (stop - start)).clamp(0.0, 1.0);
        part * part * (3.0 - 2.0 * part)
    };
    let (left, right, back) = (turn(24.0, 36.0), turn(74.0, 90.0), turn(126.0, 140.0));
    [
        left * 32.0 - right * 57.0 + back * 25.0,
        left * 7.0 - right * 11.0 + back * 4.0,
    ]
}

fn caged(size: f32, turn: f32) -> Grid {
    let spin = |x: f32, y: f32, angle: f32| {
        let (sin, cos) = (angle * 0.5).sin_cos();
        turned([x * sin, y * sin, 0.0, cos])
    };
    let steps = [
        spin(0.0, 1.0, TAU * turn),
        moved([0.0, -0.2, 0.0]),
        spin(1.0, 0.0, -PI / 6.0),
        sized([0.53125 / size; 3]),
    ];
    let start = moved([0.0, 0.4, 0.0]);
    steps.iter().fold(start, |grid, step| product(&grid, step))
}

pub(super) fn moment(motion: Motion, frame: usize) -> Moment {
    let frame = frame as f32;
    let still = Moment {
        ticks: 5.0 + frame,
        ..Moment::default()
    };
    match motion {
        Motion::Still => still,
        Motion::Idle => Moment {
            turn: glance(frame),
            ..still
        },
        Motion::Walk => Moment {
            walk: frame * 0.5,
            speed: 0.5,
            ..still
        },
    }
}

impl Track {
    fn takes(&self, piece: &Piece) -> bool {
        let first = &self.first;
        let kind = |one: &Piece| (one.sheet, one.finish, one.bright, one.flat);
        kind(first) == kind(piece)
            && (Arc::ptr_eq(&first.mesh, &piece.mesh) || first.loose && piece.loose)
    }

    fn gap(&self, one: usize, other: usize) -> f32 {
        let pose = |at: usize| self.frames.get(at).map_or(&[][..], |(bones, _)| bones);
        let pairs = pose(one).iter().zip(pose(other));
        let cells = pairs.flat_map(|(a, b)| a.iter().zip(b));
        cells.map(|(a, b)| (a - b) * (a - b)).sum()
    }

    fn at(&self, frame: usize) -> (Vec<Grid>, [f32; 4]) {
        match self.frames.get(frame) {
            Some((bones, tint)) if !bones.is_empty() => (bones.clone(), *tint),
            _ => (vec![HIDDEN; self.first.mesh.parts], self.first.tint),
        }
    }

    fn looped(&self, frame: usize, frames: usize) -> (Vec<Grid>, [f32; 4]) {
        if frames == 1 || frame >= FADE {
            return self.at(frame);
        }
        let part = frame as f32 / FADE as f32;
        let ((late, late_tint), (early, tint)) = (self.at(frames + frame), self.at(frame));
        let bones = late.into_iter().zip(early).map(|(from, to)| {
            if from != HIDDEN && to != HIDDEN {
                between(from, to, part)
            } else if part < 0.5 {
                from
            } else {
                to
            }
        });
        (bones.collect(), between(late_tint, tint, part))
    }

    fn layer(&self, frames: usize, others: &[ActorLayer]) -> ActorLayer {
        let parts = self.first.mesh.parts;
        let (poses, mut tints): (Vec<_>, Vec<_>) = (0..frames)
            .map(|frame| {
                let (bones, tint) = self.looped(frame, frames);
                (bones, tint.map(|part| part.round() as u8))
            })
            .unzip();
        let mut bones: Vec<Bone> = poses.into_iter().flatten().map(rows).collect();
        if bones
            .chunks_exact(parts)
            .all(|pose| *pose == bones[..parts])
        {
            bones.truncate(parts);
        }
        if tints.iter().all(|tint| *tint == tints[0]) {
            tints.truncate(1);
        }
        let known = others.iter().find(|other| *other.bones == *bones);
        let speed = |axis: usize| {
            let step = self.scroll[axis] - self.first.scroll[axis];
            (step - step.round()) * TICKS
        };
        ActorLayer {
            mesh: self.first.mesh.clone(),
            bones: known.map_or_else(|| bones.into(), |other| other.bones.clone()),
            sheet: self.first.sheet,
            finish: self.first.finish,
            tints,
            bright: self.first.bright,
            flat: self.first.flat,
            scroll: [speed(0), speed(1)],
        }
    }
}

fn closing(tracks: &[Track], ends: Range<usize>) -> usize {
    let cost = |end: usize| -> f32 {
        let steps = (0..FADE).step_by(3);
        let gaps = steps.flat_map(|step| tracks.iter().map(move |one| one.gap(end + step, step)));
        gaps.sum()
    };
    let start = ends.start;
    ends.min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
        .unwrap_or(start)
}

impl Zoo {
    pub fn clip(
        &mut self,
        look: &str,
        motion: Motion,
        textures: &BlockTextures,
    ) -> Option<ActorClip> {
        let (look, round) = match look.split_once('/') {
            Some(("spawner", mob)) => (mob, Some(24)),
            Some(("trial_spawner", mob)) => (mob, Some(36)),
            _ => (look, None),
        };
        let (kind, traits) = read_look(look);
        let shoots = traits.contains(&("aggressive", "true"))
            && ["bow", "crossbow"]
                .map(|item| ("mainhand", item))
                .iter()
                .any(|held| traits.contains(held));
        let ends = match (motion, round) {
            (Motion::Still, _) => 1..2,
            (_, Some(round)) => round..round + 1,
            _ if kind == "item" => TURN..TURN + 1,
            (Motion::Idle, _) if shoots => 3 * AIM..3 * AIM + 1,
            (Motion::Walk, _) if shoots => AIM..AIM + 1,
            (Motion::Idle, _) => 150..190,
            (Motion::Walk, _) => 60..100,
        };
        let still = motion == Motion::Still;
        self.tidy();
        let actor = self.meet(look)?;
        let backwards = look.starts_with("ender_dragon");
        let sides = ["Entity.getBbWidth", "Entity.getBbHeight"];
        let sides = sides.map(|side| self.vm.ask(actor.entity, side, &[]));
        let size = sides
            .iter()
            .flatten()
            .fold(1.0, |size, side| side.float().max(size));
        let mut tracks: Vec<Track> = Vec::new();
        for frame in 0..if still { 1 } else { ends.end + FADE } {
            let (moment, stand) = match round {
                Some(round) => {
                    let turn = frame as f32 / round as f32;
                    (moment(Motion::Still, 0), caged(size, turn))
                }
                None if backwards => (moment(motion, frame), turned([0.0, 1.0, 0.0, 0.0])),
                None => (moment(motion, frame), UNIT),
            };
            let (shots, offset) = self.shots(&actor, &moment)?;
            let stand = product(&stand, &moved(offset));
            for shot in shots {
                for mut piece in self.pieces(shot, textures) {
                    for bone in &mut piece.bones {
                        *bone = product(&stand, bone);
                    }
                    let known = tracks
                        .iter_mut()
                        .position(|track| track.frames.len() <= frame && track.takes(&piece));
                    let pose = (piece.bones.clone(), piece.tint);
                    let track = match known {
                        Some(at) => &mut tracks[at],
                        None => {
                            tracks.push(Track {
                                scroll: piece.scroll,
                                first: piece,
                                frames: Vec::new(),
                            });
                            tracks.last_mut()?
                        }
                    };
                    track.frames.resize(frame, (Vec::new(), [0.0; 4]));
                    track.frames.push(pose);
                }
            }
        }
        tracks.sort_by_key(|track| track.first.order);
        let frames = if still { 1 } else { closing(&tracks, ends) };
        let mut layers = Vec::new();
        for track in &tracks {
            layers.push(track.layer(frames, &layers));
        }
        Some(ActorClip::new(layers, frames, frames as f32 / TICKS))
    }

    pub(super) fn tidy(&mut self) {
        if self.vm.load() < self.limit {
            return;
        }
        let stage = &self.vm.stage;
        let mut keep = vec![self.context, self.collector, self.camera];
        let kinds = self.kinds.iter();
        keep.extend(kinds.flat_map(|(_, kind, provider)| [*kind, *provider]));
        keep.extend(self.renderers.values().map(|(renderer, _)| *renderer));
        keep.extend(stage.tools.values().chain(stage.tokens.values()));
        let named = stage.named.iter().map(|(id, (_, key))| (id, key));
        let pairs = named.chain(&stage.holders);
        keep.extend(pairs.flat_map(|(id, value)| [Value::Ref(*id), *value]));
        keep.extend(stage.owners.keys().map(|id| Value::Ref(*id)));
        let alive = self.vm.sweep(keep);
        let lives = |id: &Id| alive[*id as usize];
        let stage = &mut self.vm.stage;
        stage.stacks.retain(|id, _| lives(id));
        stage.shown.retain(|id, _| lives(id));
        stage.consumers.clear();
        stage.worn.clear();
        self.limit = self.vm.load() + ROOM;
    }

    pub(super) fn pieces(&mut self, shot: Shot, textures: &BlockTextures) -> Vec<Piece> {
        let dressed = |look: &Look, path: &str, tint: u32, mesh: &Arc<ActorMesh>, bones| {
            Some(Piece {
                mesh: mesh.clone(),
                sheet: textures.sheet(path)?,
                finish: look.finish,
                bright: look.bright,
                flat: look.flat,
                scroll: look.scroll,
                order: look.order,
                loose: false,
                bones,
                tint: channels(tint),
            })
        };
        let (props, grid) = match shot {
            Shot::Model {
                tree,
                bones,
                look,
                gear,
            } => {
                let mesh = self.vm.mesh_of(tree);
                let skins = if gear {
                    self.gear(&look.sheet)
                } else {
                    vec![(look.sheet.clone(), look.tint)]
                };
                let skins = skins.iter();
                return skins
                    .filter_map(|(path, tint)| dressed(&look, path, *tint, &mesh, bones.clone()))
                    .collect();
            }
            Shot::Shape { mesh, look } => {
                let piece = dressed(&look, &look.sheet, look.tint, &mesh, vec![UNIT]);
                let piece = piece.map(|piece| Piece {
                    loose: true,
                    ..piece
                });
                return piece.into_iter().collect();
            }
            Shot::Block { block, grid } => (self.block(&block, textures), grid),
            Shot::Item { item, place, grid } => (self.item(&item, &place, textures), grid),
        };
        let pieces = props.iter().map(|prop| Piece {
            mesh: prop.mesh.clone(),
            sheet: prop.sheet,
            finish: prop.finish,
            bright: false,
            flat: false,
            scroll: [0.0; 2],
            order: 0,
            loose: false,
            bones: vec![product(&grid, &prop.grid)],
            tint: channels(prop.tint),
        });
        pieces.collect()
    }

    fn gear(&mut self, key: &Arc<str>) -> Sheets {
        if let Some(known) = self.gear.get(key) {
            return known.clone();
        }
        let (layer, asset) = key.split_once('/').unwrap_or((key, ""));
        let read = |folder: &str| {
            let file = format!("assets/minecraft/{folder}equipment/{asset}.json");
            serde_json::from_slice::<serde_json::Value>(&self.vm.file(&file)?).ok()
        };
        let found = match read("").or_else(|| read("models/")) {
            Some(json) => {
                let skins = json["layers"][layer].as_array().into_iter().flatten();
                let skins = skins.filter_map(|skin| {
                    let name = skin["texture"].as_str()?;
                    let name = name.strip_prefix("minecraft:").unwrap_or(name);
                    let tint = match skin.get("dyeable") {
                        Some(dye) => dye["color_when_undyed"].as_i64()? as u32,
                        None => u32::MAX,
                    };
                    let file = format!("textures/entity/equipment/{layer}/{name}.png");
                    Some((file.into(), tint))
                });
                skins.collect()
            }
            None => {
                let material = asset.trim_end_matches("_scute");
                let sheet = 1 + u32::from(layer == "humanoid_leggings");
                let file = |end: &str| -> Arc<str> {
                    format!("textures/models/armor/{material}_layer_{sheet}{end}.png").into()
                };
                let plain = if material == "leather" {
                    LEATHER
                } else {
                    u32::MAX
                };
                vec![(file(""), plain), (file("_overlay"), u32::MAX)]
            }
        };
        self.gear.insert(key.clone(), found.clone());
        found
    }

    fn block(&mut self, block: &Arc<str>, textures: &BlockTextures) -> Arc<[Prop]> {
        let key = (block.clone(), "".into());
        if let Some(known) = self.props.get(&key) {
            return known.clone();
        }
        let props: Arc<[Prop]> = textures.block_props(block).into();
        self.props.insert(key, props.clone());
        props
    }

    fn item(&mut self, item: &Arc<str>, place: &Arc<str>, textures: &BlockTextures) -> Arc<[Prop]> {
        let key = (item.clone(), place.clone());
        if let Some(known) = self.props.get(&key) {
            return known.clone();
        }
        let (mut props, tools) = textures.item_props(item, place);
        for (tool, grid) in tools {
            props.extend(self.tool(&tool, grid, textures));
        }
        let props: Arc<[Prop]> = props.into();
        let twin = self.props.values().find(|known| **known == props);
        let props = twin
            .filter(|_| item.contains('@'))
            .cloned()
            .unwrap_or(props);
        self.props.insert(key, props.clone());
        props
    }

    fn tool(&mut self, tool: &str, grid: Grid, textures: &BlockTextures) -> Option<Prop> {
        let (layer, files) = match tool {
            "shield" => (
                "ModelLayers.SHIELD",
                ["shield/shield_base_nopattern", "shield_base_nopattern"],
            ),
            "trident" => ("ModelLayers.TRIDENT", ["trident/trident", "trident"]),
            _ => return None,
        };
        let mut sheets = files.iter();
        let sheet =
            sheets.find_map(|file| textures.sheet(&format!("textures/entity/{file}.png")))?;
        let layer = self.vm.fixed(layer);
        let models = self
            .vm
            .fetch(self.context, "EntityRendererProvider$Context.modelSet");
        let root = self
            .vm
            .ask(models, "EntityModelSet.bakeLayer", &[layer])
            .ok()?;
        let look = Look {
            sheet: "".into(),
            finish: ActorFinish::Cutout,
            tint: u32::MAX,
            bright: false,
            flat: false,
            scroll: [0.0; 2],
            order: 0,
        };
        self.vm.shoot(root, &sized([1.0, -1.0, -1.0]), look);
        let shot = self.vm.stage.shots.pop();
        let Some(Shot::Model { tree, bones, .. }) = shot else {
            return None;
        };
        let mut mesh = (*self.vm.mesh_of(tree)).clone();
        for face in &mut mesh.faces {
            let bone = &bones[usize::from(face.part)];
            face.corners = face.corners.map(|corner| place(bone, corner));
            face.part = 0;
        }
        mesh.parts = 1;
        Some(Prop {
            mesh: Arc::new(mesh),
            grid,
            sheet,
            finish: ActorFinish::Cutout,
            tint: u32::MAX,
        })
    }
}

pub(crate) fn banner(look: &str, textures: &BlockTextures) -> Option<ActorClip> {
    const WAVE: usize = 25;
    let mut words = look.split('/');
    let wall = match words.next()? {
        "wall_banner" => true,
        "banner" => false,
        _ => return None,
    };
    let dye = |name: &str| {
        let at = super::dress::DYES.iter().position(|dye| *dye == name)?;
        let [red, green, blue] = DYE_COLORS[at];
        Some([red, green, blue, 255])
    };
    let base = dye(words.next()?)?;
    let sheet = |files: &[&str]| {
        let mut files = files.iter();
        files.find_map(|file| textures.sheet(&format!("textures/entity/{file}.png")))
    };
    let solid = |uv, low, size| ActorBox {
        part: 0,
        uv,
        low,
        size,
        grow: 0.0,
        mirror: false,
    };
    let mesh = |boxes: &[ActorBox]| {
        let faces = boxes.iter().flat_map(|one| one.faces([64.0; 2]));
        Arc::new(ActorMesh {
            parts: 1,
            faces: faces.collect(),
        })
    };
    let size = sized([2.0 / 3.0, -2.0 / 3.0, -2.0 / 3.0]);
    let (frame, top) = if wall {
        let bar = solid([0.0, 42.0], [-10.0, -20.5, 9.5], [20.0, 2.0, 2.0]);
        (mesh(&[bar]), [0.0, -20.5, 10.5])
    } else {
        let bar = solid([0.0, 42.0], [-10.0, -44.0, -1.0], [20.0, 2.0, 2.0]);
        let pole = solid([44.0, 0.0], [-1.0, -42.0, -1.0], [2.0, 42.0, 2.0]);
        (mesh(&[pole, bar]), [0.0, -44.0, 0.0])
    };
    let flag = mesh(&[solid([0.0; 2], [-10.0, 0.0, -2.0], [20.0, 40.0, 1.0])]);
    let hang = product(&size, &moved(top.map(|part| part / 16.0)));
    let wave = (0..WAVE).map(|step| {
        let lean = (-0.0125 + 0.01 * (TAU * step as f32 / WAVE as f32).cos()) * PI;
        let (sin, cos) = (lean * 0.5).sin_cos();
        rows(product(&hang, &turned([sin, 0.0, 0.0, cos])))
    });
    let wave: Arc<[Bone]> = wave.collect();
    let layer = |mesh: &Arc<ActorMesh>, bones: Arc<[Bone]>, sheet, finish, tint| ActorLayer {
        mesh: mesh.clone(),
        bones,
        sheet,
        finish,
        tints: vec![tint],
        bright: false,
        flat: false,
        scroll: [0.0; 2],
    };
    let wood = sheet(&["banner/banner_base", "banner_base"])?;
    let white = [255; 4];
    let still: Arc<[Bone]> = [rows(size)].into();
    let mut layers = vec![
        layer(&frame, still, wood, ActorFinish::Cutout, white),
        layer(&flag, wave.clone(), wood, ActorFinish::Cutout, white),
    ];
    let cloth = std::iter::once(("base", base));
    let patterns = words.filter_map(|word| {
        let (name, color) = word.split_once(':')?;
        Some((name, dye(color)?))
    });
    for (name, tint) in cloth.chain(patterns) {
        if let Some(sheet) = sheet(&[&format!("banner/{name}")]) {
            layers.push(layer(&flag, wave.clone(), sheet, ActorFinish::Blend, tint));
        }
    }
    Some(ActorClip::new(layers, WAVE, 5.0))
}
