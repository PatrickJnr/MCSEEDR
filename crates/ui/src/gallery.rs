use super::*;
use mcseedr_core::{
    ENTITY_FLAG_BABY, ENTITY_FLAG_CHEST, ENTITY_FLAG_HIDE_DECOR, ENTITY_FLAG_SADDLE,
    ENTITY_FLAG_TAME, ENTITY_KINDS, SimpleEntity,
};
use mcseedr_java::{entity_texture_path, equipment_texture_path};
use mcseedr_renderer::{
    GalleryMobMesh, GalleryPreview, gallery_baby_model, gallery_keyframed, gallery_mob_details,
    gallery_mob_mesh, render_gallery_mesh,
};
use rayon::prelude::*;

const AUDIT_TEXT: &str = include_str!("../../../docs/AUDIT.md");
const DYE_NAMES: [&str; 16] = [
    "White",
    "Orange",
    "Magenta",
    "Light blue",
    "Yellow",
    "Lime",
    "Pink",
    "Gray",
    "Light gray",
    "Cyan",
    "Purple",
    "Blue",
    "Brown",
    "Green",
    "Red",
    "Black",
];

const G_TITLE: f32 = 15.0;
const G_SECTION: f32 = 11.0;
const G_BODY: f32 = 12.5;
const G_SMALL: f32 = 11.0;
const G_GAP: f32 = 10.0;

const JAR_MODELS: [(&str, &str); 108] = [
    ("cow", "net.minecraft.client.model.animal.cow.CowModel"),
    ("pig", "net.minecraft.client.model.animal.pig.PigModel"),
    (
        "sheep",
        "net.minecraft.client.model.animal.sheep.SheepModel",
    ),
    (
        "chicken",
        "net.minecraft.client.model.animal.chicken.AdultChickenModel",
    ),
    (
        "creeper",
        "net.minecraft.client.model.monster.creeper.CreeperModel",
    ),
    ("zombie", "net.minecraft.client.model.HumanoidModel"),
    (
        "skeleton",
        "net.minecraft.client.model.monster.skeleton.SkeletonModel",
    ),
    ("villager", "net.minecraft.client.model.npc.VillagerModel"),
    ("player", "net.minecraft.client.model.player.PlayerModel"),
    (
        "horse",
        "net.minecraft.client.model.animal.equine.AbstractEquineModel",
    ),
    (
        "wolf",
        "net.minecraft.client.model.animal.wolf.AdultWolfModel",
    ),
    (
        "cat",
        "net.minecraft.client.model.animal.feline.AdultFelineModel",
    ),
    (
        "enderman",
        "net.minecraft.client.model.monster.enderman.EndermanModel",
    ),
    (
        "spider",
        "net.minecraft.client.model.monster.spider.SpiderModel",
    ),
    (
        "slime",
        "net.minecraft.client.model.monster.slime.SlimeModel",
    ),
    (
        "magma_cube",
        "net.minecraft.client.model.monster.slime.MagmaCubeModel",
    ),
    (
        "squid",
        "net.minecraft.client.model.animal.squid.SquidModel",
    ),
    (
        "glow_squid",
        "net.minecraft.client.model.animal.squid.SquidModel",
    ),
    (
        "rabbit",
        "net.minecraft.client.model.animal.rabbit.AdultRabbitModel",
    ),
    ("fox", "net.minecraft.client.model.animal.fox.AdultFoxModel"),
    (
        "polar_bear",
        "net.minecraft.client.model.animal.polarbear.PolarBearModel",
    ),
    (
        "panda",
        "net.minecraft.client.model.animal.panda.PandaModel",
    ),
    (
        "iron_golem",
        "net.minecraft.client.model.animal.golem.IronGolemModel",
    ),
    (
        "snow_golem",
        "net.minecraft.client.model.animal.golem.SnowGolemModel",
    ),
    (
        "witch",
        "net.minecraft.client.model.monster.witch.WitchModel",
    ),
    (
        "guardian",
        "net.minecraft.client.model.monster.guardian.GuardianModel",
    ),
    (
        "axolotl",
        "net.minecraft.client.model.animal.axolotl.AdultAxolotlModel",
    ),
    ("bat", "net.minecraft.client.model.ambient.BatModel"),
    ("bee", "net.minecraft.client.model.animal.bee.AdultBeeModel"),
    (
        "parrot",
        "net.minecraft.client.model.animal.parrot.ParrotModel",
    ),
    (
        "dolphin",
        "net.minecraft.client.model.animal.dolphin.DolphinModel",
    ),
    (
        "turtle",
        "net.minecraft.client.model.animal.turtle.AdultTurtleModel",
    ),
    ("frog", "net.minecraft.client.model.animal.frog.FrogModel"),
    ("goat", "net.minecraft.client.model.animal.goat.GoatModel"),
    (
        "camel",
        "net.minecraft.client.model.animal.camel.AdultCamelModel",
    ),
    (
        "armadillo",
        "net.minecraft.client.model.animal.armadillo.AdultArmadilloModel",
    ),
    (
        "wandering_trader",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "pillager",
        "net.minecraft.client.model.monster.illager.IllagerModel",
    ),
    (
        "vindicator",
        "net.minecraft.client.model.monster.illager.IllagerModel",
    ),
    (
        "evoker",
        "net.minecraft.client.model.monster.illager.IllagerModel",
    ),
    (
        "ravager",
        "net.minecraft.client.model.monster.ravager.RavagerModel",
    ),
    (
        "blaze",
        "net.minecraft.client.model.monster.blaze.BlazeModel",
    ),
    (
        "ghast",
        "net.minecraft.client.model.monster.ghast.GhastModel",
    ),
    (
        "wither_skeleton",
        "net.minecraft.client.model.monster.skeleton.SkeletonModel",
    ),
    (
        "piglin",
        "net.minecraft.client.model.monster.piglin.AdultPiglinModel",
    ),
    (
        "hoglin",
        "net.minecraft.client.model.monster.hoglin.HoglinModel",
    ),
    (
        "strider",
        "net.minecraft.client.model.monster.strider.AdultStriderModel",
    ),
    (
        "shulker",
        "net.minecraft.client.model.monster.shulker.ShulkerModel",
    ),
    (
        "phantom",
        "net.minecraft.client.model.monster.phantom.PhantomModel",
    ),
    (
        "drowned",
        "net.minecraft.client.model.monster.zombie.DrownedModel",
    ),
    (
        "husk",
        "net.minecraft.client.model.monster.zombie.ZombieModel",
    ),
    (
        "stray",
        "net.minecraft.client.model.monster.skeleton.SkeletonModel",
    ),
    (
        "silverfish",
        "net.minecraft.client.model.monster.silverfish.SilverfishModel",
    ),
    (
        "endermite",
        "net.minecraft.client.model.monster.endermite.EndermiteModel",
    ),
    (
        "wither",
        "net.minecraft.client.model.monster.wither.WitherBossModel",
    ),
    ("cod", "net.minecraft.client.model.animal.fish.CodModel"),
    (
        "salmon",
        "net.minecraft.client.model.animal.fish.SalmonModel",
    ),
    (
        "tropical_fish",
        "net.minecraft.client.model.animal.fish.TropicalFishSmallModel",
    ),
    (
        "pufferfish",
        "net.minecraft.client.model.animal.fish.PufferfishBigModel",
    ),
    (
        "tadpole",
        "net.minecraft.client.model.animal.frog.TadpoleModel",
    ),
    (
        "allay",
        "net.minecraft.client.model.animal.allay.AllayModel",
    ),
    ("vex", "net.minecraft.client.model.monster.vex.VexModel"),
    (
        "warden",
        "net.minecraft.client.model.monster.warden.WardenModel",
    ),
    (
        "elder_guardian",
        "net.minecraft.client.model.monster.guardian.GuardianModel",
    ),
    (
        "ender_dragon",
        "net.minecraft.client.model.monster.dragon.EnderDragonModel",
    ),
    (
        "llama",
        "net.minecraft.client.model.animal.llama.LlamaModel",
    ),
    (
        "trader_llama",
        "net.minecraft.client.model.animal.llama.LlamaModel",
    ),
    (
        "donkey",
        "net.minecraft.client.model.animal.equine.DonkeyModel",
    ),
    (
        "mule",
        "net.minecraft.client.model.animal.equine.DonkeyModel",
    ),
    (
        "mooshroom",
        "net.minecraft.client.model.animal.cow.CowModel",
    ),
    (
        "ocelot",
        "net.minecraft.client.model.animal.feline.AdultOcelotModel",
    ),
    (
        "sniffer",
        "net.minecraft.client.model.animal.sniffer.SnifferModel",
    ),
    (
        "skeleton_horse",
        "net.minecraft.client.model.animal.equine.HorseModel",
    ),
    (
        "zombie_horse",
        "net.minecraft.client.model.animal.equine.HorseModel",
    ),
    (
        "zombie_villager",
        "net.minecraft.client.model.monster.zombie.ZombieVillagerModel",
    ),
    (
        "villager_armorer",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_butcher",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_cartographer",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_cleric",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_farmer",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_fisherman",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_fletcher",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_leatherworker",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_librarian",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_mason",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_nitwit",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_shepherd",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_toolsmith",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "villager_weaponsmith",
        "net.minecraft.client.model.npc.VillagerModel",
    ),
    (
        "bogged",
        "net.minecraft.client.model.monster.skeleton.BoggedModel",
    ),
    (
        "parched",
        "net.minecraft.client.model.monster.skeleton.SkeletonModel",
    ),
    (
        "breeze",
        "net.minecraft.client.model.monster.breeze.BreezeModel",
    ),
    (
        "creaking",
        "net.minecraft.client.model.monster.creaking.CreakingModel",
    ),
    (
        "happy_ghast",
        "net.minecraft.client.model.animal.ghast.HappyGhastModel",
    ),
    (
        "copper_golem",
        "net.minecraft.client.model.animal.golem.CopperGolemModel",
    ),
    (
        "nautilus",
        "net.minecraft.client.model.animal.nautilus.NautilusModel",
    ),
    (
        "camel_husk",
        "net.minecraft.client.model.animal.camel.AdultCamelModel",
    ),
    (
        "sulfur_cube",
        "net.minecraft.client.model.monster.slime.SulfurCubeModel",
    ),
    (
        "cave_spider",
        "net.minecraft.client.model.monster.spider.SpiderModel",
    ),
    (
        "illusioner",
        "net.minecraft.client.model.monster.illager.IllagerModel",
    ),
    (
        "armor_stand",
        "net.minecraft.client.model.object.armorstand.ArmorStandModel",
    ),
    (
        "zoglin",
        "net.minecraft.client.model.monster.hoglin.HoglinModel",
    ),
    ("giant", "net.minecraft.client.model.HumanoidModel"),
    (
        "zombie_nautilus",
        "net.minecraft.client.model.animal.nautilus.NautilusModel",
    ),
    (
        "zombified_piglin",
        "net.minecraft.client.model.monster.piglin.AdultZombifiedPiglinModel",
    ),
    (
        "arrow",
        "net.minecraft.client.model.object.projectile.ArrowModel",
    ),
    (
        "minecart",
        "net.minecraft.client.model.object.cart.MinecartModel",
    ),
    ("boat", "net.minecraft.client.model.object.boat.BoatModel"),
];

