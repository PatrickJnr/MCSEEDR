use super::*;

#[derive(Clone, Copy)]
struct Pose {
    matrix: Matrix,
    shift: [f64; 3],
}

impl Pose {
    const BLOCK: Self = Self {
        matrix: IDENTITY,
        shift: [0.0; 3],
    };

    fn moved(mut self, x: f64, y: f64, z: f64) -> Self {
        let by = transform(&self.matrix, [x, y, z]);
        self.shift = std::array::from_fn(|axis| self.shift[axis] + by[axis]);
        self
    }

    fn turned(mut self, x: f64, y: f64, z: f64) -> Self {
        self.matrix = multiply(self.matrix, rotation_matrix([x, y, z]));
        self
    }

    fn scaled(mut self, x: f64, y: f64, z: f64) -> Self {
        self.matrix = self.matrix.map(|row| [row[0] * x, row[1] * y, row[2] * z]);
        self
    }

    fn centred_turn(self, yaw: f64) -> Self {
        self.moved(8.0, 8.0, 8.0)
            .turned(0.0, yaw, 0.0)
            .moved(-8.0, -8.0, -8.0)
    }
}

struct Cuboid {
    pose: Pose,
    from: [f64; 3],
    size: [f64; 3],
    offset: [f64; 2],
    grow: f64,
    mirror: bool,
    front_only: bool,
}

fn cuboid(pose: Pose, from: [f64; 3], size: [f64; 3], offset: [f64; 2]) -> Cuboid {
    Cuboid {
        pose,
        from,
        size,
        offset,
        grow: 0.0,
        mirror: false,
        front_only: false,
    }
}

struct Piece {
    textures: Vec<String>,
    sheet: [f64; 2],
    cuboids: Vec<Cuboid>,
}

fn piece(textures: &[&str], sheet: [f64; 2], cuboids: Vec<Cuboid>) -> Piece {
    Piece {
        textures: textures
            .iter()
            .map(|name| format!("entity/{name}"))
            .collect(),
        sheet,
        cuboids,
    }
}

fn yaw_of(facing: &str) -> f64 {
    match facing {
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        _ => 0.0,
    }
}

fn chest(block: &str, props: &HashMap<&str, &str>, yaw: f64) -> Vec<Piece> {
    let base = match block.strip_prefix("waxed_").unwrap_or(block) {
        "ender_chest" => "ender",
        "trapped_chest" => "trapped",
        "copper_chest" => "copper",
        "exposed_copper_chest" => "copper_exposed",
        "weathered_copper_chest" => "copper_weathered",
        "oxidized_copper_chest" => "copper_oxidized",
        _ => "normal",
    };
    let (suffix, left, width, lock, lock_width) = match props.get("type").copied() {
        Some("left") => ("_left", 0.0, 15.0, 0.0, 1.0),
        Some("right") => ("_right", 1.0, 15.0, 15.0, 1.0),
        _ => ("", 1.0, 14.0, 7.0, 2.0),
    };
    let pose = Pose::BLOCK.centred_turn(-yaw);
    vec![piece(
        &[&format!("chest/{base}{suffix}")],
        [64.0, 64.0],
        vec![
            cuboid(pose, [left, 0.0, 1.0], [width, 10.0, 14.0], [0.0, 19.0]),
            cuboid(pose, [left, 9.0, 1.0], [width, 5.0, 14.0], [0.0, 0.0]),
            cuboid(pose, [lock, 7.0, 15.0], [lock_width, 4.0, 1.0], [0.0, 0.0]),
        ],
    )]
}

fn shulker_box(block: &str, facing: &str) -> Vec<Piece> {
    let turn = match facing {
        "down" => (180.0, 0.0),
        "north" => (90.0, 180.0),
        "south" => (90.0, 0.0),
        "west" => (90.0, 90.0),
        "east" => (90.0, -90.0),
        _ => (0.0, 0.0),
    };
    let pose = Pose::BLOCK
        .moved(8.0, 8.0, 8.0)
        .turned(turn.0, 0.0, 0.0)
        .turned(0.0, 0.0, turn.1)
        .scaled(1.0, -1.0, -1.0)
        .moved(0.0, 8.0, 0.0);
    let name = match block.strip_suffix("_shulker_box") {
        Some(color) => format!("shulker/shulker_{color}"),
        None => "shulker/shulker".to_string(),
    };
    vec![piece(
        &[&name],
        [64.0, 64.0],
        vec![
            cuboid(pose, [-8.0, -16.0, -8.0], [16.0, 12.0, 16.0], [0.0, 0.0]),
            cuboid(pose, [-8.0, -8.0, -8.0], [16.0, 8.0, 16.0], [0.0, 28.0]),
        ],
    )]
}

