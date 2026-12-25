# Architecture

MCSEEDR turns a seed and a version into a picture in four steps: it reads the game files, generates chunks, turns them into triangles and draws them. This page shows where each step lives.

## Crates

| Crate | Job |
| --- | --- |
| `crates/core` | Types that everything shares: seeds, versions, biomes, structures, voxel and mob data. No dependencies apart from serde. |
| `crates/java` | Reads the game jars, generates worlds, lets fluids flow, builds far terrain, runs the game's model code, keeps the chunk cache. |
| `crates/cubiomes` | Safe wrapper around the C library in `native/cubiomes`: biome maps and structure positions for old Java and for Bedrock. |
| `crates/renderer` | Meshes, GPU renderer, sky, water, shadows and a small software rasteriser for the command line. |
| `crates/export` | Downloads from Mojang, PNG maps, structure lists, update check. |
| `crates/ui` | The desktop app, built with egui. |
| `crates/cli` | The `mcseedr` command. |

`vendor/chunker-data` and `vendor/chunker-worldgen` are copies of the chunker crates 0.3.3 with support for 19 older versions added. `native/dxc` holds the shader compiler that ships with the Windows build.

## Reading the game

Nothing from Minecraft is part of this repository. The app downloads the client and server jar of a version from Mojang and checks them against Mojang's checksums.

- **Server jar:** world settings, noise, biomes, structures, templates, loot tables and tags. The generator reads the JSON and NBT files as they are.
- **Client jar:** block states, block models, textures, colour maps, sky colours, language files. `crates/java/src/textures` bakes them into one 4096 x 4096 atlas with mip levels.
- **Client jar, code:** mobs, chests, signs, banners and the like have no model files, the game builds them in code. `crates/java/src/jvm` is a small Java interpreter that runs exactly that code, and `crates/java/src/zoo` records what it draws. [MOBS.md](MOBS.md) has the details.

The jars of 1.21.11 and older are obfuscated. `crates/java/src/jvm/names.txt` maps the few hundred names the reader needs for each version.

## Generating a world

`crates/java/src/lib.rs` drives the generator in tiles of 2 x 2 chunks. A tile gets a ring of neighbour chunks so that trees, structures and caves cross its borders correctly:

1. Structure starts and references
2. Biomes, noise terrain, aquifers, ore veins
3. Surface and carvers
4. Structures and features, row by row
5. Fluids: `fluids.rs` lets springs, aquifers and lava run with the game's rules
6. Block entities, mobs, particles sources and light data for the renderer

Finished chunks go to a disk cache, packed with lz4 and limited to 2 GB. `CHUNK_CACHE_REVISION` in `disk_cache.rs` must grow whenever the output of the generator changes.

**Far terrain** (`far.rs`) covers everything beyond the loaded chunks, up to 32 km. It samples the same noise and surface rules at growing steps and adds tree tops that were grown with the biome's real trees, so the horizon shows the landscape of the seed.

**Old Java versions and Bedrock** have no generator here. For them the Cubiomes library supplies biomes, structure positions and slime chunks.

## Drawing

Meshes are built on worker threads: faces between solid blocks are dropped, light and ambient occlusion are baked per corner, and the faces of a chunk are sorted by direction so that the renderer can skip those that point away. Shaders are in `crates/renderer/src/shaders`.

One frame consists of these passes:

| Pass | What happens |
| --- | --- |
| Shadows | Four cascades around the camera |
| Reflection | The world mirrored at the water surface |
| Terrain | Chunks, far terrain, mobs, sky, stars, clouds |
| Soft light | Ambient occlusion from the depth buffer |
| See-through | Water, ice, glass, rain, particles |
| Finish | Glow, light shafts, tone mapping, output |

The renderer uses wgpu, which means Direct3D 12 on Windows and Vulkan on Linux. Shaders have to compile with both DXC and the older FXC compiler.

## The app

`crates/ui/src/main.rs` runs one frame: collect finished work, handle keys, draw the world or the map, draw the interface on top. Nothing slow happens on that thread:

- `stream.rs` and `pool.rs` keep a pool of workers busy with the chunks nearest to the camera. A newer task replaces an outdated one.
- Mob animations are recorded on their own thread.
- GPU pipelines are compiled in the background while the first chunks load.

`shell.rs` holds the bars, tools and keys, `commands.rs` the search field behind Ctrl+K, `studio.rs` and `gallery.rs` the mob and player views, `theme.rs` colours and spacing, `widgets.rs` the shared controls.

## Tools

| File | Use |
| --- | --- |
| `build.bat` | Fresh build and zip for Windows |
| `tools/tour.py` | Starts the app, visits a list of views, saves a picture and the timings of each |
| `tools/names.py`, `tools/fetch_mappings.py` | Rebuild the name table for obfuscated versions |
| `tools/block_tables.py` | Asks the block classes of a version for their facts and writes the tables in `vendor/chunker-data`, needs a JDK |
| `tools/check-docs.py` | Checks links, pictures and the version table of the documentation |
| `tools/compare_official_chunks.py` | Compares generated chunks with region files of an official server |
| `tools/make_branding.py` | Draws every logo, icon and banner in `assets/branding`, `--check` compares them with the drawings |
