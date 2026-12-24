# Architecture

MCSEEDR is a Rust workspace with a strict separation between version metadata, map-only worldgen lookups, real chunk generation and presentation. Unsupported capabilities are represented explicitly in the version registry and are never filled with placeholder data.

## Workspace map

| Crate | Binary / library | Responsibility |
|---|---|---|
| `mcseedr-core` | library | Edition, dimension, chunk and block coordinates, seed parsing, biome IDs, structure kinds, version registry and capability matrix, cache and jar directory resolution, `VoxelSource`, `VoxelBlock` and `AtlasImage` types |
| `mcseedr-cubiomes` | library + `build.rs` | Compiles the vendored xpple/cubiomes C sources and the MCSEEDR C shim, and exposes a safe Rust API for biomes, biome grids, approximate relief heights, version-filtered structures, spawn, strongholds, slime chunks, names/colors from Beta 1.7 through 26.4 and parallel seed range structure search |
| `mcseedr-java` | library | Loads official Java server data from 1.18.2 through 26.4 through vendored `chunker-data`, builds terrain, jar-derived structures and feature-decorated chunks through vendored `chunker-worldgen`, finds real structure locations from placement grids and rings, loads version-specific runtime block textures and models (including legacy numeric IDs) and implements `VoxelSource` |
| `mcseedr-export` | library | Shared top-down PNG exporter for CLI and UI: Mojang jar downloader with SHA-1 checks, download-all-jars helper, update checker with release, tag and commit fallbacks, Java chunker-worldgen textured surface tile worker pool, nearest-neighbour atlas tile cache, water/plant compositing, Cubiomes biome + approximate relief map export and PNG writer |
| `mcseedr-renderer` | library | GPU voxel mesher (cube faces, jar block models, cactus, cross plants, waterlogged blocks, face shading, ambient occlusion, full 15-level sky/block light with smooth corners and animation attributes), WGSL shaders for nearest atlas sampling, water, fog and animation, orbit/fly camera helpers, plus a software textured rasterizer and PNG writer used by the CLI `render` command |
| `mcseedr-cli` | `mcseedr` | Command line interface for registry queries, seed parsing, map lookups, seed range search, terrain chunks, renders, textured export and data downloads; integration tests live in `crates/cli/tests` |
| `mcseedr-ui` | `mcseedr-ui` | Desktop app using `eframe`/`egui` 0.38.1 on the wgpu backend; streams chunks on worker threads, renders near meshes and a textured LOD ring in wgpu, and exposes world, structure, export, display and status controls |

## Data flow

### Registry and seed handling

`mcseedr-core` owns a single static list of version entries. Each entry records an id, edition, display label, backend, optional Cubiomes key, notes and a capability set with 13 aspects. JSON output and the Markdown matrix are generated from the same list, so the CLI, UI and documentation stay aligned.

Seeds are parsed strictly. Decimal integers must fit a signed 64-bit value; out-of-range integers are rejected with a two's-complement suggestion, and `text:` forces Java `String.hashCode` hashing on UTF-16 code units. Text seeds are rejected for Bedrock because that backend does not exist yet.

### Cubiomes map path

```text
CLI or UI request
  -> core seed/version/dimension parsing
  -> mcseedr-cubiomes generator with a Cubiomes version key and dimension flags
  -> shim calls into vendored C (biomes, finders, spawn, strongholds)
  -> text, JSON, biome-grid PNG or UI map/result rows
```

The C shim hides Cubiomes structs from Rust and handles range and cache allocation details. The Rust wrapper exposes only supported operations, including `approx_heights` through `mapApproxHeight` and version-filtered structure support through `getStructureConfig`. Commands such as `structures` report `biome-viable` or `ring-viable` statuses; they do not claim block confirmation. Relief maps are labelled Approximate and are never described as block terrain.

Seed range search (`search` in the CLI, the Seed range section in the Find panel) runs a local rayon pool. Each worker task owns its own Cubiomes `Generator`, created once and reseeded for each seed; generators are never shared or locked. Workers send matches and progress over a bounded crossbeam channel with backpressure to a dispatcher that orders results by seed by default and sends them to the CLI or UI over a second bounded channel. Cancellation sets an atomic flag checked between seeds, and dropping the receiver ends the worker tasks.

### Java chunker-worldgen chunk and structure path (1.18.2 through 26.4)

