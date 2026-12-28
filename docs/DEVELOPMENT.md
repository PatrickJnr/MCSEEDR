# Development

[ARCHITECTURE.md](ARCHITECTURE.md) explains how the code is organised. This page is about working on it.

## Setup

- Rust: `rust-toolchain.toml` pins the version, rustup installs it by itself.
- A C compiler for the Cubiomes library. On Windows the Visual Studio C++ build tools are enough.
- Python 3 for the scripts in `tools`. `make_branding.py` also needs Pillow.
- On Linux the usual X11 or Wayland and Vulkan packages. Java is not needed, except by `tools/block_tables.py`, which asks for a JDK 25.

## Everyday commands

```sh
cargo run --release -p mcseedr-ui
cargo test --workspace --release
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all
python tools/check-docs.py
```

Use release builds, also for tests: the world generator is painfully slow without optimisation.

## Release build for Windows

```bat
build.bat
```

It empties `target`, builds the app and the command line tool, and packs the setup, the portable zip and the update files into `dist\v<version>`. That needs the .NET SDK 8 or newer. `/nopause` skips the final key press, and `tools\package-windows.ps1 -SkipBuild` only packs. [RELEASING.md](RELEASING.md) has the steps from there to a published release.

## Tests and game files

Tests that need game files look for them in the user's MCSEEDR folder and skip themselves with a message if a version is missing. To fetch a version, start the app once with it or run:

```sh
mcseedr server-jar --version 26.3 --allow-download
```

What the main groups cover:

| Where | What |
| --- | --- |
| `crates/java` | Hashes of generated chunks, slices of official chunks, fluids, far terrain, mob models |
| `crates/saves` | Worlds and region files of every format, made by the tests, places in them, damaged and hostile files, the folders of all launchers, and proof that nothing in them changes |
| `crates/renderer` | Meshes, cameras, all shaders compiled with the settings of the app, small pictures drawn on the GPU |
| `crates/ui` | Search, camera, settings, saved places, layout of the panels |
| `crates/cli` | The commands, run as a user would |

If a change alters generated chunks on purpose, update the recorded hashes and raise `CHUNK_CACHE_REVISION` in `crates/java/src/disk_cache.rs`. Without that, users keep seeing old chunks from their cache.

## Looking at pictures

`python tools/tour.py [shots.json] [folder] [size]` starts the release build, visits a list of views and saves a picture of each, together with loading and frame times. `tools/tour.json` is an example. A shot can set the seed, version, camera, time, weather and panels, and can press keys and click. With `burst` it saves a series of pictures with a gliding or turning camera, to look for flicker. `rush` in a burst takes the pictures without waiting for the land to load, from the moment the world opens, to see how it arrives. During an expedition every frame of a tour lasts 1/60 of a second, `eye` puts the player at that place, `landmark` puts them near the next landmark, and `burst` moves the game on by exactly `seconds` between two pictures.

## Measuring speed

`tools/tour.py` prints how long each view takes to load and how long a frame takes. Run it before and after a change, with the same shots and window size. To see where the time goes, build with symbols and open the program in a sampling profiler:

```sh
cargo build --release -p mcseedr-ui --config profile.release.debug=true
```

## When something fails

| Problem | Way out |
| --- | --- |
| `linker 'link.exe' not found` | Install the C++ build tools of Visual Studio |
| `failed to remove file ... mcseedr-ui.exe`, access denied | Close MCSEEDR, Windows locks a running program |
| `no usable official 26.3 server jar`, `no official 26.3 client jar` | Load that version once in the app |
| Tests of the generator end at once | They skipped themselves, because the game files are missing |
| Chunks look as they did before the change | Raise `CHUNK_CACHE_REVISION`, or press the button that clears the cache in the settings |
| `THIRD_PARTY_NOTICES.md is older than Cargo.lock` | Run `python tools/notices.py` |

## New game versions

1. Add the version to `crates/core/src/version.rs`.
2. Check that `vendor/chunker-data` knows its blocks and animals. `python tools/block_tables.py VERSION` writes the tables from the official classes.
3. Run `python tools/fetch_mappings.py --all-cached` and `python tools/names.py` if the version is obfuscated (1.21.11 and older).
4. Generate a few chunks of every dimension and add one to the hash test.
5. Add the version to `tools/generator_classes.py` and run it. Snapshots are compared with this table.
6. Add the data version to `crates/saves/src/versions.rs`. It is the `world_version` in the `version.json` of the jar. If saves have moved the seed again, add the new place too.
7. Update the tables in [VERSION_SUPPORT.md](VERSION_SUPPORT.md).

## Environment variables

| Variable | Meaning |
| --- | --- |
| `MCSEEDR_USER_DIR` | Folder for settings, saved seeds, game files and cache |
| `MCSEEDR_JARS_DIR` | Only the game files |
| `MCSEEDR_CACHE_DIR` | Only the cache |
| `MCSEEDR_RESOURCE_PACK` | Resource pack laid over the game's textures |
| `MCSEEDR_CLIENT_JAR`, `MCSEEDR_ASSETS` | Client jar or unpacked assets to read textures from |
| `MCSEEDR_WINDOW_SIZE` | Window size at start, for example `1600x1000` |
| `MCSEEDR_TELEMETRY_URL` | Server that gets the usage statistics, to test against a website on your own computer |
| `MCSEEDR_TOUR` | Plan of a picture tour, set by `tools/tour.py` |
| `MCSEEDR_PAYLOAD` | Read when the setup is compiled: the package it installs, set by `tools/package-windows.ps1` |
| `MCSEEDR_TEST_FEED` | Read when the app is compiled, not when it runs: another place to look for updates, set by `tools/test-update.ps1` |

## Conventions

- No comments in code: no line, block or doc comments, no TODOs, no section headers, no commented-out code. The vendored crates keep the style of their authors.
- Commit messages are plain sentences in the imperative, without trailers such as `Signed-off-by`.
- A push to `main` can publish a release, see [RELEASING.md](RELEASING.md). Work on a branch.
- Keep generated or downloaded data out of the repository: no jars, worlds, caches or test pictures. Pictures for the documentation go to `docs/images` as JPEG.
- Text in the app uses British spelling and plain words.
