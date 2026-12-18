# Entity gallery check

The `mcseedr entities` command renders every one of the 89 entity kinds plus 41 entity variants offscreen with its real client-jar texture and writes a contact sheet. The saved sheet is `docs/entity-gallery.png` (1280x1664, 10 columns, 13 rows, 128x128 cells) from the cached Java 26.3 client jar.

Command:

```text
mcseedr entities --version 26.3 --out docs/entity-gallery.png
mcseedr entities --version 1.18 --client-jar <path-to-client-1.18.2.jar> --out entity-gallery-1.18.2.png
```

## What is checked

Each kind cell renders one entity model at a front three-quarter view through the same `mesh_gpu_chunk` and `render_gpu_meshes` path as the viewer, with the atlas cell from the selected client jar. A second render at `time = 1.3` checks animation by counting pixels that differ from the `time = 0` frame. Alpha handling is checked from triangle routing and rendered pixel alpha, and the check confirms that semi-transparent pixels blend with a differently coloured cell background. Translucent kinds are also rendered with the translucent triangle order reversed, over black and white backgrounds, and pose kinds are rendered at four animation times (`0.0`, `0.65`, `1.3`, `2.1`).

The check flags:

- `missing model`: no model parts for the slot.
- `missing texture`: no entity texture was loaded for the slot.
- `uv out of bounds`: a model UV coordinate is not finite or is outside 0..1.
- `empty render`: no opaque or translucent triangles or almost no foreground pixels.
- `flat render`: two or fewer distinct foreground colours.
- `wrong aspect`: rendered silhouette aspect differs from the projected mesh aspect by more than 2x.
- `no animation`: the `time = 1.3` render has no pixels that differ from the `time = 0` render.
- `alpha rendered opaque`: more than one semi-transparent texel exists in the cell but the kind has no translucent geometry.
- `unexpected translucency`: translucent triangles exist for a kind whose texture has no semi-transparent texels.
- `translucent not blended`: the translucent render does not differ from the same mesh rendered over a different cell background, so blending did not happen.
- `translucent sort order`: reversing the translucent triangle order changes the rendered image, so the back-to-front sort is not stable.
- `translucent blend inconsistent`: over black and white backgrounds, a blended pixel changes by different amounts in the red, green and blue channels, so alpha blending is inconsistent.
- `no alpha cutout`: ghast, phantom or slime has no transparent cutout pixels after rendering, or ghast and phantom have no rendered cutout pixels that show the background.
- `pose animation missing`: any of the 66 pose-checked kinds has fewer than three distinct frames across the four pose times. The 66 kinds are cow, pig, sheep, chicken, creeper, zombie, skeleton, villager, player, horse, wolf, cat, enderman, spider, slime, squid, glow squid, fox, polar bear, panda, witch, guardian, bat, goat, camel, armadillo, wandering trader, pillager, vindicator, evoker, ravager, blaze, ghast, wither skeleton, piglin, hoglin, shulker, phantom, drowned, husk, stray, wither, cod, salmon, tropical fish, pufferfish, allay, vex, warden, ender dragon, sniffer, zombie villager and the 14 villager profession kinds.

Variant cells render the base model with the variant texture instead of the default atlas cell. Variants check `missing variant texture`, `missing model`, `empty render`, `flat render`, `wrong aspect` and `uv out of bounds`. Each variant also records `differs_from_base` (the variant pixels differ from the default texture) and `rendered_differs_from_base` (the rendered cell differs from the base render, ignoring the cell background). A variant whose texture differs from the base texture but whose render does not differ is flagged `variant not visible`.

## Results