```text
official 1.18.2 through 26.4 server jar in cache or %LOCALAPPDATA%\MCSEEDR\jars
  -> chunker-data vanilla pack, generated 1.18.2 and 1.19 worldgen packs when needed, and registries (blocks, biomes, noise settings, block environment)
  -> Java263Data::generator(seed, dimension)
       lazy SharedStructureData: StructureRegistry + TemplateManager from the jar
       Java263Generator { generator, structures, starts: StartCache }
  -> Java263Generator::generate(chunk_x, chunk_z)
       build_proto:
         resolve neighbour terrain/biome resolvers
         resolve structure grid placements and references for the chunk neighbourhood
         StructureGenerator::references
         beardifier from placed structure pieces
         TerrainGenerator::build_terrain with the beardifier
         structures_nbt for the chunk
         fill chunk biomes and copy block states to a palette
         sample noise biomes and WorldSurfaceWg heightmap
       decorate_region:
         decorate_step over chunk regions with the real feature and structure passes
  -> ChunkData implementing VoxelSource
```

The generator is deterministic for a seed and dimension. Overworld uses min y -64 and height 384; Nether and End use min y 0 and height 256. Structure locations come only from jar-derived placement grids and rings; generated starts are real template starts, never guessed coordinates.

### Structure search

```text
UI Structures/Find panel
  -> chunker-worldgen versions: Java263Generator::find_structures(kind, center_x, center_z, radius, limit)
       scans jar-derived placement grids and rings, generates real starts
  -> Cubiomes versions: Cubiomes structure config and finder (plus stronghold ring search)
  -> filters (radius, minimum distance, max results) and sort (nearest, farthest, X, Z)
  -> sorted StructureRow list with distance and block coordinates
  -> Jump moves the camera, Waypoint saves a labelled waypoint
```

### Textured PNG export

```text
ExportConfig (seed, version or all, chunksize, pos, out, scale, jars dir)
  -> ensure_jars: Mojang version manifest -> server and client jars in external jars folder (SHA-1 checked)
  -> Java263Data::open_with_textures(server jar, BlockTextures::load_from_client_jar(client jar))
  -> tile grid of N x N chunks split into T-chunk tiles (T chosen up to 8)
  -> worker pool: Java263Generator::generate_surface_tile(base_cx, base_cz, T)
       terrain, structure and feature passes, extract top surface columns for T^2 chunks
  -> TileCache: direct nearest-neighbour reads of the atlas mip 0 pixels (atlas tiles keep 4 px padding)
  -> render_surface_tile_with_cache: ground/water/floor/plant RGB pixels, static output
  -> composite tile buffers into the final RGB image
  -> write_png
```

The CLI and the desktop Export panel both call `mcseedr_export::export`. The CLI prints throttled progress and a summary. The UI runs the export on a worker thread, forwards progress through a channel and keeps the viewport interactive. `ExportConfig` carries the chosen dimension; chunker-worldgen versions render top-down textured Overworld, Nether (sub-roof slice at y <= 100) or End tiles, and non-Overworld output names include a dimension suffix. For Cubiomes Java versions the exporter writes a biome map in the chosen dimension with approximate relief shading at 1:4 cells only for the Overworld, labelled as not block terrain. `-ver all` exports Overworld only: all 21 chunker-worldgen versions as textured terrain plus a Cubiomes biome + approximate relief PNG for each of the 22 Cubiomes Java entries, and reports unsupported selections instead of faking terrain. The Export panel also saves the whole current viewer window to a PNG in the screenshots folder (F2 does the same).

### Windows package

`tools/package-windows.ps1` builds `dist/MCSEEDR-0.1.0-windows-x64.zip` from the release `mcseedr.exe` and `mcseedr-ui.exe` binaries plus `tools/package/README.txt`, `tools/package/ASSETS.txt`, `LICENSE` and `THIRD_PARTY_NOTICES.md`. With `-SkipBuild` it packages existing release binaries without rebuilding. The `dist` folder is ignored by Git, and no game assets, jars or worlds are included.

### Jar downloads and update checks

