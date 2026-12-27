<div align="center">
  <h1><a href="https://mcseedr.grimtech.co.uk/"><img src="assets/branding/social/readme-header.png" alt="MCSEEDR. Type a Minecraft seed. Walk through its world. A small voxel world with a mountain, trees and a bay."></a></h1>
  <p>
    <a href="#versions"><img src="https://img.shields.io/badge/3D_worlds-Java_1.18.2_to_26.4.1-2EA043?style=flat-square" alt="3D worlds for Java 1.18.2 to 26.4.1"></a>
    <a href="#versions"><img src="https://img.shields.io/badge/Maps-Java_Beta_1.7_and_later-2F81F7?style=flat-square" alt="Maps for Java Beta 1.7 and later"></a>
    <a href="#build-it-yourself"><img src="https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square" alt="Windows x64"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/Licence-MIT-8957E5?style=flat-square" alt="MIT licence"></a>
  </p>
</div>

![A bay at sunset with a cherry grove on the hill behind it](docs/images/bay.jpg)

MCSEEDR shows what a Minecraft seed really looks like, without starting the game. It reads the official game files, builds the same world the game would build and draws it in 3D with the game's own blocks, mobs, water and sky. You need neither Minecraft nor Java on your computer.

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

**Explore.** Fly, walk, orbit or use the isometric view in the Overworld, the Nether and the End. Up to 24 chunks around you are shown in full detail, and the real landscape of the seed continues for up to 32 km. Choose the time of day and the weather, switch on night vision, or cut the world open at any height to look inside.

**Find.** Press Ctrl+K and type "village", "cherry grove", "fox" or coordinates. Search for structures and biomes, compare two seeds, or let MCSEEDR look for a seed that has what you want. The map adds slime chunks and height lines.

**Go on an expedition.** Press Ctrl+K and type "expedition". You start at the spawn of the seed at dawn, on foot, and a compass leads you to five real landmarks. The first one gives you a glider, the later ones flares that push it upwards. Steer it with A and D and it leans into the turn. Falls, walls, water and lava can hurt you. Escape pauses and shows all keys. At the end you get a card with your route, your time and a picture of every landmark.

**Open your own worlds.** Drop the folder of a Minecraft world or its `level.dat` on the window, or let MCSEEDR look for worlds in the folders of Minecraft and the usual launchers. It takes the seed, the version and the spawn from the save. In the 3D versions the chunks you visited look as you left them, with your buildings, the text on your signs and the patterns of your banners, and everything further away comes from the seed. A list finds buildings, signs, beds, portals, players and everything with a name. MCSEEDR never changes anything in the folder.

**Look closer.** The gallery shows every mob of the chosen version with its variants, young and movements. The player view shows any skin and cape, from a file or by player name.

**Keep.** Take pictures up to 8K, export maps and transparent player pictures as PNG, and save seeds and places.

**Share.** The button with the chain copies a link to the world and the place you are looking at. Whoever has MCSEEDR opens it with one click. [docs/LINKS.md](docs/LINKS.md) describes the format.

## Get started

1. Get the setup or the portable zip from the [download page](https://mcseedr.grimtech.co.uk/download/). Until the first release is out, [build it yourself](#build-it-yourself).
2. Start MCSEEDR, type a seed, choose a version and press **Load**.
3. The first time you use a version, MCSEEDR downloads its official files from Mojang, about 100 MB. After that it works offline.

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
| Java | Beta 1.7 to 1.17 (21 versions) | Biome map, structures, slime chunks |
| Bedrock | 1.18 to 1.21 | Biome map, slime chunks |

[docs/VERSION_SUPPORT.md](docs/VERSION_SUPPORT.md) lists every version.

## How close is it to the game?

Very close, because hardly anything is imitated:

- World settings, structures, block models, textures and colours come from the official files of the version you chose.
- The world generator follows the game's code of each version. It is checked against chunks saved by official servers.
- Mobs, chests, signs and banners are drawn by running the game's own model code inside MCSEEDR.

Some things still differ. In the game, the order in which neighbouring chunks are filled is not fixed, so single plants or ores at chunk borders can differ, just as they do between two runs of the game. The same goes for places where water and lava race each other. [docs/ACCURACY.md](docs/ACCURACY.md) lists the known differences.

## Command line

`mcseedr.exe` does the same work without a window:

```text
mcseedr --ver 26.3 --seed dasboot --chunksize 16 --out map.png
mcseedr structures --version 26.3 --seed dasboot --kind village --radius 2000
mcseedr biomes --version 26.3 --seed dasboot --scale 16 --png biomes.png
mcseedr entities --version 26.3 --out mobs.png
```

`mcseedr --help` lists all commands.

## Build it yourself

Install [Rust](https://rustup.rs) and, on Windows, the Visual Studio C++ build tools. Then run:

```text
cargo run --release -p mcseedr-ui
```

`build.bat` makes a fresh build and packs the setup, the portable zip and the update files in `dist`. That also needs the [.NET SDK](https://dotnet.microsoft.com/download). Linux builds from source but is tested less often, and macOS has not been tried.

## Your files and your privacy

Settings, saved seeds and downloaded game files are in `%LOCALAPPDATA%\MCSEEDR`, pictures and maps in `Pictures\MCSEEDR`. MCSEEDR talks to Mojang for game files and player skins and to GitHub to look for updates. It sends nothing about you or your seeds unless you switch that on.

Your Minecraft worlds stay on your computer. MCSEEDR looks for them only when you press the button for it, opens their files for reading only, and never sends their names, folders or seeds, whatever is switched on.

Settings has a page named Privacy with two switches of that kind, both off: usage statistics under a random ID, and a status on your Discord profile. It lists everything that would be sent, and so does the [privacy page](https://mcseedr.grimtech.co.uk/privacy/) of the website.

When there is a new version, MCSEEDR says so and installs it after one click. It checks the download first, and your files stay where they are. [How updates work](docs/UPDATES.md) has the details. The check at the start can be switched off.

## More

[Website](https://mcseedr.grimtech.co.uk/) · [Architecture](docs/ARCHITECTURE.md) · [Accuracy](docs/ACCURACY.md) · [Development](docs/DEVELOPMENT.md) · [Changes](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.md)

MCSEEDR is made by Patrick Jr. and published under the [MIT licence](LICENSE). It contains no Minecraft files. Minecraft is a trademark of Mojang Synergies AB. This project is not affiliated with Mojang or Microsoft.