fn bed(color: &str, head: bool, yaw: f64) -> Vec<Piece> {
    let pose = Pose::BLOCK
        .moved(0.0, 9.0, 0.0)
        .turned(90.0, 0.0, 0.0)
        .moved(8.0, 8.0, 8.0)
        .turned(0.0, 0.0, 180.0 + yaw)
        .moved(-8.0, -8.0, -8.0);
    let leg = |turn: f64, from: [f64; 3], v: f64| {
        cuboid(pose.turned(90.0, 0.0, turn), from, [3.0; 3], [50.0, v])
    };
    let cuboids = if head {
        vec![
            cuboid(pose, [0.0; 3], [16.0, 16.0, 6.0], [0.0, 0.0]),
            leg(90.0, [0.0, 6.0, 0.0], 6.0),
            leg(180.0, [-16.0, 6.0, 0.0], 18.0),
        ]
    } else {
        vec![
            cuboid(pose, [0.0; 3], [16.0, 16.0, 6.0], [0.0, 22.0]),
            leg(0.0, [0.0, 6.0, -16.0], 0.0),
            leg(270.0, [-16.0, 6.0, -16.0], 12.0),
        ]
    };
    vec![piece(&[&format!("bed/{color}")], [64.0, 64.0], cuboids)]
}

fn sign(wood: &str, wall: bool, turn: f64) -> Vec<Piece> {
    let mut pose = Pose::BLOCK.moved(8.0, 8.0, 8.0).turned(0.0, -turn, 0.0);
    if wall {
        pose = pose.moved(0.0, -5.0, -7.0);
    }
    let pose = pose.scaled(2.0 / 3.0, -2.0 / 3.0, -2.0 / 3.0);
    let mut cuboids = vec![cuboid(
        pose,
        [-12.0, -14.0, -1.0],
        [24.0, 12.0, 2.0],
        [0.0, 0.0],
    )];
    if !wall {
        cuboids.push(cuboid(
            pose,
            [-1.0, -2.0, -1.0],
            [2.0, 14.0, 2.0],
            [0.0, 14.0],
        ));
    }
    vec![piece(&[&format!("signs/{wood}")], [64.0, 32.0], cuboids)]
}

fn hanging_sign(wood: &str, wall: bool, attached: bool, turn: f64) -> Vec<Piece> {
    let pose = Pose::BLOCK
        .moved(8.0, 15.0, 8.0)
        .turned(0.0, -turn, 0.0)
        .moved(0.0, -5.0, 0.0)
        .scaled(1.0, -1.0, -1.0);
    let mut cuboids = vec![cuboid(
        pose,
        [-7.0, 0.0, -1.0],
        [14.0, 10.0, 2.0],
        [0.0, 12.0],
    )];
    if wall {
        cuboids.push(cuboid(
            pose,
            [-8.0, -6.0, -2.0],
            [16.0, 2.0, 4.0],
            [0.0, 0.0],
        ));
    }
    if attached {
        cuboids.push(cuboid(
            pose,
            [-6.0, -6.0, 0.0],
            [12.0, 6.0, 0.0],
            [14.0, 6.0],
        ));
    } else {
        for (side, angle, u) in [
            (-5.0, -45.0, 0.0),
            (-5.0, 45.0, 6.0),
            (5.0, -45.0, 0.0),
            (5.0, 45.0, 6.0),
        ] {
            cuboids.push(cuboid(
                pose.moved(side, -6.0, 0.0).turned(0.0, angle, 0.0),
                [-1.5, 0.0, 0.0],
                [3.0, 6.0, 0.0],
                [u, 6.0],
            ));
        }
    }
    vec![piece(
        &[&format!("signs/hanging/{wood}")],
        [64.0, 32.0],
        cuboids,
    )]
}

