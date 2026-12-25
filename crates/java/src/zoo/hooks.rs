use super::{Look, Shape, Shot, Thing, dress};
use crate::jvm::space::{Grid, UNIT, place};
use crate::jvm::{Call, Hook, Id, Outcome, Value, Vm};
use crate::textures::{FONT, decode_png_raw};
use mcseedr_core::{ActorFace, ActorFinish as Finish, ActorMesh};
use std::sync::Arc;

const FINISHES: &[(&str, Finish)] = &[
    ("RenderTypes.entitySolid", Finish::Cutout),
    ("RenderTypes.entitySolidZOffsetForward", Finish::Cutout),
    ("RenderTypes.entityCutoutCull", Finish::Culled),
    ("RenderTypes.entityCutout", Finish::Cutout),
    ("RenderTypes.entityCutoutZOffset", Finish::Cutout),
    ("RenderTypes.entityCutoutDissolve", Finish::Cutout),
    ("RenderTypes.entitySmoothCutout", Finish::Cutout),
    ("RenderTypes.entityTranslucentCull", Finish::Blend),
    ("RenderTypes.entityTranslucent", Finish::Blend),
    ("RenderTypes.itemEntityTranslucentCull", Finish::Blend),
    ("RenderTypes.entityTranslucentEmissive", Finish::Glow),
    ("RenderTypes.entityNoOutline", Finish::Blend),
    ("RenderTypes.armorCutoutNoCull", Finish::Cutout),
    ("RenderTypes.eyes", Finish::Glow),
    ("RenderTypes.breezeEyes", Finish::Glow),
    ("RenderTypes.breezeWind", Finish::Blend),
    ("RenderTypes.energySwirl", Finish::Swirl),
    ("RenderTypes.endCrystalBeam", Finish::Cutout),
    ("RenderTypes.lightning", Finish::Glow),
    ("RenderTypes.textBackground", Finish::Blend),
];

const TOOLS: &[(&str, &str)] = &[
    ("EntityRendererProvider$Context.getAtlas", "TextureAtlas"),
    (
        "EntityRendererProvider$Context.getBlockModelResolver",
        "BlockModelResolver",
    ),
    (
        "EntityRendererProvider$Context.getItemModelResolver",
        "ItemModelResolver",
    ),
    (
        "EntityRendererProvider$Context.getEquipmentRenderer",
        "EquipmentLayerRenderer",
    ),
    (
        "EntityRendererProvider$Context.getItemInHandRenderer",
        "ItemInHandRenderer",
    ),
    (
        "EntityRendererProvider$Context.getItemRenderer",
        "ItemRenderer",
    ),
    (
        "EntityRendererProvider$Context.getBlockRenderDispatcher",
        "BlockRenderDispatcher",
    ),
    (
        "EntityRendererProvider$Context.getModelManager",
        "ModelManager",
    ),
    ("EntityRendererProvider$Context.getFont", "Font"),
    (
        "EntityRendererProvider$Context.getEntityRenderDispatcher",
        "EntityRenderDispatcher",
    ),
    ("EntityRenderDispatcher.cameraOrientation", "Quaternionf"),
    ("FishingHook.getPlayerOwner", "Player"),
    (
        "BlockRenderDispatcher.getModelRenderer",
        "ModelBlockRenderer",
    ),
    (
        "BlockRenderDispatcher.getBlockModelShaper",
        "BlockModelShaper",
    ),
    ("BlockModelShaper.getModelManager", "ModelManager"),
    ("ItemRenderer.getItemModelShaper", "ItemModelShaper"),
    ("ItemModelShaper.getModelManager", "ModelManager"),
    ("ItemRenderer.resolveItemModel", "BakedModel"),
    ("ItemRenderer.getModel", "BakedModel"),
    ("BakedModel.getTransforms", "ItemTransforms"),
    ("Minecraft.getInstance", "Minecraft"),
    ("Minecraft.getItemInHandRenderer", "ItemInHandRenderer"),
    ("Minecraft.getItemRenderer", "ItemRenderer"),
    ("Minecraft.getBlockRenderer", "BlockRenderDispatcher"),
    ("Minecraft.getPaintingTextures", "PaintingTextureManager"),
    ("Minecraft.getModelManager", "ModelManager"),
];

