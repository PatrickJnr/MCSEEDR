# Changes

## 0.1.0 (not released yet)

### World

- Real 3D worlds for 23 versions from Java 1.18.2 to 26.4.1 in all three dimensions, generated from the official game files.
- Java snapshots, pre-releases and release candidates since 26.1 open like a release. The app says which parts of their generator differ, which new blocks it draws in the shape of a similar one, and what it leaves out.
- The generator follows the code of every version, for example the older rules for lakes, disks, corals, geodes, mushrooms and bee nests.
- Facts about blocks, such as light, shape and what they can carry, come from the classes of each version. Before, 19 older versions shared those of 26.3.
- Kelp, bamboo and other plants that thin out are counted with the precision of each version.
- A spider corridor has one spawner, however many chunks it runs through. A beached ship lies at one height, except before 26.1, where the game itself cuts it at the borders of chunks.
- Chests, piston heads and other turned blocks in structures of older versions face the right way.
- The Nether and End of Java 1.18.2 have the right terrain and biomes.
- The generator of each version was checked block by block against the one inside its own game file. For older versions this corrected badlands, swamps, water and lava underground, ore veins, the ground of the End, tall plants, pale moss, and strongholds, mansions, villages, mineshafts, ruined portals, ocean ruins, temples, ancient cities and End cities.
- In every version, a structure that shares a chunk with a ruined portal is no longer cut in the wrong place.
- A structure at the edge of two equally fitting biomes no longer depends on which chunks were made before.
- New chunks load as in the game. Water and lava flow from springs, aquifers and cliffs, however far they run, loose sand and gravel fall, fences and walls join, bubble columns rise, and plants that have lost their hold are gone.
- Mobs that belong to structures, spawners, chests with loot, signs and banners.
- The text on signs is drawn with the letters of the game: dyes, glowing ink, styles, and both sides. Letters that the game keeps outside its own file, such as Chinese, are empty boxes.
- The animals that the game adds to new chunks, from sheep to striders with their riders: the same kinds in the same places, with the young, colours and gear of each version.
- Sheep, cats and other animals of villages in Java 1.18.2 to 1.21.1 have different colours, not all the same.
- The landscape of the seed continues for up to 32 km. Around the loaded chunks its trees, villages and other buildings stand where the game puts them, also on the map. In the End so do chorus plants, small islands and the obsidian pillars. In the Nether it shows the real caves, lava seas, forests and fortresses for 768 blocks.
- Land that already shows every block keeps doing so until the real chunks are ready, instead of turning into large blocks for a moment. The view also no longer drops to huge flat slabs when new land appears at its far edge during a flight, and after a jump to a new place a simple version of the land shows first. The nearest chunks load first, and the next ones are made ahead of time.
- Chunks are cached on disk, up to 2 GB.

### Picture

- New renderer: soft shadows, water with waves, depth and reflections, glow, light shafts, fog and a sky with sun, moon and stars.
- Frames are blended with earlier ones, which calms flickering leaves and distant edges.
- With effects on, clouds are lit volumes, distant land turns blue instead of milky, and water has clearer depths and calmer waves far away. The side of still water is clear, only falling water foams.
- Land up to 512 blocks away is the real one, with its trees and houses. Up to 256 blocks it looks like loaded chunks. Tiles fade into each other when the detail changes.
- Rain, snow and thunder, day and night, brightness and night vision. Rain stops at roofs, trees and water, catches the light of lamps, and sheens on wet ground.
- Block models, textures and animations are read from the game file of each version.
- Flames, smoke, bubbles, drips, portals, spores, ash, falling leaves and petals, fireflies and the splashes of rain, with the numbers, movements and limits of the game. Campfire smoke gathers under a roof.
- Mobs are drawn by the game's own model code, with variants, young and movements. So are dropped items, displays, falling blocks, lightning and fishing bobbers.
- Mobs draw their bows and crossbows, item frames lie on floors and hang from ceilings, and trial spawners show their mob.
- The sides of grass blocks have the colour of the biome, like their tops.
- Faces that point away from the camera are skipped, which saves almost half of the triangles.
- Near chunks and distant land share their terrain and biomes instead of working them out twice, and the generator and the graphics card use less memory.

### App

