# Contributing

Reports, ideas and code are welcome.

## Reports and ideas

[Open an issue](https://github.com/PatrickJnr/MCSEEDR/issues/new/choose) and pick the form that fits. For a world that differs from the game, the seed, the version, the coordinates and two pictures are worth more than a long text. Leave out what is private: names of folders, addresses of servers, your own worlds.

Security problems do not belong in an issue. [SECURITY.md](SECURITY.md) says where to send them.

## Code

1. For anything larger than a correction, open an issue first, so that nobody works for nothing.
2. Make a branch from `main` and keep it to one subject. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains the setup, the commands and the tests. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) shows which crate does what and where new code belongs.
3. Before you send it, run what GitHub runs too:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --release --locked
   python tools/check-docs.py
   ```

   Tests that need Minecraft's files skip themselves when those are missing, so a change to the generator or the drawing needs a computer that has them.
4. Open a pull request to `main` and fill in its short form. Commit messages say in one plain sentence what the commit does.

A few rules are firm:

- **No Minecraft files.** Never commit jars, worlds, caches, textures or anything else taken out of the game. [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md#minecraft) names the few tables that are an exception, and no more are added without an agreement in an issue first.
- **Read, do not imitate.** What the official files contain is read from them. A guess that only looks right is not accepted.
- **No comments in code.** Names and small functions have to be enough. Vendored crates keep the style of their authors.
- **No unnecessary dependencies.** The standard library and the crates already in use come first. A new one needs a reason and a licence that fits MIT. Run `python tools/notices.py` afterwards, which lists it in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **British spelling and plain words** in the app and in the documentation.

What you contribute is published under the [MIT licence](LICENSE).
