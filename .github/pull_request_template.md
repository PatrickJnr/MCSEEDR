## What changes and why

## Checklist

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `python tools/check-docs.py` pass
- [ ] `cargo test --workspace --release --locked` passes, on a computer with the game files if the generator or the drawing changed
- [ ] The documentation and `CHANGELOG.md` say what is new, if users notice it
- [ ] No Minecraft files, no worlds, no comments in the code