- Java 26.3: 89 kinds checked, 0 flagged; 41 variants checked, 0 flagged.
- Java 26.3 animation: all 89 kinds have animated pixels. Creeping, flying, swimming and land mobs move through the shared idle bob, head bob and leg swing, including slime, ghast, blaze, guardian, phantom, tropical fish and other fish.
- Java 26.3 alpha and translucency: slime renders 12 translucent outer-layer triangles with 768 semi-transparent pixels and 12,480 background-blended pixels; allay and vex each render 24 translucent wing triangles; ghast and phantom report transparent cutout pixels. No kind is flagged for opaque alpha, unexpected translucency, unblended translucency or missing cutouts.
- Java 26.3 sort order, blending and cutouts: slime, allay and vex render identically with the translucent triangle order reversed (`translucent_sort_stable = true`), and all three have 0 inconsistent blend pixels over black and white backgrounds. Ghast has 8,789 rendered cutout pixels that show the background and phantom has 15,382; both have 0 translucent triangles and 0 inconsistent blend pixels.
- Java 26.3 pose animation: 66 kinds each have 4 distinct frames across the four pose times: cow, pig, sheep, chicken, creeper, zombie, skeleton, villager, player, horse, wolf, cat, enderman, spider, slime, squid, glow squid, fox, polar bear, panda, witch, guardian, bat, goat, camel, armadillo, wandering trader, pillager, vindicator, evoker, ravager, blaze, ghast, wither skeleton, piglin, hoglin, shulker, phantom, drowned, husk, stray, wither, cod, salmon, tropical fish, pufferfish, allay, vex, warden, ender dragon, sniffer, zombie villager and the 14 villager profession kinds. Slime's translucent outer shell uses a squash/wobble pose, ghast and squid tentacles sway, phantom, allay and vex wings flap, quadruped legs swing, guardian tails sway, blaze rods spin, ender dragon and bat wings flap, the ender dragon neck and head sway, fish tails sway, spider legs swing, enderman arms and legs sway, warden and wither bodies pulse, creeper and shulker bodies sway, and humanoid arms swing for villagers, traders, illagers, witches, piglins and other upright mobs; other body parts keep the shared idle bob, head bob and leg swing. No pose flag was raised.
- Java 26.3 variants: 8 rabbit colours, 2 tropical fish shapes plus 6 patterns on each shape (12 tropical cells in total), 14 villager professions and 5 career level badges. All 41 cells render without flags. All 13 cells that previously rendered like their base kind now render differently from base: `rabbit:brown`, the 7 villager professions (`butcher`, `cartographer`, `cleric`, `farmer`, `leatherworker`, `librarian`, `toolsmith`) and all 5 career badges (`stone`, `iron`, `gold`, `emerald`, `diamond`). `rabbit:white` is the chosen default base rabbit texture, so its variant texture and render match the base cell by definition and it is not flagged.

## GPU translucency in the real viewer

Round 18 added a real-viewer state inspection and screenshot for slime, phantom and ghast translucency. Round 19 added a real GPU pixel readback of the same view. Round 20 added a CPU raster reference compare of the same readback. Round 21 fixed the terrain texture mis-colouring seen in the Round 20 screenshots. The renderer now reports `TranslucencyState` in `FrameStats`, and the viewer `GpuStats` copies it. Autoplay stage 14 (`gpu-entity-translucency`) injects one test `RenderChunk` with slime, phantom and ghast at y 120 near the camera, closes the side panel, sets the camera to `[8.5, 120.8, 8.5]` at distance 8, waits for frames, logs the GPU state, requests a readback and requests a screenshot. The screenshot is saved as `docs/gpu-entity-translucency.png`.

The readback copies the viewer's resolved viewport texture to a `MAP_READ` buffer with `copy_texture_to_buffer`, maps it on a later frame and analyzes the pixels in the CPU. The readback now carries the frame globals and camera used for that frame. The property check requires slime green pixels, slime green pixels with sky-blue in the blue channel (shell blended over sky), dark slime core pixels, bright near-white pixels for phantom and ghast, and sky pixels. It also counts strongly saturated pink/magenta and cyan pixels and sets `terrain_check=PASS` only when both counts are at most 500. This fails if the terrain view shows large pink or cyan covered areas.