const BABY_MODEL_CLASSES: [(&str, &str); 30] = [
    (
        "baby_armadillo",
        "net.minecraft.client.model.animal.armadillo.BabyArmadilloModel",
    ),
    (
        "baby_axolotl",
        "net.minecraft.client.model.animal.axolotl.BabyAxolotlModel",
    ),
    (
        "baby_bee",
        "net.minecraft.client.model.animal.bee.BabyBeeModel",
    ),
    (
        "baby_camel",
        "net.minecraft.client.model.animal.camel.BabyCamelModel",
    ),
    (
        "baby_chicken",
        "net.minecraft.client.model.animal.chicken.BabyChickenModel",
    ),
    (
        "baby_cow",
        "net.minecraft.client.model.animal.cow.BabyCowModel",
    ),
    (
        "baby_dolphin",
        "net.minecraft.client.model.animal.dolphin.BabyDolphinModel",
    ),
    (
        "baby_donkey",
        "net.minecraft.client.model.animal.equine.BabyDonkeyModel",
    ),
    (
        "baby_horse",
        "net.minecraft.client.model.animal.equine.BabyHorseModel",
    ),
    (
        "baby_cat",
        "net.minecraft.client.model.animal.feline.BabyCatModel",
    ),
    (
        "baby_ocelot",
        "net.minecraft.client.model.animal.feline.BabyOcelotModel",
    ),
    (
        "baby_fox",
        "net.minecraft.client.model.animal.fox.BabyFoxModel",
    ),
    (
        "baby_goat",
        "net.minecraft.client.model.animal.goat.BabyGoatModel",
    ),
    (
        "baby_llama",
        "net.minecraft.client.model.animal.llama.BabyLlamaModel",
    ),
    (
        "baby_panda",
        "net.minecraft.client.model.animal.panda.BabyPandaModel",
    ),
    (
        "baby_pig",
        "net.minecraft.client.model.animal.pig.BabyPigModel",
    ),
    (
        "baby_polar_bear",
        "net.minecraft.client.model.animal.polarbear.BabyPolarBearModel",
    ),
    (
        "baby_rabbit",
        "net.minecraft.client.model.animal.rabbit.BabyRabbitModel",
    ),
    (
        "baby_sheep",
        "net.minecraft.client.model.animal.sheep.BabySheepModel",
    ),
    (
        "baby_squid",
        "net.minecraft.client.model.animal.squid.BabySquidModel",
    ),
    (
        "baby_turtle",
        "net.minecraft.client.model.animal.turtle.BabyTurtleModel",
    ),
    (
        "baby_wolf",
        "net.minecraft.client.model.animal.wolf.BabyWolfModel",
    ),
    (
        "baby_hoglin",
        "net.minecraft.client.model.monster.hoglin.BabyHoglinModel",
    ),
    (
        "baby_piglin",
        "net.minecraft.client.model.monster.piglin.BabyPiglinModel",
    ),
    (
        "baby_zombified_piglin",
        "net.minecraft.client.model.monster.piglin.BabyZombifiedPiglinModel",
    ),
    (
        "baby_strider",
        "net.minecraft.client.model.monster.strider.BabyStriderModel",
    ),
    (
        "baby_drowned",
        "net.minecraft.client.model.monster.zombie.DrownedModel",
    ),
    (
        "baby_zombie",
        "net.minecraft.client.model.monster.zombie.BabyZombieModel",
    ),
    (
        "baby_zombie_villager",
        "net.minecraft.client.model.monster.zombie.BabyZombieVillagerModel",
    ),
    (
        "baby_villager",
        "net.minecraft.client.model.npc.BabyVillagerModel",
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GalleryDimension {
    All,
    Overworld,
    Nether,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GalleryAge {
    All,
    Adult,
    Baby,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GalleryVariantOption {
    label: String,
    sheep_color: u8,
    horse_marking: u8,
    llama_carpet: u8,
    mooshroom_variant: u8,
    panda_gene: u8,
    tame: bool,
    collar: u8,
    baby: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct PreviewKey {
    kind: String,
    sheep_color: u8,
    horse_marking: u8,
    llama_carpet: u8,
    mooshroom_variant: u8,
    panda_gene: u8,
    tame: bool,
    collar: u8,
    baby: bool,
    gear_on: bool,
    gear_held: bool,
    gear_armor: bool,
    gear_decor: bool,
    yaw_tenths: i32,
    anim_tick: u64,
    width: usize,
    height: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct PreviewMeshKey {
    kind: String,
    sheep_color: u8,
    horse_marking: u8,
    llama_carpet: u8,
    mooshroom_variant: u8,
    panda_gene: u8,
    tame: bool,
    collar: u8,
    baby: bool,
    gear_on: bool,
    gear_held: bool,
    gear_armor: bool,
    gear_decor: bool,
    anim_tick: u64,
}

struct GalleryRowCell {
    label: String,
    texture: egui::TextureHandle,
    option: GalleryVariantOption,
    mesh: GalleryMobMesh,
    draw_key: Option<(u64, i32)>,
}

fn render_gallery_batch(
    atlas: &mcseedr_core::AtlasImage,
    jobs: &[(&GalleryMobMesh, usize, usize)],
    yaw_deg: f64,
    time: f32,
    atlas_pixels: Option<&[u8]>,
) -> Vec<Option<GalleryPreview>> {
    if jobs.is_empty() {
        return Vec::new();
    }
    if jobs.len() == 1 {
        let (mesh, width, height) = jobs[0];
        return vec![render_gallery_mesh(
            atlas,
            mesh,
            yaw_deg,
            time,
            width,
            height,
            atlas_pixels,
        )];
    }
    jobs.par_iter()
        .map(|&(mesh, width, height)| {
            render_gallery_mesh(atlas, mesh, yaw_deg, time, width, height, atlas_pixels)
        })
        .collect()
}

pub(super) struct GalleryState {
    pub selected: usize,
    pub search: String,
    pub dimension: GalleryDimension,
    pub age: GalleryAge,
    pub sheep_color: u8,
    pub horse_marking: u8,
    pub llama_carpet: u8,
    pub mooshroom_variant: u8,
    pub panda_gene: u8,
    pub tame: bool,
    pub collar: u8,
    pub baby: bool,
    pub show_row: bool,
    pub turntable: bool,
    pub paused: bool,
    pub gear_on: bool,
    pub gear_held: bool,
    pub gear_armor: bool,
    pub gear_decor: bool,
    pub yaw: f32,
    anim_time: f32,
    spin_accum: f32,
    preview: Option<egui::TextureHandle>,
    preview_key: Option<PreviewKey>,
    preview_mesh_key: Option<PreviewMeshKey>,
    preview_mesh: Option<GalleryMobMesh>,
    preview_shadow: Option<(f32, f32, f32)>,
    row: Vec<GalleryRowCell>,
    row_key: Option<String>,
    frame_ready: bool,
}

impl GalleryState {
    pub(super) fn new() -> Self {
        Self {
            selected: 0,
            search: String::new(),
            dimension: GalleryDimension::All,
            age: GalleryAge::All,
            sheep_color: 0,
            horse_marking: 0,
            llama_carpet: 30,
            mooshroom_variant: 0,
            panda_gene: 0,
            tame: true,
            collar: 14,
            baby: false,
            show_row: false,
            turntable: true,
            paused: true,
            gear_on: true,
            gear_held: true,
            gear_armor: true,
            gear_decor: true,
            yaw: 145.0,
            anim_time: 0.0,
            spin_accum: 0.0,
            preview: None,
            preview_key: None,
            preview_mesh_key: None,
            preview_mesh: None,
            preview_shadow: None,
            row: Vec::new(),
            row_key: None,
            frame_ready: false,
        }
    }

    pub(super) fn reset_variant_fields(&mut self) {
        self.sheep_color = 0;
        self.horse_marking = 0;
        self.llama_carpet = 30;
        self.mooshroom_variant = 0;
        self.panda_gene = 0;
        self.tame = true;
        self.collar = 14;
        self.baby = false;
        self.show_row = false;
        self.preview_key = None;
        self.preview_shadow = None;
        self.row_key = None;
        self.frame_ready = false;
    }

    pub(super) fn select_kind(&mut self, index: usize) {
        if self.selected != index {
            self.selected = index;
            self.reset_variant_fields();
        }
    }

    fn kind(&self) -> &'static str {
        ENTITY_KINDS.get(self.selected).copied().unwrap_or("cow")
    }

    fn build_entity(&self, kind: &str) -> SimpleEntity {
        let mut entity = SimpleEntity::new(kind, 8.5, 0.0, 8.5, 0.0);
        match kind {
            "sheep" => entity.color = self.sheep_color.min(15),
            "horse" => {
                entity.variant = 4;
                entity.marking = self.horse_marking.min(4);
            }
            "llama" => entity.equipment[6] = self.llama_carpet,
            "mooshroom" => entity.variant = u8::from(self.mooshroom_variant == 1),
            "panda" => entity.variant = self.panda_gene.min(6),
            "wolf" | "cat" => {
                entity.collar = self.collar.min(15);
                if self.tame {
                    entity.flags |= ENTITY_FLAG_TAME;
                }
            }
            _ => {}
        }
        self.apply_gear(kind, &mut entity);
        if self.baby && gallery_baby_model(kind).is_some() {
            entity.flags |= ENTITY_FLAG_BABY;
        }
        entity
    }

    fn variant_options(&self, kind: &str) -> Vec<GalleryVariantOption> {
        let base = GalleryVariantOption {
            label: String::new(),
            sheep_color: self.sheep_color,
            horse_marking: self.horse_marking,
            llama_carpet: self.llama_carpet,
            mooshroom_variant: self.mooshroom_variant,
            panda_gene: self.panda_gene,
            tame: self.tame,
            collar: self.collar,
            baby: self.baby,
        };
        match kind {
            "sheep" => (0..16)
                .map(|index| GalleryVariantOption {
                    label: DYE_NAMES[index].to_string(),
                    sheep_color: index as u8,
                    ..base.clone()
                })
                .collect(),
            "horse" => ["None", "White", "White dots", "White field", "Black dots"]
                .iter()
                .enumerate()
                .map(|(index, label)| GalleryVariantOption {
                    label: (*label).to_string(),
                    horse_marking: index as u8,
                    ..base.clone()
                })
                .collect(),
            "llama" => (0..17)
                .map(|index| GalleryVariantOption {
                    label: if index == 0 {
                        "None".to_string()
                    } else {
                        DYE_NAMES[index - 1].to_string()
                    },
                    llama_carpet: if index == 0 { 0 } else { 15 + index as u8 },
                    ..base.clone()
                })
                .collect(),
            "mooshroom" => ["Red", "Brown"]
                .iter()
                .enumerate()
                .map(|(index, label)| GalleryVariantOption {
                    label: (*label).to_string(),
                    mooshroom_variant: index as u8,
                    ..base.clone()
                })
                .collect(),
            "panda" => [
                "Normal",
                "Lazy",
                "Worried",
                "Playful",
                "Aggressive",
                "Weak",
                "Brown",
            ]
            .iter()
            .enumerate()
            .map(|(index, label)| GalleryVariantOption {
                label: (*label).to_string(),
                panda_gene: index as u8,
                ..base.clone()
            })
            .collect(),
            "wolf" | "cat" => (0..16)
                .map(|index| GalleryVariantOption {
                    label: DYE_NAMES[index].to_string(),
                    tame: true,
                    collar: index as u8,
                    ..base.clone()
                })
                .collect(),
            _ if gallery_baby_model(kind).is_some() => ["Adult", "Baby"]
                .iter()
                .enumerate()
                .map(|(index, label)| GalleryVariantOption {
                    label: (*label).to_string(),
                    baby: index == 1,
                    ..base.clone()
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn selected_option_index(&self, kind: &str) -> Option<usize> {
        match kind {
            "sheep" => Some(self.sheep_color.min(15) as usize),
            "horse" => Some(self.horse_marking.min(4) as usize),
            "llama" => Some(if self.llama_carpet == 0 {
                0
            } else {
                (self.llama_carpet - 15) as usize
            }),
            "mooshroom" => Some(usize::from(self.mooshroom_variant == 1)),
            "panda" => Some(self.panda_gene.min(6) as usize),
            "wolf" | "cat" => Some(self.collar.min(15) as usize),
            _ if gallery_baby_model(kind).is_some() => Some(usize::from(self.baby)),
            _ => None,
        }
    }

    fn apply_option(&mut self, option: &GalleryVariantOption) {
        self.sheep_color = option.sheep_color;
        self.horse_marking = option.horse_marking;
        self.llama_carpet = option.llama_carpet;
        self.mooshroom_variant = option.mooshroom_variant;
        self.panda_gene = option.panda_gene;
        self.tame = option.tame;
        self.collar = option.collar;
        self.baby = option.baby;
        self.preview_key = None;
    }

    fn entity_for_option(&self, kind: &str, option: &GalleryVariantOption) -> SimpleEntity {
        let mut entity = SimpleEntity::new(kind, 8.5, 0.0, 8.5, 0.0);
        match kind {
            "sheep" => entity.color = option.sheep_color.min(15),
            "horse" => {
                entity.variant = 4;
                entity.marking = option.horse_marking.min(4);
            }
            "llama" => entity.equipment[6] = option.llama_carpet,
            "mooshroom" => entity.variant = u8::from(option.mooshroom_variant == 1),
            "panda" => entity.variant = option.panda_gene.min(6),
            "wolf" | "cat" => {
                entity.collar = option.collar.min(15);
                if option.tame {
                    entity.flags |= ENTITY_FLAG_TAME;
                }
            }
            _ => {}
        }
        self.apply_gear(kind, &mut entity);
        if option.baby && gallery_baby_model(kind).is_some() {
            entity.flags |= ENTITY_FLAG_BABY;
        }
        entity
    }

    fn apply_gear(&self, kind: &str, entity: &mut SimpleEntity) {
        let gear_on = self.gear_on;
        let decor = gear_on && self.gear_decor;
        let held = gear_on && self.gear_held;
        let armor = gear_on && self.gear_armor;
        if !decor {
            entity.flags |= ENTITY_FLAG_HIDE_DECOR;
            entity.flags &= !ENTITY_FLAG_SADDLE;
            entity.flags &= !ENTITY_FLAG_CHEST;
            if matches!(kind, "llama" | "horse" | "skeleton_horse" | "zombie_horse") {
                entity.equipment[6] = 0;
            }
        }
        if armor {
            let code = match kind {
                "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => 4,
                "piglin" => 2,
                "player" => 3,
                "zombie" | "husk" | "drowned" | "zombie_villager" => 1,
                "copper_golem" => 6,
                _ => 0,
            };
            if code != 0 {
                entity.equipment[..4].fill(code);
            }
        }
        if held && gallery_has_arms(kind) {
            entity.held_items = [
                mcseedr_core::item_model_code("diamond_sword"),
                mcseedr_core::item_model_code("shield"),
            ];
            entity.equipment[4] = 66;
        }
        if decor {
            match kind {
                "horse" => {
                    entity.flags |= ENTITY_FLAG_SADDLE;
                    entity.equipment[6] = 84;
                }
                "skeleton_horse" | "zombie_horse" => {
                    entity.flags |= ENTITY_FLAG_SADDLE;
                }
                "camel" | "camel_husk" | "pig" | "strider" | "donkey" | "mule" | "nautilus" => {
                    entity.flags |= ENTITY_FLAG_SADDLE;
                }
                "llama" | "trader_llama" => {
                    entity.flags |= ENTITY_FLAG_CHEST;
                }
                _ => {}
            }
        }
    }

    pub(super) fn apply_stage(&mut self, stage: usize) {
        self.search.clear();
        self.dimension = GalleryDimension::All;
        self.age = GalleryAge::All;
        self.turntable = true;
        self.paused = true;
        self.gear_on = true;
        self.gear_held = true;
        self.gear_armor = true;
        self.gear_decor = true;
        self.yaw = 145.0;
        self.spin_accum = 0.0;
        self.reset_variant_fields();
        match stage {
            141 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "cow") {
                    self.selected = index;
                }
            }
            142 | 146 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "horse") {
                    self.selected = index;
                }
                self.show_row = true;
            }
            143 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "wolf") {
                    self.selected = index;
                }
                self.tame = true;
                self.collar = 14;
                self.baby = true;
            }
            154 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "zombie") {
                    self.selected = index;
                }
            }
            155 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "horse") {
                    self.selected = index;
                }
                self.horse_marking = 2;
                self.show_row = true;
            }
            156 => {
                if let Some(index) = ENTITY_KINDS.iter().position(|kind| *kind == "horse") {
                    self.selected = index;
                }
                self.show_row = true;
                self.gear_on = false;
            }
            157 => {
                let kind =
                    std::env::var("MCSEEDR_GALLERY_KIND").unwrap_or_else(|_| "horse".to_string());
                if let Some(index) = ENTITY_KINDS.iter().position(|name| *name == kind) {
                    self.selected = index;
                }
                self.show_row = std::env::var("MCSEEDR_GALLERY_ROW")
                    .map(|value| value != "0")
                    .unwrap_or(true);
                self.gear_on = std::env::var("MCSEEDR_GALLERY_GEAR")
                    .map(|value| value != "0")
                    .unwrap_or(true);
                self.paused = std::env::var("MCSEEDR_GALLERY_SPIN")
                    .map(|value| value == "0")
                    .unwrap_or(true);
            }
            177 => {
                let kind =
                    std::env::var("MCSEEDR_GALLERY_KIND").unwrap_or_else(|_| "sheep".to_string());
                if let Some(index) = ENTITY_KINDS.iter().position(|name| *name == kind) {
                    self.selected = index;
                }
                self.baby = std::env::var("MCSEEDR_GALLERY_BABY")
                    .map(|value| value != "0")
                    .unwrap_or(false);
                self.show_row = std::env::var("MCSEEDR_GALLERY_ROW")
                    .map(|value| value != "0")
                    .unwrap_or(false);
                self.gear_on = std::env::var("MCSEEDR_GALLERY_GEAR")
                    .map(|value| value != "0")
                    .unwrap_or(true);
                self.tame = std::env::var("MCSEEDR_GALLERY_TAME")
                    .map(|value| value != "0")
                    .unwrap_or(true);
                self.collar = std::env::var("MCSEEDR_GALLERY_COLLAR")
                    .ok()
                    .and_then(|value| value.parse::<u8>().ok())
                    .unwrap_or(14)
                    .min(15);
                self.paused = true;
            }
            _ => {}
        }
        self.preview_key = None;
        self.preview_mesh_key = None;
        self.preview_mesh = None;
        self.row_key = None;
        self.frame_ready = false;
    }

    pub(super) fn frame_ready(&self) -> bool {
        self.frame_ready
    }
}

