use crate::entity_model::TexturedPart;
use mcseedr_core::{ENTITY_FLAG_WALKING, SimpleEntity};

#[derive(Clone, Copy)]
pub(crate) struct KeyframeDef {
    pub time: f32,
    pub pre: [f32; 3],
    pub post: [f32; 3],
    pub catmull: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct AnimationChannelDef {
    pub bone: &'static str,
    pub target: u8,
    pub frames: &'static [KeyframeDef],
}

#[derive(Clone, Copy)]
pub(crate) struct AnimationDef {
    pub name: &'static str,
    pub length: f32,
    pub looping: bool,
    pub channels: &'static [AnimationChannelDef],
}

#[derive(Clone, Copy)]
pub(crate) struct BoneFrame {
    pub bone: &'static str,
    pub offset: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
}

pub(crate) const ROLE_NONE: f32 = 0.0;
pub(crate) const ROLE_HEAD: f32 = 1.0;
pub(crate) const ROLE_BODY: f32 = 2.0;
pub(crate) const ROLE_LEG: f32 = 3.0;
pub(crate) const ROLE_ARM: f32 = 4.0;
pub(crate) const ROLE_WING: f32 = 5.0;
pub(crate) const ROLE_WING_TIP: f32 = 6.0;
pub(crate) const ROLE_TAIL: f32 = 7.0;
pub(crate) const ROLE_TENTACLE: f32 = 8.0;
pub(crate) const ROLE_EAR: f32 = 9.0;
pub(crate) const ROLE_NECK: f32 = 10.0;
pub(crate) const ROLE_ROD: f32 = 11.0;
pub(crate) const ROLE_FIN: f32 = 12.0;

pub(crate) const FAMILY_GENERIC: f32 = 0.0;
pub(crate) const FAMILY_QUADRUPED: f32 = 1.0;
pub(crate) const FAMILY_HUMANOID: f32 = 2.0;
pub(crate) const FAMILY_BIRD: f32 = 3.0;
pub(crate) const FAMILY_FLYER: f32 = 4.0;
pub(crate) const FAMILY_SPIDER: f32 = 5.0;
pub(crate) const FAMILY_AQUATIC: f32 = 6.0;
pub(crate) const FAMILY_CUBE: f32 = 7.0;
pub(crate) const FAMILY_EQUINE: f32 = 8.0;
pub(crate) const FAMILY_SMALL_QUADRUPED: f32 = 9.0;

#[derive(Clone, Copy)]
pub(crate) struct AnimationProfile {
    pub family: f32,
    pub speed: f32,
    pub idle_period: f32,
    pub head_yaw: f32,
    pub flap_amp: f32,
    pub flap_freq: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct PartAnimation {
    pub role: f32,
    pub phase: f32,
    pub family: f32,
    pub walk_amp: f32,
    pub walk_freq: f32,
    pub idle_amp: f32,
    pub idle_freq: f32,
    pub pivot: [f32; 3],
}

impl Default for PartAnimation {
    fn default() -> Self {
        Self {
            role: ROLE_NONE,
            phase: 0.0,
            family: FAMILY_GENERIC,
            walk_amp: 0.0,
            walk_freq: 0.0,
            idle_amp: 0.0,
            idle_freq: 0.0,
            pivot: [0.0; 3],
        }
    }
}

impl PartAnimation {
    pub(crate) fn entity_data(&self) -> [f32; 4] {
        [self.role, self.phase, self.family, 0.0]
    }

    pub(crate) fn params(&self) -> [f32; 4] {
        [self.walk_amp, self.walk_freq, self.idle_amp, self.idle_freq]
    }
}

fn kind_hash(kind: &str) -> f32 {
    let mut hash = 2166136261u32;
    for byte in kind.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16777619);
    }
    (hash % 10_000) as f32 / 10_000.0
}

pub(crate) fn rigid_kind(kind: &str) -> bool {
    matches!(
        kind,
        "arrow" | "minecart" | "boat" | "item" | "falling_block" | "armor_stand"
    )
}

pub(crate) fn movement_speed(kind: &str) -> f32 {
    match kind {
        "cow" | "mooshroom" | "slime" | "magma_cube" => 0.2,
        "pig" | "sheep" | "chicken" | "creeper" | "skeleton" | "stray" | "bogged"
        | "wither_skeleton" | "parched" | "polar_bear" | "wolf" | "cat" | "ocelot" | "fox"
        | "rabbit" | "spider" | "cave_spider" | "silverfish" | "endermite" | "iron_golem"
        | "snow_golem" | "witch" | "turtle" | "goat" | "zoglin" | "sulfur_cube" => 0.25,
        "zombie" | "husk" | "drowned" | "zombie_villager" | "giant" | "zombified_piglin"
        | "blaze" => 0.23,
        "villager" | "player" | "wandering_trader" => 0.5,
        "zombie_horse" | "skeleton_horse" | "horse" => 0.1125,
        "donkey" | "mule" => 0.175,
        "camel" | "camel_husk" => 0.09,
        "armadillo" => 0.14,
        "panda" => 0.15,
        "strider" => 0.175,
        "enderman" | "pillager" | "vindicator" | "evoker" | "illusioner" | "ravager" | "breeze"
        | "creaking" => 0.35,
        "piglin" | "hoglin" | "sniffer" | "warden" | "happy_ghast" | "copper_golem" => 0.3,
        "guardian" | "elder_guardian" | "dolphin" | "cod" | "salmon" | "tropical_fish"
        | "pufferfish" | "tadpole" | "nautilus" | "zombie_nautilus" | "axolotl" => 0.5,
        "squid" | "glow_squid" => 0.7,
        "bat" | "phantom" | "bee" | "parrot" | "allay" | "vex" | "wither" | "ender_dragon"
        | "ghast" | "shulker" => 0.3,
        "frog" => 0.2,
        _ if kind.starts_with("villager_") => 0.5,
        _ => 0.22,
    }
}

