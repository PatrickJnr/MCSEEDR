# Security

## Reporting a problem

Please do not open an issue. Use **Report a vulnerability** on the [Security page](https://github.com/PatrickJnr/MCSEEDR/security) of the repository, or write to admin@grimtech.co.uk.

Say which version you use, what an attacker could do and how to repeat it. You get an answer as soon as possible, and your name in the release notes if you want that.

## Which versions are looked after

Only the newest release. Corrections come as a new version, and the app offers it by itself.

## What matters most

- Links that begin with `mcseedr://`. Anyone can write one, so a link may only open a view of a seed. It must never read or write files, start a download or change a setting.
- Files from outside: opened worlds, downloaded game files and updates. Worlds are only read, never written. Game files are checked against the sums Mojang publishes, updates against the sums of the release.
- Privacy. Nothing about you, your seeds or your worlds may leave the computer unless you switched it on.

[docs/LINKS.md](docs/LINKS.md) and [docs/UPDATES.md](docs/UPDATES.md) describe how links and updates are checked.
