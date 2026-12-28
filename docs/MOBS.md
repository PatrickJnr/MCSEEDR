# Mobs

MCSEEDR ships no mob models, textures or animations. Everything comes from the Minecraft client jar of the selected version: a small Java interpreter runs the game's own renderer classes and the app records what they draw. A cow in Java 1.18 therefore looks like a cow in 1.18, and a cold cow in 26.3 looks like the cold cow of 26.3.

![Every entity of Java 26.3 as the game draws it](images/all-mobs.jpg)

## How a mob is read

1. `crates/java/src/jvm` opens the client jar and interprets its bytecode. Vectors, matrices, collections, strings and random numbers are answered by Rust code, everything else runs as Mojang wrote it. Old jars are obfuscated, so `names.txt` maps the few names the reader needs for each version.
2. `crates/java/src/zoo` creates the renderer of an entity type, builds a bare entity, gives it a variant, a pose and gear, and calls `render` or `submit`, whichever the version has. Model parts, items, blocks and loose shapes that reach the game's vertex consumers are written down with their matrices.
3. The recording becomes an `ActorClip`: meshes, one matrix per part and frame, a sheet inside the texture atlas and a finish (cutout, blend, glow, swirl). A clip has 20 frames per second and loops without a visible seam.
4. The renderer draws all mobs of one look with one instanced call. They cast shadows, show up in water reflections and move in step with the game clock.

Clips are made on a background thread and kept in memory; a mob stands still for a moment before it starts to move.

## Coverage

Mobs are drawn in the 23 versions with a 3D world, and in [snapshots](VERSION_SUPPORT.md#java-snapshots). In each of the 23, every entity type with a model has a picture. The numbers include boats, minecarts, arrows, item frames and other entities that are not mobs:

| Version | Entity types drawn |
| --- | --- |
| 1.18.2 | 110 |
| 1.19 and 1.19.2 | 115 |
| 1.19.3 | 116 |
| 1.19.4 and 1.20.1 | 120 |
| 1.20.4 | 122 |
| 1.20.6 and 1.21.1 | 126 |
| 1.21.3 | 146 |
| 1.21.4 | 145 |
| 1.21.5 | 146 |
| 1.21.6 to 1.21.8 | 147 |
| 1.21.9 and 1.21.10 | 148 |
| 1.21.11 and 26.1 | 152 |
| 26.2 | 153 |
| 26.3 | 156 |
| 26.4 and 26.4.1 | 158 |

From 1.21.3 on each kind of wood has a boat type of its own. `mcseedr entities` prints the number for a version, see [Command line](#command-line).

## Looks

A look is the entity name with choices in brackets, for example `cow[variant=cold]`, `sheep[color=lime,baby=true]` or `zombie[head=iron_helmet,mainhand=iron_sword,walking=true]`. The choices are not written down in a table. The reader tries them on the mob and keeps those that change the picture, so each version offers exactly what it has:

| Choice | Examples |
| --- | --- |
| Kind and colour | `variant`, `color`, `markings`, `pattern`, `size`, `biome`, `job`, `level`, `wood` |
| State | `baby`, `sitting`, `sleeping`, `angry`, `aggressive`, `sheared`, `tame`, `charged`, `open`, `rolled_up`, `cracks`, `hangs_on`, `walking` |
| Gear | `mainhand`, `head`, `chest`, `legs`, `feet`, `body`, `saddle`, `collar`, `carried` |
| Contents | `item`, `block`, `text` for dropped items, frames, falling blocks and displays |

Mobs in generated chunks get their look from the entity data that the terrain generator writes: villager type, cat and horse variants, item frame contents, saddles and passengers. This covers the mobs of structures and the animals that the game adds to a new chunk. For those the generator follows the game's own steps: the list of the biome, the ground, the light and the room each kind needs, and then its young, colours and gear. Three more looks exist for blocks that show something from the entity renderers: `banner/...` for banners, `spawner/<mob>` and `trial_spawner/<mob>` for the small spinning mob inside a spawner.

An aggressive mob with a bow, crossbow or trident uses it with the timing of the game: a bow is drawn for 20 ticks, a crossbow for 25, and the next shot follows after three seconds.

## In the app

The Mobs tool shows every entity that the version can draw, with its name from the game's language file. A chosen mob stands in a small landscape that fits it. The bar at the bottom lists its choices.

## Command line

```text
mcseedr entities --version 26.3 --out mobs.png
mcseedr entities --version 1.21.1 --variants --cell 96 --out mobs.png --json
mcseedr entities --version 26.3 --look "fox[variant=snow]" --look "wolf[tame=true,collar=blue]" --out two.png
```

Without `--look` the command draws every entity type once; `--variants` adds one picture for each choice. `--jars-dir` and `--client-jar` select other jars. `--json` lists each look with its layers, parts and size.

## Adding names

New code that asks the game for a class, field or method in quotes needs that name in the table for the obfuscated versions:

```text
python tools/fetch_mappings.py --all-cached
python tools/names.py
python tools/names.py --check
```

`fetch_mappings.py` downloads Mojang's mapping files to the user folder. They may not be redistributed, so the repository only holds the table with the names in use.

## Limits

- Area effect cloud, interaction and marker have no model in the game, so they have no picture. The command names them, the app leaves them out.
- A fishing bobber is shown without its line, because the line needs a player at the other end.
- Text displays show one of four sample words. The game takes the text from the entity data, which only commands create.
- Item frames also lie on floors and hang from ceilings. Paintings only hang on walls, because the game allows nothing else.
- A trial spawner that can hold several mobs shows the most common one. The game picks one without the seed.
- Resource packs change the textures of mobs, not their models.
