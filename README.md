# MCSEEDR

<p align="center">
  <img src="docs/logo.png" alt="MCSEEDR grass cube logo" width="160">
</p>

<h3 align="center">Minecraft seeds, seen in 3D.</h3>
<p align="center">A desktop seed explorer and live world viewer for real Java terrain, structures, biomes and mobs.</p>

<p align="center">
  <a href="README_TECH.md">Technical guide</a> ·
  <a href="docs/ACCURACY.md">Accuracy</a> ·
  <a href="docs/VERSION_SUPPORT.md">Version support</a> ·
  <a href="docs/ENTITY_GALLERY.md">Entity gallery</a>
</p>

---

![MCSEEDR desktop viewer on seed dasboot](docs/screenshot-viewer.png)

MCSEEDR is a Rust desktop app built with egui and wgpu. It reads official Mojang server and client jars at runtime, so terrain, textures, models, structures and biomes match the version you load. No jars, worlds, textures or other game assets are stored in this repository.

## Feature tour

| Area | What you get |
|---|---|
| **Live 3D world view** | Stream real Java chunks in perspective, orbit or fly/walk, switch to an optional isometric orthographic camera, cut the world at any Y level, and watch near chunks plus a textured far LOD ring. The toggleable chunk load-in animation eases new chunks up with a near highlight and fades far and leaving chunks gently. |
| **Biomes and structures** | Find villages, mansions, trial chambers, ancient cities, ruined portals and more from the loaded jar's own structure data; search, sort, jump and verify. Biome names, colours, climate, rain and snow, sky, fog and biome map tints come from the loaded jar. |
| **Mobs** | 98 common mob kinds with client-jar textures and per-version box geometry extracted from 22 client jars (1.18.2 to 26.4) by `tools/extract_models.py`; 26.3 and 26.4 resolve all 98 kinds. Animation poses and a few overlays still use labelled approximations. |
| **Lighting and textures** | Nearest-neighbour pixel art, jar biome grass/foliage/dry-foliage/water tints with 5x5 across-border blending, animated `.mcmeta` textures, 15-level sky/block light flood fill, ambient occlusion, day/night shading and a moving cloud sky layer. |
| **Compare** | Search two seeds side by side, swap them, jump to the best match and export the table. |
| **Saved seeds and cache** | Save seeds with version, dimension and camera position; export/import JSON; batch export maps and structure lists; bounded per-version chunk cache. |
| **CLI and exports** | One `mcseedr` binary for terrain dumps, biome maps, structure search, slime chunks, entity gallery and PNG export. |
| **Themes** | Default Navy plus Minecraft, The End and Nether; every panel, dialog and control follows the selected theme and the choice is saved in `ui-settings.json` and restored on launch. |
| **Honest labels** | Every version declares Exact, Compatible, Approximate or Unsupported. Missing data returns nothing or an error, never fake blocks. |

## Screenshots

| | |
|---|---|
| ![Entity gallery](docs/entity-gallery.png) | ![GPU entity translucency check](docs/gpu-entity-translucency.png) |
| **Entity gallery** — every mob kind and variant checked offscreen | **GPU translucency** — slime, phantom and ghast checked pixel by pixel |

Narrative details of the Round 31 desert village check are in [docs/ACCURACY.md](docs/ACCURACY.md).

## Run MCSEEDR

**Requirements:** Rust stable, a C compiler for Cubiomes, and a desktop GPU supported by wgpu. Java is not needed to run the app; the model extraction tool uses `javap` only when you regenerate extracted data.

```sh
cargo build --workspace --release
cargo run --release -p mcseedr-ui
```

On Windows, start `target\release\mcseedr-ui.exe` directly. Pick a version, press **Load**, and the viewer streams seed `dasboot` around 0,0. If the server jar is not cached, press Load again to download it.

### Controls

