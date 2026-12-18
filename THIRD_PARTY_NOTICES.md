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

The embedded default fonts brought in by `egui`/`epaint_default_fonts` are distributed under `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`. License strings reported by `cargo metadata` for transitive crates in `Cargo.lock` include MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, Unicode-3.0, CDLA-Permissive-2.0, Unlicense, OFL-1.1, Ubuntu-font-1.0 and a disjunctive LGPL-2.1-or-later option on at least one crate. This list is a summary, not legal advice; run `cargo metadata --format-version 1` or a license auditing tool against the committed `Cargo.lock` to enumerate exact versions and license texts for redistribution.

## Runtime data

Official Minecraft 1.21.4, 26.3 and 26.4 server data is used at runtime through the `chunker-data` crate. It is downloaded to the user's cache outside the repository and is not redistributed by MCSEEDR. Users are responsible for complying with Mojang's terms when downloading and using that data.