pub(crate) fn profile(kind: &str) -> AnimationProfile {
    let family = match kind {
        "cow" | "mooshroom" | "pig" | "sheep" | "polar_bear" | "panda" | "goat" | "ravager"
        | "hoglin" | "zoglin" | "llama" | "trader_llama" | "camel" | "camel_husk" | "armadillo"
        | "sniffer" | "creeper" => FAMILY_QUADRUPED,
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" => FAMILY_EQUINE,
        "wolf" | "cat" | "ocelot" | "fox" => FAMILY_SMALL_QUADRUPED,
        "zombie" | "skeleton" | "villager" | "player" | "witch" | "wandering_trader"
        | "pillager" | "vindicator" | "evoker" | "illusioner" | "wither_skeleton" | "piglin"
        | "drowned" | "husk" | "stray" | "warden" | "zombie_villager" | "bogged" | "parched"
        | "creaking" | "copper_golem" | "giant" | "zombified_piglin" | "iron_golem"
        | "snow_golem" => FAMILY_HUMANOID,
        "chicken" | "parrot" => FAMILY_BIRD,
        "bat" | "bee" | "phantom" | "ghast" | "happy_ghast" | "allay" | "vex" | "wither"
        | "ender_dragon" | "breeze" => FAMILY_FLYER,
        "spider" | "cave_spider" | "silverfish" | "endermite" | "sulfur_cube" => FAMILY_SPIDER,
        "squid" | "glow_squid" | "guardian" | "elder_guardian" | "axolotl" | "dolphin"
        | "turtle" | "frog" | "cod" | "salmon" | "tropical_fish" | "pufferfish" | "tadpole"
        | "nautilus" | "zombie_nautilus" => FAMILY_AQUATIC,
        "slime" | "magma_cube" => FAMILY_CUBE,
        "strider" | "shulker" => FAMILY_GENERIC,
        _ if kind.starts_with("villager_") => FAMILY_HUMANOID,
        _ => FAMILY_GENERIC,
    };
    let speed = movement_speed(kind);
    let idle_base = match kind {
        "chicken" | "parrot" => 2.6,
        "bat" => 1.6,
        "bee" => 1.8,
        "rabbit" => 2.0,
        "dolphin" => 2.2,
        "cod" | "salmon" | "tropical_fish" | "pufferfish" | "tadpole" => 2.4,
        "frog" => 3.2,
        "squid" | "glow_squid" => 3.0,
        "wolf" | "cat" | "ocelot" | "fox" => 3.6,
        "pig" => 4.0,
        "armadillo" => 4.4,
        "sheep" => 4.6,
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" => 5.0,
        "cow" | "mooshroom" | "camel" | "camel_husk" => 5.4,
        "ghast" | "happy_ghast" => 5.6,
        "villager" | "wandering_trader" | "player" => 5.6,
        "zombie" | "husk" | "drowned" | "zombie_villager" => 6.0,
        "skeleton" | "stray" | "bogged" | "parched" => 5.4,
        "creeper" => 6.5,
        "enderman" => 6.8,
        "irongolem" | "iron_golem" | "snow_golem" => 7.0,
        "warden" => 7.5,
        "sniffer" => 6.2,
        "ender_dragon" => 6.0,
        _ if family == FAMILY_FLYER => 3.0,
        _ => 5.0,
    };
    let idle_period = idle_base + kind_hash(kind) * 0.9;
    let head_yaw = match kind {
        "chicken" | "parrot" => 0.65,
        "bat" | "bee" => 0.35,
        "ghast" | "happy_ghast" => 0.32,
        "ender_dragon" | "wither" => 0.34,
        "warden" | "sniffer" => 0.26,
        "squid" | "glow_squid" | "nautilus" | "zombie_nautilus" => 0.2,
        "slime" | "magma_cube" | "sulfur_cube" => 0.16,
        "cod" | "salmon" | "tropical_fish" | "pufferfish" | "tadpole" => 0.24,
        _ => 0.52,
    };
    let (flap_amp, flap_freq) = match kind {
        "bat" => (0.82, 8.0),
        "phantom" => (0.3, 5.5),
        "bee" => (0.47, 38.0),
        "chicken" => (0.18, 5.0),
        "parrot" => (0.36, 9.0),
        "allay" | "vex" => (0.42, 10.0),
        "ghast" | "happy_ghast" => (0.28, 1.4),
        "ender_dragon" => (0.72, 2.2),
        "breeze" => (0.34, 2.0),
        "wither" => (0.32, 3.0),
        _ => (0.3, 6.0),
    };
    AnimationProfile {
        family,
        speed,
        idle_period,
        head_yaw,
        flap_amp,
        flap_freq,
    }
}

fn phase_seed(kind: &str, entity: &SimpleEntity) -> f32 {
    let spatial = entity.x * 0.73 + entity.y * 0.11 + entity.z * 0.41;
    (spatial + kind_hash(kind) * std::f32::consts::TAU).rem_euclid(std::f32::consts::TAU)
}

