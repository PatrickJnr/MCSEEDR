# Version support

The tables below are generated from the version registry in `mcseedr-core`. Regenerate them with:

```sh
./target/release/mcseedr versions --edition java --matrix
./target/release/mcseedr versions --edition bedrock --matrix
```

## How to read the matrix

- **Backend** names the implementation that serves the entry. `cubiomes` is the vendored C library. `chunker-worldgen` is the vendored Rust generator used for real Java terrain, features and jar-derived structures. `cubiomes-biomes` maps modern Bedrock Overworld biomes through the shared Java 1.18+ biome model and supplies the fixed Bedrock slime-chunk pattern. `none` means the entry is registered for clarity but has no implementation.
- **Exact** means parity is claimed from the upstream implementation. The chunker-worldgen biome presets are checked against official server reports: 1.21.1 and 1.21.3 have 7,593 entries and 53 biomes (`0xee247c863ca8dde0`), 1.21.4 through 1.21.11 have 7,593 entries and 54 biomes, 26.1 has 7,593 and 54, 26.2 has 7,594 and 55, 26.3 matches 26.2, and 26.4 has 7,595 entries and 57 unique biomes with FNV-1a `0xd54defb71f476318`. Legacy 1.19, 1.19.3, 1.19.4, 1.20.1, 1.20.4 and 1.20.6 presets match their official server reports and jar data; 1.18.2 uses the legacy preset with deep_dark removed and mangrove_swamp mapped to swamp and is covered by official chunk fixtures.
- **Compatible** means real version data or algorithms are used. All 43 Java entries provide Cubiomes or chunker slime chunks using the Java LCG formula. The 21 chunker-worldgen Java entries (1.18.2, 1.19, 1.19.3, 1.19.4, 1.20.1, 1.20.4, 1.20.6, 1.21.1, 1.21.3, 1.21.4, 1.21.5, 1.21.6, 1.21.7, 1.21.8, 1.21.9, 1.21.10, 1.21.11, 26.1, 26.2, 26.3 and 26.4) generate real terrain, heightmaps, caves, structures, features, dimensions, block rendering and spawn from official server data. Bedrock 1.18 to 1.21 use `cubiomes-biomes` for Overworld biome maps and fixed seed-independent slime chunks.
- **Approximate** means a statistic or heuristic. Cubiomes Java entries use it for approximate spawn and 1.18+ structure viability, and for optional relief shading from Cubiomes surface-height estimates. Relief maps are not block terrain and omit caves, features and structures.
- **Unsupported** means no data is produced and no placeholder result is generated. Bedrock terrain, structures, features, caves, spawn, Nether, End and block rendering stay Unsupported. Bedrock 1.16 and 1.17 remain fully Unsupported because their biome generator and seed history differ.
- Matrix version names use the registry labels. CLI `--version` values use entry ids such as `1.18` (1.18.2), `1.19`, `1.19.3`, `1.20` (1.20.6), `1.20.1`, `1.20.4`, `1.21.1`, `1.21.3`, `1.21.4`, `1.21.11`, `26.1`, `26.2`, `26.3`, `26.4`, and `--edition bedrock` selects decoded Bedrock entries (`1.18`, `1.19`, `1.20`, `1.21`).

### Java Edition

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Beta 1.7 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| Beta 1.8 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.0 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.1 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.2 (1.2.5) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.3 (1.3.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.4 (1.4.7) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.5 (1.5.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.6 (1.6.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.7 (1.7.10) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.8 (1.8.9) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.9 (1.9.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.10 (1.10.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.11 (1.11.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.12 (1.12.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.13 (1.13.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.14 (1.14.4) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.15 (1.15.2) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.16.1 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.16 (1.16.5) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.17 (1.17.1) | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.18.2 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |
| 1.19.2 | cubiomes | Compatible | Approximate | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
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

### Bedrock Edition

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Bedrock 1.16 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.17 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.18 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.19 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.20 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.21 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