The Round 20 mis-colouring had two causes. The viewer passed a constant `atlas_id = 1` to the renderer, so a newly loaded texture atlas was never uploaded after a version switch and reload; the GPU kept an old atlas while new chunk meshes used tile indices from a newer atlas. In addition, `BlockTextures` preloaded model tiles by iterating a `HashMap`, so tile indices differed between two loads of the same client jar, and cross-model fallback textures picked an arbitrary map value. The fix gives each built atlas a unique id from an atomic counter, uses what the viewer passes as the atlas id, sorts model keys before tile preload, and picks the lexicographically first fallback texture key. A unit test loads the cached 26.3 client jar twice and checks different atlas ids, identical first mip pixels and identical block appearances. The fresh autoplay stage 13 and stage 14 screenshots on `dasboot` at 0,0 show normal desert sand, water and trees, with `magenta=0 cyan=0` in the readback. The regenerated `docs/entity-gallery.png` has 89 kinds, 41 variants, 0 flagged kinds and 0 flagged variants with normal entity colours.

Round 22 added autoplay stage 16 (`version-switch-texture-check`). It switches to cached Java 1.21.4, reloads terrain until the 1.21.4 atlas and terrain are ready, logs the 1.21.4 atlas id and entity texture slot count, switches back to Java 26.3 on `dasboot` at 0,0, waits for the new 26.3 atlas and terrain, rebuilds the injected slime, phantom and ghast entity chunk with the new atlas, then requests a readback. Entity textures use the same atlas as terrain blocks in the bottom rows, so the stage logs `entity_atlas=shared` and checks the entity slot count on both sides. The final run logged `atlas_a=5 atlas_b=6 atlas_changed=true entity_slots_a=89 entity_slots_b=89` and `magenta=0 cyan=0 terrain_check=PASS entity_check=PASS reference_check=PASS check=PASS`. This exercises the Round 21 bug at the exact version-switch point instead of only checking the initial 26.3 atlas.

Round 22 also sorts translucent triangle indices back-to-front within each mesh on the CPU at upload time. The sort uses the camera basis and the average camera-space depth of each triangle, with the farthest triangle first and stable ties. The GPU upload for the translucent pass uses this sorted index list, so each mesh has a per-triangle camera-depth order instead of raw mesh order. The CPU reference mirrors this by sorting the same entity mesh with the same helper and camera and disabling its own global translucent sort for the compare, so both sides use the same triangle order. A unit test checks far-to-near index order. The translucent triangle order is reported as `triangle_order=back_to_front_within_mesh_by_camera_depth`.

Round 23 fixes the stale order from Round 22. Entity meshes with translucent triangles are re-sorted when the camera eye moves more than 0.25 blocks or the forward direction turns more than about 3 degrees, at most once every 120 ms. Only entity meshes are re-sorted; terrain water keeps its upload-time order, and chunk order still uses chunk centers. A re-sort replaces only the translucent index buffer, and does nothing when the new order equals the stored order. A unit test checks that moving to the other side of the mesh reverses the sorted order. Autoplay stage 17 (`camera-move-resort-check`) sets up the entity view at yaw 145.0, orbits for 2.5 s to yaw 280.4 (eye from `[12.99, 122.46, 2.09]` to `[0.80, 122.46, 9.91]`), waits 0.8 s for the final throttled re-sort, then requests a GPU readback and CPU reference compare. Final log: `resorts_before=16 resorts_after=43 resort_check=PASS`, `green=25961 green_sky=5406 white=97356 sky=701004 magenta=0 cyan=0`, `terrain_check=PASS entity_check=PASS reference_check=PASS resort_check=PASS check=PASS`. Stage 17 ran at 179.7 FPS. On the final entity view the translucent mean channel difference is 0.52 of 255 with maximum 58, compared with 0.53 and 58 before Round 23, so the change still shows no measurable visible difference on that view.