const HOOKS: &[(&str, &str, Hook)] = &[
    ("Registry.register", "", register),
    ("Registry.registerForHolder", "holder", register),
    ("Registry.internalRegister", "", given),
    ("Registry.getKey", "", key_of),
    ("DefaultedRegistry.getKey", "", key_of),
    ("MappedRegistry.getKey", "", key_of),
    ("DefaultedMappedRegistry.getKey", "", key_of),
    ("BootstrapContext.register", "holder", bootstrap),
    ("Util.fetchChoiceType", "", nothing),
    ("SharedConstants.getCurrentVersion", "", nothing),
    ("Bootstrap.checkBootstrapCalled", "", nothing),
    ("LayerDefinition.bakeRoot", "", baked),
    ("TextureAtlas.getSprite", "", sprite),
    ("PaintingTextureManager.get", "", painting),
    ("PaintingTextureManager.getBackSprite", "", painting),
    ("ModelPart.render", "", part_drawn),
    ("SubmitNodeCollector.order", "", ordered),
    ("OrderedSubmitNodeCollector.submitModel", "", model_drawn),
    ("OrderedSubmitNodeCollector.submitModelPart", "", limb_drawn),
    (
        "OrderedSubmitNodeCollector.submitCustomGeometry",
        "",
        shape_drawn,
    ),
    ("OrderedSubmitNodeCollector.submitBlock", "", block_drawn),
    (
        "OrderedSubmitNodeCollector.submitBlockModel",
        "",
        block_drawn,
    ),
    (
        "OrderedSubmitNodeCollector.submitMovingBlock",
        "",
        moving_block,
    ),
    ("ModelBlockRenderer.renderModel", "", block_drawn),
    ("ModelBlockRenderer.tesselateBlock", "", block_drawn),
    ("BlockModelShaper.getBlockModel", "", given),
    ("BlockRenderDispatcher.getBlockModel", "", given),
    (
        "BlockStateDefinitions.getItemFrameFakeState",
        "",
        fake_frame,
    ),
    ("ModelManager.getModel", "", frame_model),
    ("MultiBufferSource.getBuffer", "", buffer),
    ("VertexConsumer.addVertex", "vertex", point),
    ("VertexConsumer.setUv", "uv", point),
    ("VertexConsumer.setColor", "color", point),
    ("VertexConsumer.setUv1", "", itself),
    ("VertexConsumer.setUv2", "", itself),
    ("VertexConsumer.setLight", "", itself),
    ("VertexConsumer.setOverlay", "", itself),
    ("VertexConsumer.setNormal", "normal", point),
    ("VertexConsumer.setLineWidth", "", itself),
    ("VertexConsumer.endVertex", "", nothing),
    ("BlockModelRenderState.isEmpty", "", hides),
    ("BlockModelRenderState.submit", "", block_drawn),
    ("BlockModelRenderState.submitWithZOffset", "", block_drawn),
    ("BlockModelRenderState.submitOnlyOutline", "", nothing),
    ("BlockModelResolver.update", "", shows_block),
    ("BlockModelResolver.updateForItemFrame", "", shows_frame),
    ("BlockRenderDispatcher.renderSingleBlock", "", block_drawn),
    ("OrderedSubmitNodeCollector.submitText", "2", written),
    ("OrderedSubmitNodeCollector.submitTextBackground", "", plate),
    ("Font.drawInBatch", "0", written),
    ("Font.split", "", lines),
    ("Font.width", "", width),
    ("ItemStackRenderState.isEmpty", "", hides),
    ("ItemStackRenderState.getModelBoundingBox", "", lying),
    ("ItemEntityRenderer.calculateModelBoundingBox", "", lying),
    ("ItemStackRenderState.transform", "", halved),
    ("ItemTransforms.getTransform", "", halved),
    ("ItemStackRenderState.submit", "", item_drawn),
    ("ItemStackRenderState.render", "", item_drawn),
    ("ItemModelResolver.updateForLiving", "", shows_item),
    ("ItemModelResolver.updateForNonLiving", "", shows_item),
    ("ItemModelResolver.updateForTopItem", "", shows_item),
    ("ItemInHandRenderer.renderItem", "", item_drawn),
    ("ItemRenderer.renderStatic", "", item_drawn),
    ("ItemRenderer.render", "", item_drawn),
    ("Llama.getSwag", "", swag),
    ("LivingEntity.getItemBySlot", "", worn),
    ("Mob.getItemBySlot", "", worn),
    ("ArmorStand.getItemBySlot", "", worn),
    ("Player.getItemBySlot", "", worn),
    ("Mob.getBodyArmorItem", "", worn),
    ("LivingEntity.getBodyArmorItem", "", worn),
    ("Entity.isInWater", "", wet),
    ("Block.byItem", "", block_of),
    ("BlockItemStateProperties.apply", "", given),
    ("ItemStack.isEmpty", "", stack_empty),
    ("ItemStack.is", "", stack_is),
    ("TypedInstance.is", "", typed_is),
    ("ItemStack.getItem", "", stack_item),
    ("ItemStack.hasFoil", "", nothing),
    ("CrossbowItem.isCharged", "", loaded),
    ("CrossbowItem.getChargeDuration", "", charge_time),
    ("ItemStack.copy", "", itself),
    ("DataComponentHolder.has", "", stack_has),
    ("DataComponentHolder.get", "", stack_part),
    ("DataComponentHolder.getOrDefault", "", stack_part),
    ("EquipmentLayerRenderer.renderLayers", "", gear_drawn),
    ("CustomHeadLayer.render", "", crown),
    ("VillagerProfessionLayer.getHatData", "", hat),
    ("LivingEntity.getScale", "", one),
    ("LivingEntity.getMaxHealth", "", one),
    ("Camel.getPoseTime", "", long_ago),
    ("LivingEntity.isAlive", "", yes),
];