fn jar_model(kind: &str) -> &'static str {
    if kind == "item" {
        return "item sprite (no entity model)";
    }
    if kind == "falling_block" {
        return "block model (no entity model)";
    }
    JAR_MODELS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, class)| *class)
        .unwrap_or("none")
}

fn baby_jar_model(kind: &str) -> Option<&'static str> {
    let model = gallery_baby_model(kind)?;
    BABY_MODEL_CLASSES
        .iter()
        .find(|(name, _)| *name == model)
        .map(|(_, class)| *class)
}

fn jar_model_short(kind: &str) -> &'static str {
    jar_model(kind).rsplit('.').next().unwrap_or("none")
}

fn display_name(kind: &str) -> String {
    kind.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn kind_dimensions(kind: &str) -> &'static [GalleryDimension] {
    use GalleryDimension::{End, Nether, Overworld};
    match kind {
        "blaze" | "ghast" | "wither_skeleton" | "piglin" | "hoglin" | "strider" | "zoglin"
        | "zombified_piglin" | "magma_cube" | "sulfur_cube" => &[Nether],
        "enderman" => &[Overworld, Nether, End],
        "endermite" | "shulker" | "ender_dragon" => &[End],
        "wither" => &[Overworld, Nether, End],
        _ => &[Overworld],
    }
}

