# Changelog

## [Unreleased]

### Added

Open version cache keys hash server jar contents instead of modification time
Fresh official 26.3 comparison records saved-world tick residuals and remaining stone, ore and fluid differences
UI seed search and chunk streamer split all logical CPUs without an eight thread search cap or oversubscription
Structure attempts only mode lists raw jar placement attempts instead of verified starts and Cubiomes stronghold JSON includes dimension
Headless GPU tests check End portal shader pixels and the real jar Nether portal translucency fixture
Saved seed, PNG export and jar download replacement uses atomic Windows replace, export default folders share core helpers, and raster portal layer and cache category report tests are added
GPU translucent triangle order resorts for every terrain chunk after camera movement, not only chunks with entities
Software raster clips triangles across the near plane and the RGBA reference target stops writing depth for translucent fragments
Software raster draws jar End portal, gateway, beacon, conduit and campfire fx layers and animated atlas frames, top-down export draws End portal and gateway fx tops, and CLI render gains time and animate options
Rotated block state providers choose vanilla random directions and set axis, facing and horizontal facing so hay piles match the official hay block states and the desert village chunk diff total drops from 390 to 374
Ray traced lighting captures a live active End portal frame in the End dimension with the projected portal surface, autoplay stage view-ray-end-portal and docs round56 ray end portal screenshot
Sugar cane placement at the chunk 11,2 border matches fresh official 26.3 generation and the sugar cane placement rule, with the saved world border difference recorded in the audit
Pillager outpost watchtower mossy cobblestone blocks match the real 26.3 official world and the template list pool overlay, with all nine blocks agreeing in position and block state
Jigsaw structure placement keeps vanilla pool order so the desert village meeting point floor uses the official smooth sandstone blocks and chunk 1,10 matches the official 26.3 world with zero block differences
Audit records the rejected decoration order border trials with the measured saved and fresh chunk totals and keeps the three by three order after row major and centre first lost verified Nether twisting vines and mansion dark oak leaves features
Placeable comparison against official 26.3 chunks reports block names, states and positions for cacti, cactus flowers, dead bushes, grasses, flowers, sugar cane, pumpkins, melons, mushrooms, saplings, snow, bamboo and other placed features, with an official versus ours table in the audit
Cacti use the full 26.3 survival rule with solid and lava side clearance, liquid head clearance and upper column support, so cactus columns and cactus flowers match the official 26.3 chunks and invalid cacti near the desert village are gone
Desert red mushrooms generate during world generation because feature step raw brightness is zero before light exists, matching the official 26.3 red mushroom count
Autoplay stages view the desert mushroom cluster, the X 400 Z 3008 grass spot and the woodland mansion potted flowers for before and after placeable proof
Cacti and cactus flowers survive world generation only on valid support blocks, removing floating cacti above desert village terrain while keeping valid cactus columns and flowers
Ray traced lighting now includes End portal, End gateway, beacon, conduit and campfire layer blocks with a projected portal shader and fx texture sampling, and the ray lake view records the corrected water mask
Desert village placement matches the official 26.3 world block for block around X 35 Y 66 Z 159, leaving only cave, ore and smooth sandstone floor differences tracked in the audit
Cached data panel adds Clear buttons for each category with a matching confirmation, and autoplay stage 54 exercises the category clear path and shows the cleared count
Autoplay stages verify the desert farm at X 35 Y 66 Z 159, the cactus view at X 28 Y 68 Z 186 and the Cached data clear path
Player default skins load the real wide and slim player art from the client jar at runtime and cache it locally, with no procedural default skin and a clear empty state when the client jar has no player skins
Player model second layer boxes sit 0.5 pixels outside the base boxes on every side, leg boxes are full 4x12x4 with a visible split, and arms and legs keep their vanilla pivots so limbs stay attached at the shoulders and hips
Player camera uses a 20 degree field of view at 7.2 blocks so the whole player is framed flatter with a small margin, and Front view and Reset view use the same framing
Player lookup and skin status messages show at the top of the Player panel so unknown-name and rate-limit messages stay visible
Player panel shows a Minecraft skin viewer built on the existing renderer, with 64x64 modern and 64x32 legacy skin PNG loading, classic and slim arms, second layer overlays, optional 64x32 cape PNG, nearest-neighbour sampling, orbit drag, right-drag pan, wheel zoom, double-click reset, idle animation, turntable toggle and transparent 1024x1024 or window size PNG export into the existing export folder
Username lookup in the Player panel asks the Mojang profile APIs for a skin and cape on a worker thread, caches downloaded PNGs and profile metadata under the local cache folder, and reports unknown names and rate limits separately without bundling any Mojang textures
Player panel state saves skin path, username, arm layout, pose toggles, turntable angle and camera position in `ui-settings.json`, and the cached data panel lists player skins as an explicit clear category
Shadows use a 5 by 5 PCF filter across each cascade, blend over a four percent band at cascade boundaries, keep shadowed faces at a sky light based brightness floor with a cool tint taken from the sky light colour, and ambient occlusion reconstructs surface normals from depth so it darkens only contacts and corners instead of whole slopes
Terrain sky light follows the client jar day timeline: sky_light_level scales raw sky light before the level / (4 - 3 * level) curve, sky_light_color tints it, night level is 4/15, block light stays separate with warm lava glow, and raster and ray paths use the same curve and night display lift while noon keeps the old result
Night terrain brightness follows real time of day and sky light: the midnight surface reads dark blue grey, sky and ground darken with the timeline, and lava pools, torches and caves stay lit with their own block light while ray mode keeps lava glowing orange in the Nether and underground slices
Near chunks replace terrain-only LOD data when full feature data arrives, so lava lakes, plants and other features appear in near meshes and the ray world, and moving the camera to a far centre cancels stale chunk generation and meshing jobs
Untextured block, fluid and entity quads sample the white atlas pixel so fallback colours and entity parts show their real colours, and block and item textures stay nearest-neighbour sampled through tonemap, saturation, contrast, vignette and bloom
Ultrawide scene rendering caps its internal resolution and upscales in the post pass, so visual effects stay close to the fast path at 3440x1440 while smaller windows stay native
Ray marching honours the underground Y slice and lights emissive blocks: the ray world drops blocks above the applied cut, a fifteen level block light flood fill reads registry emission values and lava 15, voxels store the light level and the shader uses the raster light curve and warm tint, primary rays skip solid cells while the camera sits inside terrain so Nether views match raster, and lava uses its fluid texture
Ray traced lighting experiment in the Display visual effects section is off by default, saved as `raymarch` in `ui-settings.json` and overridable with `MCSEEDR_RAYMARCH`, with sparse 16x16x16 brick primary rays, one sun or moon shadow ray, water at 0.69 alpha and the existing sky, fog and post pass, plus temporal accumulation that reprojects and clamps history and resets on cuts, one bounce cosine weighted diffuse GI at 0.12 strength, two depth guided a-trous denoise passes on the GI only so textures stay sharp, a 0.75 ray target scale that post upscales, and fewer traced workgroups while the camera is still, while MSAA stays off in the ray path and plants, cactus, non-cube block models, block entities, entities, far LOD, screen-space ambient occlusion and water reflections are absent when it is on
Water reflections in the Display visual effects section are clearly labelled as an enhancement that vanilla Java does not have, with screen space depth and colour marching on still water, screen edge fade, sky and water fallback and distance based roughness, plus a startup override
Sun and moon directional shadows in the Display visual effects section are clearly labelled as an enhancement that vanilla Java does not have, with three cascades over the visible view distance, soft pixel aligned sampling and a startup override
Screen space ambient occlusion in the Display visual effects section is clearly labelled as an enhancement that vanilla Java does not have, for contact darkening in caves, corners and under overhangs with a startup override
Visual effects section in the Display panel offers Enhanced lighting and post-processing and Bloom toggles, with a plain fast path when effects are off
Terrain shading adds directional sun and moon lighting on sky light, day cycle tint, water specular highlights and fresnel sky tint, and a subtle warm distance haze
Post-processing adds quarter resolution bloom, Khronos PBR neutral tonemap, saturation, contrast and vignette
Cubiomes biome maps can darken 8-block height steps as contour lines and mark viable structure positions with gold diamonds inside the map area
Seed range search scans many seeds in parallel for a structure near the origin, with seed-order results, live progress, cancellation and a thread count in the Find panel and the CLI search command
App icon and window icon show the grass-block-and-sprout art
Fast reloads: generated chunks and near chunk meshes stay in a 2 GiB disk cache, so a warm region loads much faster