- New interface: the world fills the window, tools sit in a slim bar, and Ctrl+K finds structures, biomes, mobs, places and commands.
- Fly, walk, orbit and isometric camera, a map, a small map, and a slider that cuts the world open.
- Search for structures, biomes and, in every Java version, for whole seeds. Compare two seeds, save places.
- Open your own Minecraft worlds: choose or drop the folder or its `level.dat`, or let MCSEEDR find them in the folders of Minecraft, Prism Launcher, Modrinth App, CurseForge, ATLauncher, GDLauncher, FTB App and Minecraft for Windows. The seed, the version and the spawn come from the save, also from worlds since 26.1, which keep the seed in a second file. A summary says when the terrain cannot match, for example in a superflat world or with a data pack that changes the land. Nothing in the folder is changed.
- Opened worlds show what is saved in them: buildings, changed land, and signs, banners, beds, chests and heads as they were placed, also far away. A switch shows the untouched world of the seed for comparison. Blocks of mods are drawn as similar ones and counted. Builds that float high in the air keep the gap below them.
- "Places in this world" lists buildings, signs, beds, portals, players and everything with a name, with a search and markers in the world and on the map. Places appear while the files of a large world are still being read, and markers that would cover each other thin out until you come closer.
- Mob gallery and a player view for skins and capes.
- Pictures up to 8K, map export, transparent player pictures.
- New logo, icons and lettering. The icons up to 48 pixels are drawn for their size, and both programs carry them.
- Every text colour of all four themes has a contrast of at least 4.5 to 1, and icons sit in the middle of their buttons.
- Copying and links work, screen readers get names for all controls, more system fonts are supported.
- A setup program for Windows that needs no administrator rights, and a portable zip. The setup looks like the app, says what it will do, and lets you choose about usage statistics and the Discord status. Both are off until you switch them on.
- MCSEEDR starts on a fresh Windows without the Visual C++ runtime.
- MCSEEDR updates itself. A notice shows the new version, the size of the download and what is new. One button downloads it, checks it, installs it and starts MCSEEDR again. Nothing is downloaded before that, a version can be skipped, and the check at the start can be switched off.
- Usage statistics under a random ID and a status on your Discord profile, both off until you switch them on. The new page Privacy in the settings lists everything that would be sent.
- Links to seeds. A click on `mcseedr://seed/…` opens that world in the window that is already there. The button with the chain copies such a link wherever a seed is shown. The setup registers the links, a portable copy does so with a switch in the settings, and `--seed`, `--x`, `--z`, `--dim` and `--v` do the same on the command line.
- The Discord status says what you are doing, for how long this world has been open, and the dimension. The seed and the biome appear only if you choose to show the seed. The settings say whether Discord accepted the status, and where to look if your profile does not show it.
- A stored game file that is damaged or belongs to another version is downloaded again.
- After a crash the app writes a log and says where it is.
- Zooming in narrow caves no longer loses the camera, and a warning that was closed stays closed.

### Expedition

- A game inside the viewer: walk and glide from the spawn of the seed to five of its landmarks, with a compass, health, breath, flares and a card at the end with your route on a map of the land, your times and your best time in that world. Open it from the search with "expedition".
- The glider turns with A and D and leans into the turn. A crash folds it and throws you back. Landings, crashes and dives throw up dust in the colour of the ground, or drops and bubbles.
- Escape pauses the expedition and shows the keys, volume and mouse speed. Mouse speed and direction are also in the view settings.
- Sound for steps, water, wind, rain, birds and the interface, with quiet music. All of it is made by the app itself, none comes from Minecraft. It is off until you turn it on in the settings.
- Walking feels softer: steps sway, landings give way, and in water you float unless you dive.

### Maps

- Biomes, structures and slime chunks for Java from Beta 1.7, biomes and slime chunks for Bedrock 1.18 to 1.21, slime chunks for Bedrock 1.16 and 1.17.
- Structures of map-only versions are marked as candidates, not confirmed: dashed icons in the app, a status in the command line and in exports.
- End cities, desert pyramids and jungle temples are only listed where the ground carries them. The seed search no longer reports the many that the game never builds.

### Command line

- `mcseedr` lists structures and biomes, searches seeds, exports maps and draws mobs without opening a window.
- Positions are always in blocks, also for biome maps of any scale. Without a height, a map shows the surface.
- `biome` and `biomes` read the official files for every version with 3D worlds, snapshots included.
