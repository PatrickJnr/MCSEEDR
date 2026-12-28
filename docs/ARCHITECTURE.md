# Architecture

MCSEEDR turns a seed and a version into a picture in four steps: it reads the game files, generates chunks, turns them into triangles and draws them. This page shows where each step lives.

## Crates

| Crate | Job |
| --- | --- |
| `crates/core` | Types that everything shares: seeds, links, versions, biomes, structures, voxel and mob data. Depends on serde and thiserror only. |
| `crates/java` | Reads the game jars, generates worlds, lets fluids flow, builds far terrain, runs the game's model code, keeps the chunk cache. |
| `crates/cubiomes` | Safe wrapper around the C library in `native/cubiomes`: biome maps and structure positions for old Java and for Bedrock. |
| `crates/renderer` | Meshes, GPU renderer, sky, water, shadows and a small software rasteriser for the command line. |
| `crates/export` | Downloads from Mojang, PNG maps, structure lists. |
| `crates/saves` | Reads the saves of Minecraft: seed, version, spawn, world type, chunks and places. Finds the worlds on this computer. Never writes. |
| `crates/ui` | The desktop app, built with egui. |
| `crates/cli` | The `mcseedr` command. |
| `crates/setup` | The window of the Windows setup. |

`vendor/chunker-data` and `vendor/chunker-worldgen` are copies of the chunker crates 0.3.3 with support for 20 older versions added. `native/dxc` holds the shader compiler that ships with the Windows build.

## Reading the game

The app downloads the client and server jar of a version from Mojang and checks them against Mojang's checksums. Apart from the few tables named in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md#minecraft), nothing from Minecraft is part of this repository.

- **Server jar:** world settings, noise, biomes, structures, templates, loot tables and tags. The generator reads the JSON and NBT files as they are.
- **Client jar:** block states, block models, textures, colour maps, sky colours, language files. `crates/java/src/textures` bakes them into one 4096 x 4096 atlas with mip levels.
- **Client jar, code:** mobs, chests, signs, banners and the like have no model files, the game builds them in code. `crates/java/src/jvm` is a small Java interpreter that runs exactly that code, and `crates/java/src/zoo` records what it draws. [MOBS.md](MOBS.md) has the details.

The jars of 1.21.11 and older are obfuscated. `crates/java/src/jvm/names.txt` maps the few hundred names the reader needs for each version.

Snapshots use the generator of a release with the data of their own jar. `crates/java/src/snapshot.rs` compares the checksums of their generator classes with `generator-classes.txt`, and if the class with the biome layout differs, the interpreter runs it to read the layout. Data the generator cannot read is left out and listed instead of stopping the world, but only for snapshots.

## Generating a world

`crates/java/src/lib.rs` drives the generator in tiles of 2 x 2 chunks. A tile gets a ring of neighbour chunks so that trees, structures and caves cross its borders correctly:

1. Structure starts and references
2. Biomes, noise terrain, aquifers, ore veins
3. Surface and carvers
4. Structures and features, row by row
5. Loading: `loading.rs` and `fluids.rs` do what the game does when a player comes near. Blocks take the shape their neighbours give them, then water, lava, falling blocks and bubble columns move until everything rests
6. Block entities and mobs for the renderer

Finished chunks go to a disk cache, packed with lz4 and limited to 2 GB. `CHUNK_CACHE_REVISION` in `disk_cache.rs` must grow whenever the output of the generator changes.

A stream can be longer than the ring of neighbours is wide. A tile therefore ends its streams 15 blocks from where they start and remembers these places. In the app `streams.rs` lets them run on as soon as the chunks around them are there, and the chunks they reach are drawn again. This part is not stored, because it depends on the chunks that are loaded.

**Far terrain** (`far.rs`) covers everything beyond the loaded chunks, 16 km by default and up to 32 km. It is a set of square tiles of 32 x 32 columns. A column stands for 1 block next to the loaded chunks, and for 2, 4, 8 and up to 256 blocks farther out: a tile is split as long as it is closer than 128 times its step.

| Distance | Step | Ground | Trees | Buildings |
| --- | --- | --- | --- | --- |
| up to 256 blocks | 1 | Real surface chunks (`crust.rs`), meshed like loaded chunks | Part of the chunks | Part of the chunks |
| up to 512 blocks | 2 | Real surface chunks, one column every 2 blocks | The game's own trees with the seed of the world (`growth.rs`) | Real pieces as plain blocks |
| up to 1 km | 4 | Noise and surface rules of the game, levelled around buildings as in the game | The game's own trees with the seed of the world (`growth.rs`) | Real pieces as plain blocks |
| up to 4 km | 8 and 16 | The same rules, sampled once per column | A patch of the biome's real trees, repeated | Real pieces in blocks of 2 and 4 |
| up to 32 km | 32 to 256 | The same rules, sampled once per column | A patch of the biome's real trees, repeated | None |

