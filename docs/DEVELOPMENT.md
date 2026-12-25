# Development

## Toolchain and prerequisites

- Rust stable pinned to 1.100.1 by `rust-toolchain.toml`, with `clippy` and `rustfmt` components. Edition 2024 and workspace resolver 3 are used.
- A C compiler (`cc`) is required to build the vendored Cubiomes C sources through `cc`.
- Building the desktop app uses `eframe` 0.38.1 with `wgpu`, `default_fonts` and `x11` features. Linux builds use winit's X11 path; Wayland is not enabled in this configuration. X11 development headers were not needed in the build container, but a graphical session is needed to open the window.
- No Java runtime is required to build or run MCSEEDR. A JVM would be useful for independently rerunning upstream `chunker-worldgen` oracle tests.

## Common commands

```sh
cargo build --workspace --release
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
python tools/check-docs.py
```

Build a release zip on Windows from an empty `target` folder:

```bat
build.bat
```

`build.bat` deletes `target`, runs `tools/package-windows.ps1` and leaves the zip in `dist`. Pass `/nopause` to skip the final key press.

Run the CLI directly:

```sh
./target/release/mcseedr --help
./target/release/mcseedr versions --edition java --matrix
./target/release/mcseedr biome --version 1.19.2 --seed 262 0 0
```

Run the desktop app:

```sh
cargo run --release -p mcseedr-ui
```

## Cache and server data

`mcseedr-core` resolves the cache directory in this order:

1. `MCSEEDR_CACHE_DIR` if set and non-empty.
2. Windows: `%LOCALAPPDATA%\MCSEEDR\cache`.
3. macOS: `$HOME/Library/Caches/MCSEEDR`.
4. Linux/other: `$XDG_CACHE_HOME/mcseedr`, then `$HOME/.cache/mcseedr`.
5. Fallback: `cache`.

The 26.3 server jar is expected at `<cache>/26.3/server-26.3.jar`. Download it explicitly:

```sh
./target/release/mcseedr server-jar --cache-dir /tmp/mcseedr-cache/data --allow-download
```

Override the cache for `terrain`, `render` and `server-jar` with `--cache-dir`, or set `MCSEEDR_CACHE_DIR`. The app reads the same environment variable through `default_cache_dir()`.

Chunk and structure results use `<cache>/chunk-cache` by default: bounded to 512 MiB, keyed by version, seed, dimension and jar fingerprint, and safe to clear without touching saved seeds, waypoints or jars. Inspect or maintain it with `./target/release/mcseedr cache --action stats|trim|clear [--cache-dir <dir>] [--max-bytes <n>] [--json]` or the Clear and Trim buttons in the World panel.

Never commit server jars, extracted server data, generated worlds, caches, test renders or proprietary Minecraft assets. `.gitignore` covers `/target`, `/cache`, `/worlds`, `/server-jars`, `/vanilla`, `/output`, `*.jar`, `*.mca` and temporary PNG files.

## Real 26.3 verification

`tools/verify-26.3.sh` runs the real-data checks in an external cache:

```sh
tools/verify-26.3.sh
```

The script builds the release CLI, downloads the official 26.3 server jar into the cache, runs terrain summaries for all three dimensions, renders an Overworld image, and runs the Java 26.3 real-data test with `MCSEEDR_CACHE_DIR` pointing at that cache. The cache path defaults to `/tmp/mcseedr-cache/mcseedr-data` and can be changed by setting `CACHE_DIR` or `MCSEEDR_CACHE_DIR`.

The `mcseedr-java` real-data test skips with a message when `<cache>/26.3/server-26.3.jar` is missing. It runs automatically when `MCSEEDR_CACHE_DIR` points at a populated cache.

## Tests

- `crates/core`: seed parsing and Java hashing, version registry and matrix tests, coordinate, structure and cache path tests.
- `crates/cubiomes`: FFI wrapper checks for biomes, structures, spawn, strongholds and slime chunks, including upstream example fixtures.
- `crates/java`: palette and colour helpers, runtime texture loading, colormap and `.png.mcmeta` animation parsing, biome tint rules, real chunk tints, disk chunk and structure cache round trips, validation and trim bounds, and gated real 26.3 and 26.4 tests.
- `crates/export`: textured top-down export tests for fallback alignment, biome tint multiplication and grass differences, water blending, dead-bush overlay, auto scale, tile-size choice and file-name sanitising.
- `crates/renderer`: meshing, cropping, camera, projection, rasterization and PNG tests.
- `crates/cli/tests/cli.rs`: CLI integration tests using `CARGO_BIN_EXE_mcseedr` and fixtures under `tests/fixtures`. Covers registry honesty, biome vectors, structure vectors, seed overflow handling and refusal to download without permission.
- `crates/ui`: unit tests for saved seeds, export/import, structure CSV and JSON helpers, compare summary, version list, Go to history, walk/fly collision, Bedrock slime overlay and saved seed paths; release autoplay provides GPU and interaction checks.

## Code and commit conventions

- Do not add comments of any kind to code, including line comments, block comments, doc comments, TODOs, commented-out code or section headers.
- Make local commits only; do not push, publish releases or upload artifacts unless explicitly asked.
- Keep generated or downloaded data out of the repository.
- Update `VERSION_SUPPORT.md` with `mcseedr versions --edition java --matrix` and `mcseedr versions --edition bedrock --matrix` after changing the registry.

## Manual smoke checklist

```sh
cargo test --workspace
./target/release/mcseedr versions --edition java
./target/release/mcseedr biome --version 1.19.2 --seed 262 0 0
./target/release/mcseedr structures --version 1.20 --seed 12345 --kind village --radius 1500 --limit 5
./target/release/mcseedr biomes --version 1.19.2 --seed 12345 --x=-512 --z=-512 --width 64 --height 64 --scale 4 --cell-size 4 --png /tmp/biomes.png
MCSEEDR_CACHE_DIR=/tmp/mcseedr-cache/mcseedr-data ./target/release/mcseedr terrain --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2
MCSEEDR_CACHE_DIR=/tmp/mcseedr-cache/mcseedr-data ./target/release/mcseedr render --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2 --chunk-radius 2 --out /tmp/terrain.png
./target/release/mcseedr -seed dasboot -chunksize 4 -pos 0,0 -out /tmp/mcseedr-small.png
./target/release/mcseedr -seed dasboot -ver all -chunksize 4 -pos 0,0 -out /tmp/mcseedr-all
```

## Roadmap

1. Add background generation and rendering workers so the desktop UI stays responsive, plus a scene cache for camera-only changes.
2. Extend the direct GPU pipeline with more vanilla block models and richer data-driven entity models; textures, models, lighting, animated sprites and biome tinting are in place.
3. Extend the 26.3 pipeline with full entity models and behaviours, and add real block-terrain backends for newer Java versions or generic jar interpretation, with accuracy labels updated only as each stage is verified.
4. Run upstream chunker-worldgen oracle tests in CI with a JVM and add vanilla block parity checks.
5. Add newer Java versions and a Bedrock backend only when real data and honest capability labels are available.
6. Add cross-chunk face culling, near-plane clipping and better translucent sorting.
