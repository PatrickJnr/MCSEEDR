## What changes

## How it was checked

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `python tools/check-docs.py` pass
- [ ] `cargo test --workspace --release` passes on a computer with the game files, if the generator or the drawing changed
- [ ] The documentation and `CHANGELOG.md` say what is new
- [ ] No Minecraft files, worlds or comments in the code
