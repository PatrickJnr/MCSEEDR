# Changelog

## [Unreleased]

### Added

Shadows use a 5 by 5 PCF filter across each cascade, blend over a four percent band at cascade boundaries, keep shadowed faces at a sky light based brightness floor with a cool tint taken from the sky light colour, and ambient occlusion reconstructs surface normals from depth so it darkens only contacts and corners instead of whole slopes
Player panel shows a Minecraft skin viewer built on the existing renderer, with 64x64 modern and 64x32 legacy skin PNG loading, classic and slim arms, second layer overlays, optional 64x32 cape PNG, nearest-neighbour sampling, orbit drag, right-drag pan, wheel zoom, double-click reset, idle animation, turntable toggle and transparent 1024x1024 or window size PNG export into the existing export folder
Username lookup in the Player panel asks the Mojang profile APIs for a skin and cape on a worker thread, caches downloaded PNGs and profile metadata under the local cache folder, and reports unknown names and rate limits separately without bundling any Mojang textures
Player panel state saves skin path, username, arm layout, pose toggles, turntable angle and camera position in `ui-settings.json`, and the cached data panel lists player skins as an explicit clear category
Ray marching honours the underground Y slice and lights emissive blocks: the ray world drops blocks above the applied cut, a fifteen level block light flood fill reads registry emission values and lava 15, voxels store the light level and the shader uses the raster light curve and warm tint, primary rays skip solid cells while the camera sits inside terrain so Nether views match raster, and lava uses its fluid texture
Ray traced lighting experiment in the Display visual effects section, off by default, saved as `raymarch` in `ui-settings.json` and overridable with `MCSEEDR_RAYMARCH`, with sparse 16x16x16 brick primary rays, one sun or moon shadow ray, water at 0.69 alpha and the existing sky, fog and post pass, plus temporal accumulation that reprojects and clamps history and resets on cuts, one bounce cosine weighted diffuse GI at 0.12 strength, two depth guided a-trous denoise passes on the GI only so textures stay sharp, a 0.75 ray target scale that post upscales, and fewer traced workgroups while the camera is still, while MSAA stays off in the ray path and plants, cactus, non-cube block models, block entities, entities, far LOD, screen-space ambient occlusion and water reflections are absent when it is on
Water reflections in the Display visual effects section, clearly labelled as an enhancement that vanilla Java does not have, with screen space depth and colour marching on still water, screen edge fade, sky and water fallback and distance based roughness, plus a startup override
Sun and moon directional shadows in the Display visual effects section, clearly labelled as an enhancement that vanilla Java does not have, with three cascades over the visible view distance, soft pixel aligned sampling and a startup override
Screen space ambient occlusion in the Display visual effects section, clearly labelled as an enhancement that vanilla Java does not have, for contact darkening in caves, corners and under overhangs with a startup override
Visual effects section in the Display panel with Enhanced lighting and post-processing and Bloom toggles, and a plain fast path when effects are off
Contour lines and structure markers toggles for the Cubiomes biome map, with gold diamonds at viable structure positions inside the map area
Seed range search scans many seeds in parallel for a structure near the origin, with seed-order results, live progress, cancellation and a thread count in the Find panel and the CLI search command
App icon and window icon show the grass-block-and-sprout art
Fast reloads: generated chunks and near chunk meshes stay in a 2 GiB disk cache, so a warm region loads much faster

### Changed

Terrain sky light follows the client jar day timeline: sky_light_level scales raw sky light before the level / (4 - 3 * level) curve, sky_light_color tints it, night level is 4/15, block light stays separate with warm lava glow, and raster and ray paths use the same curve and night display lift while noon keeps the old result
Ultrawide scene rendering caps its internal resolution and upscales in the post pass, so visual effects stay close to the fast path at 3440x1440 while smaller windows stay native
Terrain shading adds directional sun and moon lighting on sky light, day cycle tint, water specular highlights and fresnel sky tint, and a subtle warm distance haze
Post-processing adds quarter resolution bloom, Khronos PBR neutral tonemap, saturation, contrast and vignette while block and item textures stay nearest-neighbour sampled
Cubiomes biome maps can darken 8-block height steps as contour lines and mark structure positions on the map

### Fixed

Player default skins load the real wide and slim player art from the client jar at runtime and cache it locally, with no procedural default skin and a clear empty state when the client jar has no player skins
Player model second layer boxes sit 0.5 pixels outside the base boxes on every side, leg boxes are full 4x12x4 with a visible split, and arms and legs keep their vanilla pivots so limbs stay attached at the shoulders and hips
Player camera uses a 20 degree field of view at 7.2 blocks so the whole player is framed flatter with a small margin, and Front view and Reset view use the same framing
Player lookup and skin status messages show at the top of the Player panel so unknown-name and rate-limit messages stay visible
Night terrain brightness follows real time of day and sky light: the midnight surface reads dark blue grey, sky and ground darken with the timeline, and lava pools, torches and caves stay lit with their own block light
Near chunks no longer keep terrain-only LOD data after full feature data arrives, so lava lakes, plants and other features appear in near meshes and the ray world
Untextured block, fluid and entity quads sample the white atlas pixel instead of the atlas centre, so fallback colours and entity parts show their real colours
Chunk and mesh cache revisions are bumped so stale entries from the old near chunk ordering and atlas sampling are discarded
Ray mode no longer shows a flat fog colour when the orbit camera sits inside Nether terrain and shows lava as glowing orange in the Nether and in underground slices
Ultrawide windows no longer drop frame rate with visual effects on
Moving the camera to a far centre stops stale chunk generation and meshing jobs
