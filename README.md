<div align="center">
  <h1><a href="https://mcseedr.grimtech.co.uk/"><img src="assets/branding/social/readme-header.png" alt="MCSEEDR. Type a Minecraft seed. Walk through its world. A small voxel world with a mountain, trees and a bay."></a></h1>
  <p>
    <a href="#versions"><img src="https://img.shields.io/badge/3D_worlds-Java_1.18.2_to_26.4.1-2EA043?style=flat-square" alt="3D worlds for Java 1.18.2 to 26.4.1"></a>
    <a href="#versions"><img src="https://img.shields.io/badge/Maps-Java_Beta_1.7_and_later-2F81F7?style=flat-square" alt="Maps for Java Beta 1.7 and later"></a>
    <a href="#get-started"><img src="https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square" alt="Windows x64"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/Licence-MIT-8957E5?style=flat-square" alt="MIT licence"></a>
  </p>
</div>

![A bay at sunset with a cherry grove on the hill behind it](docs/images/bay.jpg)

**Type a Minecraft seed. Walk through its world.**

MCSEEDR shows the world of a Minecraft seed in 3D without starting the game. It reads the official files of the version you choose, generates the world from them and draws it with the game's own blocks and mobs.

It is a free, open source app for Windows 10 and 11. You need neither Minecraft nor Java. [Download the newest version](https://github.com/PatrickJnr/MCSEEDR/releases/latest) or [build it from the source](#get-started).

<table>
  <tr>
    <td width="50%"><img src="docs/images/app.jpg" alt="The app with a mountain village in view"></td>
    <td width="50%"><img src="docs/images/map.jpg" alt="The map with biomes and structures"></td>
  </tr>
  <tr>
    <td><img src="docs/images/cherry.jpg" alt="A cherry grove above a river"></td>
    <td><img src="docs/images/ice-spikes.jpg" alt="Ice spikes next to a red poplar forest"></td>
  </tr>
  <tr>
    <td><img src="docs/images/night.jpg" alt="The mountain village at night, lit by torches and lava"></td>
    <td><img src="docs/images/nether.jpg" alt="A warped forest beside a lava lake in the Nether"></td>
  </tr>
  <tr>
    <td><img src="docs/images/end.jpg" alt="An End city with its ship"></td>
    <td><img src="docs/images/mobs.jpg" alt="The mob gallery with an axolotl"></td>
  </tr>
</table>

<p align="center"><em>All pictures: seed <code>dasboot</code>, Java 26.3, taken with MCSEEDR.</em></p>

## What you can do

**Explore.** Fly, walk, orbit or use the isometric view in the Overworld, the Nether and the End. Up to 24 chunks around you are shown in full detail. Beyond them the Overworld and the End continue for up to 32 km, simpler with the distance, and the Nether for 768 blocks. Choose the time of day and the weather, switch on night vision, or cut the world open at any height to look inside.

**Find.** Press Ctrl+K and type "village", "cherry grove", "fox" or coordinates. Search for structures and biomes, compare two seeds, or let MCSEEDR look for a seed that has what you want. The map adds slime chunks and height lines. On versions with a map only, structures are [candidates](docs/ACCURACY.md#known-differences).

**Open your own worlds.** Drop the folder of a Minecraft world or its `level.dat` on the window, or let MCSEEDR look for worlds in the folders of Minecraft and the usual launchers. It takes the seed, the version and the spawn from the save. In the 3D versions the chunks you visited look as you left them, and everything further away comes from the seed. A list finds buildings, signs, beds, portals, players and everything with a name. MCSEEDR never changes anything in the folder.

**Look closer.** The gallery shows every mob of the chosen version with its variants, young and movements. The player view shows any skin and cape, from a file or by player name.

**Keep.** Take pictures up to 8K, export maps and transparent player pictures as PNG, and save seeds and places.

**Share.** The button with the chain copies a link to the world and the place you are looking at. Whoever has MCSEEDR opens it with one click. [docs/LINKS.md](docs/LINKS.md) describes the format.

## Get started

Take one of these two files from the [newest release](https://github.com/PatrickJnr/MCSEEDR/releases/latest):

- **MCSEEDR-windows-x64-setup.exe** installs the app for your user, without administrator rights.
- **MCSEEDR-windows-x64-portable.zip** only has to be unpacked.

The programs are not signed, so Windows may show a warning before they start.

To build the app yourself, you need [Rust](https://rustup.rs) and, on Windows, the C++ build tools of Visual Studio.

```sh
git clone https://github.com/PatrickJnr/MCSEEDR.git
cd MCSEEDR
cargo run --release -p mcseedr-ui
```

Type a seed, choose a version and press **Load**. The first time you use a version, MCSEEDR downloads its official files from Mojang, about 100 MB. After that it works offline.

Windows with DirectX 12 is what MCSEEDR is made for. Linux builds from source but is tested less often, and macOS has not been tried. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) has the details, tests and packaging included.

These keys are worth knowing. **F1** lists all of them.

| Key | What it does |
| --- | --- |
| Drag, right-drag, wheel | Turn, move, zoom |
| F, G, O | Fly, walk, isometric view |
| W A S D, Space, C, Shift | Move, up, down, faster |
| Ctrl+K | Find anything |
| M | Switch between 3D and map |
| L | Night vision |
| F2 | Take a picture |
| F4 | Save this place |
| H, F11 | Hide the interface, full screen |

## Versions

| Edition | Versions | What you get |
| --- | --- | --- |
| Java | 1.18.2 to 26.4.1 (23 versions) | The whole world in 3D: terrain, caves, structures, plants and mobs |
| Java | Snapshots, pre-releases and release candidates since 26.1 | The same in 3D, read with the generator of the release they lead to. The app lists what differs |
| Java | Beta 1.7 to 1.17 (21 versions) | Biome map, structure candidates, slime chunks |
| Bedrock | 1.18 to 1.21 | Biome map of the Overworld, slime chunks |
| Bedrock | 1.16 and 1.17 | Slime chunks |

[docs/VERSION_SUPPORT.md](docs/VERSION_SUPPORT.md) lists every version.

## How close is it to the game?

Close, because little is imitated:

- World settings, structures, block models, textures and colours come from the official files of the version you chose.
- The world generator is written anew after the game's code of each version, and checked against chunks saved by official servers.
- Mobs, chests, signs and banners are drawn by running the game's own model code inside MCSEEDR.

Some things still differ. In the game, the order in which neighbouring chunks are filled is not fixed, so single plants or ores at chunk borders can differ, just as they do between two runs of the game. The same goes for places where water and lava race each other. [docs/ACCURACY.md](docs/ACCURACY.md) lists the known differences.

## Command line

`mcseedr` does the same work without a window. `cargo build --release -p mcseedr-cli` puts it in `target/release`.

```sh
mcseedr --ver 26.3 --seed dasboot --chunksize 16 --out map.png
mcseedr structures --version 26.3 --seed dasboot --kind village --radius 2000
mcseedr biomes --version 26.3 --seed dasboot --scale 16 --png biomes.png
mcseedr entities --version 26.3 --out mobs.png
```

The first line downloads the files of 26.3 if they are missing, and the others use them. `mcseedr --help` lists all commands.

## Your files and your privacy

MCSEEDR needs no account. It asks Mojang for game files, and for the skin of a player when you type a name, and GitHub for new versions. It sends nothing else unless you switch it on.

- Your Minecraft worlds are only read. Their names, folders and seeds are never sent.
- Usage statistics, the seeds in them and a status on your Discord profile are separate choices, and all of them start switched off. **Settings**, **Privacy** shows everything that would be sent, and so does the [privacy page](https://mcseedr.grimtech.co.uk/privacy/).
- Settings, saved seeds and game files are in `%LOCALAPPDATA%\MCSEEDR`, pictures and maps in `Pictures\MCSEEDR`.
- A new version is installed only after you agree. The check at the start can be switched off. [docs/UPDATES.md](docs/UPDATES.md) has the details.

## Documentation

| For | Read |
| --- | --- |
| Using MCSEEDR | [Versions](docs/VERSION_SUPPORT.md), [accuracy](docs/ACCURACY.md), [Bedrock](docs/BEDROCK.md), [mobs](docs/MOBS.md), [links](docs/LINKS.md), [updates](docs/UPDATES.md), [changes](CHANGELOG.md) |
| Working on it | [Contributing](CONTRIBUTING.md), [development](docs/DEVELOPMENT.md), [architecture](docs/ARCHITECTURE.md) |
| Reporting a security problem | [Security](SECURITY.md) |

## Licence

MCSEEDR is made by Patrick Jr. and published under the [MIT licence](LICENSE). [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists the work of others in it, and [what comes from Minecraft](THIRD_PARTY_NOTICES.md#minecraft).

**Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.** Minecraft is a trademark of Mojang Synergies AB.