fn skull(kind: &str, pose: Pose) -> Vec<Piece> {
    let head = cuboid(pose, [-4.0, -8.0, -4.0], [8.0; 3], [0.0, 0.0]);
    let hat = Cuboid {
        grow: 0.25,
        ..cuboid(pose, [-4.0, -8.0, -4.0], [8.0; 3], [32.0, 0.0])
    };
    let mob = [64.0, 32.0];
    let humanoid = [64.0, 64.0];
    match kind {
        "skeleton" => vec![piece(&["skeleton/skeleton"], mob, vec![head])],
        "wither_skeleton" => vec![piece(&["skeleton/wither_skeleton"], mob, vec![head])],
        "creeper" => vec![piece(&["creeper/creeper"], mob, vec![head])],
        "zombie" => vec![piece(&["zombie/zombie"], humanoid, vec![head, hat])],
        "piglin" => {
            let ear = |side: f64, u: f64| {
                cuboid(
                    pose.moved(4.5 * side, -6.0, 0.0)
                        .turned(0.0, 0.0, -30.0 * side),
                    [side.min(0.0), 0.0, -2.0],
                    [1.0, 5.0, 4.0],
                    [u, 6.0],
                )
            };
            vec![piece(
                &["piglin/piglin"],
                humanoid,
                vec![
                    cuboid(pose, [-5.0, -8.0, -4.0], [10.0, 8.0, 8.0], [0.0, 0.0]),
                    cuboid(pose, [-2.0, -4.0, -5.0], [4.0, 4.0, 1.0], [31.0, 1.0]),
                    cuboid(pose, [2.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2.0, 4.0]),
                    cuboid(pose, [-3.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2.0, 0.0]),
                    ear(1.0, 51.0),
                    ear(-1.0, 39.0),
                ],
            )]
        }
        "dragon" => {
            let pose = pose.moved(0.0, -7.986666, 0.0).scaled(0.75, 0.75, 0.75);
            let mirrored = |from, size, offset| Cuboid {
                mirror: true,
                ..cuboid(pose, from, size, offset)
            };
            vec![piece(
                &["enderdragon/dragon"],
                [256.0, 256.0],
                vec![
                    cuboid(pose, [-6.0, -1.0, -24.0], [12.0, 5.0, 16.0], [176.0, 44.0]),
                    cuboid(pose, [-8.0, -8.0, -10.0], [16.0; 3], [112.0, 30.0]),
                    mirrored([-5.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0.0, 0.0]),
                    mirrored([-5.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112.0, 0.0]),
                    cuboid(pose, [3.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0.0, 0.0]),
                    cuboid(pose, [3.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112.0, 0.0]),
                    cuboid(
                        pose.moved(0.0, 4.0, -8.0)
                            .turned(0.2f64.to_degrees(), 0.0, 0.0),
                        [-6.0, 0.0, -16.0],
                        [12.0, 4.0, 16.0],
                        [176.0, 65.0],
                    ),
                ],
            )]
        }
        _ => vec![piece(
            &["player/wide/steve", "steve"],
            humanoid,
            vec![head, hat],
        )],
    }
}

fn decorated_pot(yaw: f64) -> Vec<Piece> {
    let pose = Pose::BLOCK.centred_turn(180.0 - yaw);
    let neck = pose.moved(0.0, 37.0, 16.0).turned(180.0, 0.0, 0.0);
    let lid = |y: f64| {
        cuboid(
            pose.moved(1.0, y, 1.0),
            [0.0; 3],
            [14.0, 0.0, 14.0],
            [-14.0, 13.0],
        )
    };
    let side = |x: f64, z: f64, turn: [f64; 3]| Cuboid {
        front_only: true,
        ..cuboid(
            pose.moved(x, 16.0, z).turned(turn[0], turn[1], turn[2]),
            [0.0; 3],
            [14.0, 16.0, 0.0],
            [1.0, 0.0],
        )
    };
    vec![
        piece(
            &["decorated_pot/decorated_pot_base"],
            [32.0, 32.0],
            vec![
                Cuboid {
                    grow: -0.1,
                    ..cuboid(neck, [4.0, 17.0, 4.0], [8.0, 3.0, 8.0], [0.0, 0.0])
                },
                Cuboid {
                    grow: 0.2,
                    ..cuboid(neck, [5.0, 20.0, 5.0], [6.0, 1.0, 6.0], [0.0, 5.0])
                },
                lid(16.0),
                lid(0.0),
            ],
        ),
        piece(
            &["decorated_pot/decorated_pot_side"],
            [16.0, 16.0],
            vec![
                side(15.0, 1.0, [0.0, 0.0, 180.0]),
                side(1.0, 1.0, [0.0, -90.0, 180.0]),
                side(15.0, 15.0, [0.0, 90.0, 180.0]),
                side(1.0, 15.0, [180.0, 0.0, 0.0]),
            ],
        ),
    ]
}