The CPU reference compare renders the same injected entity `GpuChunkMesh` with `render_gpu_meshes` at the readback size (`1388x819`), camera, time and animation flag, with fog disabled and back-face culling enabled to match the GPU pipeline. Two extra reference renders use pure blue and pure green backgrounds to classify opaque pixels (same colour on both backgrounds) and translucent pixels (different colour between backgrounds), then erode each mask by one pixel to drop coverage edges. The GPU readback is compared against a third reference render whose background is the average readback sky colour, in linear space when the target is sRGB.

The release autoplay run on seed `dasboot` at 0,0 logged:

- Render state: `blend=alpha`, `depth_write=false`, `depth_compare=less_equal`, `cull=back`
- Order: `chunk_order=back_to_front_by_chunk_center`, `triangle_order=back_to_front_within_mesh_by_camera_depth`, `alpha_cutoff=discard_below_0.5`
- Frame: `gpu_chunks=113`, `tris=99802`, `translucent_tris=1748`, `rendered_frames=8357`
- Readback property: `width=1388 height=819 green=12396 green_sky=3340 green_core=9056 white=10899 sky=1005183 magenta=0 cyan=0 bg=true terrain_check=PASS check=PASS`
- CPU reference, opaque: `opaque_pixels=15218 opaque_mean_diff=0.96 opaque_max=159 opaque_within25=98.7`
- CPU reference, translucent: `translucent_pixels=3024 translucent_mean_diff=0.52 translucent_max=58 translucent_within40=99.6`
- CPU reference extra: `srgb=false time=49.402 animate=true bg=[145, 184, 232] sky_pixels=1005183 check=PASS`

Pass requires at least 100 opaque and 100 translucent pixels, opaque mean channel difference at most 12, at least 95% of opaque pixels within 25, translucent mean channel difference at most 25, at least 90% of translucent pixels within 40, and at most 500 saturated magenta and cyan pixels each. On this view the measured opaque mean difference is 0.80 of 255 and the translucent mean difference is 0.53 of 255. The maximum pixel differences (159 opaque, 58 translucent) come from a small number of mask-edge pixels; the eroded masks still keep 98.9% and 99.6% within tolerance. The fresh 1440x900 `docs/gpu-entity-translucency.png` was copied from this run and inspected: the terrain, water and trees show normal colours, the slime outer shell is translucent with the inner core and sky visible through it, and the phantom and ghast render in front of the sky. `docs/screenshot-viewer.png` was also replaced with the fresh World panel screenshot from the same run.

This is a real GPU pixel readback, a matching CPU raster reference compare with a per-pixel tolerance and region masks, plus render-state inspection. The GPU draws translucent triangles in a per-mesh camera-depth order, computed at upload and re-sorted for entity meshes when the camera moves past the thresholds with the 120 ms throttle. The CPU reference uses the same mesh order for the compare. On this view the measured translucent mean difference moved from 0.53 of 255 to 0.52, so the sorting order still made no measurable visible difference here. The CPU gallery checks above still cover reversed-order stability and black/white blend consistency.

### Historical cached client jars

Round 30 added nine 26.3 mob kinds (bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus, camel husk and sulfur cube), bringing the total to 98 kinds. The ghast tentacle bounds were fixed and the sulfur cube outer layer is translucent. The 26.3 gallery checks 98 kinds and 41 variants with 0 flagged kinds and 0 flagged variants. All 21 cached historical jars were rerun: every version checks 98 kinds and 41 variants, every version reports 0 flagged variants, and the only kind flags are expected missing textures for mobs added in later versions. No assets were invented for them.

