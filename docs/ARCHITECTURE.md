# Architecture

MCSEEDR is a Rust workspace with a strict separation between version metadata, map-only worldgen lookups, real chunk generation and presentation. Unsupported capabilities are represented explicitly in the version registry and are never filled with placeholder data.

## Workspace map

| Crate | Binary / library | Responsibility |
|---|---|---|
| `mcseedr-core` | library | Edition, dimension, chunk and block coordinates, seed parsing, biome IDs, structure kinds, version registry and capability matrix, cache and jar directory resolution, `VoxelSource`, `VoxelBlock` and `AtlasImage` types |
| `mcseedr-cubiomes` | library + `build.rs` | Compiles the vendored xpple/cubiomes C sources and the MCSEEDR C shim, and exposes a safe Rust API for biomes, biome grids, approximate relief heights, version-filtered structures, spawn, strongholds, slime chunks and names/colors from Beta 1.7 through 26.4 |
| `mcseedr-java` | library | Loads official Java server data from 1.18.2 through 26.4 through vendored `chunker-data`, builds terrain, jar-derived structures and feature-decorated chunks through vendored `chunker-worldgen`, finds real structure locations from placement grids and rings, loads version-specific runtime block textures and models (including legacy numeric IDs) and implements `VoxelSource` |
| `mcseedr-export` | library | Shared top-down PNG exporter for CLI and UI: Mojang jar downloader with SHA-1 checks, download-all-jars helper, update checker with release, tag and commit fallbacks, Java chunker-worldgen textured surface tile worker pool, nearest-neighbour atlas tile cache, water/plant compositing, Cubiomes biome + approximate relief map export and PNG writer |
| `mcseedr-renderer` | library | GPU voxel mesher (cube faces, jar block models, cactus, cross plants, waterlogged blocks, face shading, ambient occlusion, full 15-level sky/block light with smooth corners and animation attributes), WGSL shaders for nearest atlas sampling, water, fog and animation, orbit/fly camera helpers, plus a software textured rasterizer and PNG writer used by the CLI `render` command |
| `mcseedr-cli` | `mcseedr` | Command line interface for registry queries, seed parsing, map lookups, terrain chunks, renders, textured export and data downloads; integration tests live in `crates/cli/tests` |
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

