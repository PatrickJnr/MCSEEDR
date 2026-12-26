# Bedrock Edition

For Bedrock 1.18 to 1.21 MCSEEDR shows two things:

- **Biome map of the Overworld.** Since 1.18.30 Bedrock and Java use the same seeds and place the same biomes, so the map comes from the same code. Text seeds work as well.
- **Slime chunks.** On Bedrock they do not depend on the seed: every world has the same pattern.

A Bedrock world from this computer can be [opened like a Java world](VERSION_SUPPORT.md#opening-saves). MCSEEDR takes the seed from it and shows the map.

For Bedrock 1.16 and 1.17 the map shows slime chunks only. Their biomes come from an older generator that no available library reproduces.

## Why there is no 3D world

Bedrock is a separate game with its own code. Terrain, caves, plants, structures, the Nether and the End are generated differently, and the rules are not stored in readable data files as they are in Java. Showing a Java world under a Bedrock label would be wrong, so MCSEEDR leaves these parts out.

Structure positions are a special case: some community tools can compute part of them for Bedrock. None covers all types and versions, and none could be checked against real worlds here.

## What would change this

- An open implementation of the Bedrock generator with a licence that allows its use, and
- chunks from official Bedrock worlds to check it against.