pub(super) fn install(vm: &mut Vm) {
    for (key, _) in FINISHES {
        vm.hook(key, key, finish);
    }
    for (key, label) in TOOLS {
        vm.hook(key, label, tool);
    }
    for (key, label, hook) in HOOKS {
        vm.hook(key, label, *hook);
    }
    if vm.home("EquipmentLayerRenderer").is_none() {
        vm.hook("HumanoidArmorLayer.renderArmorPiece", "", armour_piece);
    }
}

fn nothing(_: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    Ok(Value::NULL)
}

fn lying(vm: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    let sides = [-0.25, -0.125, -0.015625, 0.25, 0.375, 0.015625];
    Ok(vm.build("AABB.<init>", &sides.map(Value::Double)))
}

fn halved(vm: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    let (transform, half) = (vm.make("ItemTransform"), vm.vector([0.5; 3]));
    vm.store(transform, "ItemTransform.scale", half);
    Ok(transform)
}

fn wet(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(Value::Int(dress::swims(vm, args[0]).into()))
}

fn block_of(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(match token(vm, args[0]) {
        Some((_, name)) => dress::token(vm, "block", &name),
        None => Value::NULL,
    })
}

fn crown(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let stage = &vm.stage;
    let helmet = stage.worn.iter().any(|(slot, stack)| {
        let item = stage.stacks.get(&stack.id());
        **slot == *"HEAD" && item.is_some_and(|item| item.ends_with("_helmet"))
    });
    if helmet {
        return Ok(Value::NULL);
    }
    vm.original(call, args)
}

fn yes(_: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    Ok(Value::Int(1))
}

fn long_ago(_: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    Ok(Value::Long(1000))
}

fn one(_: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    Ok(Value::Float(1.0))
}

fn tool(vm: &mut Vm, call: Call, _: &[Value]) -> Outcome {
    if let Some(tool) = vm.stage.tools.get(call.label) {
        return Ok(*tool);
    }
    let tool = vm.make(call.label);
    vm.stage.tools.insert(call.label, tool);
    Ok(tool)
}

fn given(_: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(args[1])
}

fn sprite(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let name = path(vm, args[1]);
    Ok(sprite_of(vm, &name))
}

fn painting(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let mut name: Arc<str> = "back".into();
    if let Some(variant) = args.get(1) {
        let asset = vm.fetch(*variant, "PaintingVariant.assetId");
        name = match vm.stage.named.get(&variant.id()) {
            Some((name, _)) => name.clone(),
            None => path(vm, asset),
        };
    }
    Ok(sprite_of(vm, &name))
}

fn sprite_of(vm: &mut Vm, name: &str) -> Value {
    let folder = if name.contains('/') { "" } else { "painting/" };
    let file: Arc<str> = format!("textures/{folder}{name}.png").into();
    let known = vm.stage.sprites.iter().position(|known| *known == file);
    let at = known.unwrap_or(vm.stage.sprites.len());
    if known.is_none() {
        vm.stage.sprites.push(file);
    }
    let sprite = vm.make("TextureAtlasSprite");
    let start = 2.0 * at as f32;
    vm.store(sprite, "TextureAtlasSprite.u0", Value::Float(start));
    vm.store(sprite, "TextureAtlasSprite.u1", Value::Float(start + 1.0));
    vm.store(sprite, "TextureAtlasSprite.v1", Value::Float(1.0));
    sprite
}

