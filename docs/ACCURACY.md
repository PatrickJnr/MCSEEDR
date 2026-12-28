# Accuracy

MCSEEDR aims to show what the game would generate. This page says what comes straight from the game files, what is rebuilt, how it is checked and where differences are known.

## What comes straight from the game

- Every number and rule that Mojang keeps in data files: noise, biomes, surface rules, carvers, features, structures, templates, loot tables, tags.
- What a block is like in each version: its shape, its light, what it can carry, how it turns, whether it burns.
- Block states, block models, textures, animated textures, tint colours, sky, fog, water and cloud settings.
- Models, textures and movements of mobs and of blocks such as chests, signs, banners, beds and shulker boxes. The game's own code draws them, MCSEEDR only records the result.

## What is rebuilt

- The world generator's code is written in Rust. It follows the code of each version, not just that of the newest one.
- So is what the game does when a player comes near a new chunk: water and lava flow, loose sand and gravel fall, stalactites without a ceiling drop, fences, walls and panes join, bubble columns rise over magma, and plants that have lost their hold break. Before 26.4 mushrooms in daylight vanish too.
- Light, water, shadows and everything else on the graphics card is our own renderer. With **Shader effects** switched off, the picture stays close to the plain game. With effects on, it adds shadows, reflections, glow and foam that the game does not have.

## How it is checked

MCSEEDR shows 23 versions in 3D. "21 versions" below means all of them except 1.19.2 and 26.4.1, which two rows of the table compare with their neighbours. The large comparisons need the game's own files, so they were run by the author and are not part of the tests in this repository. `tools/compare_official_chunks.py` repeats the comparison with chunks of an official server.

| Check | Result |
| --- | --- |
| Slices of two chunks saved by official servers, in each of 21 versions | Identical |
| 240 random chunks per dimension against chunker 0.3.3, the Overworld in 26.3 and 26.4 | Identical, apart from the two points below |
| Code of terrain features and trees, compared method by method across the jars of the 21 versions | The differences that change the world are built in |
| Facts about every block state of 26.3 and 26.4, read by `tools/block_tables.py`, against the tables of chunker | Identical |
| Animals of 4,097 new Overworld chunks and 2,469 Nether chunks in the 21 versions. The spawn, light and set-up code of each official server ran on chunks made by MCSEEDR | Same kinds, numbers, places, turns and light. Same looks and gear, apart from the point about looks below |
| Loading of new chunks: 48 areas of 12 by 12 chunks, half in the Overworld and half in the Nether, made by MCSEEDR and then loaded by the official code of 26.4.1 | Identical in all 93,753 blocks that changed |
| Streams that run on from chunk to chunk in the 3D view: 6 areas of 14 by 14 chunks in the Overworld of 26.4.1, against one run over each whole area | 15,834 of 16,034 blocks of flowing water and lava identical. Of the others 191 are at four places where water meets lava and 9 beside plants of a neighbouring chunk |
| Layout of the Overworld's biomes, built by the official classes of 26.1 to 26.4.1 in MCSEEDR's Java interpreter, against the tables of chunker | Identical |
| Every file of the official 26.4.1 server against 26.4 | Same generator classes and world data. Only the version number inside the templates differs, so the 21 versions above stand for 26.4.1 too |
| Mojang's data generator of 1.19 against that of 1.19.2, and 1,600 chunks made by MCSEEDR from the files of either | Same block states and world generation files, same chunks down to their mobs and chests. So 1.19 stands for 1.19.2 |
| 49 biomes of 1.19.2 at different heights in all dimensions against Cubiomes, which was written independently | Identical |
| Chunks made by the generator classes inside the official game files of 1.18.2 to 1.21.8, block by block against those of MCSEEDR: 1,162 places of the Overworld, one for nearly every kind of structure and biome, 16,050 chunks | 242 blocks of terrain and 8 biome cells differ, all through the rounding described below. With those put right, everything that stands and grows on them is the same too, apart from the points below |
| Fingerprints of 39 chunks from several versions and all dimensions | Guard against accidental changes |

The two points: chunker leaves out the basalt pillars of 26.3 and 26.4, MCSEEDR grows them. And chunker gives a chunk full light while it is filled. Official chunks show that it is dark then, so MCSEEDR keeps it dark. This decides where mushrooms and crops can stand.

## Known differences

**World generation**

