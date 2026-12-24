# Entity gallery check

Round 50 replaced the old hand-built gallery models with the real Java 26.3 client-jar models and textures. The `mcseedr entities` command now renders 108 base entries and 242 variants with extracted box-model geometry, real entity textures, composited overlay layers and per-entity colour variants.

- Round 50 unnumbered contact sheet: `docs/entity-gallery.png` (1280x4352, 10 columns, 34 rows, 128x128 cells). Current code produces 108 base entries and 242 variants.
- Current numbered contact sheet with cell labels: `docs/round50-entity-gallery.png`.
- Before/after close crops: `docs/round50-before-after-sheep.png`, `docs/round50-before-after-enderman.png`, `docs/round50-before-after-villager-armorer.png`, `docs/round50-before-after-rabbit.png`.

Command:

```text
mcseedr entities --version 26.3 --out docs/entity-gallery.png
mcseedr entities --version 26.3 --out docs/round50-entity-gallery.png --json
```

## What changed in Round 50

- `tools/extract_models.py` now parses the `CubeListBuilder.addBox` overloads with explicit `u`/`v` integers instead of treating `u` as box deformation, records the mirror flag and extracts 142 models: the 98 base kinds, extra kinds (cave spider, illusioner, armor stand, zombified piglin, piglin brute, zoglin, giant, zombie nautilus, zombie nautilus coral, snifflet) and the 30 baby model classes. Final extraction had 142 models, 1,452 boxes and no unresolved models.
- `crates/renderer/src/extracted_models.rs` was regenerated with all 142 models, including `mirror`, deformation, pose pivots and rotations. `TexturedPart` carries `mirror` and `face_uvs` flips U inside the face rectangle for mirrored boxes. Negative texture offsets used by flat dragon and fish fins are preserved instead of being clamped to zero area.
- Base entity textures in `crates/java/src/textures/builder.rs` composite the jar overlay layers: villager plains type, enderman and spider eyes, drowned outer layer, stray and bogged overlays, wither armour, warden bioluminescent layer, zombie villager plains type, trader llama carpet over the llama body, sheep wool in the shared mesh path, and the default tropical fish A tint. Base species texture aliases were fixed for mooshroom, cat, rabbit, trader llama and others.
- `crates/renderer/src/entity_gallery.rs` renders base cells through the shared world entity path and variants through `gallery_entity_mesh` with explicit model, atlas slot, overlay and tint layers. Variants carry an optional model override and overlay list. The gallery uses a lighter neutral checker background and gallery-only `RenderOptions.exposure = 1.18` and `lift = 0.06`; world rendering keeps the defaults `1.0` and `0.0`.
- Gallery framing now uses the bounding-sphere diagonal instead of a fixed distance offset, so small fish, parrots, cats and babies fill their cells comparably instead of looking tiny. All cells use the same front three-quarter camera except the ender dragon, which uses a higher pitch to show its flat wings.
- Variant manifest in `crates/java/src/textures/variants.rs` expands from 41 to 242 cells with 0 flags.

## Variants in the current sheet

| Group | Cells | Contents |
|---|---|---|
| Rabbit | 16 | 8 adult colours and 8 baby colours |
| Tropical fish | 14 | shape A and shape B with 6 patterns each |
| Pufferfish | 2 | mid and small shape models |
| Villager | 13 | 7 biome outfit types, 5 farmer career badges, 1 plains baby |
| Zombie villager | 21 | 6 non-default biome types, 14 professions, 1 plains baby |
| Extra mobs | 10 | cave spider, illusioner, armor stand, zombified piglin, piglin brute, zoglin, giant, zombie nautilus, zombie nautilus coral, snifflet |
| Babies | 29 plus separate baby variants | armadillo, axolotl, bee, camel, chicken, cow, dolphin, donkey, horse, cat, ocelot, fox, goat, llama, panda, pig, polar bear, rabbit, sheep, squid, glow squid, turtle, wolf, hoglin, piglin, zombified piglin, strider, zombie, husk, drowned, zombie villager, villager, sniffer |
| Drowned baby | 1 | baby drowned texture with its outer layer |
| Biomes and colours | 9 | cow, pig and chicken cold/warm, brown mooshroom, snow fox, brown panda |
| Sheep | 17 | 16 dye colours with wool overlay plus baby |
| Cat | 24 | 10 adult colours, red-collar adult tame, 11 baby colours, red-collar baby tame, base baby |
| Wolf | 19 | 8 adult colours, red-collar adult tame, 8 baby colours, red-collar baby tame, base baby |
| Horse | 21 | 6 coats, 4 markings on brown, baby base, 6 baby coats, 4 baby markings, skeleton and zombie horse babies, mule baby |
| Llama | 8 | 3 adult colours, 3 baby colours, baby base, trader llama baby with carpet |
| Parrot | 4 | blue, green, yellow-blue, grey |
| Axolotl | 9 | 4 adult colours and 4 baby colours plus base baby |
| Frog | 2 | warm, cold |
| Shulker | 15 | all non-white dye colours, white is the base cell |
| Mooshroom / strider / zoglin / fox / panda | included above | brown and red mooshroom babies, cold strider baby, zoglin baby, snow fox baby, brown panda baby |
| Illagers and piglins | included above | illusioner plus base pillager, vindicator, evoker and ravager; base piglin, baby, brute, zombified adult and baby, zoglin adult and baby |

The 98 base kinds hold the earlier 98 cells unchanged in slot order. Numbered sheet labels use `slot` for base cells and `98 + variant index` for variant cells, followed by the variant label.

## Check results

Java 26.3: 108 base entries checked, 0 flagged; 242 variants checked, 0 flagged.

