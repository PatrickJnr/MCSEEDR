# Updates

MCSEEDR tells its users about a new version and installs it after one click. This page explains what happens, what is checked and why it is built this way. Nothing has been released yet, so it describes what the finished app does once there is a release.

## What a user sees

- At the start MCSEEDR asks GitHub once which versions exist. This runs beside everything else, and without a connection nothing is shown. A start through a link skips the question.
- If there is a higher version, a notice appears at the top right with the version, the size of the download, the release notes under **What is new**, a link to GitHub and three buttons:
  - **Update and restart** downloads the new version, checks it, installs it and starts MCSEEDR again.
  - **Later** closes the notice until the next start.
  - **Skip this version** stays quiet until there is an even higher version.
- The download shows its progress and can be cancelled. After a failed or cancelled download the next try starts from the beginning.
- A running export is finished before the restart. Other windows of the same copy are closed. If two windows are asked to update, the second one says that the first is at it already.
- **Check for updates** in the settings under About asks at any time, also for a version that was skipped. The check at the start can be switched off under Privacy.

Nothing is downloaded before the click, and there is no mode that installs by itself.

## Setup, portable zip, own build

| Copy | Place | New version |
| --- | --- | --- |
| Setup | `%LOCALAPPDATA%\GrimTech.MCSEEDR`, for one user, without administrator rights | Installed by the app |
| Portable zip | The folder it was unpacked to | Installed by the app in that folder |
| Own build, or `mcseedr-ui.exe` copied alone | Anywhere | The notice has **Download page** in place of **Update and restart** |

An installed copy and a portable copy never touch each other's folder. They share settings and saved seeds.

The setup has a window of its own in the colours of the app. It says which version is installed and whether it installs, updates, repairs or goes back to an older one, and closes a running MCSEEDR after saying so. It asks two things, usage statistics and Discord status. Both are off until the user switches them on, and a later run shows what was chosen before. `MCSEEDR-windows-x64-setup.exe --silent` installs without a window and without questions, and leaves both choices as they were: off on a new computer.

If MCSEEDR is already installed, the setup also has an **Uninstall** button. The Windows settings open the same window through `current\uninstall.exe`, which is the setup without the app inside. It says what is removed and what stays before anything happens.

## What stays

| Place | Content | During an update |
| --- | --- | --- |
| `current` in the program folder | The programs and their licences | Replaced as a whole |
| `packages` in the program folder | The last package | Replaced |
| `%LOCALAPPDATA%\MCSEEDR` | Settings, saved seeds, places, game files, cache, crash log | Not touched |
| `Pictures\MCSEEDR` | Pictures and maps | Not touched |
| `HKEY_CURRENT_USER\Software\Classes\mcseedr` | Which copy opens [links to seeds](LINKS.md) | Not touched |

MCSEEDR has never kept user data beside its programs, so nothing had to move. The package is called `GrimTech.MCSEEDR` because the installer owns the folder of that name and deletes it when MCSEEDR is uninstalled. With the name `MCSEEDR` that would be the folder with the settings. A test keeps the two names apart.

Uninstalling removes the program folder, the shortcuts and the entry for links. `%LOCALAPPDATA%\MCSEEDR` stays until the user deletes it. The updater writes `%LOCALAPPDATA%\velopack\velopack_GrimTech.MCSEEDR.log`. If installing or uninstalling fails, the window keeps its own log in a folder `mcseedr-setup-…` in `%TEMP%` and shows it with **Show the log**.

## How it works

The framework is [Velopack](https://velopack.io). `crates/ui/src/updates.rs` decides what is asked, offered and accepted. `Update.exe`, which belongs to Velopack and lies beside the `current` folder, swaps the folders.

1. The app reads `https://github.com/PatrickJnr/MCSEEDR/releases/latest/download/releases.win.json`. GitHub answers with the file of the newest release. It lists the packages of that release with version, size, SHA-256 and notes, and the full package of the release before it.
2. Entries with another package name, a file name that contains a path, no valid SHA-256 or more than 500 MB are ignored. So is every version that is not higher than the running one.
3. After the click the app loads the package from `https://github.com/PatrickJnr/MCSEEDR/releases/download/v<version>/`. If the last package still lies in `packages` exactly as it was published, the difference between the versions is enough. If anything about that difference is wrong, the full package is loaded instead.
4. The SHA-256 of the file has to match the list. If it does not, the file is deleted, the notice says so and the old version goes on running.
5. MCSEEDR closes. `Update.exe` unpacks the package, moves `current` away, puts the new folder in its place and starts the new version.

The setup has 67 MB, the full package 47 MB and the portable zip 41 MB. A difference is much smaller. The first update of a portable copy always loads the full package, and so does every update that follows one put together from a difference, because that package has the published content but is compressed differently.

The update check is not telemetry. It works with the statistics switched off. The request carries the address of the file and the name MCSEEDR, but no version, no ID and nothing about the computer. As with every website, GitHub sees the IP address.

## Security

- Only HTTPS is used, and only `github.com` and `*.githubusercontent.com`, where GitHub keeps the files. Every redirect is checked before it is followed.
- The address is part of the program. No setting, file, environment variable or option changes it. A build for tests gets another address when it is compiled, and the release script refuses to pack such a build.
- A package that already lies in `packages` is checked like a download. Velopack can also install waiting packages at the start of a program. That is switched off.
- A lower version is never offered or installed.
- Limits: 4 MB and 20 seconds for the list, 500 MB and one hour for a package, 30 seconds without data.

What this does not cover:

- The SHA-256 protects against damaged and exchanged files. It does not protect against somebody who can publish releases in the repository. The defence there is a GitHub account with two-factor login and [immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases).
- The program folder belongs to the user, as with every installation without administrator rights. Another program that runs as the same user can change MCSEEDR directly, with or without updates.
- If Windows refuses to put the new folder in place, for example because a virus scanner holds it, the program folder can be left incomplete. Running the setup again repairs it. The settings are not involved.

## Why Velopack

It brings an installer without administrator rights, an uninstaller, a portable copy that updates itself and small downloads together, and the program that swaps the files is not the one that is being swapped. The price is the .NET SDK on the computer that packs a release.

MCSEEDR does not use the download code of Velopack. Its `HttpSource` sends the version and an ID of the installation with every check. Its downloads have no time limit, cannot be cancelled and follow redirects without a look at the host. Its `GithubSource` asks the GitHub API, which limits the requests per address. `updates.rs` replaces that part and leaves packing, checking, joining and swapping to Velopack. Velopack also writes a random number to `packages\.betaId` for gradual rollouts. MCSEEDR does not read or send it.

The files are on GitHub and not on the website because a release there keeps its packages, its notes and its tag together.

## Windows warnings and signing

The programs are not signed. Somebody who downloads the setup or the portable zip therefore meets two warnings:

1. **Edge** may say that the file is not commonly downloaded. The way on is the menu with the three dots beside the file, then Keep, Show more and Keep anyway.
2. **Windows** says "Windows protected your PC". The way on is More info, then Run anyway.

Updates inside the app do not go through the browser. On computers with Smart App Control switched on, Windows can block unsigned programs without a way on.

A signature would carry the reputation of a file from version to version.

## Channels

There is one channel. Pre-releases are not offered.

## Not proven yet

- The repository is not public. Until it is, GitHub answers every check with "not found", and MCSEEDR stays quiet at the start. All tests ran against a server on the same computer that answers like GitHub, including its redirects.
- The Windows warnings were not seen on a fresh computer. The steps above come from the documentation of Windows and Edge.
- Everything was tried on Windows 11. Windows 10 and computers with an ARM processor were not tested.