fn golem_statue(block: &str, pose: Pose) -> Vec<Piece> {
    let name = block
        .strip_prefix("waxed_")
        .unwrap_or(block)
        .trim_end_matches("_statue");
    let age = name.trim_end_matches("copper_golem").trim_end_matches('_');
    let textures = if age.is_empty() {
        vec!["copper_golem/copper_golem".to_string()]
    } else {
        vec![
            format!("copper_golem/copper_golem_{age}"),
            format!("copper_golem/{age}_copper_golem"),
        ]
    };
    let grown = |grow: f64, from, size, offset| Cuboid {
        grow,
        ..cuboid(pose.moved(0.0, -11.0, 0.0), from, size, offset)
    };
    vec![piece(
        &textures.iter().map(String::as_str).collect::<Vec<_>>(),
        [64.0, 64.0],
        vec![
            cuboid(
                pose.moved(0.0, -5.0, 0.0),
                [-4.0, -6.0, -3.0],
                [8.0, 6.0, 6.0],
                [0.0, 15.0],
            ),
            grown(0.015, [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], [0.0, 0.0]),
            grown(0.0, [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0], [56.0, 0.0]),
            grown(-0.015, [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0], [37.0, 8.0]),
            grown(-0.015, [-2.0, -13.0, -2.0], [4.0; 3], [37.0, 0.0]),
            cuboid(
                pose.moved(-4.0, -11.0, 0.0),
                [-3.0, -1.0, -2.0],
                [3.0, 10.0, 4.0],
                [36.0, 16.0],
            ),
            cuboid(
                pose.moved(4.0, -11.0, 0.0),
                [0.0, -1.0, -2.0],
                [3.0, 10.0, 4.0],
                [50.0, 16.0],
            ),
            cuboid(
                pose.moved(0.0, -5.0, 0.0),
                [-4.0, 0.0, -2.0],
                [4.0, 5.0, 4.0],
                [0.0, 27.0],
            ),
            cuboid(
                pose.moved(0.0, -5.0, 0.0),
                [0.0, 0.0, -2.0],
                [4.0, 5.0, 4.0],
                [16.0, 27.0],
            ),
        ],
    )]
}