fn part_index(name: &str) -> usize {
    let digits: String = name.chars().filter(|ch| ch.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

fn is_left(name: &str) -> bool {
    name.contains("left")
}

fn is_right(name: &str) -> bool {
    name.contains("right")
}

fn leg_phase(kind: &str, profile: AnimationProfile, name: &str) -> f32 {
    let pi = std::f32::consts::PI;
    if profile.family == FAMILY_SPIDER {
        let middle = name.contains("middle");
        let hind = name.contains("hind");
        let side = if is_left(name) { 0.0 } else { pi };
        if middle {
            return pi * 0.5 + side;
        }
        if hind {
            return pi + side;
        }
        return side;
    }
    if profile.family == FAMILY_HUMANOID || kind == "chicken" || kind == "parrot" {
        return if is_left(name) { pi } else { 0.0 };
    }
    if (is_left(name) && !name.contains("front")) || (is_right(name) && name.contains("front")) {
        pi
    } else {
        0.0
    }
}

fn wing_phase(name: &str) -> f32 {
    if is_right(name) {
        std::f32::consts::PI
    } else {
        0.0
    }
}

fn find_ancestor_role<'a>(
    kind: &str,
    profile: AnimationProfile,
    parts: &'a [TexturedPart],
    part: &TexturedPart,
) -> Option<(&'a TexturedPart, f32, f32)> {
    let mut parent = part.parent;
    for _ in 0..8 {
        if parent.is_empty() {
            return None;
        }
        let candidate = parts.iter().find(|candidate| candidate.name == parent)?;
        if let Some((role, phase)) = direct_role(kind, profile, candidate.name) {
            return Some((candidate, role, phase));
        }
        parent = candidate.parent;
    }
    None
}

fn direct_role(kind: &str, profile: AnimationProfile, name: &str) -> Option<(f32, f32)> {
    let n = name;
    if n.is_empty() || rigid_kind(kind) {
        return None;
    }
    if kind == "shulker" && n == "lid" {
        return None;
    }
    if n.starts_with("tentacle") || n.starts_with("tendril") {
        return Some((ROLE_TENTACLE, part_index(n) as f32 * 0.78));
    }
    if n.starts_with("rod_") || n.starts_with("wind_") {
        return Some((ROLE_ROD, part_index(n) as f32 * 1.57));
    }
    if n.contains("wing") {
        let phase = wing_phase(n) + if n.contains("tip") { 0.55 } else { 0.0 };
        let role = if n.contains("tip") {
            ROLE_WING_TIP
        } else {
            ROLE_WING
        };
        return Some((role, phase));
    }
    if n.contains("arm") || n == "arms" || n.contains("shoulder") {
        let phase = if n == "arms" {
            std::f32::consts::PI
        } else if is_left(n) {
            0.0
        } else {
            std::f32::consts::PI
        };
        return Some((ROLE_ARM, phase));
    }
    if n.contains("leg")
        || n.contains("foot")
        || n == "haunch"
        || n == "left_haunch"
        || n == "right_haunch"
    {
        return Some((ROLE_LEG, leg_phase(kind, profile, n)));
    }
    if n.contains("tail") {
        if n.contains("fin")
            || profile.family == FAMILY_AQUATIC
            || n == "tail"
                && matches!(
                    kind,
                    "tadpole" | "tropical_fish" | "cod" | "salmon" | "dolphin" | "squid"
                )
        {
            return Some((ROLE_FIN, 0.0));
        }
        let phase = if n.contains("tip") { 0.4 } else { 0.0 };
        return Some((ROLE_TAIL, phase));
    }
    if n.contains("fin") || n.contains("gills") {
        return Some((ROLE_FIN, part_index(n) as f32 * 0.5));
    }
    if n.contains("head")
        || n == "eyes"
        || n == "jaw"
        || n == "beak"
        || n == "beak1"
        || n == "beak2"
        || n == "feather"
        || n == "nose"
        || n == "mole"
        || n == "hat"
        || n == "hat_rim"
        || n == "hat2"
        || n == "hat3"
        || n == "hat4"
        || n == "upper_mouth"
        || n == "lower_beak"
        || n == "tongue"
    {
        return Some((ROLE_HEAD, 0.0));
    }
    if n == "neck" {
        return Some((ROLE_NECK, 0.0));
    }
    if n.contains("ear") || n.contains("antenna") {
        return Some((ROLE_EAR, 0.0));
    }
    if n.contains("body")
        || n == "cube"
        || kind == "shulker" && n != "lid"
        || n == "shoulders"
        || n == "ribcage"
        || n == "mane"
        || n == "hump"
        || n == "stinger"
        || n == "back_legs"
        || n == "middle_legs"
        || n == "front_legs"
        || n == "shell"
        || n == "inner_body"
    {
        return Some((ROLE_BODY, 0.0));
    }
    None
}

pub(crate) fn animation_context(
    kind: &str,
    entity: &SimpleEntity,
) -> (AnimationProfile, f32, bool) {
    (
        profile(kind),
        phase_seed(kind, entity),
        entity.flags & ENTITY_FLAG_WALKING != 0,
    )
}

pub(crate) fn part_animation(
    kind: &str,
    entity: &SimpleEntity,
    parts: &[TexturedPart],
    part: &TexturedPart,
) -> PartAnimation {
    let (profile, seed, walking) = animation_context(kind, entity);
    part_animation_prepared(kind, entity, parts, part, profile, seed, walking)
}

pub(crate) fn part_animation_prepared(
    kind: &str,
    _entity: &SimpleEntity,
    parts: &[TexturedPart],
    part: &TexturedPart,
    profile: AnimationProfile,
    seed: f32,
    walking: bool,
) -> PartAnimation {
    let speed_scale = (profile.speed / 0.2).clamp(0.55, 1.35);
    let walk_freq = 1.8 + profile.speed * 24.0;
    let idle_freq = std::f32::consts::TAU / profile.idle_period.max(0.8);
    if rigid_kind(kind) {
        return PartAnimation::default();
    }
    let own = direct_role(kind, profile, part.name);
    let ancestor_direct = find_ancestor_role(kind, profile, parts, part);
    let (role, phase, pivot) = match (own, ancestor_direct) {
        (Some((role, phase)), Some((ancestor, ancestor_role, ancestor_phase))) => {
            if role == ROLE_HEAD && ancestor_role == ROLE_HEAD
                || role == ROLE_EAR && ancestor_role == ROLE_HEAD
                || role == ROLE_HEAD && ancestor.name == "head_parts"
            {
                (ROLE_HEAD, ancestor_phase, ancestor.pivot)
            } else if role == ROLE_WING_TIP && ancestor_role == ROLE_WING {
                (ROLE_WING_TIP, ancestor_phase + 0.55, ancestor.pivot)
            } else if role == ROLE_LEG && ancestor_role == ROLE_LEG {
                (ROLE_LEG, ancestor_phase, ancestor.pivot)
            } else if role == ROLE_ARM && ancestor_role == ROLE_ARM {
                (ROLE_ARM, ancestor_phase, ancestor.pivot)
            } else if role == ROLE_TAIL && ancestor_role == ROLE_TAIL {
                (ROLE_TAIL, phase, ancestor.pivot)
            } else if role == ROLE_HEAD && ancestor_role == ROLE_BODY {
                (ROLE_HEAD, phase, part.pivot)
            } else {
                (role, phase, part.pivot)
            }
        }
        (Some((role, phase)), None) => (role, phase, part.pivot),
        (None, Some((ancestor, role, phase))) => (role, phase, ancestor.pivot),
        (None, None) => {
            if kind == "slime" || kind == "magma_cube" {
                (ROLE_BODY, 0.0, part.pivot)
            } else if part.name == "mushroom_block" {
                let body = parts.iter().find(|candidate| candidate.name == "body");
                if let Some(body) = body {
                    (ROLE_BODY, 0.0, body.pivot)
                } else {
                    (ROLE_NONE, 0.0, part.pivot)
                }
            } else {
                (ROLE_NONE, 0.0, part.pivot)
            }
        }
    };
    if role == ROLE_NONE {
        return PartAnimation::default();
    }
    let mut anim = PartAnimation {
        role,
        phase: phase + seed,
        family: profile.family,
        walk_amp: 0.0,
        walk_freq,
        idle_amp: 0.0,
        idle_freq,
        pivot,
    };
    match role {
        ROLE_HEAD => {
            anim.idle_amp = profile.head_yaw;
            if walking {
                anim.walk_amp = 0.1 * speed_scale;
            }
        }
        ROLE_BODY => {
            anim.idle_amp = 0.025;
            anim.idle_freq = idle_freq * 0.8;
            if walking {
                anim.walk_amp = match profile.family {
                    FAMILY_CUBE => 0.06,
                    FAMILY_AQUATIC => 0.04,
                    FAMILY_FLYER => 0.035,
                    _ => 0.055,
                } * speed_scale;
            }
        }
        ROLE_LEG => {
            if walking {
                let base = match profile.family {
                    FAMILY_SPIDER => 0.42,
                    FAMILY_HUMANOID => 0.78,
                    FAMILY_BIRD => 0.85,
                    FAMILY_EQUINE => 0.95,
                    FAMILY_QUADRUPED => 0.9,
                    FAMILY_SMALL_QUADRUPED => 0.95,
                    FAMILY_AQUATIC => 0.55,
                    _ => 0.75,
                };
                anim.walk_amp = base * speed_scale;
            }
        }
        ROLE_ARM => {
            if walking {
                let base = match kind {
                    "villager" | "wandering_trader" | "zombie_villager" | "witch" => 0.25,
                    "allay" | "vex" => 0.3,
                    "iron_golem" | "snow_golem" => 0.5,
                    "enderman" => 0.42,
                    _ if kind.starts_with("villager_") => 0.25,
                    _ => 0.68,
                };
                anim.walk_amp = base * speed_scale;
            }
            anim.idle_amp = if matches!(kind, "zombie" | "husk" | "drowned" | "zombie_villager") {
                0.035
            } else {
                0.025
            };
        }
        ROLE_WING => {
            anim.idle_amp = profile.flap_amp;
            anim.idle_freq = profile.flap_freq;
            if profile.family == FAMILY_BIRD {
                anim.idle_amp = profile.flap_amp * 0.75;
                anim.idle_freq = profile.flap_freq * 2.2;
            }
        }
        ROLE_WING_TIP => {
            let tip_base = match kind {
                "bat" => 0.72,
                "phantom" => 0.32,
                "ender_dragon" => 0.6,
                "bee" => 0.2,
                "chicken" | "parrot" | "allay" | "vex" => profile.flap_amp * 0.7,
                _ => profile.flap_amp * 0.8,
            };
            anim.idle_amp = tip_base;
            anim.idle_freq = profile.flap_freq;
        }
        ROLE_TAIL => {
            anim.idle_amp = match kind {
                "wolf" | "cat" | "ocelot" | "fox" => 0.34,
                "ender_dragon" | "wither" => 0.28,
                "camel" | "camel_husk" | "donkey" | "mule" | "horse" => 0.26,
                _ => 0.3,
            };
            anim.idle_freq = idle_freq * 2.1;
        }
        ROLE_TENTACLE => {
            let (amp, freq) = match kind {
                "ghast" | "happy_ghast" => (0.22, 6.0),
                "squid" | "glow_squid" => (0.36, 2.6),
                "guardian" | "elder_guardian" => (0.28, 2.3),
                "blaze" => (0.2, 4.0),
                "ender_dragon" => (0.18, 1.8),
                "silverfish" | "endermite" => (0.28, 7.5),
                "warden" => (0.12, 2.5),
                _ => (0.25, 4.0),
            };
            anim.idle_amp = amp;
            anim.idle_freq = freq;
        }
        ROLE_EAR => {
            anim.idle_amp = 0.14;
            anim.idle_freq = idle_freq * 2.3;
        }
        ROLE_NECK => {
            anim.idle_amp = profile.head_yaw * 0.45;
            if walking {
                anim.walk_amp = 0.06 * speed_scale;
            }
        }
        ROLE_ROD => {
            anim.idle_amp = match kind {
                "blaze" => 0.42,
                "breeze" => 0.32,
                _ => 0.25,
            };
            anim.idle_freq = if kind == "blaze" { 5.0 } else { 2.5 };
        }
        ROLE_FIN => {
            anim.idle_amp = match kind {
                "dolphin" | "tadpole" | "tropical_fish" | "cod" | "salmon" => 0.5,
                "pufferfish" => 0.32,
                "axolotl" => 0.34,
                "turtle" => 0.22,
                "frog" => 0.25,
                "guardian" | "elder_guardian" => 0.24,
                _ => 0.3,
            };
            anim.idle_freq = match kind {
                "dolphin" | "tadpole" | "tropical_fish" | "cod" | "salmon" => 5.2,
                "squid" | "glow_squid" => 2.4,
                _ => 3.0,
            };
        }
        _ => {}
    }
    if anim.role == ROLE_BODY && profile.family == FAMILY_CUBE {
        anim.idle_freq = 3.2;
        anim.idle_amp = 0.06;
    }
    anim
}

pub(crate) fn animation_rotation(anim: &PartAnimation, time: f32) -> [f32; 3] {
    if anim.role <= 0.5 {
        return [0.0; 3];
    }
    let t = time;
    let pulse = (t * anim.walk_freq + anim.phase).cos();
    let idle_sin = (t * anim.idle_freq + anim.phase).sin();
    let idle_cos = (t * anim.idle_freq + anim.phase).cos();
    match anim.role {
        ROLE_HEAD => [
            anim.idle_amp * 0.22 * (t * anim.idle_freq * 1.7 + anim.phase * 0.7).sin()
                + anim.walk_amp * (t * anim.walk_freq * 2.0 + anim.phase).cos(),
            anim.idle_amp * idle_sin,
            0.0,
        ],
        ROLE_BODY => [
            anim.walk_amp * (t * anim.walk_freq * 2.0 + anim.phase).cos(),
            0.0,
            anim.idle_amp * idle_sin,
        ],
        ROLE_LEG => [anim.walk_amp * pulse, 0.0, 0.0],
        ROLE_ARM => [anim.walk_amp * pulse, 0.0, anim.idle_amp * idle_sin],
        ROLE_WING => [
            0.0,
            0.08 * anim.idle_amp * idle_cos,
            anim.idle_amp * idle_cos,
        ],
        ROLE_WING_TIP => [0.0, 0.0, anim.idle_amp * idle_cos],
        ROLE_TAIL => [
            anim.idle_amp * 0.35 * idle_cos,
            anim.idle_amp * idle_sin,
            0.0,
        ],
        ROLE_TENTACLE => [
            anim.idle_amp * idle_sin,
            0.0,
            anim.idle_amp * 0.55 * (t * anim.idle_freq * 0.85 + anim.phase * 1.3).cos(),
        ],
        ROLE_EAR => [0.0, 0.0, anim.idle_amp * idle_sin],
        ROLE_NECK => [
            anim.idle_amp * 0.4 * idle_sin + anim.walk_amp * pulse,
            anim.idle_amp * 0.35 * idle_sin,
            0.0,
        ],
        ROLE_ROD => [
            anim.idle_amp * idle_sin,
            anim.idle_amp * 0.5 * idle_cos,
            anim.idle_amp * idle_cos,
        ],
        ROLE_FIN => [
            anim.idle_amp * 0.65 * idle_sin,
            anim.idle_amp * idle_cos,
            0.0,
        ],
        _ => [0.0; 3],
    }
}

fn keyframe_definition(kind: &str, baby: bool, walking: bool) -> Option<&'static str> {
    Some(match kind {
        "bat" => "BatAnimation.BAT_FLYING",
        "armadillo" if baby => {
            if walking {
                "BabyArmadilloAnimation.ARMADILLO_BABY_WALK"
            } else {
                "BabyArmadilloAnimation.ARMADILLO_BABY_PEEK"
            }
        }
        "armadillo" => {
            if walking {
                "ArmadilloAnimation.ARMADILLO_WALK"
            } else {
                "ArmadilloAnimation.ARMADILLO_PEEK"
            }
        }
        "axolotl" if baby => {
            if walking {
                "BabyAxolotlAnimation.AXOLOTL_WALK_FLOOR"
            } else {
                "BabyAxolotlAnimation.BABY_AXOLOTL_IDLE_FLOOR"
            }
        }
        "rabbit" if baby => {
            if walking {
                "BabyRabbitAnimation.HOP"
            } else {
                "BabyRabbitAnimation.IDLE_HEAD_TILT"
            }
        }
        "rabbit" => {
            if walking {
                "RabbitAnimation.HOP"
            } else {
                "RabbitAnimation.IDLE_HEAD_TILT"
            }
        }
        "camel" | "camel_husk" if baby => {
            if walking {
                "CamelBabyAnimation.CAMEL_BABY_WALK"
            } else {
                "CamelBabyAnimation.CAMEL_BABY_IDLE"
            }
        }
        "camel" | "camel_husk" => {
            if walking {
                "CamelAnimation.CAMEL_WALK"
            } else {
                "CamelAnimation.CAMEL_IDLE"
            }
        }
        "copper_golem" => {
            if walking {
                "CopperGolemAnimation.COPPER_GOLEM_WALK"
            } else {
                "CopperGolemAnimation.COPPER_GOLEM_IDLE"
            }
        }
        "breeze" => "BreezeAnimation.IDLE",
        "creaking" if walking => "CreakingAnimation.CREAKING_WALK",
        "frog" if walking => "FrogAnimation.FROG_WALK",
        "nautilus" | "zombie_nautilus" => "NautilusAnimation.SWIMMING",
        "sniffer" if !baby => {
            if walking {
                "SnifferAnimation.SNIFFER_WALK"
            } else {
                "SnifferAnimation.SNIFFER_SNIFF_SEARCH"
            }
        }
        "fox" if baby && walking => "FoxBabyAnimation.FOX_BABY_WALK",
        _ => return None,
    })
}