fn itself(_: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(args[0])
}

pub(super) fn path(vm: &mut Vm, value: Value) -> Arc<str> {
    let label = vm.label(value);
    let label = label.rsplit("minecraft:").next().unwrap_or_default();
    label.trim_end_matches(']').trim().into()
}

fn finish(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    Ok(vm.tag(call.label, args))
}

fn enlist(vm: &mut Vm, call: Call, key: Value, value: Value) -> Outcome {
    let name = path(vm, key);
    if vm.is_lambda(value) {
        vm.stage.providers.push((name, value));
        return Ok(value);
    }
    if value.id() != 0 && !name.is_empty() {
        vm.stage.named.insert(value.id(), (name, key));
    }
    match call.label {
        "holder" => Ok(dress::holder(vm, value)),
        _ => Ok(value),
    }
}

fn register(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    enlist(vm, call, args[1], args[2])
}

fn bootstrap(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    enlist(vm, call, args[1], args[2])
}

fn key_of(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    match vm.stage.named.get(&args[1].id()) {
        Some((name, _)) => {
            let name = name.clone();
            Ok(dress::identifier(vm, &name))
        }
        None => Ok(Value::NULL),
    }
}

fn baked(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let root = vm.original(call, args)?;
    vm.plant(root);
    Ok(root)
}

fn top(vm: &mut Vm, args: &[Value]) -> Grid {
    let of = |vm: &Vm, class| {
        args.iter()
            .copied()
            .find(|arg| vm.class_of(*arg) == Some(class))
    };
    let last = match of(vm, vm.stage.stack) {
        Some(stack) => vm.ask(stack, "PoseStack.last", &[]).unwrap_or(Value::NULL),
        None => {
            let pose = vm.home("PoseStack$Pose");
            pose.and_then(|pose| of(vm, pose)).unwrap_or(Value::NULL)
        }
    };
    let grid = vm.fetch(last, "PoseStack$Pose.pose");
    vm.matrix(grid).unwrap_or(UNIT)
}

fn look(vm: &mut Vm, kind: Value, args: &[Value]) -> Option<Look> {
    let (label, given) = vm.tagged(kind)?;
    let (_, finish) = FINISHES.iter().find(|(key, _)| *key == label)?;
    let picture = given.first().copied();
    let rest: Vec<Value> = given.iter().skip(1).copied().collect();
    let floats = |values: &[Value]| -> Vec<f32> {
        let floats = values
            .iter()
            .filter(|value| matches!(value, Value::Float(_)));
        floats.map(|value| value.float()).collect()
    };
    let ints: Vec<i32> = args
        .iter()
        .filter(|value| matches!(value, Value::Int(_)))
        .map(|value| value.int())
        .collect();
    let tint = match floats(args)[..] {
        [red, green, blue, alpha] => {
            u32::from_be_bytes([alpha, red, green, blue].map(|part| (part * 255.0) as u8))
        }
        _ => ints.get(2).map_or(u32::MAX, |tint| *tint as u32),
    };
    let scroll = match floats(&rest)[..] {
        [u, v, ..] => [u, v],
        _ => [0.0; 2],
    };
    let light = ints.first().copied().unwrap_or(0);
    let glows = matches!(finish, Finish::Glow | Finish::Swirl);
    Some(Look {
        sheet: picture.map_or_else(|| "white".into(), |picture| path(vm, picture)),
        finish: *finish,
        tint,
        bright: light & 0xff >= 0xf0 || glows,
        flat: false,
        scroll,
        order: vm.stage.order,
    })
}

fn ordered(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    vm.stage.order = args[1].int();
    Ok(args[0])
}

fn root_of(vm: &mut Vm, model: Value) -> Value {
    if vm.knows("Model.root", 0) {
        return vm.ask(model, "Model.root", &[]).unwrap_or(Value::NULL);
    }
    vm.fetch(model, "Model.root")
}

fn model_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let (model, state, kind) = (args[1], args[2], args[4]);
    let grid = top(vm, args);
    let look = look(vm, kind, &args[5..]);
    vm.stage.order = 0;
    if let Some(look) = look {
        let _ = vm.ask(model, "Model.setupAnim", &[state]);
        let root = root_of(vm, model);
        vm.shoot(root, &grid, look);
    }
    Ok(Value::NULL)
}