A surface chunk runs the terrain steps of the game only near the surface, which is cheaper than a whole chunk. The chunks are cached, because neighbouring tiles share them. Land that already exists as a whole chunk is taken from there, and biomes are shared both ways. `crust.rs` fills everything that no daylight reaches with stone, so that the mesher drops it.

When tiles change, `gpu/swap.rs` fades the old ones into the new ones. Every pixel shows exactly one of the two during that time, so no holes appear. A tile only turns coarser a little farther out than it turned finer, which keeps it from flipping back and forth. Block-exact land stays until the chunks that take its place are meshed. Land that is already drawn never falls back to a coarser tile because a neighbour is missing: the gap at the far edge stays open, and its tile goes to the front of the queue. After a jump there is no land yet, so coarser tiles stand in first. Close to the camera they have cells of 8 blocks, farther out larger ones, and never cells so large for their distance that the land turns into slabs.

In the End, columns of up to 8 blocks use the grid of the game itself, so the far ground is the real one for about 2 km. The game's own features add the rest:

| In the End | Shown up to |
| --- | --- |
| Chorus plants | 1 km |
| Small islands | 2 km |
| End cities and ships | 4 km |
| Obsidian pillars of the main island | 8 km |

In the Nether a column has several storeys, so a tile holds one sheet of tops and undersides for each of them. The carving masks of the game cut the caves into the rock. Lava fills everything below its sea level and lights the rock for the 14 blocks above. Fungi, basalt columns, deltas, glowstone and buildings are boxes in this space. The far Nether ends after 768 blocks, where the haze has long hidden it.

`building.rs` places the pieces of a structure on the far ground, closes everything that cannot be seen from outside and keeps the faces of what is left. Buildings that lie mostly below the ground or the sea are not drawn there: ancient cities, strongholds, mineshafts, trial chambers, trail ruins, buried treasure, ocean ruins and nether fossils. The map uses the same tiles. In the 3D view, pins name the structures within 640 blocks, also where no chunks are loaded.

**Old Java versions and Bedrock** have no generator here. For them the Cubiomes library supplies biomes, structure positions and slime chunks.

## Opening a save