- Every base kind has a model, texture, non-empty render, more than two foreground colours, aspect within tolerance and animated pixels.
- Alpha, translucency, reversed-order sort, black/white blend consistency, cutout and four-frame pose checks pass for all kinds. Allay, vex, slime and sulfur cube route translucent triangles where their textures have semi-transparent texels.
- Every variant has a valid texture, model, non-empty render, more than two colours and aspect within tolerance. Variants whose pixels differ from their base cell render differently from the base cell.

## Running app verification

The release `mcseedr-ui` binary was launched in autoplay mode with the 26.3 client jar. Stage 14 loaded the updated atlas and the injected slime, phantom and ghast chunk (`entities=true chunk=true textures_ready=true`) and logged `AUTOPLAY GPU readback ... terrain_check=PASS check=PASS` and `AUTOPLAY GPU reference ... opaque_pixels=141756 opaque_mean_diff=0.37 opaque_within25=99.7 translucent_pixels=1610 translucent_mean_diff=1.19 translucent_within40=99.3 check=PASS`. The saved running-app screenshot is `docs/round50-running-app-entity.png` and shows the slime, phantom and ghast in the World view. Stages 16 and 17 then logged `entity_slots_b=128`, `atlas_changed=true`, and `terrain_check=PASS entity_check=PASS reference_check=PASS resort_check=PASS check=PASS` with `magenta=0 cyan=0`. The gallery itself is an offscreen CPU-raster command and has no dedicated panel in the UI; the running-app check covers the shared world entity mesh path, atlas loading and GPU rendering, not an interactive gallery screen.

## Exact state

- Base and extra model geometry comes from the Java 26.3 client model classes extracted from the jar: 98 base kinds, 10 extra mobs and 30 baby model classes. Box sizes, positions, pose pivots, rotations, deformation, mirror flags and model texture sizes come from the jar.
- Base textures and their base overlays, all variant textures, dye tints, collar tints, tropical fish composite colours and overlay compositing come from the client jar or from standard vanilla dye/tropical colour values.
- The jar-supported mobs listed above render with their real jar models and textures. The complete mob list includes all villager professions and biome outfit types, zombie villager types and professions, husk, drowned, stray, bogged, wither skeleton, cave spider, all piglin and zombified piglin variants, all illagers and animals with their colour variants and the baby model classes present in the jar.
- Gameplay-independent layers now present in gallery cells: villager and zombie villager type/profession overlays, hat/jacket geometry in the extracted humanoid models, drowned/stray/bogged outer clothing, enderman and spider eye textures, wither armour, warden bioluminescence, sheep wool layer, tropical fish tint, cat and wolf collars (tame variants), trader llama carpet and horse markings.

## Approximate

- Idle poses are procedural shared animation codes, not the vanilla animation classes. Legs, wings, tentacles, tails, arms, rods and shells move, but exact vanilla animation angles, head tracking and AI poses are not reproduced.
- Gallery cells are auto-framed to fill each 128x128 tile, so relative world scale is normalised for inspection. A horse and a cat both fill most of their cells instead of keeping their in-world size ratio.
- Gallery lighting is a flat neutral stage with exposure and lift; it is not the world lighting model. World rendering is unchanged.
- The ender dragon uses real jar boxes and texture, but its flat wing planes are shown at a higher gallery pitch (42 degrees versus 20 degrees for other cells) and have no folded wing pose. Its body reads small and its wings read as flat sheets; it is recognisable but not a 1:1 game screenshot.
- Ghast and happy ghast use the handcrafted `ghast_model()` body cube and nine tentacles rather than the extracted 72-unit body because the 128x128 happy ghast texture layout does not match the extracted 64x64 metadata. Ghast and happy ghast are recognisable and textured, but their exact geometry is approximate.
- Base villager profession cells in the shared world mesh path draw a base biome layer plus the profession overlay. Variant cells composite the overlay into one atlas cell, so the final colours match but the separate layer is flattened in variant cells.
- Villager baby cells show the plains outfit only. Other villager and zombie villager baby biome overlays exist in the jar but are not added as extra cells.
- Farming career badges are shown on the farmer profession only; all five career levels are present, but the other 13 professions do not have separate badge cells.
- Cat and wolf collar cells use a red collar as the representative dye tint. Other collar colours exist in the jar texture and are not separate cells.

## Still missing or not included

- `ghast/happy_ghast_baby.png` exists in the jar but there is no baby happy ghast model class extracted from the jar, so no baby happy ghast cell was added.
- `nautilus/nautilus_baby.png` exists in the jar but there is no baby nautilus model class extracted from the jar, so no baby nautilus cell was added.
- `sulfur_cube/sulfur_cube_inner_small.png` and `sulfur_cube_outer_small.png` exist in the jar but no separate baby sulfur cube model class was extracted, so no baby sulfur cube cell was added.
- Wolf angry/tame baby textures and panda personality baby textures exist in the jar but only the normal, colour and representative red-collar tame cells were added. Fox sleep, bee angry/nectar, horse/trader llama equipment and other conditional equipment textures are not separate cells.
- No baby model or texture exists in the jar for parrot, frog, guardian, elder guardian, ravager, iron golem, snow golem, witch, illagers, shulker or the extra undead/hostile mobs listed without a baby cell, so those baby cells are left out rather than faked.
- Equipment, armour, held items, saddle layers and emissive eye shaders are not rendered as separate gallery layers. Eye textures are composited into the base texture where applicable.
- The gallery CPU checks confirm geometry, texture, alpha, animation and variant visibility; they do not prove exact vanilla animation or gameplay lighting.