`download_all_java_jars` selects all 43 supported Java entries, fetches the Mojang version manifest, resolves each entry through `jar_version_ids` / `manifest_id` (for example `1.7` to `1.7.10`, `1.18` to `1.18.2`, `1.20` to `1.20.6`) and downloads or reuses both `server-<entry-id>.jar` and `client-<entry-id>.jar` under `%LOCALAPPDATA%\MCSEEDR\jars\<entry-id>\`. Every kept jar is validated as a non-empty zip archive through `jar_file_ready`; downloads verify size and manifest SHA-1, clean up `.jar.tmp` files and wrap manifest, metadata, network and SHA-1 failures in plain messages. The four old entries without an official Mojang server jar (Beta 1.7, Beta 1.8, 1.0 and 1.1) are recorded as skipped rather than failed, while all 43 client jars are published. Server and client lookups check both the registry id and the canonical release id in the cache and jars folders, so existing `cache/1.20.6/server-1.20.6.jar` and downloaded `jars/1.20/server-1.20.jar` both work. Frame paths use cheap file checks; zip validation runs on load, download and explicit checks, and missing, broken or offline cases report checked paths and actionable next steps. The UI World panel runs the download-all flow on a worker thread with progress, summary including skipped count, folder path and a legal note.

`check_for_updates` uses `ureq` with a six-second timeout and user agent `MCSEEDR-UpdateCheck`. It reads the latest GitHub release for `PatrickJnr/MCSEEDR`; on a 404 it reads the latest tag, and if no tag exists it reads the latest `main` commit. It compares version tuples and returns an `UpdateInfo` with newer flag, latest version or commit, and URL. It never downloads or installs anything. Launch checks are silent and fail quietly; the About dialog has a manual "Check for updates" button and an on-launch checkbox.

### Desktop app and wgpu pipeline

```text
top bar row 1: edition, version group combo, seed field (Enter loads), Load, Copy, Save seed, Menu (Share coordinates, About, Keys)
top bar row 2: dimension tabs; row 3: capability chips
status bar: loading/error state, progress bar and spinner while streaming, near/LOD chunk counts, copy confirmations
left rail: World, Biomes, Structures, Find, Waypoints, Display, Go to, Export, Help
viewport HUD: one bottom-left info card with biome, coordinates, block detail and optional FPS/frame/triangle line; camera hint pills remain at top