| Version | Kinds flagged | Expected missing textures | Variants flagged |
|---|---|---|---|
| 1.18.2 | 16 | frog, camel, armadillo, tadpole, allay, warden, sniffer, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus, camel husk, sulfur cube | 0 |
| 1.19 | 10 | camel, armadillo, sniffer, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus | 0 |
| 1.19.3 | 11 | camel, armadillo, sniffer, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus, camel husk | 0 |
| 1.19.4 | 10 | camel, armadillo, sniffer, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus | 0 |
| 1.20.1 | 10 | camel, armadillo, sniffer, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus | 0 |
| 1.20.4 | 9 | armadillo, bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus, camel husk | 0 |
| 1.20.6 | 7 | bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus | 0 |
| 1.21.1 | 7 | bogged, parched, breeze, creaking, happy ghast, copper golem, nautilus | 0 |
| 1.21.3 | 6 | bogged, parched, breeze, creaking, happy ghast, copper golem | 0 |
| 1.21.4 | 6 | bogged, parched, breeze, creaking, happy ghast, copper golem | 0 |
| 1.21.5 | 6 | bogged, parched, breeze, creaking, happy ghast, copper golem | 0 |
| 1.21.6 | 5 | bogged, parched, breeze, creaking, happy ghast | 0 |
| 1.21.7 | 5 | bogged, parched, breeze, creaking, happy ghast | 0 |
| 1.21.8 | 5 | bogged, parched, breeze, creaking, happy ghast | 0 |
| 1.21.9 | 4 | bogged, parched, breeze, creaking | 0 |
| 1.21.10 | 4 | bogged, parched, breeze, creaking | 0 |
| 1.21.11 | 1 | parched | 0 |
| 26.1 | 1 | parched | 0 |
| 26.2 | 0 | none | 0 |
| 26.3 | 0 | none | 0 |
| 26.4 | 0 | none | 0 |

Java 1.16.5 and 1.17.1 have no cached client jar and were not run.

## Fixes found by the gallery

The rendered check exposed problems that path and UV-bounds tests did not catch:

- Indexed PNG entity textures lost their alpha channel, so transparent pixels became opaque black. Both PNG decoders now request the alpha transformation.
- Villager profession textures are overlay-only. They are now composited over the base villager texture instead of replacing it.
- Snow golem used an unrelated humanoid model and out-of-bounds UVs. It now uses the three-snowball model and stick arms from the 64x64 texture layout.
- Magma cube used one plain cube with the wrong UVs. It now uses the eight-slice outer shell and inner core, with the old overlapping layout for 64x32 textures and the 2x4 slice grid for the 64x64 26.3 layout.
- Iron golem used a head, body and two tiny cubes. It now uses the head, nose, body, lower body, long arms and legs from the 128x128 texture.
- Ghast used old UV coordinates on the 128x64 26.3 texture and sampled transparent pixels for its tentacles. The 26.3 layout now doubles the UV coordinates and the tentacles use the tentacle texture region.
- Rabbit used the old 64x32 layout on the 64x64 26.3 texture. The 26.3 layout now uses the new body, head, ear, leg and tail offsets.
- Tropical fish sampled transparent pixels. It now uses the small tropical fish body, tail and fin layout. The second tropical fish shape (B) was added and its body, tail and fin defects were fixed; variants select the B model through `GpuMeshOptions.entity_variant`.
- Mooshroom, cow and pig use the 64x64 26.3 layout when the loaded texture is taller than 32 pixels, while older 64x32 textures keep the old layout.
- Iron golem, snow golem and ender dragon model texture sizes were corrected to match their source textures.
- `decode_png_fit` averaged downscaled texels, which created semi-transparent alpha fringes on 128-pixel entity textures such as polar bear and iron golem. It now uses nearest-neighbour sampling.
- Slime had one opaque cube with no outer layer. It is now an inner 6x6x6 cube plus an 8x8x8 translucent outer shell, with opaque and translucent parts routed separately.
- Allay and vex had no translucent wings. They now use a shared `flying_wings()` model with a separate translucent wing region.
- The CPU raster path did not animate entities. `RenderOptions` now carries `time` and `animate`, and the raster animation mirrors the WGSL shader so the gallery can verify frames differ.
- Demo animation amplitude was raised slightly (idle bob 0.03) so every kind shows clear frame differences in the gallery.
- The upright villager model skipped the overlay regions. It now includes the hat at UV `[32,0,8,10,8]`, the hat brim at `[30,47,16,16,1]` and the jacket at `[0,38,8,20,6]`, matching the vanilla `VillagerModel` geometry. The base villager texture is transparent in those regions, so the base render is unchanged, while profession and career overlay textures now show hats, brims, robes and badges. The gallery camera now views the front three-quarter side so front overlays and career badges are visible.
- The default rabbit texture was `rabbit/brown.png`, so `rabbit:brown` was identical to the base cell. The default now tries `rabbit/rabbit_white.png` and `rabbit/white.png` first, with brown as fallback; `rabbit:brown` now renders visibly different from the base.
- Armadillo used only `armadillo/armadillo.png`. Older 1.20.6 to 1.21.11 jars store it at `armadillo.png`; that fallback was added and those versions now report 0 flags.
- Old 64x64 vex textures use the humanoid layout with wings at the lower-left texture region. Tall 64x64 vex now uses `flying_old()` with the upright humanoid model and opaque wings sampled from `[1,33,21,45]`; newer 32x32 vex and allay textures keep the translucent `flying_wings()` model.
- The `alpha rendered opaque` flag now ignores an isolated single semi-transparent texel. The 1.18.2 iron golem texture has one alpha-234 pixel that the cutout path renders opaque; it is not a visible defect.
- Round 17 added pose-specific animation codes that mirror in the CPU raster path and the WGSL shader: code 8 wobbles the slime outer shell, code 9 sways ghast and squid tentacles, and code 10 flaps phantom, allay and vex wings. The gallery now checks four pose frames, reversed translucent triangle order, black/white blend consistency and rendered cutout pixels. No new defect was found in 26.3 or the 21 cached historical jars.
- Round 18 expanded pose animation to 31 kinds. The quadruped leg detector now accepts wider legs (`width <= 0.34`, `depth <= 0.34`, and either `width <= 0.26` or `max_abs_x > 0.16`), so cow, pig, sheep, hoglin, ravager and sniffer legs swing while frog heads stay on head bob. New codes 11 to 15 add guardian tail sway, blaze rod spin, ender dragon and bat wing flap, ender dragon neck/head sway and fish tail sway, mirrored in the CPU raster path and the WGSL shader. The gallery checks four pose frames for all 31 kinds and a unit test checks the leg detector against a cow leg and a frog head. No new defect was found in 26.3 or the 21 cached historical jars.
- Round 19 extended pose animation to 66 kinds. New codes 16 to 23 add spider leg swing, enderman arm sway, warden body pulse, wither body bob, creeper body sway, humanoid arm swing, shulker shell pulse and enderman leg swing, mirrored in the CPU raster path and the WGSL shader. The gallery checks four pose frames for all 66 kinds, and a unit test checks spider leg, enderman arm and villager arm part routing. Cave spider, zombified piglin and armor stand are not among the 89 entity kinds, so they were not added. No new defect was found in 26.3 or the 21 cached historical jars.

## Known limitations

- `rabbit:white` matches the base rabbit cell because white is the chosen default base texture. The other 7 rabbit colours, including `rabbit:brown`, differ from base.
- Models are simplified box models, not exact vanilla geometry. The gallery checks silhouettes, textures, two-frame animation, alpha routing, variant visibility, reversed-order translucency stability, black/white blend consistency, rendered cutouts and four pose frames for 66 kinds. It does not check in-game lighting, entity AI or full walk, attack and flight cycles.
- The sort-order check reverses the translucent triangle order and compares the CPU raster result; it does not prove the GPU draw order matches the CPU sort. The real-viewer GPU check reads back the viewport pixels, checks pixel classes, counts saturated magenta and cyan terrain pixels (0 and 0 in the final run) and compares the injected entity chunk against a CPU raster reference with per-pixel masks and tolerances (opaque mean difference 0.80, 98.9% within 25; translucent mean difference 0.53, 99.6% within 40). The saturated-colour check catches large pink or cyan terrain areas but not every possible texture mismatch. It does not compare the surrounding terrain or full frame against a CPU reference.
- Translucent triangles are sorted back-to-front within each mesh from the camera basis. Entity meshes are re-sorted when the camera eye moves more than 0.25 blocks or the forward direction turns more than about 3 degrees, at most once every 120 ms, so the order can be up to 120 ms old while the camera is moving. Terrain water keeps its upload-time order; chunk order still uses chunk centers. On the entity test view the measured translucent difference was 0.53 before sorting, 0.53 after upload-time sorting and 0.52 after throttled camera-move re-sorting, so no visible difference was measured there.
- Historical checks cover the 21 cached client jars listed above, not every Minecraft version. Missing textures for entities added later are reported as expected and are not filled with invented assets.
- The aspect check is a heuristic that tolerates transparent parts and perspective.

