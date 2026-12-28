# Version support

| Version | What MCSEEDR shows |
| --- | --- |
| Java 1.18.2 to 26.4.1 (23 versions) | 3D world and map of all three dimensions, structures, mobs, seed search |
| Java Beta 1.7 to 1.17 (21 versions) | Map, structure candidates, seed search. The Nether from 1.16, the End from 1.9 |
| Java [snapshots](#java-snapshots) since 26.1 | 3D world and map, marked as approximate |
| Bedrock 1.18 to 1.21 | [Biome map](BEDROCK.md) of the Overworld and slime chunks |
| Bedrock 1.16 and 1.17 | Slime chunks |

[ACCURACY.md](ACCURACY.md) says how close the 3D worlds come to the game and how that was checked.

## Every version in detail

The two tables below come from the version list in the program:

```sh
mcseedr versions --edition java --matrix
mcseedr versions --edition bedrock --matrix
```

| Word | Meaning |
| --- | --- |
| Exact | The list of biomes is that of the official server. Single cells can still differ, see [ACCURACY.md](ACCURACY.md#known-differences) |
| Compatible | Made with the real rules or data of this version |
| Approximate | An estimate, for example whether a structure really fits at a place |
| Unsupported | Not available. The app says so and never shows a stand-in |

`chunker-worldgen` is the full generator, `cubiomes` the map library for older Java versions, `cubiomes-biomes` the same library limited to Bedrock biomes.

<details>
<summary>Java Edition, 44 versions</summary>

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Beta 1.7 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| Beta 1.8 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.0 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.1 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.2 (1.2.5) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.3 (1.3.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.4 (1.4.7) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.5 (1.5.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.6 (1.6.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.7 (1.7.10) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.8 (1.8.9) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.9 (1.9.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.10 (1.10.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.11 (1.11.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.12 (1.12.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.13 (1.13.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.14 (1.14.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.15 (1.15.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.16.1 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.16 (1.16.5) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.17 (1.17.1) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.18.2 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19.2 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19.3 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19.4 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.20.1 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.20.4 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.20 (1.20.6) | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.1 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.3 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.4 (Winter Drop) | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.5 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.6 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.7 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.8 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.9 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.10 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.21.11 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 26.1 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 26.2 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 26.3 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 26.4 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 26.4.1 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |

</details>

<details>
<summary>Bedrock Edition, 6 versions</summary>

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Bedrock 1.16 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.17 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.18 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.19 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.20 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.21 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |

</details>

## Java snapshots

Snapshots, pre-releases and release candidates of Java 26.1 and newer open like a release. The version picker lists them under **Snapshots** after you ask Mojang for the list, and so does `mcseedr snapshots`. Older snapshots are not supported: their code has no readable names.

A snapshot is read with the generator of the release it leads to, or with that of the newest release as long as MCSEEDR does not know the next one. Everything else comes from the files of the snapshot itself: the layout of the biomes, noise, surface, features, structures, animals, models, textures and mobs. The page **Version** in the app and `mcseedr snapshots 26.4-snapshot-10` say what that means for one snapshot:

| Entry | Meaning |
| --- | --- |
| Parts of the generator that differ | Classes of the game's world generator that are not those of the release. Without any, the generator is the same. With some, places can differ from the game |
| New blocks | Blocks the release does not have. They have their own models and textures, but the light, collision shape and other facts of the block with the most similar name |
| Left out | Features, structures, surface rules and tags MCSEEDR cannot read. The world is built without them |
| Dimensions that cannot be built | The terrain itself uses something unknown. The app shows the error and no stand-in |

Every aspect counts as Approximate, slime chunks as Compatible. Worlds of snapshots have not been compared with the game. The seed search does not cover them, because its library knows releases only.

These builds were tried, with 27 places in three dimensions each:

| Snapshot | Parts that differ | Result |
| --- | --- | --- |
| 26.1-rc-1, 26.2-pre-6, 26.3-rc-3, 26.4-rc-2, 26.4.1-rc-1 | 0 | The generator of the release |
| 26.4-pre-1, 26.4-snapshot-10, 26.4-snapshot-7, 26.4-snapshot-5 | 2, 27, 55, 64 | All dimensions |
| 26.3-snapshot-1 | 229 | All dimensions |
| 26.1-snapshot-1 | 160 | All dimensions, but only a few mobs have a picture |
| 26.3-snapshot-10, 26.3-snapshot-5 | 41, 132 | All dimensions, without some corals |
| 26.2-snapshot-5, 26.2-snapshot-1 | 56, 107 | All dimensions, without one surface rule |
| 26.1-snapshot-6 | 124 | All dimensions, without trees |
| 26.4-snapshot-3, 26.4-snapshot-1 | 105, 144 | None. Their terrain uses a function that 26.4 no longer has |

## Opening saves

MCSEEDR can open the folder of a Minecraft world and use its seed, version and spawn. Where the seed is depends on the version that saved the world last:

| Saved in | Place of the seed |
| --- | --- |
| Java up to 1.15.2 | `level.dat`, `Data.RandomSeed` |
| Java 1.16 to 1.21.11 | `level.dat`, `Data.WorldGenSettings.seed` |
| Java 26.1 and newer | `data/minecraft/world_gen_settings.dat`, `data.seed`. A copy of `level.dat` alone has no seed |
| Bedrock | `level.dat`, `RandomSeed`, with the bytes in the other order and without compression |

The version comes from the save too. Java 1.19.1, 1.20, 1.20.3, 1.20.5, 1.21 and 1.21.2 are not in the list, because each builds the same world as the version after it: the code and the data that make the world are the same in Mojang's files. Their worlds open as 1.19.2, 1.20.1, 1.20.4, 1.20.6, 1.21.1 and 1.21.3. On the command line `--version 1.20` means 1.20.6 and `--version 1.18` means 1.18.2. For any other version MCSEEDR does not have, it takes the closest later version of the same family, for example 1.20.4 for a world from 1.20.2, and says so. A world newer than every version in the list opens with the newest one. Worlds from before 1.9 do not name their version. MCSEEDR guesses it from the settings in the file and says that as well.

In the versions with a 3D world, chunks that were saved are shown as they are in the save, with everything built there. This covers worlds saved by Java 1.13 or later. Versions with a map only, and Bedrock, show the places of the seed. Blocks of mods are drawn as similar blocks, and the app says how many there are.

What a save cannot tell is how the rest was made. MCSEEDR builds everything that was never visited with one version, so land next to parts that were explored in an older version can meet them with a step, as in the game. World types without normal terrain, such as superflat, amplified and large biomes, show only the saved places of the Overworld, while the Nether and the End are complete. In a version with a map only, or without saved chunks, the app warns first, because it would show the normal terrain of the seed.

## New versions

A new release of Java works only after it has been added, because its generator and blocks have to be checked first. Until then its worlds open with the newest version in the list, and a snapshot opens as described above. [DEVELOPMENT.md](DEVELOPMENT.md#new-game-versions) has the steps.