fn limb_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let grid = top(vm, args);
    let tint = args.get(9).copied().unwrap_or(Value::Int(-1));
    if let Some(look) = look(vm, args[3], &[args[4], args[5], tint]) {
        vm.shoot(args[1], &grid, look);
    }
    Ok(Value::NULL)
}

fn part_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let grid = top(vm, args);
    let look = match vm.stage.consumers.get(&args[2].id()).copied() {
        Some(kind) => look(vm, kind, &args[3..]),
        None => None,
    };
    let gear = look.is_none();
    if let Some(look) = look.or_else(|| vm.stage.gear.clone()) {
        vm.shoot(args[0], &grid, look);
        if let Some(Shot::Model { gear: own, .. }) = vm.stage.shots.last_mut() {
            *own = gear;
        }
    }
    Ok(Value::NULL)
}

fn consumer(vm: &mut Vm, kind: Value) -> Value {
    let consumer = vm.make("VertexConsumer");
    vm.stage.consumers.insert(consumer.id(), kind);
    consumer
}

fn buffer(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(consumer(vm, args[1]))
}

fn shape_of(vm: &mut Vm, id: Id) -> Option<&mut Shape> {
    if vm.stage.shapes.iter().all(|shape| shape.owner != id) {
        let kind = vm.stage.consumers.get(&id).copied()?;
        let mut look = look(vm, kind, &[])?;
        look.flat = true;
        vm.stage.shapes.push(Shape {
            owner: id,
            look,
            points: Vec::new(),
        });
    }
    vm.stage.shapes.iter_mut().find(|shape| shape.owner == id)
}

fn point(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let numbers: Vec<f32> = args[1..].iter().map(|arg| arg.float()).collect();
    if let Some(shape) = shape_of(vm, args[0].id()) {
        match (call.label, &numbers[..]) {
            ("vertex", [x, y, z]) => shape.points.push(([*x, *y, *z], [0.5; 2])),
            ("uv", [u, v]) => {
                if let Some((_, uv)) = shape.points.last_mut() {
                    *uv = [*u, *v];
                }
            }
            ("normal", [_, up, _]) => shape.look.flat &= *up > 0.99,
            ("color", [_]) if shape.points.len() == 1 => {
                shape.look.tint = args[1].int() as u32;
            }
            ("color", [red, green, blue, alpha]) if shape.points.len() == 1 => {
                let color = [*alpha, *red, *green, *blue].map(|part| part as u8);
                shape.look.tint = u32::from_be_bytes(color);
            }
            _ => {}
        }
    }
    Ok(args[0])
}

fn shape_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let [_, stack, kind, shape] = args else {
        return Ok(Value::NULL);
    };
    let consumer = consumer(vm, *kind);
    let pose = vm.ask(*stack, "PoseStack.last", &[])?;
    vm.apply(shape.id(), &[pose, consumer])?;
    Ok(Value::NULL)
}

fn glyphs(vm: &mut Vm, text: &str) -> Vec<(usize, f32)> {
    if vm.stage.glyphs.is_empty() {
        let file = vm.file(&format!("assets/minecraft/{FONT}"));
        let font = file.and_then(|data| decode_png_raw(&data));
        let (side, pixels) = font.map_or((0, Vec::new()), |(width, _, rgba)| (width, rgba));
        let cell = side / 16;
        let filled = |glyph: usize, column: usize| {
            let (left, top) = (glyph % 16 * cell + column, glyph / 16 * cell);
            (top..top + cell).any(|row| pixels[(row * side + left) * 4 + 3] > 0)
        };
        let wide = |glyph: usize| {
            let last = (0..cell).rev().find(|column| filled(glyph, *column));
            last.map_or(4.0, |last| (last + 1) as f32 * 8.0 / cell as f32 + 1.0)
        };
        vm.stage.glyphs = (0..128).map(wide).collect();
    }
    let known = text.bytes().filter(u8::is_ascii).map(usize::from);
    known.map(|glyph| (glyph, vm.stage.glyphs[glyph])).collect()
}

fn lines(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(vm.series(vec![args[1]]))
}

fn width(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let text = named(vm, args, "text").unwrap_or_default();
    let wide: f32 = glyphs(vm, &text).into_iter().map(|(_, wide)| wide).sum();
    Ok(Value::Int(wide as i32))
}