fn pieces(block: &str, props: &HashMap<&str, &str>) -> Vec<Piece> {
    let facing = props.get("facing").copied().unwrap_or("south");
    let yaw = yaw_of(facing);
    let turn = props
        .get("rotation")
        .and_then(|step| step.parse::<f64>().ok())
        .map_or(yaw, |step| step * 22.5);
    let standing = Pose::BLOCK.moved(8.0, 0.0, 8.0);
    if block.ends_with("chest") {
        return chest(block, props, yaw);
    }
    if block.ends_with("shulker_box") {
        return shulker_box(block, props.get("facing").copied().unwrap_or("up"));
    }
    if let Some(color) = block.strip_suffix("_bed") {
        return bed(color, props.get("part") == Some(&"head"), yaw);
    }
    if let Some(wood) = block.strip_suffix("_wall_hanging_sign") {
        return hanging_sign(wood, true, false, yaw);
    }
    if let Some(wood) = block.strip_suffix("_hanging_sign") {
        return hanging_sign(wood, false, props.get("attached") == Some(&"true"), turn);
    }
    if let Some(wood) = block.strip_suffix("_wall_sign") {
        return sign(wood, true, yaw);
    }
    if let Some(wood) = block.strip_suffix("_sign") {
        return sign(wood, false, turn);
    }
    if block.ends_with("copper_golem_statue") {
        let pose = standing
            .turned(0.0, -(yaw + 180.0), 0.0)
            .scaled(-1.0, -1.0, 1.0);
        return golem_statue(block, pose);
    }
    if block.ends_with("_skull") || block.ends_with("_head") && !block.starts_with("piston") {
        let name = block.trim_end_matches("_skull").trim_end_matches("_head");
        let pose = match name.strip_suffix("_wall") {
            Some(_) => {
                let (dx, dz) = match facing {
                    "west" => (-1.0, 0.0),
                    "east" => (1.0, 0.0),
                    "north" => (0.0, -1.0),
                    _ => (0.0, 1.0),
                };
                standing
                    .moved(-4.0 * dx, 4.0, -4.0 * dz)
                    .turned(0.0, -(yaw + 180.0), 0.0)
            }
            None => standing.turned(0.0, -turn, 0.0),
        };
        return skull(name.trim_end_matches("_wall"), pose.scaled(-1.0, -1.0, 1.0));
    }
    match block {
        "decorated_pot" => decorated_pot(yaw),
        "conduit" => vec![piece(
            &["conduit/base"],
            [32.0, 16.0],
            vec![cuboid(
                Pose::BLOCK.moved(8.0, 8.0, 8.0),
                [-3.0; 3],
                [6.0; 3],
                [0.0, 0.0],
            )],
        )],
        "bell" => vec![piece(
            &["bell/bell_body"],
            [32.0, 32.0],
            vec![
                cuboid(Pose::BLOCK, [5.0, 6.0, 5.0], [6.0, 7.0, 6.0], [0.0, 0.0]),
                cuboid(Pose::BLOCK, [4.0; 3], [8.0, 2.0, 8.0], [0.0, 13.0]),
            ],
        )],
        _ => Vec::new(),
    }
}

pub(super) fn block_entity_textures(block: &str) -> Vec<String> {
    ["single", "left", "right"]
        .iter()
        .flat_map(|kind| pieces(block, &HashMap::from([("type", *kind)])))
        .flat_map(|piece| piece.textures)
        .collect()
}

fn entity_shade(normal: [f64; 3]) -> f32 {
    let length = (0.2f64 * 0.2 + 1.0 + 0.7 * 0.7).sqrt();
    let facing = |light: [f64; 3]| {
        (0..3)
            .map(|axis| normal[axis] * light[axis] / length)
            .sum::<f64>()
            .max(0.0)
    };
    let lit = facing([0.2, 1.0, -0.7]) + facing([-0.2, 1.0, 0.7]);
    (0.4 + 0.6 * lit).min(1.0) as f32
}

fn push_cuboid(cuboid: &Cuboid, sprite: Sprite, sheet: [f64; 2], quads: &mut Vec<ModelQuad>) {
    let [w, h, d] = cuboid.size;
    let [u, v] = cuboid.offset;
    let [mut x1, y1, z1] = cuboid.from.map(|value| value - cuboid.grow);
    let mut x2 = cuboid.from[0] + w + cuboid.grow;
    let y2 = cuboid.from[1] + h + cuboid.grow;
    let z2 = cuboid.from[2] + d + cuboid.grow;
    if cuboid.mirror {
        std::mem::swap(&mut x1, &mut x2);
    }
    let faces = [
        (
            [[x2, y1, z1], [x1, y1, z1], [x1, y2, z1], [x2, y2, z1]],
            [u + d, v + d, u + d + w, v + d + h],
        ),
        (
            [[x2, y1, z2], [x1, y1, z2], [x1, y1, z1], [x2, y1, z1]],
            [u + d, v, u + d + w, v + d],
        ),
        (
            [[x2, y2, z1], [x1, y2, z1], [x1, y2, z2], [x2, y2, z2]],
            [u + d + w, v + d, u + d + w + w, v],
        ),
        (
            [[x1, y1, z1], [x1, y1, z2], [x1, y2, z2], [x1, y2, z1]],
            [u, v + d, u + d, v + d + h],
        ),
        (
            [[x2, y1, z2], [x2, y1, z1], [x2, y2, z1], [x2, y2, z2]],
            [u + d + w, v + d, u + d + w + d, v + d + h],
        ),
        (
            [[x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2]],
            [u + d + w + d, v + d, u + d + w + d + w, v + d + h],
        ),
    ];
    let count = if cuboid.front_only { 1 } else { faces.len() };
    for (corners, [u1, v1, u2, v2]) in faces.into_iter().take(count) {
        let mut points = corners.map(|corner| {
            let point = transform(&cuboid.pose.matrix, corner);
            std::array::from_fn(|axis| (point[axis] + cuboid.pose.shift[axis]) / 16.0)
        });
        let mut uv = [[u2, v1], [u1, v1], [u1, v2], [u2, v2]].map(|[u, v]| {
            [
                (u / sheet[0] * f64::from(sprite.size[0]) / 16.0) as f32,
                (v / sheet[1] * f64::from(sprite.size[1]) / 16.0) as f32,
            ]
        });
        if cuboid.mirror {
            points.reverse();
            uv.reverse();
        }
        let normal = quad_normal(&points);
        if normal == [0.0; 3] {
            continue;
        }
        quads.push(ModelQuad {
            corners: points.map(|point| point.map(|value| value as f32)),
            tile: sprite.tile,
            uv,
            shade: entity_shade(normal),
            dir: nearest_face(normal),
            ..ModelQuad::default()
        });
    }
}