fn matches_filters(state: &GalleryState, kind: &str) -> bool {
    let query = state.search.trim().to_ascii_lowercase();
    if !query.is_empty() {
        let haystack = format!(
            "{} {} {}",
            display_name(kind).to_ascii_lowercase(),
            kind.to_ascii_lowercase(),
            jar_model(kind).to_ascii_lowercase()
        );
        if !haystack.contains(&query) {
            return false;
        }
    }
    if state.dimension != GalleryDimension::All && !kind_dimensions(kind).contains(&state.dimension)
    {
        return false;
    }
    match state.age {
        GalleryAge::All => true,
        GalleryAge::Adult => true,
        GalleryAge::Baby => gallery_baby_model(kind).is_some(),
    }
}

fn audit_part_label(key: &str) -> &'static str {
    let Some(section) = AUDIT_TEXT.split("## Gallery part labels").nth(1) else {
        return "drawn from jar";
    };
    let section = section.split("\n## ").next().unwrap_or("");
    for line in section.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("- approximate:")
            && rest.split_whitespace().next() == Some(key)
        {
            return "approximate";
        }
        if let Some(rest) = line.strip_prefix("- drawn from jar:")
            && rest.split_whitespace().next() == Some(key)
        {
            return "drawn from jar";
        }
    }
    "drawn from jar"
}

fn gallery_heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(title.to_ascii_uppercase())
            .font(egui::FontId::proportional(G_SECTION))
            .strong()
            .color(c_muted()),
    );
    ui.add_space(3.0);
}

fn gallery_hint(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(egui::FontId::proportional(G_SMALL))
                .color(c_muted()),
        )
        .wrap(),
    );
}

fn gallery_has_arms(kind: &str) -> bool {
    matches!(
        kind,
        "villager"
            | "wandering_trader"
            | "pillager"
            | "vindicator"
            | "evoker"
            | "illusioner"
            | "witch"
            | "piglin"
            | "zombified_piglin"
            | "player"
            | "zombie"
            | "zombie_villager"
            | "husk"
            | "drowned"
            | "giant"
            | "skeleton"
            | "stray"
            | "wither_skeleton"
            | "bogged"
            | "parched"
            | "copper_golem"
            | "armor_stand"
    ) || kind.starts_with("villager_")
}

fn gallery_toggle(ui: &mut egui::Ui, active: bool, label: &str, enabled: bool) -> egui::Response {
    let font = egui::FontId::proportional(G_BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), c_text());
    let width = galley.size().x + 34.0;
    let mut button = egui::Button::new("")
        .frame(false)
        .min_size(egui::vec2(width, 24.0));
    if !enabled {
        button = button.sense(egui::Sense::hover());
    }
    let response = ui.add(button);
    let rect = response.rect;
    let hovered = enabled && response.hovered();
    let fill = if active {
        c_accent_dim()
    } else if hovered {
        c_hover()
    } else {
        c_tab()
    };
    let border = if active {
        c_accent().gamma_multiply(0.78)
    } else if hovered {
        c_border_soft()
    } else {
        c_border()
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS_SMALL),
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    let marker = if active {
        c_accent()
    } else if enabled {
        c_muted()
    } else {
        c_muted().gamma_multiply(0.5)
    };
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 11.0, rect.center().y), 4.0, marker);
    let text_color = if !enabled {
        c_muted().gamma_multiply(0.55)
    } else if active {
        c_text()
    } else {
        c_muted()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    response
}

fn gallery_chip(ui: &mut egui::Ui, selected: bool, label: &str, width: f32) -> egui::Response {
    let font = egui::FontId::proportional(G_BODY);
    let response = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(egui::vec2(width, 26.0)),
    );
    let rect = response.rect;
    let hovered = response.hovered();
    let fill = if selected {
        c_accent_dim()
    } else if hovered {
        c_hover()
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    if selected {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(RADIUS_SMALL),
            egui::Stroke::new(1.0, c_accent().gamma_multiply(0.78)),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        if selected { c_accent() } else { c_text() },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    response
}

fn gallery_chip_grid<V: Copy + PartialEq>(
    ui: &mut egui::Ui,
    items: &[(V, &str)],
    selected: V,
    cols: usize,
) -> Option<V> {
    let gap = 6.0;
    let cols = cols.max(1);
    let width = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(40.0);
    let mut picked = None;
    for (row_index, row) in items.chunks(cols).enumerate() {
        if row_index > 0 {
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (value, label) in row {
                if gallery_chip(ui, selected == *value, label, width).clicked() {
                    picked = Some(*value);
                }
            }
        });
    }
    picked
}

fn gallery_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font = egui::FontId::proportional(G_BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), c_text());
    let width = galley.size().x + 20.0;
    let response = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(egui::vec2(width, 26.0)),
    );
    let rect = response.rect;
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if pressed {
        c_accent_dim()
    } else if hovered {
        c_hover()
    } else {
        c_tab()
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS_SMALL),
        egui::Stroke::new(1.0, if hovered { c_border_soft() } else { c_border() }),
        egui::StrokeKind::Inside,
    );
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        if pressed { c_accent() } else { c_text() },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    response
}