`crates/saves` turns the folder of a world into a `World`: name, seed, version, spawn, world type, mods and data packs. [VERSION_SUPPORT.md](VERSION_SUPPORT.md#opening-saves) shows where each version keeps its seed. The world folder is somebody's work, so the rules are strict:

- **Read only.** The crate has no call that writes, renames, locks or starts a program, and a test searches its source for them. Files are opened so that Minecraft can go on writing. Tests compare the checksum and the time of every file before and after.
- **Limits.** A file may have 16 MB, and 64 MB unpacked. The NBT reader in `nbt.rs` keeps only the tags it is asked for and skips the rest without storing it, whatever lengths the file claims.
- **Nothing is trusted.** Names lose control characters and formatting codes and are cut to 120 characters. The name of a data pack is used as a path only if it is a plain file name.
- **The backup is the second choice.** `level.dat_old` is read when `level.dat` is missing or damaged, never when another program holds it, and the summary says so.

`scan.rs` knows the folders of the launchers and looks at fixed depths in them. Folders that the user adds are searched five levels deep. Links to other folders are not followed there, and a search ends after 2,000 worlds or 100,000 entries.

`region.rs` reads the region files (`.mca`): packed with gzip, zlib or lz4 or not at all, and chunks in files of their own (`.mcc`). A damaged chunk is left out and does not stop the others. `places.rs` searches chunks, entities, points of interest and players for signs, named things, beds, portals and groups of things that only players place, on several threads and with fixed limits.

`crates/java/src/saved.rs` turns a saved chunk, from Java 1.13 on, into the same `ChunkData` as the generator, so the renderer sees no difference. Blocks that the version does not know are replaced by similar ones and counted. Chunks that the game had not finished come from the generator. Saved chunks are never put in the disk cache. `signs.rs` turns the text of signs into quads with the glyphs of the game's font.

`crates/ui/src/saves.rs` shows the result. The list of opened worlds, the added folders and the seeds of these worlds are in `worlds.json` in the user's MCSEEDR folder. `seed_is_private` checks that list, and both the statistics and the Discord status ask it before they use a seed.

## Drawing

Meshes are built on worker threads: faces between solid blocks are dropped, light and ambient occlusion are baked per corner, and the faces of a chunk are sorted by direction so that the renderer can skip those that point away. Shaders are in `crates/renderer/src/shaders`.

One frame consists of these passes:

| Pass | What happens |
| --- | --- |
| Shadows | Four cascades around the camera |
| Reflection | The world mirrored at the water surface |
| Terrain | Chunks, far terrain, mobs, sky, stars, clouds seen from below, particles on the other side of the water surface |
| Soft light | Ambient occlusion from the depth buffer, and the light shafts |
| See-through | Water, ice, glass, rain, clouds seen from above, the other particles |
| Steady | Adds the light shafts and blends with the earlier frames, which smooths edges and flicker (`gpu/steady.rs`) |
| Finish | Glow, tone mapping, output |

Particles live in `crates/java/src/particles/`. `emit.rs` picks blocks around the viewer as the game does and says what they send out, `flier.rs` moves every particle on its own rules. Both run 20 times a second, and the picture shows places between two ticks. They see the world through the trait `Surroundings`, which `crates/ui/src/air.rs` answers from the loaded chunks. For pictures of a tour the particles start again from the same numbers, so that two runs give the same picture.

The renderer uses wgpu, which means Direct3D 12 on Windows, and Vulkan or OpenGL on Linux. Shaders have to compile with both DXC and the older FXC compiler.

## The app

`crates/ui/src/expedition.rs` is the expedition: it asks the generator for landmarks, places the player, keeps health, breath and time, and draws its own display. `structure_box` and `stands_clear` in `crates/java/src/structures.rs` tell it how big a landmark is and whether it rises above the ground. The player's movement, the glider and the dip and lean of the view are in `camera.rs`, which reports landings, splashes and crashes as `Feel`. Sound and particles both read that list, so a hit is seen and heard in the same frame. A link never starts an expedition.

`crates/ui/src/sound.rs` calculates every sound at start-up from noise and tones, so there are no sound files. The app sets the loudness of each layer once per frame, and `rodio` plays them. Sound is off by default, and then no sound device is opened. Without a sound device the app stays silent and tries again later.

`crates/ui/src/main.rs` runs one frame: collect finished work, handle keys, draw the world or the map, draw the interface on top. Nothing slow happens on that thread:

- `stream.rs` and `pool.rs` keep a pool of workers busy with the chunks nearest to the camera, and make chunks a little past the view distance ahead of time. A newer task replaces an outdated one.
- Mob animations are recorded on their own thread.
- GPU pipelines are compiled in the background while the first chunks load.
- `telemetry.rs` and `presence.rs` talk to the website and to Discord, each on a thread that starts only if the user has switched it on.

`links.rs` opens worlds from `mcseedr://` links, hands them to the window that is open and makes the registry entry. `crates/core/src/link.rs` checks them. [LINKS.md](LINKS.md) describes both.

`shell.rs` holds the bars, tools and keys, `saves.rs` the page for Minecraft worlds, `commands.rs` the search field behind Ctrl+K, `studio.rs` and `gallery.rs` the mob and player views, `theme.rs` colours and spacing, `widgets.rs` the shared controls.

## Connections

MCSEEDR talks to Mojang for game files and skins, and to GitHub to look for updates (`updates.rs`, described in [UPDATES.md](UPDATES.md)). Two more connections exist, both off by default:

**Usage statistics** (`telemetry.rs`). `Usage::notice` compares each frame with the one before and is the only place that makes events, so nothing from before the switch was turned on can be sent. A worker collects events for three seconds, sends them to `mcseedr.grimtech.co.uk` and forgets them if that fails. Seeds have a switch of their own, which starts off, and are sent as numbers, never as the text that was typed. The sentences on the Privacy page are constants in `consent.rs`, which the setup shows as well. The privacy page of the website has the same ones, so change both or neither.

**Discord status** (`presence.rs`). It writes to the pipe of the Discord app on the same computer: no bot, no login, no token, no network, and no party, invite or join fields, because MCSEEDR is a single player program. It is off by default because it shows other people what somebody is looking at, and a seed can belong to a private world.

| Choice | First line | Second line |
| --- | --- | --- |
| Off | nothing, the thread does not even start | |
| Hide seed | What the user is doing: Exploring a world, Generating a world, Looking for structures, Comparing two seeds, Changing the settings | In a world: the dimension, with 3D view or map view |
| Show seed | The same, but Exploring seed 2013921 instead of Exploring a world | The same, but in the 3D view the biome: Cherry Grove, Overworld |

- The seed is always the number, never the text somebody typed. A position is never sent in any mode. `Status::allowed` is the only place that decides this.
- The clock starts when a world is opened. Another panel, another dimension or loading the same world again does not reset it.
- In a world the large picture is `island` and the small one `logo`, everywhere else the other way round: the island shows a world at a glance, and the logo reads better when there is none. The first line, the second line and the large picture lead to the website.
- `StatusDisplayType::Details` puts the first line into the list of members instead of the name of the app. For the activity Playing, Discord adds no word in front of it there.
- A change waits 2 seconds, so that only the newest one of several counts, and then up to 15 seconds after the last message. Discord's own app passes on five changes in 20 seconds at most, so a new choice in the settings always has room and is sent at once.
- Every 60 seconds the status is repeated to notice that Discord was restarted. Without Discord the next try comes after 5, 10, 20, 40 and then every 60 seconds. No error interrupts the user. The settings show the last answer below the choice (`Answer`): Discord was not found, another window has the status, Discord refused it with its reason, or Discord accepted it. An accepted status can still be hidden by the user's own Discord settings, which Discord does not tell us, so that text names them.
- The first window that shows a status holds a lock on `discord.lock` in the user folder. Other windows wait for it, so they never overwrite each other. Windows releases the lock when a window ends in any way.
- On exit the status is cleared. After a crash the pipe closes with the process, and Discord drops the status of a closed pipe.

The ID of the application, the keys of the pictures, the links and the labels of the two buttons are constants at the top of the file. Others see the buttons, the user does not: that is how Discord works.

A choice about privacy holds for every open window: each one looks every two seconds whether the settings file has changed and takes over the Discord status, the statistics and the ID.

The pipe is handled by the crate `discord-rich-presence`, pinned to one version. It opens nothing but the local pipe and needs neither an async runtime nor TLS.

**Setup** (`crates/setup`). A small egui window around the setup that Velopack makes. `build.rs` puts the file named in `MCSEEDR_PAYLOAD` into the program, and `tools/package-windows.ps1` sets that variable. Without it the crate still builds, but such a setup only says that it carries no program. The window takes `theme.rs`, `widgets.rs` and `consent.rs` from `crates/ui`, so colours, buttons and sentences are the same in both. It runs Velopack's setup with `--silent`, waits, and then writes the two choices about statistics and Discord into `ui-settings.json`, where all other settings stay as they are. Any word on the command line goes to Velopack's setup without a window, and so does everything on a computer where the window cannot open.

The programs carry the C runtime (`.cargo/config.toml`), because a fresh Windows does not have it. The packaging script stops if the app or the command line asks for it again.

## Where new code belongs

| What | Where |
| --- | --- |
| A new version, or a type that several crates need | `crates/core` |
| Anything read from Minecraft's files, the generator, mobs | `crates/java` |
| Biomes and structures of the map-only versions | `crates/cubiomes` |
| Reading a Minecraft world | `crates/saves`, which never writes |
| Meshes, shaders, everything on the graphics card | `crates/renderer` |
| Pictures and maps as files, downloads from Mojang | `crates/export` |
| Panels, input, settings, updates, statistics | `crates/ui`, which generates nothing itself |
| Commands | `crates/cli`, as a thin layer over the other crates |

A change in `vendor` is the last choice, and only when the generator itself is wrong or lacks a version.

## Tools

| File | Use |
| --- | --- |
| `build.bat` | Fresh build for Windows, packed by `tools/package-windows.ps1` as setup, portable zip and update files |
| `tools/test-update.ps1` | Updates a test copy from a server on the same computer, with `-Broken` from a damaged package |
| `tools/tour.py` | Starts the app, visits a list of views, saves a picture and the timings of each |
| `tools/names.py`, `tools/fetch_mappings.py` | Rebuild the name table for obfuscated versions |
| `tools/block_tables.py`, `tools/tables/BlockTables.java` | Asks the classes of a version about its blocks and animals and writes the tables in `vendor/chunker-data`, needs a JDK |
| `tools/generator_classes.py` | Writes the checksums of the generator classes of the newest releases, to compare snapshots with |
| `tools/check-docs.py` | Checks links, pictures, the version table and the list of crates in the documentation |
| `tools/notices.py` | Writes the crates and their licences into `THIRD_PARTY_NOTICES.md` |
| `tools/release-due.ps1` | Tells the workflow whether `CHANGELOG.md` holds a version to publish |
| `tools/compare_official_chunks.py` | Compares generated chunks with region files of an official server |
| `tools/verify-structures.py` | Checks for every version that each kind of structure is found |
| `tools/verify-26.3.sh` | Builds the command line on Linux and tries it with 26.3: terrain, a picture and the generator tests |
| `tools/package/README.txt` | Becomes the read-me file in the portable zip |
| `tools/make_branding.py` | Draws every logo, icon and banner in `assets/branding`, `--check` compares them with the drawings |