fn flat(vm: &mut Vm, args: &[Value], sheet: &str, tint: Value, faces: Vec<ActorFace>) {
    let grid = args.iter().find_map(|arg| vm.matrix(*arg));
    let grid = grid.unwrap_or_else(|| top(vm, args));
    let place = |face: ActorFace| ActorFace {
        corners: face.corners.map(|corner| place(&grid, corner)),
        ..face
    };
    let faces = faces.into_iter().map(place).collect();
    let finish = match sheet {
        FONT => Finish::Cutout,
        _ => Finish::Blend,
    };
    let look = Look {
        sheet: sheet.into(),
        finish,
        tint: tint.int() as u32,
        bright: false,
        flat: true,
        scroll: [0.0; 2],
        order: 0,
    };
    let mesh = Arc::new(ActorMesh { parts: 1, faces });
    vm.stage.shots.push(Shot::Shape { mesh, look });
}

fn panel([left, top, right, bottom]: [f32; 4], [u, v, u1, v1]: [f32; 4], lift: f32) -> ActorFace {
    ActorFace {
        part: 0,
        corners: [
            [left, top, lift],
            [left, bottom, lift],
            [right, bottom, lift],
            [right, top, lift],
        ],
        uv: [[u, v], [u, v1], [u1, v1], [u1, v]],
    }
}

fn kinds(args: &[Value]) -> (Vec<f32>, Vec<Value>) {
    let floats = args.iter().filter(|arg| matches!(arg, Value::Float(_)));
    let ints = args.iter().filter(|arg| matches!(arg, Value::Int(_)));
    (
        floats.map(|arg| arg.float()).collect(),
        ints.copied().collect(),
    )
}

fn written(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let text = named(vm, args, "text").unwrap_or_default();
    let (floats, ints) = kinds(args);
    let tint = ints[call.label.parse::<usize>().unwrap_or(0)];
    let (mut left, top) = (floats[0], floats[1]);
    let mut faces = Vec::new();
    for (glyph, wide) in glyphs(vm, &text) {
        let ink = wide - 1.0;
        let (u, v) = ((glyph % 16) as f32 / 16.0, (glyph / 16) as f32 / 16.0);
        if glyph != usize::from(b' ') {
            let side = [left, top, left + ink, top + 8.0];
            faces.push(panel(side, [u, v, u + ink / 128.0, v + 1.0 / 16.0], 0.02));
        }
        left += wide;
    }
    flat(vm, args, FONT, tint, faces);
    Ok(Value::NULL)
}

fn plate(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let (floats, ints) = kinds(args);
    if let [left, top, right, bottom] = floats[..] {
        let face = panel([left, top, right, bottom], [0.5; 4], 0.0);
        flat(vm, args, "white", ints[0], vec![face]);
    }
    Ok(Value::NULL)
}

fn token(vm: &Vm, value: Value) -> Option<(&'static str, Arc<str>)> {
    let (label, args) = vm.tagged(value)?;
    Some((label, vm.text(*args.first()?)?))
}

fn named(vm: &Vm, args: &[Value], label: &str) -> Option<Arc<str>> {
    let mut tokens = args.iter().filter_map(|arg| token(vm, *arg));
    tokens
        .find(|(known, _)| *known == label)
        .map(|(_, name)| name)
}

fn shows_block(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    match named(vm, args, "block") {
        Some(name) => vm.stage.shown.insert(args[1].id(), Thing::Block(name)),
        None => vm.stage.shown.remove(&args[1].id()),
    };
    Ok(Value::NULL)
}

fn shows_frame(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let glow = if args[2].int() != 0 { "glow_" } else { "" };
    let map = args.get(3).is_some_and(|map| map.int() != 0);
    let name = format!("{glow}item_frame[map={map}]");
    vm.stage
        .shown
        .insert(args[1].id(), Thing::Block(name.into()));
    Ok(Value::NULL)
}

fn fake_frame(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let glow = if args[0].int() != 0 { "glow_" } else { "" };
    let name = format!("{glow}item_frame[map={}]", args[1].int() != 0);
    Ok(dress::token(vm, "block", &name))
}

fn frame_model(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let name = vm.label(args[1]);
    let Some((name, traits)) = name.split_once('#') else {
        return Ok(Value::NULL);
    };
    let name = name.rsplit(':').next().unwrap_or(name);
    Ok(dress::token(vm, "block", &format!("{name}[{traits}]")))
}