Java surface biome maps follow the active dimension. Nether probes sample a sub-roof slice at y <= 100, End probes use the natural top surface, the map note names the dimension and the slime overlay applies only to the Overworld. Cubiomes maps also label the dimension and limit relief shading, contour lines and slime overlay to the Overworld where heights exist, and can draw gold structure markers for viable structures inside the map area.
dialogs: Go to coordinates with Recent jumps history (10 deduplicated, dimension-aware entries with Jump and Clear), About MCSEEDR (version list, credits and update check), Keyboard shortcuts (F1); F2 saves a view screenshot
camera: Orbit, Fly (terrain collision, optional no-clip) and Walk (gravity, AABB collision, 0.6-block step-up, jump, sprint)
```

The UI stores the loaded `Arc<Java263Data>`, version-matched `BlockTextures` (reloaded when the terrain version changes), camera state including walk physics, waypoints, Go to jump history, recent and saved seeds, screenshot state, export/search/download worker channels and GPU state. Jump history records Go to position, chunk, origin, world spawn, structure rows and waypoint jumps through the tested `record_goto` helper. Chunk generation and meshing run on worker pools with priority queues, caches and capped GPU uploads per frame. Stale results are ignored by epoch; old meshes stay visible while replacements build. The chunk streamer exposes `is_solid(x, y, z)` from loaded generated chunk data for Fly collision and Walk AABB checks without extra generation.

Rendering uses a direct wgpu voxel pipeline: origin-relative vertex coordinates, indexed chunk meshes with neighbour-aware face culling, depth buffer, back-face culling, 4x MSAA, directional face shading, ambient occlusion, fog, sky gradient and a textured far LOD ring built from real generator samples. The render graph runs an optional depth-only shadow pass for the sun or moon into a 2048x2048 `Depth32Float` atlas of three 1024x1024 cascades fitted to the perspective or orthographic frustum, with texel snapped centres and per-cascade AABB culling, then the scene pass to a 4x MSAA colour and depth target (scene target capped at 2560x1440 pixels with post upscaling to the window), resolves to the scene texture, runs an optional depth-tested `voxel-water-pass` over top water faces into a 4x MSAA resolved `Rgba16Float` mask holding water normal and depth, runs an optional quarter-resolution `Rgba16Float` bloom bright-pass, then composites scene and bloom in the post pass with 5x5 PCF shadows over each cascade, four percent cascade overlap blending with a sky light based brightness floor and cool sky light tint, eight-tap screen-space ambient occlusion on stored depth tested against a depth reconstructed normal and limited to contact and corner darkening, screen-space water reflections marching the stored depth and resolved scene colour through the water mask with screen edge fade, sky and water fallback and distance-based roughness, Khronos PBR neutral tonemap, saturation, contrast and vignette. Enhanced lighting adds face normals from derivatives, sun and moon shading on sky light with shadow visibility, day cycle tint, water specular and fresnel tint, and warm distance haze; effects, bloom, shadows, ambient occlusion and reflections have Display settings and startup env hooks, and turning effects off keeps a neutral post pass with no bloom, shadows, ambient occlusion or reflections as the fast path. Chunk draw lists frustum-cull chunk AABBs, and GPU chunk meshes are cached and reused across frames. An experimental Display setting, `Ray traced lighting (experimental)`, replaces the raster scene pass with a GPU voxel ray march when enabled; it is off by default (`raymarch` in `ui-settings.json`, `MCSEEDR_RAYMARCH`). `ChunkStreamer` packs loaded near `ChunkData` full cubes and fluids into a sparse 16x16x16 brick grid in storage buffers (brick index, 4096 `u32` voxels per non-empty brick with a 16-bit material id, 8-bit sky exposure and 8-bit block light level, and a table of 48-byte materials) and caches it by the loaded chunk signature and applied Y cut so it rebuilds when loaded near chunks or the underground slice change. The ray world drops blocks above the cut, matches the raster Y slice, and a fifteen level block light flood fill over the loaded bounds reads palette emission values, sets lava to 15 and stops spread at opaque blocks and lava; full cube palette emitters include lava, glowstone, sea lantern, shroomlight, magma and crying obsidian, and non-full-cube emitters such as fire, torches, lanterns and campfires light nearby air and surfaces through their palette emission without own geometry. The ray pass uses a target 0.75 times the scene size (`RAYMARCH_SCALE = 0.75`) that bloom and post read through the linear blit sampler and upscale. A compute pass (`voxel-raymarch`) traces one primary ray per ray-target pixel with a DDA loop, samples the atlas, applies the same directional sun and moon flat face shading, uses the raster block light curve `level / (4 - 3 * level)` and warm tint `(1.0, 0.92, 0.78)` from stored voxel light in primary shading and the GI bounce, uses the fluid tile for lava and casts one shadow ray toward the current light direction when shadows are enabled, blends water at alpha 0.69, copies the sky, cloud, celestial, fog and haze logic, and casts one cosine-weighted diffuse GI bounce up to 28 blocks at 0.12 strength with its own shadow ray and sky fallback. Primary rays skip solid voxels from the camera until the first open cell, so a camera inside solid terrain sees the cave as the raster back face cutaway does; shadow and GI rays do not skip. Entity light and dynamic lights do not emit in the ray path. While the camera is still and history is valid, one in four 8x8 workgroups traces a full sample each frame and the rest copy history; moving frames trace every pixel with history weight capped at 1/4 and still frames cap at 1/24. Direct colour with linear depth divided by 512 in alpha and the indirect sample each have ping-pong `Rgba16Float` history targets reprojected with the previous view-projection and anchor delta, depth tested at `max(0.2, t * 0.05)`, clamped against smearing and reset on first frame, world, viewport, camera cut above 2 blocks or about 2 degrees, FOV, time of day, dimension, effects or shadow changes. Two a-trous passes with steps 1 and 2 denoise only the accumulated GI guided by linear depth and the sky mask, and the final pass adds denoised GI to unblurred accumulated direct colour so block textures stay sharp. MSAA stays off in the ray path, and screen-space ambient occlusion and water reflections bind to raster depth and colour and are skipped in this mode. Far LOD, plants, cactus, non-cube block models, block entities, entities and chunk rise animations are not represented in the grid, non-full-cube emitters light nearby surfaces but have no own model, and entity or dynamic lights do not emit. Near chunks use a 2x2-aligned rectangle; the LOD ring starts on the next whole chunk boundary, is trimmed to a circular reach that follows the same view distance and fog distance, and samples a 3x3 chunk neighbourhood. LOD cells are one block on a 16x16 grid with exact coordinates, tile UVs and water height 0.875. Fresh-start defaults are view distance 8 (slider and clamp 2-8), full 15-level lighting, far LOD ring, atmospheric fog, animations, chunk load-in animation, rain or snow particles, continuous rendering and FPS overlay all on, with FOV 62 and perspective view. All of these stay adjustable in the Display panel and save on change; an existing `ui-settings.json` is loaded as saved and never overwritten at launch. The streamer reuses cached chunk data and meshes when the camera moves and caps each cache at 1800 entries; workers clamp to 2-8 and follow the CPU core count. Anti-aliasing is fixed 4x MSAA, the atlas sampler stays nearest-neighbour at one mip level, shadows use nearest compare sampling on texel snapped cascades and ambient occlusion is screen space only; there is no global illumination, supersampling or anisotropic-filter setting to max. Jar blockstate and model JSON produce non-cube `BlockModel` quads for slabs, stairs, fences, gates, walls, panes, bars, doors, trapdoors, torches, lanterns, snow layers, farmland, crops, vines, buttons, pressure plates, ladders, rails, signs and waterlogged blocks, with simple fallbacks for model-less blocks. Vertices carry sky and block light attributes. The mesher runs a 15-level sky and block light BFS over a 3x3 chunk neighbourhood (`48x48xheight` grid), with sunlight from the top and through openings, block light from registry emission values and lava, opaque blocks stopping spread, smooth per-corner light and an own-cell emission boost. The Display panel toggles `Full15` and `Simple`; the far LOD ring stays on `Simple`. Cross plants render as double-sided planes with an animation attribute; cacti use the inset side model with connected columns. Water blocks alone emit water geometry; water faces are culled against water plants and blocks, translucent water chunks are sorted back to front, and water tops sit at 0.875. The atlas sampler is nearest-neighbour with one mip level; WGSL samples with `textureSampleLevel(..., 0.0)`. Shader globals carry time and an animation flag to sway plants, ripple water and lava and pulse lava glow. The Display panel toggles animation.

### Player view

The Player panel renders a Minecraft player skin with the existing renderer, not a separate render service or offscreen window. `crates/renderer/src/player.rs` decodes a 64x64 modern or 64x32 legacy skin PNG, builds the standard head, body, two arms, two legs, second layer overlay boxes and optional 10x16x1 cape as a `GpuChunkMesh`, packs the skin and cape into a small RGBA atlas and calls `render_gpu_meshes_rgba` in `crates/renderer/src/raster.rs`. Sampling stays nearest-neighbour, base pixels use alpha cutout, overlay and cape pixels alpha blend with depth writes, and the result is a transparent RGBA buffer that the UI uploads as a nearest-filtered egui texture over a checkerboard. The head is 8x8x8 on top of the 8x12x4 body, classic arms are 4x12x4, slim arms are 3x12x4, legs are 4x12x4 with a visible split and vanilla shoulder and hip pivots, and all second layer boxes sit 0.5 pixels outside their base box on every side. Classic and slim arms select the 4-pixel and 3-pixel arm widths and matching UV boxes; legacy 64x32 skins mirror the left arm and leg from the right side and only include the hat overlay. Idle animation rotates the arms, legs, head and cape around their pivots, and the turntable adds a yaw rotation. Default wide and slim skins are read at runtime from the client jar through the same entity texture roots and paths as other jar textures (`player/wide/steve.png`, `player/slim/alex.png`, fallback box/Slim/legacy names) by `BlockTextures` in `crates/java/src/textures/builder.rs`; the Player panel caches them as PNGs under `<cache>/player-skins/default-wide/skin.png` and `<cache>/player-skins/default-slim/skin.png` and shows an empty state when the jar or texture is missing. The player camera uses a 20 degree vertical field of view at 7.2 blocks with target `[0, 1.0, 0]`, and Reset view, Front view and the turntable all use that framing so the whole player fills the viewport with a small margin; orbit drag, right-drag pan and wheel zoom keep the same controls. The preview renders only while the panel is open, and the world viewport stays on the existing wgpu callback path when it is closed.

Username lookup runs on a worker thread through the Mojang username and session profile APIs with `ureq`; it decodes the base64 texture property, downloads the skin and optional cape, and caches the PNGs and profile JSON under `<cache>/player-skins/<username>/` using `default_cache_dir`. Unknown names, HTTP 429 rate limits and network errors produce separate messages shown at the top of the Player panel. Local files use an in-app browser for skin or cape PNGs. Transparent exports call `write_png_rgba` into `default_export_dir()` at 1024x1024 or at the current window size. Player skin path, username, arm layout, pose toggles, turntable angle and camera state are saved in `ui-settings.json`. Proofs: `docs/player-default-wide.png`, `docs/player-default-slim.png`, `docs/player-lookup-Patrick_Jr.png` and `docs/player-export.png` (1024x1024 transparent RGBA).

Fonts, spacing, cards and controls use the dark navy and teal theme with corner radii of 4 px or less. Textures load at runtime from the user's Minecraft install, the official client jar, an extracted assets folder or a resource pack; no game assets are committed. Startup loads `BlockTextures` on a dedicated `mcseedr-textures` worker thread and polls the result through a channel; the first frame draws a loading spinner and status label, then starts the chunk stream with the loaded models when the textures arrive.

## Lighting and time of day

`mcseedr-java` reads `sky_light_level` and `sky_light_color` from the client jar `data/minecraft/timeline/day.json` for 26.3. The default tracks hold a night sky light level of `4/15` and night colour `#7a7aff`; non-Overworld dimensions keep level 1 and white. The raster and ray shaders multiply raw sky light by the level before the `level / (4 - 3 * level)` curve, tint it by the colour, keep block light separate with warm tint `(1.0, 0.92, 0.78)` and combine `sky_light + block_light * 1.05`. A display lift `mix(0.4, 1.0, smoothstep(0.98, 1.0, sky_light_level))` keeps noon at exponent 1 and raises night brightness so midnight ground reads dark blue grey and lava stays bright orange; the ray path applies the same level, curve, colour and lift.

