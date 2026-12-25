use super::{Look, Shot};
use crate::jvm::space::{Grid, moved, product, turned};
use crate::jvm::{Id, Value, Vm};
use mcseedr_core::{ActorFace, ActorMesh};
use std::ops::Range;
use std::sync::Arc;

pub(super) const HIDDEN: Grid = [0.0; 16];

type Corners = ([[f32; 3]; 4], [[f32; 2]; 4]);

pub(super) struct Tree {
    parts: Vec<Limb>,
    rest: Vec<Vec<Value>>,
    mesh: Option<Arc<ActorMesh>>,
}

struct Limb {
    id: Id,
    end: usize,
    parent: Option<usize>,
}

struct Joint {
    grid: Grid,
    visible: bool,
    cubes: Value,
    skipped: bool,
}

fn bent(angles: [f32; 3]) -> Grid {
    let half = angles.map(|angle| (angle * 0.5).sin_cos());
    let [(sx, cx), (sy, cy), (sz, cz)] = half;
    turned([
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    ])
}

impl Vm {
    fn joint(&self, part: Value) -> Option<Joint> {
        let mut numbers = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let (mut count, mut flags, mut lists) = (0, 0, 0);
        let (mut visible, mut skipped, mut cubes) = (true, false, Value::NULL);
        for (kind, value) in self.fields(part) {
            match kind {
                b'F' if count < 9 => {
                    numbers[count] = value.float();
                    count += 1;
                }
                b'Z' => {
                    match flags {
                        0 => visible = value.int() != 0,
                        1 => skipped = value.int() != 0,
                        _ => {}
                    }
                    flags += 1;
                }
                b'L' => {
                    if lists == 0 {
                        cubes = value;
                    }
                    lists += 1;
                }
                _ => {}
            }
        }
        let [x, y, z, rx, ry, rz, sx, sy, sz] = numbers;
        let mut grid = product(
            &moved([x, y, z].map(|part| part / 16.0)),
            &bent([rx, ry, rz]),
        );
        for (axis, by) in [sx, sy, sz].into_iter().enumerate() {
            for cell in &mut grid[axis * 4..axis * 4 + 3] {
                *cell *= by;
            }
        }
        (count >= 6).then_some(Joint {
            grid,
            visible,
            cubes,
            skipped,
        })
    }

    fn limbs(&self, part: Value) -> Vec<Value> {
        let maps = self
            .fields(part)
            .into_iter()
            .map(|(_, value)| self.entries(value));
        let children = maps.max_by_key(|entries| entries.len()).unwrap_or_default();
        children.into_iter().map(|(_, child)| child).collect()
    }

    pub(super) fn plant(&mut self, root: Value) {
        let tree = self.stage.trees.len();
        let mut parts: Vec<Limb> = Vec::new();
        let mut queue = vec![(root, None)];
        while let Some((part, parent)) = queue.pop() {
            let at = parts.len();
            parts.push(Limb {
                id: part.id(),
                end: at + 1,
                parent,
            });
            self.stage.owners.insert(part.id(), (tree, at));
            let children = self.limbs(part);
            queue.extend(children.into_iter().rev().map(|child| (child, Some(at))));
        }
        for at in (0..parts.len()).rev() {
            if let Some(parent) = parts[at].parent {
                parts[parent].end = parts[parent].end.max(parts[at].end);
            }
        }
        self.stage.trees.push(Tree {
            parts,
            rest: Vec::new(),
            mesh: None,
        });
    }

    pub(super) fn note_rest(&mut self, trees: Range<usize>) {
        for tree in trees {
            let parts = self.stage.trees[tree].parts.iter();
            let ids: Vec<Id> = parts.map(|limb| limb.id).collect();
            let rest = ids.into_iter().map(|id| {
                let slots = self.slots(Value::Ref(id));
                slots.map(|slots| slots.clone()).unwrap_or_default()
            });
            self.stage.trees[tree].rest = rest.collect();
        }
    }

