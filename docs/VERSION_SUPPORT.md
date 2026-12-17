# Version support

The table below is generated from the version registry in `mcseedr-core`. Regenerate it with:

```sh
./target/release/mcseedr versions --edition java --matrix
./target/release/mcseedr versions --edition bedrock --matrix
```

## How to read the matrix

- **Backend** names the implementation that serves the entry. `cubiomes` is the vendored C library; `chunker-worldgen` is the Java 26.3 terrain-stage adapter using official server data; `none` means the entry is registered for clarity but has no implementation.
- **Exact** means parity is claimed from the upstream implementation. Java 26.3 biomes use this label from upstream `chunker-worldgen` oracle tests; the tests were not rerun locally because no JVM was installed.
- **Compatible** means real version data or algorithms are used without a local block-for-block vanilla comparison. Cubiomes maps use Compatible for supported versions; Java 26.3 terrain, heightmaps, caves and dimensions use Compatible for the terrain stage.
- **Approximate** means a statistic or heuristic, such as spawn estimates or 1.18+ structure biome viability.
- **Unsupported** means the operation is not provided. No placeholder results are generated.
- Matrix version names use the registry labels. Command line `--version` values use entry ids such as `1.18`, `1.19.2`, `1.20`, `1.21.4` and `26.3`.

## Java Edition

### Java Edition

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Beta 1.7 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| Beta 1.8 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.0 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.1 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.2 (1.2.5) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.3 (1.3.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.4 (1.4.7) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.5 (1.5.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.6 (1.6.4) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.7 (1.7.10) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.8 (1.8.9) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Approximate | Unsupported |
| 1.9 (1.9.4) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.10 (1.10.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.11 (1.11.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.12 (1.12.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.13 (1.13.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.14 (1.14.4) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.15 (1.15.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Unsupported | Compatible | Compatible | Approximate | Unsupported |
| 1.16.1 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.16 (1.16.5) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.17 (1.17.1) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.18 (1.18.2) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.19.2 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.19 (1.19.4) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.20 (1.20.6) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.21.1 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.21.3 | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.21.4 (Winter Drop) | cubiomes | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Approximate | Unsupported | Compatible | Compatible | Compatible | Compatible | Approximate | Unsupported |
| 1.21.5 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 1.21.8 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 1.21.10 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 1.21.11 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 26.1 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 26.2 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| 26.3 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Unsupported | Unsupported | Unsupported | Compatible | Compatible | Compatible | Unsupported | Unsupported | Unsupported |
| 26.4 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |

Java notes:

- 28 Cubiomes entries cover Beta 1.7 through 1.21.4 (Winter Drop). They provide biome maps, structure candidates, structure viability, slime chunks and approximate spawn only. Terrain, heightmaps, caves, features and block rendering are Unsupported.
- Java 26.3 provides real terrain-stage chunk blocks, heightmaps, caves-stage output as produced by `chunker-worldgen`, and Overworld, Nether and End dimensions. Biomes are Exact; terrain aspects are Compatible. Structures, structure viability, features, slime chunks, spawn and block rendering are Unsupported. The terrain stage does not apply features, structures, the beardifier or lighting.
- Java 1.21.5, 1.21.8, 1.21.10, 1.21.11, 26.1, 26.2 and 26.4 are pending and explicitly Unsupported. The vendored Cubiomes snapshot stops at 1.21.4, and no newer terrain backend is wired yet.

## Bedrock Edition

### Bedrock Edition

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Bedrock 1.16 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.17 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.18 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.19 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.20 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.21 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |

Bedrock entries are registered only to make the support gap explicit. There is no Bedrock seed, biome, structure or terrain implementation yet, and Bedrock text seeds are rejected by the core parser.
