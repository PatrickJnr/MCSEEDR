# Architecture

MCSEEDR is a Rust workspace with a strict separation between version metadata, map-only worldgen lookups, real chunk generation and presentation. Unsupported capabilities are represented explicitly in the version registry and are never filled with placeholder data.

## Workspace map

| Crate | Binary / library | Responsibility |
|---|---|---|
| `mcseedr-core` | library | Edition, dimension, chunk and block coordinates, seed parsing, biome IDs, structure kinds, version registry and capability matrix, cache directory resolution, `VoxelSource` and `VoxelBlock` traits |
| `mcseedr-cubiomes` | library + `build.rs` | Compiles the vendored Cubiomes C sources and the MCSEEDR C shim, and exposes a safe Rust API for biomes, biome grids, structures, spawn, strongholds, slime chunks and names/colors |
| `mcseedr-java` | library | Loads official Java 26.3 server data through `chunker-data`, builds terrain-stage chunks through `chunker-worldgen`, extracts block and biome palettes, surface heightmaps and implements `VoxelSource` |
| `mcseedr-renderer` | library | Converts a `VoxelSource` into an indexed-free vertex mesh with face culling, crops columns when asked, projects and rasterizes meshes with a CPU z-buffer, and writes RGB PNG files |
| `mcseedr-cli` | `mcseedr` | Command line interface for registry queries, seed parsing, map lookups, terrain chunks, renders and data downloads; integration tests live in `crates/cli/tests` |
| `mcseedr-ui` | `mcseedr-ui` | Desktop app using `eframe`/`egui` 0.38.1 on the wgpu backend; displays a CPU-rasterized viewport texture and exposes world, camera and status controls |

## Data flow

### Registry and seed handling

`mcseedr-core` owns a single static list of version entries. Each entry records an id, edition, display label, backend, optional Cubiomes key, notes and a capability set with 14 aspects. JSON output and the Markdown matrix are generated from the same list, so the CLI and documentation stay aligned.

Seeds are parsed strictly. Decimal integers must fit a signed 64-bit value; out-of-range integers are rejected with a two's-complement suggestion, and `text:` forces Java `String.hashCode` hashing on UTF-16 code units. Text seeds are rejected for Bedrock because that backend does not exist yet.

### Cubiomes map path

```text
CLI arguments
  -> core seed/version/dimension parsing
  -> mcseedr-cubiomes generator with a Cubiomes version key and dimension flags
  -> shim calls into vendored C (biomes, finders, spawn, strongholds)
  -> text, JSON or biome-grid PNG output
```

The C shim hides Cubiomes structs from Rust and handles range and cache allocation details. The Rust wrapper exposes only supported operations. Commands such as `structures` report `biome-viable` or `ring-viable` statuses; they do not claim block confirmation.

### Java 26.3 chunk path

```text
official 26.3 server jar in the cache
  -> chunker-data vanilla pack and registries (blocks, biomes, noise settings, block environment)
  -> Java263Data::generator(seed, dimension)
  -> Java263Generator::generate(chunk_x, chunk_z)
       resolve 9 neighbour biome resolvers
       fill chunk biomes, status = Biomes
       TerrainGenerator::build_terrain with beardifier = None, status = Terrain
       copy block states into a per-chunk palette
       sample noise biomes into a 4x4x4 quart palette
       copy WorldSurfaceWg heightmap
  -> ChunkData implementing VoxelSource
```

The generator is deterministic for a seed and dimension. Overworld uses min y -64 and height 384; Nether and End use min y 0 and height 256. `ChunkData` stores only data produced by the chunker pipeline; no synthetic blocks are inserted.

### Meshing and rasterization

```text
ChunkData / any VoxelSource
  -> mesh_chunk or mesh_chunk_cropped (optional maximum y for Nether roof)
  -> per-block cube faces culled against opaque neighbours
  -> opaque vertices and translucent water vertices (alpha 176)
  -> OrbitCamera / Camera basis
  -> render_meshes: project, near-plane test, z-buffer opaque pass, back-to-front translucent pass, fog blend
  -> RenderResult (RGB buffer and triangle counts)
  -> write_png or egui ColorImage texture
```

Faces use directional shading. Water is kept in a separate translucent pass sorted by triangle centroid depth; lava is emitted as opaque geometry. Colors come from the registry map color when available, otherwise from a small material table or a deterministic hash. `mesh_chunk_cropped` wraps any source and hides blocks above a limit so the renderer and UI can look under the Nether roof.

### Desktop app

`mcseedr-ui` stores the loaded `Arc<Java263Data>`, an optional generated scene (meshes and timing metadata), the orbit camera state and one GPU texture. Panels are laid out with `egui::Panel::left`, `egui::Panel::right` and `egui::CentralPanel`.

Rendering is on demand. On first frame the app checks for the cached server jar; if present it loads the data and generates the default scene, otherwise it shows a notice and a button that downloads and generates. Generation and meshing run synchronously when requested. Camera drags schedule draft renders at 480x270; drag release, zoom, slider changes and resets schedule a 960x540 render. Each raster result is uploaded through `ColorImage` into a `TextureHandle` and painted into the central viewport.

## Design boundaries

- `mcseedr-core` has no renderer, Cubiomes or chunker dependency.
- `mcseedr-renderer` depends only on `mcseedr-core`; it can render any `VoxelSource`.
- `mcseedr-java` owns all Minecraft-data-specific parsing and never stores jars in the repository.
- Network downloads occur only through `Java263Data::open(..., allow_download = true)`, reached from `server-jar --allow-download`, `terrain`/`render --allow-download`, or the explicit load button in the app.
- Capability labels are explicit values: `Exact`, `Compatible`, `Approximate`, `Unsupported`. Map-only output is never described as full world generation.

## Known architectural limits

- Chunk meshing does not cull faces between adjacent chunks, producing duplicated boundary faces.
- The rasterizer uses CPU buffers and drops triangles that have a vertex behind the near plane instead of clipping them.
- Chunk generation and rendering block the UI thread; background workers and an incremental cache are future work.
- The UI presents a CPU-rasterized image through wgpu rather than rendering meshes with a GPU pipeline.
- No world saving, block interaction, textures, models or lighting are implemented.