`ChunkStreamer` tracks terrain-only LOD data separately from full near chunks. Full tiles replace terrain-only entries, and near meshing and the ray world wait for full data, so features such as lava lakes and plants are not lost when LOD data arrives first. Untextured quad UVs use `mapping.white_quad()` and sample the white atlas pixel instead of the atlas centre. `CHUNK_CACHE_REVISION` 10 and `MESH_CACHE_REVISION` 2 discard entries made before these fixes.

Live proofs: `docs/night-day-before.png` (noon), `docs/night-dusk.png` and `docs/night-midnight.png` for raster, `docs/night-ray-noon.png`, `docs/night-ray-dusk.png` and `docs/night-ray-midnight.png` for ray, plus `docs/night-cave-check.png` and `docs/night-nether-check.png`.

## Design boundaries

- `mcseedr-core` has no renderer, Cubiomes or chunker dependency.
- `mcseedr-renderer` depends only on `mcseedr-core`; it can mesh or render any `VoxelSource`.
- `mcseedr-java` owns all Minecraft-data-specific parsing and never stores jars in the repository.
- Network downloads occur through explicit user actions: the viewer Load and Download official jars buttons, `server-jar --allow-download`, `terrain`/`render --allow-download`, textured export (unless `-no-download`) or `-ver all`. The update checker performs a metadata-only HTTPS request on launch or manual check.
- Capability labels are explicit values: `Exact`, `Compatible`, `Approximate`, `Unsupported`. Map-only output is never described as full world generation.