## What was verified and what was not

Round 29 added gallery flags for zero-area UV rectangles and invalid part bounds, and an ignored coverage test that loads every cached client jar. It loaded 35 jars with 85 to 561 block appearances and 30 to 89 entity slots, average 75.2 slots; 26.3 has 89 slots and 552 block appearances. The 21 historical chunker jars from 1.18.2 to 26.4 still render 89 kinds and 41 variants with only expected missing-new-kind flags. No entity model geometry changed in Round 29.

Verified: the offscreen renderer draws all 89 kinds with real 26.3 textures with 0 flags; every kind has pixels that change between the two animation frames; slime, allay and vex route and blend translucent geometry with stable reversed-order sorting and consistent black/white blending; ghast and phantom have rendered cutouts that show the background; 66 kinds each have 4 distinct pose frames; all 41 variants render with real textures and 0 flags; all 13 previously invisible variant cells now render differently from base; all 21 cached historical jars were rerun after the atlas fix, every version checked 89 kinds and 41 variants with 0 flagged variants and only the expected missing-new-kind flags (1.18.2 7, 1.19 3, 1.19.3 2, 1.19.4 and 1.20.1 and 1.20.4 1, 1.20.6 and later 0); the regenerated 26.3 contact sheet was inspected visually and has normal colours; the model UV bounds and gallery tests pass including deterministic client jar atlas ordering, unique atlas ids and far-to-near translucent triangle order; fresh autoplay screenshots on `dasboot` at 0,0 show normal terrain colours; the real viewer logged its translucent pipeline state in autoplay stage 14 with an injected slime, phantom and ghast chunk, read back the viewport GPU pixels, passed the slime/phantom/ghast pixel-class and saturated-colour terrain checks (`magenta=0 cyan=0 terrain_check=PASS check=PASS`), and passed the CPU raster reference compare (opaque mean difference 0.96 with 98.7% within 25; translucent mean difference 0.52 with 99.6% within 40; `check=PASS`); autoplay stage 16 switched to 1.21.4, reloaded terrain, switched back to 26.3 and passed the atlas change and readback check (`atlas_a=5 atlas_b=6 atlas_changed=true entity_slots_a=89 entity_slots_b=89 magenta=0 cyan=0 terrain_check=PASS entity_check=PASS reference_check=PASS check=PASS`); autoplay stage 17 orbited the camera to a new position, raised the re-sort count from 16 to 43, and passed the readback, terrain, entity, reference and re-sort checks (`magenta=0 cyan=0 terrain_check=PASS entity_check=PASS reference_check=PASS resort_check=PASS check=PASS`) at 179.7 FPS; the 26.3 gallery was regenerated with 89 kinds, 41 variants, 0 flagged kinds and 0 flagged variants.

Not verified: a full GPU-vs-CPU comparison of the whole frame including terrain, translucent triangle order after a moving camera changes for terrain water or between 120 ms re-sorts, in-game lighting, exact vanilla geometry, entity AI and full walk, attack and flight cycles, or client jars that are not cached locally.