- **Orbit:** drag to orbit, right-drag or Shift-drag to pan, wheel to zoom, double-click to reset.
- **Fly (F):** look with the mouse; W A S D move; Space up; Ctrl down; Shift boost; wheel changes speed.
- **Walk (G):** W A S D, Space jump, Shift sprint, with gravity and collision.
- **Shortcuts:** F1 help, F2 screenshot, F3 frame rate overlay, Esc closes dialogs.

The top bar holds edition, version, seed actions, dimension tabs and capability chips. The left rail opens World, Biomes, Structures, Find, Compare, Waypoints, Display, Go to, Export and Help. Menu holds Share coordinates, About and Keys.

## Version support

MCSEEDR lists **49 versions: 43 Java and 6 Bedrock.** The full generated matrix is in [docs/VERSION_SUPPORT.md](docs/VERSION_SUPPORT.md).

| Group | Count | What you get |
|---|---:|---|
| Classic Java, Beta 1.7 to 1.19.2 (excluding 1.18.2, 1.19 and 1.19.3) | 22 | Cubiomes biomes, structure finder, slime chunks, approximate spawn and relief maps |
| Modern Java, 1.18.2 to 26.4 | 21 | Real terrain, caves, structures, features, lighting, spawn, entities and block rendering |
| Bedrock 1.18 to 1.21 | 4 | Overworld biome maps and fixed slime chunks |
| Bedrock 1.16 and 1.17 | 2 | Unsupported: returns no fake terrain |

Entity model extraction from jars works for **22 versions from 1.18.2 to 26.4** (98 of 98 kinds on 26.3 and 26.4, 93 on 1.20.6 and 83 on 1.18.2). Cached pre-26 client jars use obfuscated class names and mappings, so extraction resolves them through the cached mapping files.

## CLI basics

```sh
mcseedr -seed dasboot
mcseedr -seed dasboot -chunksize 32 -pos 0,0 -out map.png
mcseedr terrain --version 1.21.1 --seed dasboot --chunk-x -47 --chunk-z 312
mcseedr biomes --edition bedrock --version 1.20 --seed dasboot --x=-512 --z=-512 --width 128 --height 128 --scale 4 --png bedrock.png
mcseedr structures --version 1.20 --seed 12345 --kind village --radius 1500 --limit 5
mcseedr slime --version 26.3 --seed 12345 --radius 4 --limit 5
mcseedr textures --version 1.21.3 --out atlas.png
mcseedr entities --version 26.3 --out gallery.png
mcseedr versions --edition java --matrix
```

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python tools/check-docs.py
cargo build --workspace --release
```

Regenerate jar-extracted entity data from an unobfuscated client jar:

```sh
python tools/extract_models.py --jar "%LOCALAPPDATA%/MCSEEDR/jars/26.3/client-26.3.jar" --out dist/models.json --rust-out crates/renderer/src/extracted_versions.rs
```

Build the standalone Windows x64 zip:

```sh
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/package-windows.ps1 -SkipBuild
```

The zip is written to `dist/MCSEEDR-0.1.0-windows-x64.zip`. It contains the viewer, CLI, README, notices and license; no game jars, assets or worlds.

## Documentation

- **[README_TECH.md](README_TECH.md)** — architecture, internals, accuracy, tests and packaging
- [Version support](docs/VERSION_SUPPORT.md)
- [Accuracy and verification](docs/ACCURACY.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Development](docs/DEVELOPMENT.md)
- [Bedrock support](docs/BEDROCK.md)
- [Research notes](docs/RESEARCH.md)
- [Entity gallery](docs/ENTITY_GALLERY.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)
- [License](LICENSE)

## Credits

Creator **Patrick Jr.**

Third-party credits: Cubiomes by Extreme4all and contributors, chunker-worldgen and chunker-data, Rust, egui and eframe, wgpu, bytemuck, serde_json, ureq, zip, sha1 and png. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

MCSEEDR is released under the MIT License. See [LICENSE](LICENSE). MCSEEDR is not affiliated with Mojang or Microsoft.