## Known architectural limits

- The CLI `render` command uses the shared mesher data and a software textured rasterizer that samples the runtime atlas and full 15-level lighting, but it is not the wgpu pipeline and drops triangles crossing the near plane. The desktop viewer uses the wgpu pipeline and the textured PNG exporter uses a top-down atlas path.
- Textured PNG export is top-down Overworld, Nether or End for the Java 1.18.2 through 26.4 chunker-worldgen terrain backends; the remaining 22 Java entries export Cubiomes biome + approximate relief maps in the chosen dimension when supported, not block terrain. Legacy schema JSON is adapted in the vendored chunker compatibility layer, including the generated 1.18.2 and 1.19 worldgen packs and legacy feature/block fallbacks.
- 110 entity kinds are defined and 108 base texture paths are loaded with extracted vanilla box models, client-jar entity textures and shader animation; other entities use shaped stand-in models. Villager entities map their `VillagerData` profession to dedicated villager profession kinds. The runtime atlas is 4096x4096: base entity cells start at y 1536, equipment uses four rows from y 1280, and extra baby and non-living slots start at y 2048. Special slots 98 to 127 hold chests, banner base, sheep wool, villager type overlays and cat and wolf collars. Entity texture slots use `u128` presence masks and model UVs are bounds-checked. The 26.3 mooshroom texture is 64x64 while its model keeps the older 64x32 UV layout. Block entities record positions and kinds; chests, signs and banners use improved synthesized shapes.
- The experimental ray traced lighting path is limited to loaded near full cubes and fluids. It traces one primary ray, one shadow ray and one diffuse GI bounce with a shadow ray per ray-target pixel, accumulates direct colour and GI in `Rgba16Float` history targets, and denoises only the GI with two depth guided a-trous passes; MSAA stays off and textures stay sharp because direct colour is added after denoise. It applies the Display underground Y slice and carries block light from palette emitters including lava. It omits plants, cactus, non-cube block models and layer blocks such as portals, block entities, entities, far LOD, chunk animations, screen-space ambient occlusion and water reflections. The voxel grid and material table are rebuilt on the CPU only when the loaded near chunk signature or applied Y cut changes, and their storage memory grows with the loaded near volume and non-empty bricks.
- Water reflections are screen-space: the march uses the resolved scene colour and stored opaque depth with 28 fixed steps and deterministic distance-based roughness taps, so off-screen surfaces do not reflect, there is no temporal accumulation and only the water material receives reflections.
- Fly mode has terrain collision unless "Fly no-clip" is enabled. Walk mode has gravity, AABB collision and 0.6-block step-up, but no swimming, door opening or block interaction.
- Legacy texture mapping covers numeric block IDs where the client jar supplies a texture; unmapped legacy IDs and unknown models fall back to registry colours or simple boxes.
- No world saving or block interaction is implemented.
- Player skin PNGs carry no slim or classic metadata, so local files use the Classic or Slim arms control; Mojang profile metadata sets the layout on lookup. A skin PNG has no cape data, so capes come from a separate 64x32 PNG or from the Mojang profile; legacy capes at 22x17 are not accepted. Player rendering is a CPU software raster pass over the small box mesh, so it is not part of the GPU world viewport and does not run while the Player panel is closed.

