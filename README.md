# MCSEEDR

MCSEEDR is a Minecraft seed explorer and 3D terrain viewer for desktop. It combines map-only Java seed queries for versions supported by Cubiomes (Beta 1.7 through 1.21.4 Winter Drop) with a real Java 26.3 terrain-stage chunk generator driven by official Mojang server data, plus a desktop viewer built with Rust, egui and wgpu.

MCSEEDR is not affiliated with Mojang or Microsoft. No Minecraft server jars, worlds or textures are stored in this repository; runtime data lives in a cache outside the checkout.

## Current status

- 42 registered versions: 36 Java and 6 Bedrock.
- 28 Java versions from Beta 1.7 to 1.21.4 Winter Drop use the vendored Cubiomes library for biomes, structures, structure viability, slime chunks and approximate spawn. These entries are map-only: terrain, caves, features and block rendering are marked Unsupported.
- Java 26.3 uses `chunker-worldgen` and `chunker-data` 0.2.1 with the official 26.3 server data downloaded at runtime. Biomes are labelled Exact, Terrain, Heightmaps, Caves, Overworld, Nether and End are labelled Compatible, and structures, features, structure viability, slime chunks, spawn and block rendering are Unsupported.
- Java 1.21.5, 1.21.8, 1.21.10, 1.21.11, 26.1, 26.2 and 26.4 are registered as Unsupported pending a backend. Bedrock 1.16 through 1.21 are registered as Unsupported.
- The CLI, the Java 26.3 terrain adapter, the chunk mesher and the CPU 3D rasterizer are built and exercised against real 26.3 server data.
- The desktop app compiles and links in release mode. Its window could not be launched in the headless build environment because no display server or GPU surface was available, so runtime interaction in a real window is not yet verified.
- Offline by default: network access happens only through an explicit download command, button or `--allow-download` flag.

The complete capability matrix is in [docs/VERSION_SUPPORT.md](docs/VERSION_SUPPORT.md).

## Quick start

Requirements: Rust stable (the repository pins 1.100.1 in `rust-toolchain.toml`) and a C compiler for the Cubiomes shim. No Java runtime is needed.

```sh
cd MCSEEDR
cargo build --workspace --release
./target/release/mcseedr versions --edition java
```

On Windows the binaries are under `target\release\` with `.exe` suffixes.

### Map-only queries

```sh
./target/release/mcseedr seed --edition java "hello"
./target/release/mcseedr biome --version 1.18 --seed 262 0 0
./target/release/mcseedr biomes --version 1.20 --seed 12345 --x=-512 --z=-512 --width 128 --height 128 --scale 4 --cell-size 4 --png biomes.png
./target/release/mcseedr structures --version 1.20 --seed 12345 --kind village --radius 1500 --limit 5
./target/release/mcseedr structures --version 1.20 --seed 3055141959546 --kind stronghold --radius 0 --limit 3
./target/release/mcseedr spawn --version 1.20 --seed 3055141959546
./target/release/mcseedr slime --seed 12345 --radius 4 --limit 5
```

Biome and structure results are Cubiomes maps. Structure statuses are biome- or ring-viability checks, not block confirmation. Add `--json` to commands that support it for machine-readable output.

### Real Java 26.3 terrain

Download the official 26.3 server jar into the cache outside the repository, then generate and render a terrain-stage chunk:

```sh
./target/release/mcseedr server-jar --cache-dir /tmp/mcseedr-cache/data --allow-download
./target/release/mcseedr terrain --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2 --cache-dir /tmp/mcseedr-cache/data
./target/release/mcseedr render --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2 --chunk-radius 2 --width 1280 --height 720 --out terrain.png --cache-dir /tmp/mcseedr-cache/data
```

Use `MCSEEDR_CACHE_DIR` or `--cache-dir` to choose the cache location. `terrain` labels its output as terrain-stage only: structures, features, beardifier, lighting and world spawn are not applied. Nether renders hide blocks above y=100 by default so the roof does not block the camera; `--cut-y` overrides that.

### Desktop app

```sh
cargo run --release -p mcseedr-ui
```

The app uses `eframe` 0.38.1 with the wgpu backend. On first use, if the 26.3 server jar is already in the cache, it loads the data and generates the default scene (Java 26.3, seed 20261130, Overworld, chunk 9, 2, radius 2). Otherwise click **Load 26.3 data and generate** to download the official server jar into the cache. Choose a version, seed, dimension, center chunk and radius on the left, then generate. Drag in the viewport to orbit, scroll to zoom, and double-click or press **Reset camera** to restore the view. The right panel shows scene and render timings.

The viewport image is produced by the CPU rasterizer and presented as a texture through the wgpu egui backend. A direct GPU mesh pipeline is not implemented yet. Only Java 26.3 has a 3D backend in this build; other versions are listed so their capability status is visible, with map-only use directed to the CLI.

## Repository layout

```text
MCSEEDR/
  crates/
    core/       versions, editions, seeds, biomes, structures, coordinates, voxel trait, cache paths
    cubiomes/   safe Rust wrapper over the vendored Cubiomes C library
    java/       Java 26.3 server-data loader and terrain-stage chunk adapter
    renderer/   chunk mesher, orbit camera, CPU z-buffer rasterizer, PNG writer
    cli/        `mcseedr` command line tool and CLI integration tests
    ui/         `mcseedr-ui` desktop application
  native/cubiomes/  vendored Cubiomes sources, license and the MCSEEDR C shim
  tests/fixtures/   JSON fixtures used by CLI integration tests
  tools/            verification helper scripts
  docs/             architecture, accuracy, version support, research, development and ADR notes
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Accuracy and verification](docs/ACCURACY.md)
- [Version support](docs/VERSION_SUPPORT.md)
- [Research notes](docs/RESEARCH.md)
- [Development](docs/DEVELOPMENT.md)
- [ADR 0001: technology stack](docs/adr/0001-stack.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

## Known limitations

- Java 26.3 output is the terrain stage only. Structures, features (including trees and vegetation), the beardifier, lighting, block entities, entities and world spawn are absent.
- Block colors are temporary map/fallback colors from the registry, not Minecraft textures. Non-full-cube blocks such as plants and fences are not meshed. Water uses a simple translucent pass; lava is opaque.
- The mesher works chunk by chunk and does not cull faces across chunk boundaries, so boundary faces are duplicated. Triangles with a vertex behind the near plane are dropped rather than clipped.
- The GUI runs chunk generation and rasterization synchronously on the UI thread.
- No block-for-block comparison against a running vanilla 26.3 client or server has been performed by this project. The Exact biome label for 26.3 comes from upstream chunker-worldgen tests; no Java runtime was available in the build environment to rerun a JVM oracle.
- Cubiomes stops at 1.21.4 Winter Drop in the vendored snapshot. Newer versions and Bedrock have no backend yet.

## License

MCSEEDR is released under the MIT License; see [LICENSE](LICENSE). Third-party components and their licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