    pub(super) fn relax(&mut self, trees: Range<usize>) {
        for tree in trees {
            let rest = std::mem::take(&mut self.stage.trees[tree].rest);
            for (at, known) in rest.iter().enumerate() {
                let id = self.stage.trees[tree].parts[at].id;
                if let Some(slots) = self.slots(Value::Ref(id)) {
                    slots.clone_from(known);
                }
            }
            self.stage.trees[tree].rest = rest;
        }
    }

    fn corners(&self, polygon: Value) -> Option<Corners> {
        let mut found = None;
        for (_, value) in self.fields(polygon) {
            let list = self.list(value);
            if list.len() == 4 {
                found = Some(list.to_vec());
            }
        }
        let mut corners = [[0.0; 3]; 4];
        let mut uv = [[0.0; 2]; 4];
        for (at, corner) in found?.into_iter().enumerate() {
            let mut numbers = Vec::with_capacity(5);
            for (kind, value) in self.fields(corner) {
                match kind {
                    b'F' => numbers.push(value.float()),
                    _ => numbers.extend(self.numbers(&[value])),
                }
            }
            let [x, y, z, u, v] = numbers[..] else {
                return None;
            };
            corners[at] = [x, y, z].map(|part| part / 16.0);
            uv[at] = [u, v];
        }
        Some((corners, uv))
    }

    pub(super) fn mesh_of(&mut self, tree: usize) -> Arc<ActorMesh> {
        if let Some(mesh) = &self.stage.trees[tree].mesh {
            return mesh.clone();
        }
        let ids: Vec<Id> = self.stage.trees[tree]
            .parts
            .iter()
            .map(|limb| limb.id)
            .collect();
        let mut faces = Vec::new();
        for (part, id) in ids.iter().enumerate() {
            let Some(joint) = self.joint(Value::Ref(*id)) else {
                continue;
            };
            for cube in self.list(joint.cubes) {
                let polygons = self.fields(*cube);
                let polygons = polygons.iter().find(|(kind, _)| *kind == b'[');
                for polygon in polygons.map_or(&[][..], |(_, list)| self.list(*list)) {
                    if let Some((corners, uv)) = self.corners(*polygon) {
                        faces.push(ActorFace {
                            part: part as u16,
                            corners,
                            uv,
                        });
                    }
                }
            }
        }
        let mesh = Arc::new(ActorMesh {
            parts: ids.len(),
            faces,
        });
        self.stage.trees[tree].mesh = Some(mesh.clone());
        mesh
    }

    pub(super) fn shoot(&mut self, part: Value, grid: &Grid, look: Look) {
        let Some((tree, start)) = self.stage.owners.get(&part.id()).copied() else {
            return;
        };
        let (end, count) = {
            let parts = &self.stage.trees[tree].parts;
            (parts[start].end, parts.len())
        };
        let mut whole = vec![HIDDEN; count];
        let mut bones = vec![HIDDEN; count];
        for at in start..end {
            let limb = &self.stage.trees[tree].parts[at];
            let (id, parent) = (limb.id, limb.parent);
            let above = match parent {
                Some(parent) if at > start => whole[parent],
                _ => *grid,
            };
            let Some(joint) = self.joint(Value::Ref(id)) else {
                continue;
            };
            if joint.visible && above != HIDDEN {
                whole[at] = product(&above, &joint.grid);
                if !joint.skipped {
                    bones[at] = whole[at];
                }
            }
        }
        if let Some(Shot::Model {
            tree: last,
            bones: known,
            look: same,
            ..
        }) = self.stage.shots.last_mut()
            && *last == tree
            && *same == look
            && known[start..end].iter().all(|bone| *bone == HIDDEN)
        {
            known[start..end].copy_from_slice(&bones[start..end]);
            return;
        }
        self.stage.shots.push(Shot::Model {
            tree,
            bones,
            look,
            gear: false,
        });
    }
}
