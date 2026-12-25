<div align="center">
  <img src="docs/logo.png" alt="MCSEEDR logo: isometric grass block with a sprout" width="112">
  <h1>MCSEEDR</h1>
  <p><strong>Minecraft seeds, seen in 3D.</strong></p>
  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043?style=for-the-badge" alt="License: MIT" height="28"></a>
    <a href="Cargo.toml"><img src="https://img.shields.io/badge/Version-0.1.0-2F81F7?style=for-the-badge" alt="Version 0.1.0" height="28"></a>
    <a href="docs/DEVELOPMENT.md"><img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D4?style=for-the-badge" alt="Prebuilt package: Windows x64" height="28"></a>
  </p>
  <p>
    <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/Rust-1.100.1-DEA584?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Rust 1.100.1" height="28"></a>
    <a href="docs/VERSION_SUPPORT.md"><img src="https://img.shields.io/badge/Java-43%20versions-EA2D2E?style=for-the-badge" alt="Java Edition: 43 version entries" height="28"></a>
    <a href="docs/VERSION_SUPPORT.md"><img src="https://img.shields.io/badge/Bedrock-6%20entries-8957E5?style=for-the-badge" alt="Bedrock Edition: 6 version entries" height="28"></a>
    <a href="docs/ENTITY_GALLERY.md"><img src="https://img.shields.io/badge/Entities-110%20kinds-3FB950?style=for-the-badge" alt="Entity kinds: 110 kinds defined for Java 26.3" height="28"></a>
  </p>
</div>

MCSEEDR is a desktop Minecraft seed explorer. It generates real Java worlds from the official server jar files and renders them in 3D, aiming for 1:1 terrain. You do not need Minecraft or a Java runtime to use it.

![MCSEEDR showing a badlands high vista at seed dasboot in Java 26.3](docs/ui-after-1600x900.png)

<p align="center"><em>Badlands high vista, Java 26.3, seed <code>dasboot</code>. Real generated terrain at the default view distance of 8.</em></p>

## Features

- **Seed search**: type a number or text seed, pick an edition and version, and press **Load**.
- **Real Java terrain**: 21 Java versions from 1.18.2 to 26.4 generate blocks, biomes, structures and features from official jar data.
- **Three dimensions**: Overworld, Nether and End tabs for the selected version.
- **Older Java and Bedrock maps**: 22 Cubiomes Java entries and Bedrock 1.18 to 1.21 give biome maps, structure finder positions and slime chunks.
- **Structures finder**: search around the view or the origin, sort results, jump to them, save waypoints and export CSV or JSON.
- **Seed compare**: search two Java seeds side by side for the same structure.
- **3D viewer**: orbit, fly, walk and isometric cameras, with day/night, weather and full block lighting.
- **Entities**: 110 entity kinds and 242 variants, using client jar textures where available.
- **Player skin viewer**: open the **Player** panel to load a 64x64 or 64x32 skin or cape PNG, or look up a Minecraft username through Mojang, then orbit, zoom, pan, pose and export transparent PNGs at 1024x1024 or window size.
- **Saved seeds and PNG export**: reopen saved seeds, save the view with **F2**, export top-down maps, or batch export every saved Java seed.
- **Fast reloads**: generated chunks are cached on disk, so a warm region loads much faster.
- **Command line**: `mcseedr` exposes terrain, structures, biomes, slime chunks, atlases, entity sheets and PNG export without the window.

## Supported versions

| Edition | Entries | Real block terrain | Maps and finders |
| --- | ---: | --- | --- |
| Java | 21 | 1.18.2 to 26.4, from official server jars | Biomes, structures, features, spawn and slime chunks |
| Java | 22 | None | Biome maps, structure finders, slime chunks and spawn estimates from Beta 1.7 to 1.17.1, plus 1.19.2 |
| Bedrock | 4 | None | Overworld biome maps and fixed slime chunk patterns for 1.18 to 1.21 |
| Bedrock | 2 | None | 1.16 and 1.17 are Unsupported |

The full generated matrix is in [docs/VERSION_SUPPORT.md](docs/VERSION_SUPPORT.md).

## Quick start

You need Rust via `rustup` and a C compiler (MSVC Build Tools on Windows, `cc` on Linux). The first build compiles the vendored Cubiomes C sources.

```sh
git clone https://github.com/PatrickJnr/MCSEEDR.git
cd MCSEEDR
cargo build --workspace --release
```

Start the viewer on Windows:

```powershell
.\target\release\mcseedr-ui.exe
```

On Linux run `./target/release/mcseedr-ui`. `cargo run --release -p mcseedr-ui` also works. The CLI is `.\target\release\mcseedr.exe --help` on Windows and `./target/release/mcseedr --help` on Linux.

To load a seed:

1. Keep **Java** and **26.3** (the default), or pick another version.
2. Type a seed in the top bar and press **Load** or Enter.
3. The first load downloads the official 26.3 server jar into `%LOCALAPPDATA%\MCSEEDR` if it is missing. Later loads use the cache.
4. Use the **Overworld**, **Nether** and **End** tabs, open **Structures** or **Find**, or press **F1** for the key list.

Run `build.bat` to build a Windows x64 zip in `dist` from a clean `target` folder. After a release build, `powershell -NoProfile -ExecutionPolicy Bypass -File tools/package-windows.ps1 -SkipBuild` packs the existing binaries. There is no public release yet.

## Controls and data

Left-drag orbits, the wheel zooms, **F** and **G** switch Orbit, Fly and Walk, **O** toggles the isometric view, and **F1** lists every key. The **Player** panel uses the same drag, right-drag pan and wheel zoom controls for the player model. Settings, saved seeds and cached jars live under `%LOCALAPPDATA%\MCSEEDR`; downloaded player skins are cached there too and are never bundled. Exports and screenshots go to `%USERPROFILE%\Pictures\MCSEEDR`.

## Honest limits

- Real block terrain exists only for the 21 Java versions from 1.18.2 to 26.4. Other Java entries give biome maps, finder positions and slime chunks, not blocks. Bedrock gives Overworld biome maps and fixed slime chunk patterns only.
- Terrain, structures, features and block rendering are labelled **Compatible**, not proven 1:1 for every block. Biomes on the terrain path are **Exact**. Cubiomes structure positions are finder estimates, not block-confirmed. Methods and residuals are in [docs/ACCURACY.md](docs/ACCURACY.md).
- Entity models come from extracted client jar tables (143 models and 1,459 boxes for 26.3), with hand-built fallbacks, shaped stand-ins and procedural animation limits listed in [README_TECH.md](README_TECH.md). Textures load from your own jars; none are bundled.
- Packaged builds target Windows 10 or 11 x64 with a `wgpu` GPU driver. Linux source builds need X11. macOS is not verified.

Full details, measurements and round history are in [README_TECH.md](README_TECH.md) and [docs/AUDIT.md](docs/AUDIT.md).

## Links

[README_TECH.md](README_TECH.md) · [docs/BRANDING.md](docs/BRANDING.md) · [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) · [docs/AUDIT.md](docs/AUDIT.md) · [LICENSE](LICENSE)

Created by Patrick Jr. Minecraft is a trademark of Mojang Synergies AB / Microsoft. MCSEEDR is not affiliated with Mojang or Microsoft.