fn gallery_elide_middle(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    max_width: f32,
) -> String {
    let measure = |candidate: &str| {
        painter
            .layout_no_wrap(candidate.to_string(), font.clone(), c_text())
            .size()
            .x
    };
    if measure(text) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let build = |keep: usize| -> String {
        if keep == 0 {
            return "…".to_string();
        }
        let left = keep.div_ceil(2);
        let right = keep - left;
        let prefix: String = chars[..left].iter().collect();
        let suffix: String = chars[chars.len() - right..].iter().collect();
        format!("{prefix}…{suffix}")
    };
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate = build(mid);
        if measure(&candidate) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    build(low)
}

struct GalleryValueDraw {
    advance: f32,
    value_rect: egui::Rect,
    elided: bool,
}

fn gallery_draw_value(
    painter: &egui::Painter,
    x: f32,
    line_top: f32,
    label: &str,
    value: &str,
    max_width: f32,
) -> GalleryValueDraw {
    let label_font = egui::FontId::proportional(G_SECTION);
    let label_text = label.to_ascii_uppercase();
    let label_w = painter
        .layout_no_wrap(label_text.clone(), label_font.clone(), c_muted())
        .size()
        .x;
    let value_font = egui::FontId::proportional(G_BODY);
    let value_max = (max_width - label_w - 7.0).max(24.0);
    let full_w = painter
        .layout_no_wrap(value.to_string(), value_font.clone(), c_text())
        .size()
        .x;
    let elided = full_w > value_max;
    let shown = if elided {
        gallery_elide_middle(painter, value, value_font.clone(), value_max)
    } else {
        value.to_string()
    };
    let shown_w = painter
        .layout_no_wrap(shown.clone(), value_font.clone(), c_text())
        .size()
        .x;
    let center_y = line_top + 8.5;
    painter.text(
        egui::pos2(x, center_y),
        egui::Align2::LEFT_CENTER,
        label_text,
        label_font,
        c_muted(),
    );
    let value_x = x + label_w + 7.0;
    painter.text(
        egui::pos2(value_x, center_y),
        egui::Align2::LEFT_CENTER,
        shown,
        value_font,
        c_text(),
    );
    GalleryValueDraw {
        advance: value_x + shown_w - x,
        value_rect: egui::Rect::from_min_size(
            egui::pos2(value_x, line_top),
            egui::vec2(shown_w.max(1.0), 17.0),
        ),
        elided,
    }
}

struct GalleryChipDraw {
    label: String,
    approximate: bool,
    width: f32,
}

fn gallery_layout_chips(
    painter: &egui::Painter,
    labels: &[(String, bool)],
    max_width: f32,
    font: &egui::FontId,
) -> Vec<Vec<GalleryChipDraw>> {
    let gap = 6.0;
    let mut rows: Vec<Vec<GalleryChipDraw>> = Vec::new();
    let mut current: Vec<GalleryChipDraw> = Vec::new();
    let mut x = 0.0;
    for (label, approximate) in labels {
        let text_w = painter
            .layout_no_wrap(label.clone(), font.clone(), c_text())
            .size()
            .x;
        let width = (text_w + 16.0).ceil();
        if !current.is_empty() && x + width > max_width {
            rows.push(std::mem::take(&mut current));
            x = 0.0;
        }
        x += width + gap;
        current.push(GalleryChipDraw {
            label: label.clone(),
            approximate: *approximate,
            width,
        });
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

fn gallery_paint_card(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, egui::CornerRadius::same(RADIUS), c_card());
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS),
        egui::Stroke::new(1.0, c_border()),
        egui::StrokeKind::Inside,
    );
}

fn gallery_paint_stage(painter: &egui::Painter, rect: egui::Rect) {
    let top = mix_color(c_bg(), c_panel(), 0.65);
    let floor = mix_color(c_card(), c_border(), 0.35);
    let radius = 6.0_f32.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let color_at = |y: f32| {
        let t = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        mix_color(top, floor, t)
    };
    let segments = 4;
    let mut points = Vec::new();
    let corners = [
        (
            egui::pos2(rect.right() - radius, rect.top() + radius),
            -std::f32::consts::FRAC_PI_2,
        ),
        (
            egui::pos2(rect.right() - radius, rect.bottom() - radius),
            0.0,
        ),
        (
            egui::pos2(rect.left() + radius, rect.bottom() - radius),
            std::f32::consts::FRAC_PI_2,
        ),
        (
            egui::pos2(rect.left() + radius, rect.top() + radius),
            std::f32::consts::PI,
        ),
    ];
    for (center, start) in corners {
        for step in 0..=segments {
            let angle = start + std::f32::consts::FRAC_PI_2 * step as f32 / segments as f32;
            points.push(egui::pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
    }
    let mut mesh = egui::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex::untextured(
        rect.center(),
        color_at(rect.center().y),
    ));
    for point in &points {
        mesh.vertices
            .push(egui::epaint::Vertex::untextured(*point, color_at(point.y)));
    }
    let count = points.len() as u32;
    for index in 0..count {
        mesh.indices.extend([0, 1 + index, 1 + (index + 1) % count]);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS),
        egui::Stroke::new(1.0, c_border_soft()),
        egui::StrokeKind::Inside,
    );
}

fn gallery_draw_ellipse(
    painter: &egui::Painter,
    center: egui::Pos2,
    rx: f32,
    ry: f32,
    color: egui::Color32,
) {
    let mut points = Vec::with_capacity(32);
    for step in 0..32 {
        let angle = std::f32::consts::TAU * step as f32 / 32.0;
        points.push(egui::pos2(
            center.x + rx * angle.cos(),
            center.y + ry * angle.sin(),
        ));
    }
    painter.add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
}

fn gallery_alpha_bounds(rgba: &[u8], width: usize, height: usize) -> Option<(f32, f32, f32)> {
    let mut min_x = width;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for (index, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] > 24 {
            let x = index % width;
            let y = index / width;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            found = true;
        }
    }
    if !found {
        return None;
    }
    Some((
        (min_x + max_x) as f32 * 0.5 / width as f32,
        max_y as f32 / height as f32,
        (max_x - min_x) as f32 / width as f32,
    ))
}