pub(crate) fn keyframed(kind: &str, baby: bool) -> bool {
    keyframe_definition(kind, baby, false).is_some()
        || keyframe_definition(kind, baby, true).is_some()
}

fn sample_channel(frames: &[KeyframeDef], elapsed: f32) -> [f32; 3] {
    let last = frames.len() - 1;
    let mut i = 0usize;
    for (index, frame) in frames.iter().enumerate() {
        if frame.time <= elapsed {
            i = index;
        } else {
            break;
        }
    }
    let j = (i + 1).min(last);
    let alpha = if i == j || frames[j].time <= frames[i].time {
        0.0
    } else {
        ((elapsed - frames[i].time) / (frames[j].time - frames[i].time)).clamp(0.0, 1.0)
    };
    if frames[j].catmull {
        let p0 = frames[i.saturating_sub(1)].post;
        let p1 = frames[i].post;
        let p2 = frames[j].post;
        let p3 = frames[(j + 1).min(last)].post;
        let mut out = [0.0; 3];
        for axis in 0..3 {
            let a = p0[axis];
            let b = p1[axis];
            let c = p2[axis];
            let d = p3[axis];
            out[axis] = 0.5
                * (2.0 * b
                    + (-a + c) * alpha
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * alpha * alpha
                    + (-a + 3.0 * b - 3.0 * c + d) * alpha * alpha * alpha);
        }
        out
    } else {
        let mut out = [0.0; 3];
        for axis in 0..3 {
            out[axis] = frames[i].post[axis] + (frames[j].pre[axis] - frames[i].post[axis]) * alpha;
        }
        out
    }
}

