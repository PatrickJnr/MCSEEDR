# Third-party notices

MCSEEDR itself is released under the MIT License. See [LICENSE](LICENSE).

MCSEEDR is not affiliated with Mojang or Microsoft. Minecraft server data is not included in this repository and is downloaded only from the official version manifest when the user explicitly requests it. Minecraft is a trademark of Mojang Synergies AB / Microsoft.

## Vendored Cubiomes

The C sources and tables under `native/cubiomes` come from the xpple Cubiomes fork (`https://github.com/xpple/cubiomes`) of Cubiomes (`https://github.com/Cubitect/cubiomes`), snapshot commit `c46948910da94c7a1cd4747ac1db78474dc1a531`. Small MSVC portability fixes were applied to `rng.h`, `finders.c` and `terrainnoise.c`. The upstream license is preserved at `native/cubiomes/LICENSE` and reproduced here:

```text
MIT License

Copyright (c) 2020 Cubitect

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

`native/cubiomes/mcseedr_shim.c` and `native/cubiomes/mcseedr_shim.h` are original MCSEEDR code under the project MIT License.

## Rust dependencies

Direct dependencies declared by workspace crates:

| Crate | Version series | License |
|---|---|---|
| `chunker-data` | 0.2.1 | MIT OR Apache-2.0 |
| `chunker-worldgen` | 0.2.1 | MIT OR Apache-2.0 |
| `eframe` | 0.38.1 | MIT OR Apache-2.0 |
| `egui` | 0.38.1 | MIT OR Apache-2.0 |
| `egui-wgpu` | 0.38.1 | MIT OR Apache-2.0 |
| `egui-winit` | 0.38.1 | MIT OR Apache-2.0 |
| `wgpu` | 30.0.2 via eframe | MIT OR Apache-2.0 |
| `winit` | 0.30.x via eframe | Apache-2.0 |
| `clap` | 4.x | MIT OR Apache-2.0 |
| `anyhow` | 1.x | MIT OR Apache-2.0 |
| `thiserror` | 1.x and 2.x | MIT OR Apache-2.0 |
| `serde`, `serde_json` | 1.x | MIT OR Apache-2.0 |
| `cc` | 1.x | MIT OR Apache-2.0 |
| `png` | 0.17.x and 0.18.x | MIT OR Apache-2.0 |
| `r-efi` | 6.0.0 and 7.2.0, target-only | MIT OR Apache-2.0 (chosen from MIT OR Apache-2.0 OR LGPL-2.1-or-later) |
| `self_cell` | 1.3.0 | Apache-2.0 (chosen from Apache-2.0 OR GPL-2.0-only) |
| `webpki-roots` | 0.26.11 and 1.0.12 | CDLA-Permissive-2.0 |

The embedded default fonts brought in by `egui`/`epaint_default_fonts` are distributed under `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`. License strings reported by `cargo metadata` for transitive crates in `Cargo.lock` include MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, Unicode-3.0, CDLA-Permissive-2.0, Unlicense, OFL-1.1, Ubuntu-font-1.0 and a disjunctive LGPL-2.1-or-later option on at least one crate. This list is a summary, not legal advice; run `cargo metadata --format-version 1` or a license auditing tool against the committed `Cargo.lock` to enumerate exact versions and license texts for redistribution.

## Selected transitive licence notices

`r-efi` is Copyright (c) the r-efi contributors (`https://github.com/r-efi/r-efi`). MCSEEDR selects the MIT OR Apache-2.0 option from its MIT OR Apache-2.0 OR LGPL-2.1-or-later licence set. It is a target-only dependency and is not linked into the Windows build. The MIT and Apache-2.0 licence texts are the standard texts also listed for the other Rust dependencies.

`self_cell` 1.3.0 is Copyright (c) 2020 L_Blue (`https://github.com/Voultapher/self_cell`). MCSEEDR selects the Apache-2.0 option from its Apache-2.0 OR GPL-2.0-only licence set. The Apache-2.0 licence text is the standard Apache License, Version 2.0 text also listed for the other Rust dependencies.

`webpki-roots` is Copyright (c) the rustls contributors (`https://github.com/rustls/webpki-roots`). The root certificate data is used under the CDLA-Permissive-2.0 agreement (Community Data License Agreement - Permissive, Version 2.0, `https://cdla.dev/permissive-2-0/`). The agreement permits use, modification and sharing of the data and results without restriction, and provides the data "AS IS" without warranties or conditions of any kind.

## Runtime data

Official Minecraft 1.21.4, 26.3 and 26.4 server data is used at runtime through the `chunker-data` crate. It is downloaded to the user's cache outside the repository and is not redistributed by MCSEEDR. Users are responsible for complying with Mojang's terms when downloading and using that data. Player skins and capes fetched by username are downloaded from the Mojang session and profile APIs into the local cache only and are never bundled or committed.