impl McseedrApp {
    pub(super) fn gallery_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.atlas.is_none() {
            if !self.textures_tried {
                self.begin_texture_load(ctx);
            }
            gallery_hint(
                ui,
                if self.textures_failed {
                    "Load the Java 26.3 client jar in World to draw mobs from the jar."
                } else {
                    "Loading jar entity textures..."
                },
            );
            return;
        }
        ui.spacing_mut().interact_size.y = 22.0;
        let mut search = self.gallery.search.clone();
        ui.add(
            egui::TextEdit::singleline(&mut search)
                .desired_width(f32::INFINITY)
                .hint_text(egui::RichText::new("Search mob, kind id or jar model").color(c_muted()))
                .font(egui::FontId::proportional(G_BODY))
                .margin(egui::Margin::symmetric(9, 6)),
        );
        self.gallery.search = search;
        gallery_heading(ui, "Dimension");
        let dimension_cols = if ui.available_width() < 246.0 { 2 } else { 4 };
        if let Some(value) = gallery_chip_grid(
            ui,
            &[
                (GalleryDimension::All, "All"),
                (GalleryDimension::Overworld, "Overworld"),
                (GalleryDimension::Nether, "Nether"),
                (GalleryDimension::End, "End"),
            ],
            self.gallery.dimension,
            dimension_cols,
        ) {
            self.gallery.dimension = value;
        }
        gallery_heading(ui, "Age");
        if let Some(value) = gallery_chip_grid(
            ui,
            &[
                (GalleryAge::All, "All"),
                (GalleryAge::Adult, "Adult"),
                (GalleryAge::Baby, "Baby"),
            ],
            self.gallery.age,
            3,
        ) {
            self.gallery.age = value;
        }
        let kind = self.gallery.kind();
        gallery_heading(ui, "Variant");
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut changed = false;
            match kind {
                "sheep" => {
                    egui::ComboBox::from_id_salt("gallery-sheep-colour")
                        .selected_text(DYE_NAMES[self.gallery.sheep_color.min(15) as usize])
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (index, name) in DYE_NAMES.iter().enumerate() {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.gallery.sheep_color,
                                        index as u8,
                                        *name,
                                    )
                                    .changed();
                            }
                        });
                }
                "horse" => {
                    let labels = ["None", "White", "White dots", "White field", "Black dots"];
                    egui::ComboBox::from_id_salt("gallery-horse-marking")
                        .selected_text(labels[self.gallery.horse_marking.min(4) as usize])
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (index, name) in labels.iter().enumerate() {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.gallery.horse_marking,
                                        index as u8,
                                        *name,
                                    )
                                    .changed();
                            }
                        });
                }
                "llama" => {
                    let selected = if self.gallery.llama_carpet == 0 {
                        0usize
                    } else {
                        (self.gallery.llama_carpet - 15) as usize
                    };
                    egui::ComboBox::from_id_salt("gallery-llama-carpet")
                        .selected_text(if selected == 0 {
                            "None".to_string()
                        } else {
                            DYE_NAMES[(selected - 1).min(15)].to_string()
                        })
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(&mut self.gallery.llama_carpet, 0, "None")
                                .changed()
                            {
                                changed = true;
                            }
                            for (index, name) in DYE_NAMES.iter().enumerate() {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.gallery.llama_carpet,
                                        16 + index as u8,
                                        *name,
                                    )
                                    .changed();
                            }
                        });
                }
                "trader_llama" => {
                    gallery_hint(
                        ui,
                        "Trader decor is drawn from the jar for every trader llama.",
                    );
                }
                "mooshroom" => {
                    egui::ComboBox::from_id_salt("gallery-mooshroom-type")
                        .selected_text(if self.gallery.mooshroom_variant == 1 {
                            "Brown"
                        } else {
                            "Red"
                        })
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            changed |= ui
                                .selectable_value(&mut self.gallery.mooshroom_variant, 0, "Red")
                                .changed();
                            changed |= ui
                                .selectable_value(&mut self.gallery.mooshroom_variant, 1, "Brown")
                                .changed();
                        });
                }
                "panda" => {
                    let labels = [
                        "Normal",
                        "Lazy",
                        "Worried",
                        "Playful",
                        "Aggressive",
                        "Weak",
                        "Brown",
                    ];
                    egui::ComboBox::from_id_salt("gallery-panda-gene")
                        .selected_text(labels[self.gallery.panda_gene.min(6) as usize])
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (index, name) in labels.iter().enumerate() {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.gallery.panda_gene,
                                        index as u8,
                                        *name,
                                    )
                                    .changed();
                            }
                        });
                }
                "wolf" | "cat" => {
                    changed |= check_box(ui, &mut self.gallery.tame, "Tame").changed();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Collar").font(egui::FontId::proportional(G_BODY)),
                        );
                        egui::ComboBox::from_id_salt("gallery-collar-colour")
                            .selected_text(DYE_NAMES[self.gallery.collar.min(15) as usize])
                            .width((ui.available_width() - 4.0).max(80.0))
                            .show_ui(ui, |ui| {
                                for (index, name) in DYE_NAMES.iter().enumerate() {
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.gallery.collar,
                                            index as u8,
                                            *name,
                                        )
                                        .changed();
                                }
                            });
                    });
                }
                _ => {}
            }
            let baby_available = gallery_baby_model(kind).is_some();
            let has_variants = matches!(
                kind,
                "sheep" | "horse" | "llama" | "mooshroom" | "panda" | "wolf" | "cat"
            ) || baby_available;
            if baby_available || has_variants {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if baby_available {
                        changed |= check_box(ui, &mut self.gallery.baby, "Baby").changed();
                    }
                    if has_variants {
                        changed |=
                            check_box(ui, &mut self.gallery.show_row, "Variant row").changed();
                    }
                });
            }
            if matches!(kind, "sheep" | "horse" | "llama" | "mooshroom" | "panda")
                && gallery_baby_model(kind).is_none()
            {
                let text = match kind {
                    "sheep" => "Wool colour uses the capture colour field and jar dye colour.",
                    "horse" => "Markings use the capture marking field and jar marking layers.",
                    "llama" => "Carpet uses the capture equipment slot and jar decor layers.",
                    "mooshroom" => "Red and brown use the capture variant field and jar textures.",
                    "panda" => "Genes use the capture main gene field and jar panda textures.",
                    _ => "",
                };
                gallery_hint(ui, text);
            }
            if changed {
                self.gallery.preview_key = None;
                self.gallery.row_key = None;
                self.gallery.frame_ready = false;
                ctx.request_repaint();
            }
        });
        gallery_heading(ui, "View");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            check_box(ui, &mut self.gallery.turntable, "Turntable");
            let label = if self.gallery.paused {
                "Resume"
            } else {
                "Pause"
            };
            if gallery_button(ui, label).clicked() {
                self.gallery.paused = !self.gallery.paused;
                if self.gallery.paused {
                    self.gallery.preview_key = None;
                    self.gallery.frame_ready = false;
                }
                ctx.request_repaint();
            }
            if gallery_button(ui, "Reset view").clicked() {
                self.gallery.yaw = 145.0;
                self.gallery.spin_accum = 0.0;
                self.gallery.paused = true;
                self.gallery.preview_key = None;
                self.gallery.frame_ready = false;
                ctx.request_repaint();
            }
        });
        ui.add_space(5.0);
        gallery_hint(
            ui,
            if self.gallery.turntable && !self.gallery.paused {
                "Turning slowly. Press Pause to hold this angle."
            } else {
                "Paused. Press Resume or drag the view to orbit."
            },
        );
        let visible: Vec<(usize, &'static str)> = ENTITY_KINDS
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, kind)| !matches!(*kind, "item" | "falling_block"))
            .filter(|(_, kind)| matches_filters(&self.gallery, kind))
            .collect();
        gallery_heading(ui, &format!("Mobs ({})", visible.len()));
        let list_height = ui.available_height().max(72.0);
        egui::ScrollArea::vertical()
            .id_salt("gallery-mob-list")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if visible.is_empty() {
                    gallery_hint(ui, "No mobs match the search and filters.");
                }
                for (index, kind) in visible {
                    let selected = self.gallery.selected == index;
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 34.0),
                        egui::Sense::click(),
                    );
                    let hovered = response.hovered();
                    let fill = if selected {
                        c_accent_dim()
                    } else if hovered {
                        c_hover()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            egui::CornerRadius::same(RADIUS_SMALL),
                            egui::Stroke::new(1.0, c_accent().gamma_multiply(0.75)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let kind_color = if selected { c_accent() } else { c_muted() };
                    ui.painter().text(
                        egui::pos2(rect.left() + 8.0, rect.top() + 5.0),
                        egui::Align2::LEFT_TOP,
                        display_name(kind),
                        egui::FontId::proportional(G_BODY),
                        if selected { c_accent() } else { c_text() },
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 8.0, rect.top() + 20.0),
                        egui::Align2::LEFT_TOP,
                        format!("{} · {}", kind, jar_model_short(kind)),
                        egui::FontId::proportional(G_SMALL),
                        kind_color,
                    );
                    if hovered {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            true,
                            selected,
                            display_name(kind),
                        )
                    });
                    let response =
                        response.on_hover_text(format!("{}  ·  kind id {}", jar_model(kind), kind));
                    if response.clicked() {
                        self.gallery.select_kind(index);
                        ctx.request_repaint();
                    }
                }
            });
    }

    pub(super) fn gallery_viewport(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::ZERO, c_bg());
        if self.atlas.is_none() {
            if !self.textures_tried {
                self.begin_texture_load(ctx);
            }
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.textures_failed {
                    "Jar entity textures are not loaded"
                } else {
                    "Loading jar entity textures..."
                },
                egui::FontId::proportional(G_TITLE),
                c_text(),
            );
            self.gallery.frame_ready = false;
            return;
        }
        let Some(atlas) = self.atlas.clone() else {
            return;
        };
        let dt = ui.input(|input| input.stable_dt).clamp(0.0005, 0.1);
        self.gallery.anim_time += dt;
        if self.gallery.anim_time > 3600.0 {
            self.gallery.anim_time -= 3600.0;
        }
        let anim_tick = (self.gallery.anim_time * 20.0).floor() as u64;
        ctx.request_repaint();
        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            self.gallery.yaw = (self.gallery.yaw - delta.x * 0.3).rem_euclid(360.0);
            self.gallery.paused = true;
            self.gallery.preview_key = None;
        }
        if self.gallery.turntable && !self.gallery.paused {
            self.gallery.spin_accum += dt;
            if self.gallery.spin_accum >= 0.07 {
                self.gallery.yaw =
                    (self.gallery.yaw + self.gallery.spin_accum * 18.0).rem_euclid(360.0);
                self.gallery.spin_accum = 0.0;
                self.gallery.preview_key = None;
            }
            ctx.request_repaint();
        }
        let kind = self.gallery.kind();
        let entity = self.gallery.build_entity(kind);
        let details = gallery_mob_details(kind, &entity);
        let layer_names = details
            .layers
            .iter()
            .map(|layer| layer.key.replace('_', " "))
            .collect::<Vec<_>>()
            .join(" + ");
        let textures = details
            .layers
            .iter()
            .map(|layer| {
                if layer.key.starts_with("held_") {
                    return "jar item models".to_string();
                }
                (if layer.equipment {
                    equipment_texture_path(layer.slot)
                } else {
                    entity_texture_path(layer.slot)
                })
                .map(|path| format!("entity/{path}"))
                .unwrap_or_else(|| "item sprite / block atlas".to_string())
            })
            .collect::<Vec<_>>();
        let label_data = details
            .layers
            .iter()
            .map(|layer| {
                let source = audit_part_label(layer.key);
                (
                    format!("{}: {}", layer.key.replace('_', " "), source),
                    source == "approximate",
                )
            })
            .collect::<Vec<_>>();
        let outer = rect.shrink(14.0);
        let top_h = 64.0;
        let detail_w = (outer.width() - 24.0).max(120.0);
        let chip_font = egui::FontId::proportional(G_SMALL);
        let chip_rows = gallery_layout_chips(&painter, &label_data, detail_w, &chip_font);
        let line_h = 17.0;
        let chip_h = 20.0;
        let chip_row_gap = 4.0;
        let value_two_lines = detail_w < 610.0;
        let value_lines = if value_two_lines { 2.0 } else { 1.0 };
        let chip_count = chip_rows.len() as f32;
        let details_h = 9.0
            + line_h * value_lines
            + 4.0 * (value_lines - 1.0)
            + 8.0
            + chip_h * chip_count
            + chip_row_gap * (chip_count - 1.0).max(0.0)
            + 9.0;
        let row_options = if self.gallery.show_row {
            self.gallery.variant_options(kind)
        } else {
            Vec::new()
        };
        let row_h = if row_options.len() > 1 {
            (outer.height() * 0.25).clamp(108.0, 148.0)
        } else {
            0.0
        };
        let top_rect = egui::Rect::from_min_size(outer.min, egui::vec2(outer.width(), top_h));
        let details_rect = egui::Rect::from_min_max(
            egui::pos2(outer.left(), outer.bottom() - details_h),
            egui::pos2(outer.right(), outer.bottom()),
        );
        let row_rect = if row_h > 0.0 {
            egui::Rect::from_min_max(
                egui::pos2(outer.left(), details_rect.top() - G_GAP - row_h),
                egui::pos2(outer.right(), details_rect.top() - G_GAP),
            )
        } else {
            egui::Rect::NOTHING
        };
        let stage_rect = egui::Rect::from_min_max(
            egui::pos2(outer.left(), top_rect.bottom() + G_GAP),
            egui::pos2(
                outer.right(),
                if row_h > 0.0 {
                    row_rect.top() - G_GAP
                } else {
                    details_rect.top() - G_GAP
                },
            ),
        );
        let preview_rect = stage_rect.shrink(6.0);
        let ppp = ctx.pixels_per_point().max(1.0);
        let width = (preview_rect.width() * ppp).round().max(96.0) as usize;
        let height = (preview_rect.height() * ppp).round().max(96.0) as usize;
        let mesh_key = PreviewMeshKey {
            kind: kind.to_string(),
            sheep_color: self.gallery.sheep_color,
            horse_marking: self.gallery.horse_marking,
            llama_carpet: self.gallery.llama_carpet,
            mooshroom_variant: self.gallery.mooshroom_variant,
            panda_gene: self.gallery.panda_gene,
            tame: self.gallery.tame,
            collar: self.gallery.collar,
            baby: self.gallery.baby,
            gear_on: self.gallery.gear_on,
            gear_held: self.gallery.gear_held,
            gear_armor: self.gallery.gear_armor,
            gear_decor: self.gallery.gear_decor,
            anim_tick: if gallery_keyframed(kind, self.gallery.baby) {
                anim_tick
            } else {
                0
            },
        };
        if self.gallery.preview_mesh_key.as_ref() != Some(&mesh_key) {
            self.gallery.preview_mesh =
                gallery_mob_mesh(atlas.as_ref(), &entity, self.gallery.anim_time);
            self.gallery.preview_mesh_key = Some(mesh_key);
        }
        let key = PreviewKey {
            kind: kind.to_string(),
            sheep_color: self.gallery.sheep_color,
            horse_marking: self.gallery.horse_marking,
            llama_carpet: self.gallery.llama_carpet,
            mooshroom_variant: self.gallery.mooshroom_variant,
            panda_gene: self.gallery.panda_gene,
            tame: self.gallery.tame,
            collar: self.gallery.collar,
            baby: self.gallery.baby,
            gear_on: self.gallery.gear_on,
            gear_held: self.gallery.gear_held,
            gear_armor: self.gallery.gear_armor,
            gear_decor: self.gallery.gear_decor,
            yaw_tenths: (self.gallery.yaw * 10.0).round() as i32,
            anim_tick,
            width,
            height,
        };
        let atlas_pixels = atlas.mip_levels.first().map(|pixels| pixels.as_slice());
        let mut rendered = false;
        if self.gallery.preview_key.as_ref() != Some(&key)
            && let Some(mesh) = self.gallery.preview_mesh.as_ref()
            && let Some(preview) = render_gallery_mesh(
                atlas.as_ref(),
                mesh,
                self.gallery.yaw as f64,
                self.gallery.anim_time,
                width,
                height,
                atlas_pixels,
            )
        {
            let shadow = gallery_alpha_bounds(&preview.rgba, preview.width, preview.height);
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [preview.width, preview.height],
                &preview.rgba,
            );
            match &mut self.gallery.preview {
                Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
                None => {
                    self.gallery.preview = Some(ctx.load_texture(
                        "gallery-preview",
                        image,
                        egui::TextureOptions::NEAREST,
                    ));
                }
            }
            self.gallery.preview_key = Some(key);
            self.gallery.preview_shadow = shadow;
            rendered = true;
        }
        gallery_paint_stage(&painter, stage_rect);
        if let Some(texture) = &self.gallery.preview {
            let size = texture.resolution_vec2();
            let scale = (preview_rect.width() / size.x.max(1.0))
                .min(preview_rect.height() / size.y.max(1.0))
                .max(0.01);
            let draw_size = size * scale;
            let draw_rect = egui::Rect::from_center_size(preview_rect.center(), draw_size);
            if let Some((center_x, bottom_y, silhouette_w)) = self.gallery.preview_shadow {
                let center = egui::pos2(
                    draw_rect.left() + center_x * draw_rect.width(),
                    draw_rect.top() + bottom_y * draw_rect.height() + 1.0,
                );
                let rx =
                    (silhouette_w * draw_rect.width() * 0.55).clamp(18.0, draw_rect.width() * 0.4);
                let ry = (rx * 0.18).max(3.0);
                gallery_draw_ellipse(
                    &painter,
                    center,
                    rx * 1.25,
                    ry * 1.25,
                    egui::Color32::from_black_alpha(12),
                );
                gallery_draw_ellipse(
                    &painter,
                    center,
                    rx,
                    ry,
                    egui::Color32::from_black_alpha(22),
                );
                gallery_draw_ellipse(
                    &painter,
                    center,
                    rx * 0.68,
                    ry * 0.68,
                    egui::Color32::from_black_alpha(30),
                );
            }
            painter.image(
                texture.id(),
                draw_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        let mut gear_changed = false;
        {
            let controls_rect = egui::Rect::from_min_size(
                stage_rect.min + egui::vec2(12.0, 10.0),
                egui::vec2((stage_rect.width() - 24.0).max(10.0), 24.0),
            );
            let mut controls_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(controls_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            controls_ui.spacing_mut().item_spacing.x = 6.0;
            let master = if self.gallery.gear_on {
                "Gear: On"
            } else {
                "Gear: Off"
            };
            if gallery_toggle(&mut controls_ui, self.gallery.gear_on, master, true)
                .on_hover_text(
                    "Turns all gallery gear on or off for the preview and the whole variant row.",
                )
                .clicked()
            {
                self.gallery.gear_on = !self.gallery.gear_on;
                gear_changed = true;
            }
            if gallery_toggle(
                &mut controls_ui,
                self.gallery.gear_on && self.gallery.gear_held,
                "Held items",
                self.gallery.gear_on,
            )
            .on_hover_text("Show held main hand and offhand items in the preview and row.")
            .clicked()
            {
                self.gallery.gear_held = !self.gallery.gear_held;
                gear_changed = true;
            }
            if gallery_toggle(
                &mut controls_ui,
                self.gallery.gear_on && self.gallery.gear_armor,
                "Armour",
                self.gallery.gear_on,
            )
            .on_hover_text("Show armour in all four slots in the preview and row.")
            .clicked()
            {
                self.gallery.gear_armor = !self.gallery.gear_armor;
                gear_changed = true;
            }
            if gallery_toggle(
                &mut controls_ui,
                self.gallery.gear_on && self.gallery.gear_decor,
                "Saddle and decor",
                self.gallery.gear_on,
            )
            .on_hover_text(
                "Show saddles, horse armour, llama chests and carpets in the preview and row.",
            )
            .clicked()
            {
                self.gallery.gear_decor = !self.gallery.gear_decor;
                gear_changed = true;
            }
        }
        if gear_changed {
            self.gallery.preview_key = None;
            self.gallery.row_key = None;
            self.gallery.frame_ready = false;
            ctx.request_repaint();
        }
        let mut clicked_row: Option<usize> = None;
        if row_h > 0.0 && row_options.len() > 1 {
            gallery_paint_card(&painter, row_rect);
            let cell_gap = 8.0;
            let cell_w = ((row_rect.width() - 16.0 - cell_gap * (row_options.len() as f32 - 1.0))
                / row_options.len() as f32)
                .max(36.0);
            let cell_h = (row_rect.height() - 24.0).max(40.0);
            let cw = (cell_w * ppp).round().max(40.0) as usize;
            let ch = (cell_h * ppp).round().max(40.0) as usize;
            let row_key = format!(
                "{}:{:?}:{}x{}:{}:{}:{}:{}:{}",
                kind,
                row_options,
                cw,
                ch,
                self.gallery.gear_on,
                self.gallery.gear_held,
                self.gallery.gear_armor,
                self.gallery.gear_decor,
                if gallery_keyframed(kind, self.gallery.baby) {
                    anim_tick
                } else {
                    0
                }
            );
            let yaw_tenths = (self.gallery.yaw * 10.0).round() as i32;
            let target_key = (anim_tick, yaw_tenths);
            let rebuild = self.gallery.row_key.as_deref() != Some(row_key.as_str())
                || self.gallery.row.len() != row_options.len();
            if rebuild {
                self.gallery.row.clear();
                let meshes = row_options
                    .iter()
                    .map(|option| {
                        let cell_entity = self.gallery.entity_for_option(kind, option);
                        gallery_mob_mesh(atlas.as_ref(), &cell_entity, self.gallery.anim_time)
                    })
                    .collect::<Vec<_>>();
                let jobs = meshes
                    .iter()
                    .filter_map(|mesh| mesh.as_ref())
                    .map(|mesh| (mesh, cw, ch))
                    .collect::<Vec<_>>();
                let previews = render_gallery_batch(
                    atlas.as_ref(),
                    &jobs,
                    self.gallery.yaw as f64,
                    self.gallery.anim_time,
                    atlas_pixels,
                );
                let mut previews = previews.into_iter();
                for (index, (option, mesh)) in row_options.iter().zip(meshes).enumerate() {
                    let Some(mesh) = mesh else {
                        continue;
                    };
                    let Some(Some(preview)) = previews.next() else {
                        continue;
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [preview.width, preview.height],
                        &preview.rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("gallery-row-{index}"),
                        image,
                        egui::TextureOptions::NEAREST,
                    );
                    self.gallery.row.push(GalleryRowCell {
                        label: option.label.clone(),
                        texture,
                        option: option.clone(),
                        mesh,
                        draw_key: Some(target_key),
                    });
                }
                self.gallery.row_key = Some(row_key);
                rendered = true;
            } else {
                let dirty_indices = self
                    .gallery
                    .row
                    .iter()
                    .enumerate()
                    .filter(|(_, cell)| cell.draw_key != Some(target_key))
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                if !dirty_indices.is_empty() {
                    let jobs = dirty_indices
                        .iter()
                        .map(|&index| (&self.gallery.row[index].mesh, cw, ch))
                        .collect::<Vec<_>>();
                    let previews = render_gallery_batch(
                        atlas.as_ref(),
                        &jobs,
                        self.gallery.yaw as f64,
                        self.gallery.anim_time,
                        atlas_pixels,
                    );
                    for (&index, preview) in dirty_indices.iter().zip(previews) {
                        if let (Some(cell), Some(preview)) =
                            (self.gallery.row.get_mut(index), preview)
                        {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [preview.width, preview.height],
                                &preview.rgba,
                            );
                            cell.texture.set(image, egui::TextureOptions::NEAREST);
                            cell.draw_key = Some(target_key);
                        }
                    }
                    rendered = true;
                }
            }
            let count = self.gallery.row.len().max(1);
            let cell_w = ((row_rect.width() - 16.0 - cell_gap * (count as f32 - 1.0))
                / count as f32)
                .max(32.0);
            let cell_h = (row_rect.height() - 24.0).max(32.0);
            let total_w = cell_w * count as f32 + cell_gap * (count as f32 - 1.0);
            let start_x = row_rect.center().x - total_w * 0.5;
            let selected_index = self.gallery.selected_option_index(kind);
            for (index, cell) in self.gallery.row.iter().enumerate() {
                let cell_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        start_x + index as f32 * (cell_w + cell_gap),
                        row_rect.top() + 8.0,
                    ),
                    egui::vec2(cell_w, cell_h),
                );
                let size = cell.texture.resolution_vec2();
                let scale = (cell_rect.width() / size.x.max(1.0))
                    .min(cell_rect.height() / size.y.max(1.0))
                    .max(0.01);
                let draw_rect = egui::Rect::from_center_size(cell_rect.center(), size * scale);
                if selected_index == Some(index) {
                    let highlight = cell_rect.expand(3.0);
                    painter.rect_stroke(
                        highlight,
                        egui::CornerRadius::same(RADIUS_SMALL),
                        egui::Stroke::new(1.0, c_accent()),
                        egui::StrokeKind::Inside,
                    );
                }
                painter.image(
                    cell.texture.id(),
                    draw_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                painter.text(
                    egui::pos2(cell_rect.center().x, row_rect.bottom() - 13.0),
                    egui::Align2::CENTER_CENTER,
                    &cell.label,
                    egui::FontId::proportional(G_SMALL),
                    c_muted(),
                );
                let click = ui.interact(
                    cell_rect,
                    ui.scope_id().with(("gallery-row-cell", index)),
                    egui::Sense::click(),
                );
                if click.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if click.clicked() {
                    clicked_row = Some(index);
                }
            }
        }
        if let Some(index) = clicked_row
            && let Some(option) = self.gallery.row.get(index).map(|cell| cell.option.clone())
        {
            self.gallery.apply_option(&option);
            self.gallery.row_key = None;
            ctx.request_repaint();
        }
        gallery_paint_card(&painter, top_rect);
        let shown_model = if self.gallery.baby {
            baby_jar_model(kind).unwrap_or_else(|| jar_model(kind))
        } else {
            jar_model(kind)
        };
        let mut top_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(top_rect.shrink2(egui::vec2(12.0, 8.0)))
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        top_ui.spacing_mut().item_spacing = egui::vec2(8.0, 1.0);
        top_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new(display_name(kind))
                    .font(egui::FontId::proportional(G_TITLE))
                    .strong()
                    .color(c_text()),
            );
            ui.label(
                egui::RichText::new(format!("kind id {kind}"))
                    .font(egui::FontId::proportional(G_BODY))
                    .color(c_muted()),
            );
        });
        top_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new("JAR MODEL")
                    .font(egui::FontId::proportional(G_SECTION))
                    .strong()
                    .color(c_muted()),
            );
            let copy_w = 54.0;
            let avail = (ui.available_width() - copy_w - 8.0).max(30.0);
            let model_font = egui::FontId::monospace(G_SMALL);
            let shown = gallery_elide_middle(ui.painter(), shown_model, model_font.clone(), avail);
            let model_response = ui.add(
                egui::Label::new(egui::RichText::new(shown).font(model_font).color(c_text()))
                    .sense(egui::Sense::hover()),
            );
            model_response.on_hover_text(shown_model);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if gallery_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(shown_model.to_string());
                }
            });
        });
        gallery_paint_card(&painter, details_rect);
        let value_x = details_rect.left() + 12.0;
        let value_right = details_rect.right() - 12.0;
        let parts_value = details.parts.to_string();
        let layers_value = format!("{} ({})", details.layers.len(), layer_names);
        let texture_value = textures.join(" + ");
        let mut y = details_rect.top() + 9.0;
        if value_two_lines {
            let parts = gallery_draw_value(
                &painter,
                value_x,
                y,
                "Parts",
                &parts_value,
                value_right - value_x,
            );
            let layers_x = value_x + parts.advance + 18.0;
            let layers = gallery_draw_value(
                &painter,
                layers_x,
                y,
                "Layers",
                &layers_value,
                value_right - layers_x,
            );
            if layers.elided {
                let _ = ui
                    .interact(
                        layers.value_rect,
                        ui.make_persistent_id("gallery-detail-layers"),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(&layers_value);
            }
            y += line_h + 4.0;
            let texture = gallery_draw_value(
                &painter,
                value_x,
                y,
                "Texture",
                &texture_value,
                value_right - value_x,
            );
            if texture.elided {
                let _ = ui
                    .interact(
                        texture.value_rect,
                        ui.make_persistent_id("gallery-detail-texture"),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(&texture_value);
            }
            y += line_h + 8.0;
        } else {
            let mut x = value_x;
            let parts = gallery_draw_value(&painter, x, y, "Parts", &parts_value, value_right - x);
            x += parts.advance + 18.0;
            let layers =
                gallery_draw_value(&painter, x, y, "Layers", &layers_value, value_right - x);
            if layers.elided {
                let _ = ui
                    .interact(
                        layers.value_rect,
                        ui.make_persistent_id("gallery-detail-layers"),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(&layers_value);
            }
            x += layers.advance + 18.0;
            let texture =
                gallery_draw_value(&painter, x, y, "Texture", &texture_value, value_right - x);
            if texture.elided {
                let _ = ui
                    .interact(
                        texture.value_rect,
                        ui.make_persistent_id("gallery-detail-texture"),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(&texture_value);
            }
            y += line_h + 8.0;
        }
        for (row_index, row) in chip_rows.iter().enumerate() {
            let mut x = value_x;
            for chip in row {
                let chip_rect =
                    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(chip.width, chip_h));
                let (fill, border, text_color) = if chip.approximate {
                    (
                        mix_color(c_card(), c_muted(), 0.22),
                        mix_color(c_border(), c_muted(), 0.32),
                        c_muted(),
                    )
                } else {
                    (c_tab(), c_border(), c_text())
                };
                painter.rect_filled(chip_rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
                painter.rect_stroke(
                    chip_rect,
                    egui::CornerRadius::same(RADIUS_SMALL),
                    egui::Stroke::new(1.0, border),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    chip_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &chip.label,
                    chip_font.clone(),
                    text_color,
                );
                x += chip.width + 6.0;
            }
            y += chip_h;
            if row_index + 1 < chip_rows.len() {
                y += chip_row_gap;
            }
        }
        self.gallery.frame_ready = rendered || self.gallery.preview_key.is_some();
    }
}
