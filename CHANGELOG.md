# Changes

## 0.1.0 (not released yet)

MCSEEDR shows the world behind a Minecraft seed without starting the game: in 3D for Java 1.18.2 to 26.4.1, as a map for older Java versions and for Bedrock. This is the first release.

### What you need

- Windows 10 or 11, 64-bit, with a graphics card that supports DirectX 12.
- An internet connection the first time you open a version, for about 100 MB of official game files from Mojang. After that the version works offline.
- Neither Minecraft nor Java has to be installed.

### Worlds

- Real 3D worlds for 23 versions from Java 1.18.2 to 26.4.1, in the Overworld, the Nether and the End.
- Java snapshots, pre-releases and release candidates since 26.1 open as well. The app lists what differs, which new blocks it draws in the shape of a similar one, and what it leaves out.
- Terrain, caves, structures, plants and ores follow the generator of each version, including the older rules for lakes, disks, corals, geodes, mushrooms and bee nests.
- Water and lava flow, loose sand and gravel fall, fences and walls join, and bubble columns rise, as when the game loads a chunk.
- Structures come with their mobs, spawners, chests, signs and banners, and new chunks with the animals the game puts there, in their own variants and colours.
- Signs show their text on both sides, with dyes, glowing ink and styles.
- The landscape continues for up to 32 km, with trees, villages and other buildings where the game puts them. In the Nether it reaches 768 blocks.
- Finished chunks are kept on disk, up to 2 GB, so a place you have seen opens faster.

### Picture

- Soft shadows, ambient occlusion, glow, light shafts, fog and volumetric clouds.
- Water with waves, depth and reflections.
- Day and night, rain, snow and thunder, brightness and night vision.
- Block models, textures and animations come from the game files of the chosen version.
- Mobs, chests, dropped items and displays are drawn by the game's own model code, with variants, young and movements.
- Flames, smoke, drips, portals, spores, falling leaves, fireflies and other particles behave as in the game.

### App

- Fly, walk, orbit or use the isometric view, with a small map, a full map and a slider that cuts the world open.
- Ctrl+K finds structures, biomes, mobs, places and commands.
- Search for structures and biomes, compare two seeds, and search whole seeds in every Java release.
- Open your own Minecraft worlds from a folder or a level.dat, or let MCSEEDR find them in the folders of Minecraft, Prism Launcher, Modrinth App, CurseForge, ATLauncher, GDLauncher, FTB App and Minecraft for Windows. Nothing in them is changed.
- Opened worlds from Java 1.18.2 on show what you built, near and far. A switch shows the untouched world of the seed for comparison.
- "Places in this world" lists buildings, signs, beds, portals, players and everything with a name.
- A gallery of all mobs, and a view for player skins and capes.
- Pictures up to 8K, map export and transparent pictures of players.
- Links that open a world: the button with the chain copies an address that begins with mcseedr://.
- Four colour themes with readable contrast, names for screen readers, and sound that is off until you turn it on.
- A log is written after a crash, and the app says where it is.

### Expedition

- A small game inside the viewer: walk and glide from the spawn of a seed to five of its landmarks. Type "expedition" after Ctrl+K.
- You have a compass, health, breath, a glider and flares. At the end a card shows your route, your times and your best time in that world.

### Maps

- Biomes, structures and slime chunks for Java from Beta 1.7 to 1.17.
- Biomes and slime chunks for Bedrock 1.18 to 1.21, and only slime chunks for Bedrock 1.16 and 1.17.
- Structures of the map-only versions are marked as candidates, because the ground is not checked in every case.

### Command line

- mcseedr lists structures and biomes, searches seeds, exports maps and draws mobs without opening a window.

### Known limits

- Single plants, ores or streams at the edges of chunks can differ from the game, which does not fill neighbouring chunks in a fixed order.
- Bedrock has no 3D worlds and no structures.
- Terrain from mods and from data packs that change the land is not generated. Saved chunks still show it, with similar blocks in place of those from mods.
- Letters that the game keeps outside its own file, such as Chinese ones, appear as empty boxes on signs.
- The programs are not signed, so Windows may show a warning before the setup starts.
- Linux builds from the source code but is tested less often. macOS has not been tried.

### Privacy and updates

- MCSEEDR connects to Mojang for game files and player skins, and to GitHub to look for updates.
- Usage statistics and the Discord status are off until you switch them on. The Privacy page in the settings lists everything they send.
- The app tells you about a new version and installs it only when you choose to. The check at the start can be switched off.

### Files

- The setup installs MCSEEDR for your user and needs no administrator rights. The portable zip only has to be unpacked.
- GitHub lists the SHA-256 of every file on the page of the release. In PowerShell, Get-FileHash followed by the name of the file shows yours.
