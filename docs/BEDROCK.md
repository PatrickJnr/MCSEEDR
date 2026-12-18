# Bedrock Edition support

MCSEEDR provides honest **Overworld biome maps** for modern Bedrock 1.18, 1.19, 1.20 and 1.21 through the `cubiomes-biomes` backend, plus the real **fixed Bedrock slime-chunk pattern** for those versions. Terrain, heightmaps, caves, structures, features, spawn, Nether, End and block rendering remain `Unsupported` for every Bedrock entry. Bedrock 1.16 and 1.17 use backend `none` and stay fully `Unsupported`.

## What is real

- Modern Bedrock Overworld biome generation matches Java since 1.18.30. It uses the same 64-bit seed handling, the same text-seed hash (`String.hashCode`), the same climate parameter model and the same Overworld biome parameter table.
- The `cubiomes-biomes` backend reuses the validated Cubiomes Java 1.18+ biome model for the selected Bedrock version. Biome queries and biome map tiles are labelled Compatible and include the edition in CLI output.
- Bedrock text seeds are accepted for the 1.18 to 1.21 biome maps and hash like Java. Pre-1.18 Bedrock text seeds are not meaningful for the unsupported older generator.
- Bedrock slime chunks follow the reverse-engineered Bedrock rule: combine chunk coordinates as `(chunkX * 0x1f1f1f1f) ^ chunkZ` in 32-bit unsigned arithmetic, seed MT19937, and accept the chunk when the first output is divisible by 10. Bedrock does not mix the world seed into this rule, so every Bedrock world has the same slime-chunk layout. The CLI `slime --edition bedrock` command reports that fixed pattern. For 1.18 to 1.21 this aspect is labelled Compatible and marked `seed_dependent: false`.
- Bedrock 1.18 to 1.21 maps are only biome grids. They do not draw block terrain, relief, structures or feature blocks. The UI shows a clear biome-only map and the CLI rejects Bedrock terrain and relief requests with a message that the aspect is Unsupported.
- The Biomes panel has a **Slime chunk overlay** checkbox. For Bedrock it tints the fixed seed-independent slime chunks green over the real Overworld biome map and notes that the pattern does not use the world seed. The same checkbox marks Java slime chunks with the seed-dependent Java rule.

## Why terrain and other aspects stay Unsupported

1. **Structures differ.** Bedrock structure grids use their own Mersenne Twister placement, often read only the low 32 seed bits, and have edition-specific rules for villages, strongholds, fortresses and other types. Java Cubiomes structure search is not reused. Community projects such as `bedrock-dev/MCBEStructureFinder` implement parts of this in C++ on top of Cubiomes, but they are not a complete versioned library and were not validated in this build.
2. **Terrain noise and surface rules differ.** Bedrock is not driven by the Java noise settings, density functions and surface rule JSON files that `chunker-worldgen` interprets. Reusing the Java terrain pipeline would produce wrong block terrain.
3. **Caves, features and spawn differ.** Bedrock uses its own generators and version drift across 1.18 to 1.21.
4. **Nether and End differ.** Bedrock Nether seed handling uses only the low 32 seed bits, and the End generator and End city placement differ, so only Overworld biomes are mapped honestly.
5. **Pre-1.18 differs.** Bedrock 1.16 and 1.17 use their own older layered biome generator and seed history, not the Java 1.16 or 1.17 generator. Cubiomes supports Java pre-1.18 biomes only and refuses Bedrock by design. Mapping 1.16 or 1.17 Bedrock through the Java model would produce wrong biomes, so those entries stay Unsupported.

## Other Bedrock generators reviewed

- `bedrock-crustaceans/chorus` was reviewed. It is an Apache-2.0 Rust project with Bedrock world generation, but it is workspace-coupled, depends on generated vanilla data files and exposes no standalone crate or stable ABI that can be vendored cleanly for versioned 1.16 to 1.21 fixtures. Its output could not be validated here without shipping or generating game assets.
- `FragrantResult186/cubiomes-bedrock` is a relabelled fork of upstream Java Cubiomes. It does not implement Bedrock generation, so it was not vendored.
- `cubiomes` upstream explicitly declines Bedrock support. `cubiomes-biomes` therefore remains limited to the validated Java-parity Overworld model for Bedrock 1.18 to 1.21.
- Community Bedrock tools mostly read existing worlds or provide partial seed utilities, not a complete generator with a compatible license, clean interface and versioned test fixtures.
- Round 9 research pass: `Stratum` (Apache-2.0, C++20) runs Java worldgen JSON on Bedrock servers and measured 99.9998% block parity with Java 1.21.11 on sampled chunks, but it has no trees, plants or structures and its carved caves are Java-like rather than Bedrock-identical. `JSPrismarine/@jsprismarine/worldgen` (MIT OR MPL-2.0) implements Java density functions, noise router, aquifers, ore veins and a block-level chunk sampler; its own parity notes say parity stops at the first random draw, so carvers, features, legacy structures, bedrock floor and slime chunks are not reproduced. `cubiomes-bedrock` (MIT) covers biomes and structure placement only and explicitly provides no block-level generation. `MCBEStructureFinder` (MIT), `seedforge` and `MCBE-seedcracker` cover Bedrock structure placement only; `MCBE-seedcracker` is licensed for learning and research only and cannot be vendored. None of these is a seed-accurate Bedrock terrain, feature and structure generator with compatible license and official Bedrock chunk fixtures. Round 10 also checked the pre-1.18 Java terrain route; it confirmed that no reusable pre-1.18 generator covers Bedrock, so Bedrock support and limits are unchanged.

## What would be needed for real Bedrock terrain

- A versioned Bedrock terrain, cave, feature and structure implementation or data schema with a compatible license and clean interface.
- Validation fixtures from official Bedrock worlds for each target version and seed, including biome and block data.
- A clear rule for experimental toggles and platform differences.

Until then, `cubiomes-biomes` is limited to what is verified: Overworld biome maps and the fixed slime-chunk pattern for modern Bedrock 1.18 to 1.21. Nothing is guessed or faked. The Round-11 dimension and export audit keeps Bedrock Nether and End Unsupported, limits the biome-map slime overlay to the Overworld and leaves Bedrock out of textured terrain export. Round 12 downloaded and inspected the Java 1.16.5 and 1.17.1 server jars for a possible pre-1.18 terrain route; both are obfuscated with no `data/minecraft/worldgen` JSON, so pre-1.18 Java also stays map-only and no pre-1.18 Bedrock path is added. Round 13 hardened Java jar download and cache lookup with canonical manifest ids, zip validation, skipped old server entries and plain missing, broken and offline messages; Bedrock support is unchanged: real Overworld biome maps and the fixed slime-chunk pattern for 1.18 to 1.21, and Unsupported for terrain, structures, features, caves, spawn, Nether, End and block rendering.
