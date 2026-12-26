# Version support

The short version: Java 1.18.2 and newer can be explored in 3D, older Java versions and Bedrock have maps.

The tables come from the version list in the program:

```sh
mcseedr versions --edition java --matrix
mcseedr versions --edition bedrock --matrix
```

| Word | Meaning |
| --- | --- |
| Exact | Checked against the lists of the official server and identical |
| Compatible | Made with the real rules or data of this version. [ACCURACY.md](ACCURACY.md) lists known differences |
| Approximate | An estimate, for example whether a structure really fits at a place |
| Unsupported | Not available. The app says so and never shows a stand-in |

`chunker-worldgen` is the full generator, `cubiomes` the map library for older Java versions, `cubiomes-biomes` the same library limited to Bedrock biomes.

## Java Edition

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
| 26.4.1 | chunker-worldgen | Exact | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible | Compatible |

## Bedrock Edition

| Version | Backend | Biomes | Terrain | Heightmaps | Caves | Structures | Structure viability | Features | Overworld | Nether | End | Slime chunks | Spawn | Block rendering |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Bedrock 1.16 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.17 | none | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported |
| Bedrock 1.18 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.19 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.20 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
| Bedrock 1.21 | cubiomes-biomes | Compatible | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Compatible | Unsupported | Unsupported | Compatible | Unsupported | Unsupported |
