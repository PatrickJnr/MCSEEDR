# Contributing

Reports, ideas and code are welcome.

## Reports and ideas

[Open an issue](https://github.com/PatrickJnr/MCSEEDR/issues/new/choose) and pick the form that fits. For a world that differs from the game, the seed, the version, the coordinates and two pictures are worth more than a long text. Leave out what is private: names of folders, addresses of servers, your own worlds.

Security problems do not belong in an issue. [SECURITY.md](SECURITY.md) says where to send them.

## Code

1. For anything larger than a correction, open an issue first, so that nobody works for nothing.
2. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains the setup, the commands and the tests. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) shows which crate does what.
3. Send a pull request to `main`. GitHub runs the formatting, the lints, the tests and the check of the documentation.

A few rules are firm:

- **No Minecraft files.** Never commit jars, worlds, caches or pictures taken out of the game files.
- **Read, do not imitate.** What the official files contain is read from them. A guess that only looks right is not accepted.
- **No comments in code.** Names and small functions have to be enough. Vendored crates keep the style of their authors.
- **Licences.** A new dependency needs a licence that fits MIT and an entry in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **British spelling and plain words** in the app and in the documentation.

What you contribute is published under the [MIT licence](LICENSE).