## Graphics stage close-out

- **Dependency audit:** direct dependencies are listed with purpose and adopt or reject verdicts in `docs/AUDIT.md`; none is unused and none was removed. All direct and third-party licences are permissive (MIT, Apache-2.0, Zlib and similar); no copyleft-only or unclear licence is in the graph. Clean release build before the audit: 204 s; binary sizes are unchanged at 53,552,128 bytes for `mcseedr-ui.exe` and 40,357,888 bytes for `mcseedr.exe`.
- **Hardware ray query:** the RTX 5060 Ti advertises `Features::EXPERIMENTAL_RAY_QUERY` only when wgpu uses DXC. With default wgpu settings the feature is false because `dxcompiler.dll` is not on PATH or in System32, so wgpu falls back to FXC. With the Windows Kits 10.0.26100.0 x64 `dxcompiler.dll` (version 1.9.2602.17) set explicitly, wgpu reports `ray_query=true` on the RTX 5060 Ti and compiles a WGSL inline ray query compute pipeline successfully. This path would need `dxcompiler.dll` shipped next to the executable or wgpu's `static-dxc` feature. Decision: do not ship `dxcompiler.dll` and do not add `static-dxc` while the DDA loop is fast enough; revisit only if the DDA loop becomes the bottleneck.
- **Licence decisions:** `r-efi` and `self_cell` are kept with the MIT OR Apache-2.0 and Apache-2.0 options selected, and `webpki-roots` is kept under CDLA-Permissive-2.0; notices are in `THIRD_PARTY_NOTICES.md`.
- **Solstrale verdict:** parked as a later optional offline beauty render, with no adapter work planned now. Published `solstrale` 0.5.0 uses `wgpu` `^30.0.1` (same 30.0.2 series as this repo), Apache-2.0 licence and edition 2024, and is a compute path tracer library that produces image buffers offline or progressively. It can stay out of the main raster and ray paths, but a voxel-chunk to triangle/BVH and atlas-material adapter would be needed, so it is not added now.