pub(crate) fn keyframe_frames(
    kind: &str,
    entity: &SimpleEntity,
    time: f32,
) -> Option<Vec<BoneFrame>> {
    let walking = entity.flags & ENTITY_FLAG_WALKING != 0;
    let name = keyframe_definition(kind, entity.baby(), walking)?;
    if !keyframed(kind, entity.baby()) {
        return None;
    }
    if let Some(found) = crate::extracted_animations::ANIMATIONS
        .iter()
        .find(|def| def.name == name)
    {
        let elapsed = time + entity.age * 0.05;
        let elapsed = if found.looping {
            elapsed.rem_euclid(found.length.max(0.001))
        } else {
            (elapsed.rem_euclid(found.length.max(0.001))).min(found.length)
        };
        let mut frames: Vec<BoneFrame> = Vec::new();
        for channel in found.channels {
            let value = sample_channel(channel.frames, elapsed);
            if let Some(existing) = frames.iter_mut().find(|frame| frame.bone == channel.bone) {
                match channel.target {
                    0 => existing.offset = value,
                    1 => existing.rot = value,
                    _ => existing.scale = value,
                }
            } else {
                let mut frame = BoneFrame {
                    bone: channel.bone,
                    offset: [0.0; 3],
                    rot: [0.0; 3],
                    scale: [1.0; 3],
                };
                match channel.target {
                    0 => frame.offset = value,
                    1 => frame.rot = value,
                    _ => frame.scale = value,
                }
                frames.push(frame);
            }
        }
        return Some(frames);
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) struct KeyframeStep {
    pub pivot: [f32; 3],
    pub offset: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
}

fn bone_matches(part_name: &str, bone: &str) -> bool {
    part_name == bone
        || part_name
            .strip_prefix(bone)
            .is_some_and(|rest| rest.starts_with('_'))
}

fn bone_pivot(bone: &str, parts: &[TexturedPart], fallback: [f32; 3]) -> [f32; 3] {
    if let Some(part) = parts.iter().find(|part| bone_matches(part.name, bone)) {
        return part.pivot;
    }
    if let Some(part) = parts.iter().find(|part| {
        let mut parent = part.parent;
        for _ in 0..8 {
            if parent.is_empty() {
                break;
            }
            if bone_matches(parent, bone) {
                return true;
            }
            match parts.iter().find(|candidate| candidate.name == parent) {
                Some(candidate) => parent = candidate.parent,
                None => break,
            }
        }
        false
    }) {
        return part.pivot;
    }
    fallback
}

pub(crate) fn keyframe_steps(
    part: &TexturedPart,
    parts: &[TexturedPart],
    frames: &[BoneFrame],
) -> Vec<KeyframeStep> {
    let mut chain: Vec<&str> = Vec::new();
    let mut parent = part.parent;
    let mut guard = 0;
    while !parent.is_empty() && guard < 12 {
        chain.push(parent);
        match parts.iter().find(|candidate| candidate.name == parent) {
            Some(candidate) => parent = candidate.parent,
            None => break,
        }
        guard += 1;
    }
    chain.push(part.name);
    chain.reverse();
    let mut steps: Vec<KeyframeStep> = Vec::new();
    let mut used: Vec<&'static str> = Vec::new();
    for node in chain {
        for frame in frames {
            if used.contains(&frame.bone) {
                continue;
            }
            if !bone_matches(node, frame.bone) {
                continue;
            }
            used.push(frame.bone);
            steps.push(KeyframeStep {
                pivot: bone_pivot(frame.bone, parts, part.pivot),
                offset: frame.offset,
                rot: frame.rot,
                scale: frame.scale,
            });
        }
    }
    for frame in frames {
        if used.contains(&frame.bone) {
            continue;
        }
        if bone_matches(part.name, frame.bone) {
            used.push(frame.bone);
            steps.push(KeyframeStep {
                pivot: bone_pivot(frame.bone, parts, part.pivot),
                offset: frame.offset,
                rot: frame.rot,
                scale: frame.scale,
            });
        }
    }
    steps
}

pub(crate) fn apply_keyframe_step(point: [f32; 3], step: &KeyframeStep) -> [f32; 3] {
    let pivot = [
        step.pivot[0] + step.offset[0],
        step.pivot[1] + step.offset[1],
        step.pivot[2] + step.offset[2],
    ];
    let mut p = rotate_point(point, pivot, step.rot);
    p = [
        (p[0] - pivot[0]) * step.scale[0] + pivot[0],
        (p[1] - pivot[1]) * step.scale[1] + pivot[1],
        (p[2] - pivot[2]) * step.scale[2] + pivot[2],
    ];
    p
}

pub(crate) fn dragon_frames(time: f32) -> Vec<BoneFrame> {
    let flap = time * 0.45;
    let f2 = flap * std::f32::consts::TAU;
    let mut frames = Vec::new();
    let wing_x = f2.cos() * 0.2 - 0.125;
    let wing_z = (f2.sin() + 0.125) * 0.8;
    frames.push(BoneFrame {
        bone: "left_wing",
        offset: [0.0; 3],
        rot: [wing_x, -0.25, wing_z],
        scale: [1.0; 3],
    });
    frames.push(BoneFrame {
        bone: "right_wing",
        offset: [0.0; 3],
        rot: [wing_x, 0.25, -wing_z],
        scale: [1.0; 3],
    });
    let tip_z = ((f2 + 2.0).sin() + 0.5) * 0.75;
    frames.push(BoneFrame {
        bone: "left_wing_tip",
        offset: [0.0; 3],
        rot: [0.0, 0.0, -tip_z],
        scale: [1.0; 3],
    });
    frames.push(BoneFrame {
        bone: "right_wing_tip",
        offset: [0.0; 3],
        rot: [0.0, 0.0, tip_z],
        scale: [1.0; 3],
    });
    frames.push(BoneFrame {
        bone: "jaw",
        offset: [0.0; 3],
        rot: [-(f2.sin() + 1.0) * 0.2, 0.0, 0.0],
        scale: [1.0; 3],
    });
    let neck_names = ["neck0", "neck1", "neck2", "neck3", "neck4"];
    for (index, name) in neck_names.iter().enumerate() {
        frames.push(BoneFrame {
            bone: name,
            offset: [0.0; 3],
            rot: [-(flap + index as f32 * 0.45).cos() * 0.15, 0.0, 0.0],
            scale: [1.0; 3],
        });
    }
    let tail_names = [
        "tail0", "tail1", "tail2", "tail3", "tail4", "tail5", "tail6", "tail7", "tail8", "tail9",
        "tail10", "tail11",
    ];
    let mut acc = 0.0f32;
    for (index, name) in tail_names.iter().enumerate() {
        acc += (flap + index as f32 * 0.45).sin() * 0.05;
        frames.push(BoneFrame {
            bone: name,
            offset: [0.0; 3],
            rot: [-acc, std::f32::consts::PI, 0.0],
            scale: [1.0; 3],
        });
    }
    frames
}

pub(crate) fn rotate_point(point: [f32; 3], pivot: [f32; 3], rot: [f32; 3]) -> [f32; 3] {
    let mut p = [
        point[0] - pivot[0],
        point[1] - pivot[1],
        point[2] - pivot[2],
    ];
    if rot[0] != 0.0 {
        let (s, c) = rot[0].sin_cos();
        let y = p[1] * c - p[2] * s;
        let z = p[1] * s + p[2] * c;
        p[1] = y;
        p[2] = z;
    }
    if rot[1] != 0.0 {
        let (s, c) = rot[1].sin_cos();
        let x = p[0] * c + p[2] * s;
        let z = -p[0] * s + p[2] * c;
        p[0] = x;
        p[2] = z;
    }
    if rot[2] != 0.0 {
        let (s, c) = rot[2].sin_cos();
        let x = p[0] * c - p[1] * s;
        let y = p[0] * s + p[1] * c;
        p[0] = x;
        p[1] = y;
    }
    [p[0] + pivot[0], p[1] + pivot[1], p[2] + pivot[2]]
}

pub(crate) fn apply_vertex_animation(
    world: [f64; 3],
    origin: [f64; 3],
    vertex: &crate::mesh::Vertex,
    time: f64,
) -> [f64; 3] {
    if vertex.anim_entity[0] <= 0.5 {
        return world;
    }
    let anim = PartAnimation {
        role: vertex.anim_entity[0],
        phase: vertex.anim_entity[1],
        family: vertex.anim_entity[2],
        walk_amp: vertex.anim_params[0],
        walk_freq: vertex.anim_params[1],
        idle_amp: vertex.anim_params[2],
        idle_freq: vertex.anim_params[3],
        pivot: [0.0; 3],
    };
    let rot = animation_rotation(&anim, time as f32);
    let pivot = [
        origin[0] + f64::from(vertex.anim_pivot[0]),
        origin[1] + f64::from(vertex.anim_pivot[1]),
        origin[2] + f64::from(vertex.anim_pivot[2]),
    ];
    let local = [
        world[0] - pivot[0],
        world[1] - pivot[1],
        world[2] - pivot[2],
    ];
    let rotated = rotate_point(
        [local[0] as f32, local[1] as f32, local[2] as f32],
        [0.0; 3],
        rot,
    );
    [
        pivot[0] + f64::from(rotated[0]),
        pivot[1] + f64::from(rotated[1]),
        pivot[2] + f64::from(rotated[2]),
    ]
}

#[derive(Clone, Copy)]
pub(crate) struct PartTransform {
    base_pivot: [f32; 3],
    base_sc: [[f32; 2]; 3],
    base_on: [bool; 3],
    anim_pivot: [f32; 3],
    anim_sc: [[f32; 2]; 3],
    anim_on: [bool; 3],
    base_active: bool,
    anim_active: bool,
}

fn prepared_rotation(rot: [f32; 3]) -> ([[f32; 2]; 3], [bool; 3]) {
    let mut sc = [[0.0f32; 2]; 3];
    let mut on = [false; 3];
    for axis in 0..3 {
        if rot[axis] != 0.0 {
            let (s, c) = rot[axis].sin_cos();
            sc[axis] = [s, c];
            on[axis] = true;
        }
    }
    (sc, on)
}

pub(crate) fn prepare_part_transform(
    base_pivot: [f32; 3],
    base_rot: [f32; 3],
    anim: &PartAnimation,
    time: f32,
) -> PartTransform {
    let anim_rot = if anim.role > 0.5 {
        animation_rotation(anim, time)
    } else {
        [0.0; 3]
    };
    let (base_sc, base_on) = prepared_rotation(base_rot);
    let (anim_sc, anim_on) = prepared_rotation(anim_rot);
    PartTransform {
        base_pivot,
        base_sc,
        base_on,
        anim_pivot: if anim.role > 0.5 {
            anim.pivot
        } else {
            [0.0; 3]
        },
        anim_sc,
        anim_on,
        base_active: base_on.iter().any(|value| *value),
        anim_active: anim_on.iter().any(|value| *value),
    }
}

#[inline]
fn apply_prepared_rotation(
    mut p: [f32; 3],
    pivot: [f32; 3],
    sc: [[f32; 2]; 3],
    on: [bool; 3],
) -> [f32; 3] {
    p[0] -= pivot[0];
    p[1] -= pivot[1];
    p[2] -= pivot[2];
    if on[0] {
        let [s, c] = sc[0];
        let y = p[1] * c - p[2] * s;
        let z = p[1] * s + p[2] * c;
        p[1] = y;
        p[2] = z;
    }
    if on[1] {
        let [s, c] = sc[1];
        let x = p[0] * c + p[2] * s;
        let z = -p[0] * s + p[2] * c;
        p[0] = x;
        p[2] = z;
    }
    if on[2] {
        let [s, c] = sc[2];
        let x = p[0] * c - p[1] * s;
        let y = p[0] * s + p[1] * c;
        p[0] = x;
        p[1] = y;
    }
    [p[0] + pivot[0], p[1] + pivot[1], p[2] + pivot[2]]
}

pub(crate) fn apply_part_transform(point: [f32; 3], transform: &PartTransform) -> [f32; 3] {
    let p = if transform.base_active {
        apply_prepared_rotation(
            point,
            transform.base_pivot,
            transform.base_sc,
            transform.base_on,
        )
    } else {
        point
    };
    if !transform.anim_active {
        return p;
    }
    apply_prepared_rotation(
        p,
        transform.anim_pivot,
        transform.anim_sc,
        transform.anim_on,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::ENTITY_KINDS;

    #[test]
    fn living_mob_models_have_animated_parts() {
        let entity = SimpleEntity::new("cow", 0.0, 0.0, 0.0, 0.0);
        for (slot, kind) in ENTITY_KINDS.iter().enumerate() {
            if matches!(*kind, "item" | "falling_block") || rigid_kind(kind) {
                continue;
            }
            let Some(parts) = crate::entity_model::model(slot as u32, false, Some("26.3")) else {
                continue;
            };
            let mut moving = 0usize;
            for part in &parts {
                let mut sample = entity.clone();
                sample.kind = (*kind).to_string();
                let anim = part_animation(kind, &sample, &parts, part);
                if anim.role > 0.5 {
                    moving += 1;
                }
            }
            assert!(moving > 0, "{kind} has no animated part");
        }
    }

    #[test]
    fn walking_swings_legs_opposite_and_uses_speed() {
        let parts = crate::entity_model::model(0, false, Some("26.3")).unwrap();
        let mut standing = SimpleEntity::new("cow", 1.0, 0.0, 2.0, 0.0);
        let cow = &parts[0];
        let cow_anim = part_animation("cow", &standing, &parts, cow);
        standing.flags |= ENTITY_FLAG_WALKING;
        let walking = part_animation("cow", &standing, &parts, cow);
        let pig = profile("pig");
        let cow_profile = profile("cow");
        assert!(walking.walk_amp > cow_anim.walk_amp);
        assert!(walking.walk_freq > cow_profile.speed);
        assert!(pig.speed > cow_profile.speed);
        let left = parts
            .iter()
            .find(|part| part.name == "left_front_leg")
            .unwrap();
        let right = parts
            .iter()
            .find(|part| part.name == "right_front_leg")
            .unwrap();
        let left_anim = part_animation("cow", &standing, &parts, left);
        let right_anim = part_animation("cow", &standing, &parts, right);
        let t = 0.7;
        let left_rot = animation_rotation(&left_anim, t)[0];
        let right_rot = animation_rotation(&right_anim, t)[0];
        assert!(left_rot * right_rot < 0.0);
    }

    #[test]
    fn idle_turns_head_with_mob_timing() {
        let cow_parts = crate::entity_model::model(0, false, Some("26.3")).unwrap();
        let chicken_slot = mcseedr_core::ENTITY_KINDS
            .iter()
            .position(|kind| *kind == "chicken")
            .unwrap() as u32;
        let chicken_parts = crate::entity_model::model(chicken_slot, false, Some("26.3")).unwrap();
        let cow_entity = SimpleEntity::new("cow", 3.0, 1.0, 4.0, 0.0);
        let chicken = SimpleEntity::new("chicken", 3.0, 1.0, 4.0, 0.0);
        let cow_head = cow_parts.iter().find(|part| part.name == "head").unwrap();
        let chicken_head = chicken_parts
            .iter()
            .find(|part| part.name == "head")
            .unwrap();
        let cow_anim = part_animation("cow", &cow_entity, &cow_parts, cow_head);
        let chicken_anim = part_animation("chicken", &chicken, &chicken_parts, chicken_head);
        assert!(cow_anim.idle_amp > 0.0);
        assert!(chicken_anim.idle_amp > cow_anim.idle_amp);
        assert_ne!(cow_anim.idle_freq, chicken_anim.idle_freq);
        let turn = animation_rotation(&cow_anim, 1.3)[1];
        assert!(turn.abs() > 0.0);
    }

    #[test]
    fn flyer_wings_flap_and_rigid_kinds_stay_still() {
        let bat_slot = mcseedr_core::ENTITY_KINDS
            .iter()
            .position(|kind| *kind == "bat")
            .unwrap() as u32;
        let parts = crate::entity_model::model(bat_slot, false, Some("26.3")).unwrap();
        let entity = SimpleEntity::new("bat", 0.0, 0.0, 0.0, 0.0);
        let wing = parts.iter().find(|part| part.name == "left_wing").unwrap();
        let anim = part_animation("bat", &entity, &parts, wing);
        assert!(anim.role == ROLE_WING);
        assert!(animation_rotation(&anim, 0.1)[2].abs() > 0.0);
        let arrow = SimpleEntity::new("arrow", 0.0, 0.0, 0.0, 0.0);
        let arrow_slot = mcseedr_core::ENTITY_KINDS
            .iter()
            .position(|kind| *kind == "arrow")
            .unwrap() as u32;
        let arrow_parts = crate::entity_model::model(arrow_slot, false, Some("26.3")).unwrap();
        let rigid = part_animation("arrow", &arrow, &arrow_parts, &arrow_parts[0]);
        assert_eq!(rigid.role, ROLE_NONE);
    }

    #[test]
    fn keyframe_tables_match_jar_counts() {
        let animations = crate::extracted_animations::ANIMATIONS;
        assert_eq!(animations.len(), 74);
        let channels: usize = animations.iter().map(|def| def.channels.len()).sum();
        assert_eq!(channels, 848);
        let frames: usize = animations
            .iter()
            .flat_map(|def| def.channels.iter())
            .map(|channel| channel.frames.len())
            .sum();
        assert_eq!(frames, 5070);
        let bat = animations
            .iter()
            .find(|def| def.name == "BatAnimation.BAT_FLYING")
            .unwrap();
        assert!(bat.looping);
        assert_eq!(bat.length, 0.5);
        let camel = SimpleEntity::new("camel", 0.0, 0.0, 0.0, 0.0);
        let start = keyframe_frames("camel", &camel, 0.0).unwrap();
        let later = keyframe_frames("camel", &camel, 1.0).unwrap();
        assert!(!start.is_empty());
        assert_eq!(start.len(), later.len());
        assert!(start.iter().zip(later.iter()).any(|(a, b)| a.rot != b.rot));
        assert!(keyframed("camel", false));
        assert!(keyframed("camel", true));
        assert!(!keyframed("cow", false));
        let a = dragon_frames(0.0);
        let b = dragon_frames(0.4);
        assert_eq!(a.len(), 22);
        assert!(a.iter().zip(b.iter()).any(|(x, y)| x.rot != y.rot));
    }
}
