MCSEEDR for Windows x64
=======================

MCSEEDR is a Minecraft seed explorer and 3D world viewer with real Java chunker-worldgen terrain, vanilla box-model entities, a full structure finder and Bedrock 1.18 to 1.21 biome maps.

Requirements
------------
- Windows 10 or 11 x64 with a desktop GPU and a graphics driver supported by wgpu.
- No Java runtime is needed.
- Internet access only when you choose to download an official Mojang server jar for real Java terrain.

Run
---
- Double-click mcseedr-ui.exe to open the viewer. Select a version, keep the default seed dasboot or enter your own, choose a dimension, then press Load.
- Run mcseedr.exe from a terminal for CLI queries. Run mcseedr.exe --help for the command list. Example:

    mcseedr.exe terrain --version 26.4 --seed dasboot --chunk-x 0 --chunk-z 0
    mcseedr.exe versions --edition java --matrix

Data and assets
---------------
- Raw game assets, server jars and worlds are not included in this package. See ASSETS.txt for where MCSEEDR reads or downloads them.
- Textured blocks and entity models use your local Minecraft assets or an official client jar at runtime. Without assets, blocks use registry map colours and entities use coloured stand-ins.
- MCSEEDR is not affiliated with Mojang or Microsoft. Minecraft is a trademark of Mojang Synergies AB / Microsoft.
- License: MIT. Third-party notices are in THIRD_PARTY_NOTICES.md and LICENSE.

Documentation
-------------
The full README, accuracy notes, research notes and generated version support matrix are in the MCSEEDR repository.