Java surface biome maps follow the active dimension. Nether probes sample a sub-roof slice at y <= 100, End probes use the natural top surface, the map note names the dimension and the slime overlay applies only to the Overworld. Cubiomes maps also label the dimension and limit relief shading and slime overlay to the Overworld.
dialogs: Go to coordinates with Recent jumps history (10 deduplicated, dimension-aware entries with Jump and Clear), About MCSEEDR (version list, credits and update check), Keyboard shortcuts (F1); F2 saves a view screenshot
camera: Orbit, Fly (terrain collision, optional no-clip) and Walk (gravity, AABB collision, 0.6-block step-up, jump, sprint)
```

The UI stores the loaded `Arc<Java263Data>`, version-matched `BlockTextures` (reloaded when the terrain version changes), camera state including walk physics, waypoints, Go to jump history, recent and saved seeds, screenshot state, export/search/download worker channels and GPU state. Jump history records Go to position, chunk, origin, world spawn, structure rows and waypoint jumps through the tested `record_goto` helper. Chunk generation and meshing run on worker pools with priority queues, caches and capped GPU uploads per frame. Stale results are ignored by epoch; old meshes stay visible while replacements build. The chunk streamer exposes `is_solid(x, y, z)` from loaded generated chunk data for Fly collision and Walk AABB checks without extra generation.

Rendering uses a direct wgpu voxel pipeline: origin-relative vertex coordinates, indexed-free chunk meshes with neighbour-aware face culling, depth buffer, back-face culling, 4x MSAA, directional face shading, ambient occlusion, fog, sky gradient and a textured far LOD ring built from real generator samples. Near chunks use a 2x2-aligned rectangle; the LOD ring starts on the next whole chunk boundary, is trimmed to a circular reach that follows the same view distance and fog distance, and samples a 3x3 chunk neighbourhood. LOD cells are one block on a 16x16 grid with exact coordinates, tile UVs and water height 0.875. Fresh-start defaults are view distance 8 (slider and clamp 2-8), full 15-level lighting, far LOD ring, atmospheric fog, animations, chunk load-in animation, rain or snow particles, continuous rendering and FPS overlay all on, with FOV 62 and perspective view. All of these stay adjustable in the Display panel and save on change; an existing `ui-settings.json` is loaded as saved and never overwritten at launch. The streamer reuses cached chunk data and meshes when the camera moves and caps each cache at 1800 entries; workers clamp to 2-8 and follow the CPU core count. Anti-aliasing is fixed 4x MSAA, the atlas sampler stays nearest-neighbour at one mip level, and the app has no shadow, bloom, SSAO/GI, supersampling or anisotropic-filter settings to max. Jar blockstate and model JSON produce non-cube `BlockModel` quads for slabs, stairs, fences, gates, walls, panes, bars, doors, trapdoors, torches, lanterns, snow layers, farmland, crops, vines, buttons, pressure plates, ladders, rails, signs and waterlogged blocks, with simple fallbacks for model-less blocks. Vertices carry sky and block light attributes. The mesher runs a 15-level sky and block light BFS over a 3x3 chunk neighbourhood (`48x48xheight` grid), with sunlight from the top and through openings, block light from registry emission values and lava, opaque blocks stopping spread, smooth per-corner light and an own-cell emission boost. The Display panel toggles `Full15` and `Simple`; the far LOD ring stays on `Simple`. Cross plants render as double-sided planes with an animation attribute; cacti use the inset side model with connected columns. Water blocks alone emit water geometry; water faces are culled against water plants and blocks, translucent water chunks are sorted back to front, and water tops sit at 0.875. The atlas sampler is nearest-neighbour with one mip level; WGSL samples with `textureSampleLevel(..., 0.0)`. Shader globals carry time and an animation flag to sway plants, ripple water and lava and pulse lava glow. The Display panel toggles animation.

Fonts, spacing, cards and controls use the dark navy and teal theme with corner radii of 4 px or less. Textures load at runtime from the user's Minecraft install, the official client jar, an extracted assets folder or a resource pack; no game assets are committed. Startup loads `BlockTextures` on a dedicated `mcseedr-textures` worker thread and polls the result through a channel; the first frame draws a loading spinner and status label, then starts the chunk stream with the loaded models when the textures arrive.

## Design boundaries

- `mcseedr-core` has no renderer, Cubiomes or chunker dependency.
- `mcseedr-renderer` depends only on `mcseedr-core`; it can mesh or render any `VoxelSource`.
- `mcseedr-java` owns all Minecraft-data-specific parsing and never stores jars in the repository.
- Network downloads occur through explicit user actions: the viewer Load and Download official jars buttons, `server-jar --allow-download`, `terrain`/`render --allow-download`, textured export (unless `-no-download`) or `-ver all`. The update checker performs a metadata-only HTTPS request on launch or manual check.
- Capability labels are explicit values: `Exact`, `Compatible`, `Approximate`, `Unsupported`. Map-only output is never described as full world generation.

## Known architectural limits

- The CLI `render` command uses the shared mesher data and a software textured rasterizer that samples the runtime atlas and full 15-level lighting, but it is not the wgpu pipeline and drops triangles crossing the near plane. The desktop viewer uses the wgpu pipeline and the textured PNG exporter uses a top-down atlas path.
- Textured PNG export is top-down Overworld, Nether or End for the Java 1.18.2 through 26.4 chunker-worldgen terrain backends; the remaining 22 Java entries export Cubiomes biome + approximate relief maps in the chosen dimension when supported, not block terrain. Legacy schema JSON is adapted in the vendored chunker compatibility layer, including the generated 1.18.2 and 1.19 worldgen packs and legacy feature/block fallbacks.
- Eighty-nine common mobs render with vanilla box models and client-jar entity textures plus shader animation; other entities use shaped stand-in models. Villager entities map their `VillagerData` profession to dedicated villager profession kinds. Entity textures use three 32-slot rows of 64x64 cells from y 1856 of the 2048x2048 runtime atlas with a `u128` presence mask. Round 13 added 26.3 texture fallbacks for elder guardian, llama and mooshroom, corrected llama and trader llama texture width to 128x64 and gave the tadpole a 16x16-UV model; all 89 texture paths resolve in the 26.3 client jar and model UVs are bounds-checked. The 26.3 mooshroom texture is 64x64 while its model keeps the older 64x32 UV layout. Block entities record positions and kinds; chests, signs and banners use improved synthesized shapes.
- Fly mode has terrain collision unless "Fly no-clip" is enabled. Walk mode has gravity, AABB collision and 0.6-block step-up, but no swimming, door opening or block interaction.
- Legacy texture mapping covers numeric block IDs where the client jar supplies a texture; unmapped legacy IDs and unknown models fall back to registry colours or simple boxes.
- No world saving or block interaction is implemented.