- The game fills neighbouring chunks in no fixed order. Where two of them touch, single ores or plants depend on that order and can differ, also between two runs of the game. The first chunk also places the spawner of a spider corridor that runs through several, and from 26.1 on it decides how deep a beached ship lies. MCSEEDR always starts in the north-west.
- Up to 26.2 the game computes the ground and the climate with double precision. MCSEEDR uses the single precision of 26.3 for every version. About one block in 70 chunks comes out differently, mostly at the edge of a cave, and in 2,000 chunks one biome cell of 4×4×4 blocks. What grows there can follow: in a lush cave or around sculk one such block can move moss, vines, sculk and even the trees above.
- Now and then two biomes fit a spot equally well. The game then takes the one it found last, so the answer, and with it a mineshaft for example, depends on what it loaded before. MCSEEDR always gives the same answer.
- Up to 26.1 the wind can lean a large dripstone against chunks the game may not have made yet. MCSEEDR takes them as empty.
- In 1.18.2 the game keeps shuffling one list of directions for glow lichen as long as it runs, so the lichen depends on everything it has made before. Moss, clay, ores and dripstone next to it can follow.
- Up to 1.21.1 the game shuffles the sides of a tree for a bee nest with a random generator of its own, which does not know the seed. Two runs of the game give two results, so there is nothing to reproduce. The nest is on the right tree but maybe on another side.
- Animals need light. The game may add those of a chunk before the light of the next chunk has arrived, so one that stands near the edge can be missing there. MCSEEDR always waits for all light.
- In 1.18.2 the game picks colours, markings, young and riders without the seed, for new animals and for mobs in structures. In 1.21.5 this is still so for the coats of cats. Kinds, numbers and places are right, the looks are one of the possible results.
- Animals stand where they appear, sometimes two in one spot. In a world that has been played they have walked on, bred or died, and monsters have joined them.

**Worlds from your computer**

- A world of a version with 3D shows the chunks saved in it, with everything that was built there. The rest comes from the seed and looks as it would in a new world. Where chunks were made by an older version of the game, the edges can show a step.
- A world of a map-only version shows what the seed gives, not what was built.
- In a world with mods the visited places are shown as saved, with similar blocks in place of unknown ones. Land that nobody has visited is shown without the mods, so it can look completely different in the game.

**Water and lava**

- In the 3D view water and lava run until they come to rest, however far that is. A chunk that is made alone, as the command line does, ends its streams 15 blocks from where they start.
- The game lets rising lava wait for a random time and loads chunks in no fixed order. Where water and lava race each other, the stone between them can differ, also between two runs of the game.
- Foam at shores, spray at waterfalls and the tint of shallow water are additions of the effects.

**Mobs and items**

- [MOBS.md](MOBS.md) lists what the mob pictures leave out.
- Trial spawners with a choice of mobs show the most common one. The game picks it without the seed.

**Particles**

- Particles follow the rules of the game tick by tick: how often a block sends one out, how it moves, what it bumps into, when it ends, and how far away it is still shown. The numbers are random there as well, so single sparks differ.
- The game makes most particles around the player. MCSEEDR takes the camera when you walk or fly, and the middle of the view in the orbit and isometric camera.
- Mobs give off none, for example no purple sparks around endermen. Neither do blocks that only do so after something has happened to them, such as a sculk sensor that has heard a step.
- Spray and mist at the foot of waterfalls are additions of the effects.

**Far terrain**

- Up to 256 blocks from the camera the far Overworld is built from the real surface chunks, with plants and buildings, and drawn like the loaded chunks. In four test places fewer than 1 in 5,000 visible blocks differ from finished chunks. Mobs are missing, caves are closed where daylight does not reach within 14 blocks, and ores are left out where hardly any bare stone shows.
- Up to 512 blocks the ground, trees, boulders and houses are the real ones, on columns of 1 or 2 blocks. In most of the biomes tested all 4,096 columns of an area of 64 x 64 blocks match finished chunks, in the others at least 4,047.
- Beyond 512 blocks the Overworld has an approximate surface without caves, grass, flowers, waterfalls or mobs. Up to 1 km the trees of the game grow on it with the seed of the world, so some stand elsewhere than in the chunks. Farther away trees stand in the right density only.
- Villages, temples, monuments, outposts and other buildings are drawn for about 4 km from their real pieces. They are plain blocks without furniture, get coarser with the distance, and sit on the approximate ground beyond 512 blocks. Up to 256 blocks they are complete. Those below the ground are left out.
- In the End the far ground is the real one for about 2 km, and chorus plants stand where the chunks have them. From 1 km on they are left out.
- In the Nether the far rock, its caves and its lava sea are the real ones. Lava falls, ores, vines, fire, small plants and the blobs of basalt, blackstone and gravel are left out, and glowstone does not light the rock around it. The far Nether ends after 768 blocks.

**Maps of other versions**

- Java before 1.18 and Bedrock have biome maps, Bedrock 1.16 and 1.17 slime chunks only. Structures are listed for Java only. Their positions come from Cubiomes and are candidates, not confirmed buildings: place and biome fit, and for End cities the height of the island too, but MCSEEDR cannot build these versions to check the rest. Whether a village up to 1.13 grows large enough to stand is not checked, for example. The app marks candidates with dashed icons, the command line with the words "candidate, not confirmed".
- The seed search uses Cubiomes for every version, because it is fast. It also checks the island under End cities and, from 1.18, the ground under desert pyramids and jungle temples. Open a result in 3D to see the building itself.

[VERSION_SUPPORT.md](VERSION_SUPPORT.md) shows what each version offers.