fn swag(vm: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    let worn: Vec<Value> = vm.stage.worn.iter().map(|(_, stack)| *stack).collect();
    let color = worn.into_iter().find_map(|stack| {
        item_of(vm, stack)?
            .strip_suffix("_carpet")
            .map(str::to_string)
    });
    Ok(color.map_or(Value::NULL, |color| vm.member("DyeColor", &color)))
}

fn hides(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(Value::Int(
        (!vm.stage.shown.contains_key(&args[0].id())).into(),
    ))
}

fn block_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let shown = match vm.stage.shown.get(&args[0].id()) {
        Some(Thing::Block(name)) => Some(name.clone()),
        _ => named(vm, args, "block"),
    };
    if let Some(block) = shown {
        let grid = top(vm, args);
        vm.stage.shots.push(Shot::Block { block, grid });
    }
    Ok(Value::NULL)
}

fn moving_block(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let block = vm.fetch(args[2], "MovingBlockRenderState.blockState");
    block_drawn(vm, call, &[args[0], args[1], block])
}

fn item_of(vm: &mut Vm, stack: Value) -> Option<Arc<str>> {
    if let Some(item) = vm.stage.stacks.get(&stack.id()) {
        return Some(item.clone());
    }
    let item = vm.fetch(stack, "ItemStack.item");
    let item = token(vm, item).filter(|(label, _)| matches!(*label, "item" | "block"));
    item.map(|(_, name)| name).filter(|name| **name != *"air")
}

fn any_item(vm: &mut Vm, args: &[Value]) -> Option<Arc<str>> {
    let item = args.iter().find_map(|arg| item_of(vm, *arg))?;
    Some(match &vm.stage.using {
        Some(way) if matches!(&*item, "bow" | "crossbow" | "trident") => {
            format!("{item}@{way}").into()
        }
        _ => item,
    })
}

fn loaded(vm: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    let loaded = vm.stage.using.as_deref() == Some(dress::LOADED);
    Ok(Value::Int(loaded.into()))
}

fn charge_time(_: &mut Vm, _: Call, _: &[Value]) -> Outcome {
    Ok(Value::Int(25))
}

fn shows_item(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let state = args[1].id();
    vm.stage.shown.remove(&state);
    if let Some(item) = any_item(vm, &args[2..]) {
        let place = vm.name_of(args[3]);
        vm.stage.shown.insert(state, Thing::Item(item, place));
    }
    Ok(Value::NULL)
}

fn item_drawn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let shown = match vm.stage.shown.get(&args[0].id()) {
        Some(Thing::Item(item, place)) => Some((item.clone(), place.clone())),
        _ => any_item(vm, &args[1..]).map(|item| {
            let context = vm.home("ItemDisplayContext");
            let place = args.iter().find(|arg| {
                let class = vm.class_of(**arg);
                class.is_some() && class == context
            });
            (
                item,
                place.map(|place| vm.name_of(*place)).unwrap_or_default(),
            )
        }),
    };
    if let Some((item, place)) = shown {
        let grid = top(vm, args);
        vm.stage.shots.push(Shot::Item { item, place, grid });
    }
    Ok(Value::NULL)
}

fn worn(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let slot = args
        .get(1)
        .map_or_else(|| "BODY".into(), |slot| vm.name_of(*slot));
    let found = vm
        .stage
        .worn
        .iter()
        .find(|(name, _)| *name == slot)
        .map(|(_, stack)| *stack);
    Ok(match found {
        Some(stack) => stack,
        None => vm.fixed("ItemStack.EMPTY"),
    })
}

fn stack_empty(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(Value::Int(item_of(vm, args[0]).is_none().into()))
}

fn stack_is(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let Some(own) = item_of(vm, args[0]) else {
        return Ok(Value::Int(0));
    };
    let same = match token(vm, args[1]) {
        Some((_, name)) => own == name,
        None => own.starts_with("leather_") && vm.label(args[1]).contains("dyeable"),
    };
    Ok(Value::Int(same.into()))
}

fn typed_is(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    if vm.belongs(args[0], "ItemStack") {
        stack_is(vm, call, args)
    } else {
        vm.original(call, args)
    }
}

fn stack_item(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    Ok(match item_of(vm, args[0]) {
        Some(name) => match dress::animal(vm, &name) {
            Value::NULL => dress::token(vm, "item", &name),
            armour => armour,
        },
        None => Value::NULL,
    })
}