pub(super) fn append_block_entity(
    block: &str,
    props: &HashMap<&str, &str>,
    sprites: &HashMap<String, Sprite>,
    model: &mut BlockModel,
) {
    if !model.quads.is_empty() && block != "bell" {
        return;
    }
    let mut quads = Vec::new();
    for piece in pieces(block, props) {
        let sprite = piece.textures.iter().find_map(|name| sprites.get(name));
        let Some(sprite) = sprite else {
            continue;
        };
        for cuboid in &piece.cuboids {
            push_cuboid(cuboid, *sprite, piece.sheet, &mut quads);
        }
    }
    if quads.is_empty() {
        return;
    }
    if model.quads.is_empty() {
        model.ambient_occlusion = false;
    }
    if !model.parts.is_empty() {
        model.parts.push(vec![(1, quads.clone())]);
    }
    model.quads.extend(quads);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(block: &str, props: &[(&str, &str)]) -> [[f32; 3]; 2] {
        let props: HashMap<&str, &str> = props.iter().copied().collect();
        let sprites = block_entity_textures(block)
            .into_iter()
            .map(|name| {
                (
                    name,
                    Sprite {
                        tile: 1,
                        size: [64, 64],
                    },
                )
            })
            .collect();
        let mut model = BlockModel::default();
        append_block_entity(block, &props, &sprites, &mut model);
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        for corner in model.quads.iter().flat_map(|quad| quad.corners) {
            for axis in 0..3 {
                low[axis] = low[axis].min(corner[axis]);
                high[axis] = high[axis].max(corner[axis]);
            }
        }
        [low, high].map(|corner| corner.map(|value| (value * 1600.0).round() / 100.0))
    }

    #[test]
    fn block_entities_sit_where_vanilla_draws_them() {
        assert_eq!(
            bounds("chest", &[("facing", "north")]),
            [[1.0, 0.0, 0.0], [15.0, 14.0, 15.0]]
        );
        assert_eq!(
            bounds("chest", &[("facing", "east"), ("type", "left")]),
            [[1.0, 0.0, 1.0], [16.0, 14.0, 16.0]]
        );
        assert_eq!(
            bounds("red_shulker_box", &[("facing", "east")]),
            [[0.0; 3], [16.0; 3]]
        );
        assert_eq!(
            bounds("red_bed", &[("facing", "north"), ("part", "head")]),
            [[0.0; 3], [16.0, 9.0, 16.0]]
        );
        assert_eq!(
            bounds("oak_wall_sign", &[("facing", "south")]),
            [[0.0, 4.33, 0.33], [16.0, 12.33, 1.67]]
        );
        assert_eq!(
            bounds("skeleton_wall_skull", &[("facing", "south")]),
            [[4.0, 4.0, 0.0], [12.0, 12.0, 8.0]]
        );
        assert_eq!(
            bounds("decorated_pot", &[("facing", "north")]),
            [[1.0, 0.0, 1.0], [15.0, 19.9, 15.0]]
        );
    }
}
