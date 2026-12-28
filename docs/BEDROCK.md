# Bedrock Edition

MCSEEDR has maps for Bedrock, but no 3D worlds and no structures. For Bedrock 1.18 to 1.21 it shows two things:

- **Biome map of the Overworld.** Bedrock and Java place the same biomes for the same seed, so the map comes from the same code. That of 1.21 has the pale garden, which Bedrock added in 1.21.50. Text seeds work as well.
- **Slime chunks.** On Bedrock they do not depend on the seed: every world has the same pattern.

A Bedrock world from this computer can be [opened like a Java world](VERSION_SUPPORT.md#opening-saves). MCSEEDR takes the seed from it and shows the map.

For Bedrock 1.16 and 1.17 the map shows slime chunks only. Their biomes come from an older generator that no available library reproduces.

## Why there is no 3D world

Bedrock is a separate game with its own code. Terrain, caves, plants, structures, the Nether and the End are generated differently, and the rules are not stored in readable data files as they are in Java. Showing a Java world under a Bedrock label would be wrong, so MCSEEDR leaves these parts out.

Structure positions are left out for the same reason: no source for them covers all types and versions, and none could be checked against real worlds.

None of this is planned. It would take an open implementation of the Bedrock generator with a suitable licence, and chunks from official Bedrock worlds to check it against.