fn component(vm: &mut Vm, args: &[Value]) -> Value {
    match (item_of(vm, args[0]), token(vm, args[1])) {
        (Some(item), Some((_, name))) if &*name == "equippable" => dress::equippable(vm, &item),
        _ => Value::NULL,
    }
}

fn stack_has(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let found = component(vm, args);
    Ok(Value::Int((found != Value::NULL).into()))
}

fn stack_part(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let found = component(vm, args);
    let rest = args.get(2).copied().unwrap_or(Value::NULL);
    Ok(if found == Value::NULL { rest } else { found })
}

fn gear_look(layer: &str, asset: &str) -> Look {
    Look {
        sheet: format!("{layer}/{asset}").into(),
        finish: Finish::Cutout,
        tint: u32::MAX,
        bright: false,
        flat: false,
        scroll: [0.0; 2],
        order: 1,
    }
}

fn gear_drawn(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let Some(asset) = named(vm, args, "asset") else {
        return vm.original(call, args);
    };
    let layer = vm.name_of(args[1]).to_lowercase();
    let grid = top(vm, args);
    if vm.home("OrderedSubmitNodeCollector").is_some() {
        let _ = vm.ask(args[3], "Model.setupAnim", &[args[4]]);
    }
    let root = root_of(vm, args[3]);
    vm.shoot(root, &grid, gear_look(&layer, &asset));
    if let Some(Shot::Model { gear, .. }) = vm.stage.shots.last_mut() {
        *gear = true;
    }
    Ok(Value::NULL)
}

fn armour_piece(vm: &mut Vm, call: Call, args: &[Value]) -> Outcome {
    let class = vm.home("EquipmentSlot");
    let of = |vm: &Vm, class| args.iter().copied().find(|arg| vm.class_of(*arg) == class);
    let (Some(slot), Some(stack)) = (of(vm, class), of(vm, Some(vm.stage.stack))) else {
        return vm.original(call, args);
    };
    let name = vm.name_of(slot);
    let worn = vm
        .stage
        .worn
        .iter()
        .find(|(own, _)| *own == name)
        .map(|(_, stack)| *stack);
    let item = worn.and_then(|worn| item_of(vm, worn));
    let Some(asset) = item.and_then(|item| dress::asset(&item)) else {
        return Ok(Value::NULL);
    };
    let model = args[args.len() - 1];
    let parent = vm.ask(args[0], "RenderLayer.getParentModel", &[])?;
    let _ = vm.ask(parent, "HumanoidModel.copyPropertiesTo", &[model]);
    let _ = vm.ask(
        args[0],
        "HumanoidArmorLayer.setPartVisibility",
        &[model, slot],
    );
    let layer = if &*name == "LEGS" {
        "humanoid_leggings"
    } else {
        "humanoid"
    };
    vm.stage.gear = Some(gear_look(layer, &asset));
    let consumer = vm.make("VertexConsumer");
    let (none, full) = (Value::Int(0), Value::Float(1.0));
    let ends: [&[Value]; 2] = [
        &[none, none, Value::Int(-1)],
        &[none, none, full, full, full, full],
    ];
    for end in ends {
        if vm.knows("Model.renderToBuffer", end.len() + 2) {
            let all = [&[stack, consumer], end].concat();
            let _ = vm.ask(model, "Model.renderToBuffer", &all);
        }
    }
    vm.stage.gear = None;
    Ok(Value::NULL)
}

fn hat(vm: &mut Vm, _: Call, args: &[Value]) -> Outcome {
    let (mut folder, mut name) = (None, None);
    for arg in &args[1..] {
        let inner = vm.fetch(*arg, "Holder$Reference.value");
        let known = [*arg, inner]
            .iter()
            .find_map(|value| vm.stage.named.get(&value.id()));
        if let Some((known, _)) = known {
            name = Some(known.clone());
        } else if let Some(text) = vm.text(*arg) {
            folder = Some(text);
        }
    }
    let mut shown = "NONE";
    if let (Some(folder), Some(name)) = (folder, name) {
        let file = format!("assets/minecraft/textures/entity/villager/{folder}/{name}.png.mcmeta");
        let text = vm
            .file(&file)
            .and_then(|data| String::from_utf8(data).ok())
            .unwrap_or_default();
        for (word, hat) in [("\"partial\"", "PARTIAL"), ("\"full\"", "FULL")] {
            if text.contains(word) {
                shown = hat;
            }
        }
    }
    Ok(vm.member("VillagerMetadataSection$Hat", shown))
}
