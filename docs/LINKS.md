# Links

## Official addresses

| What | Address |
| --- | --- |
| Website | <https://mcseedr.grimtech.co.uk/> |
| Download page | <https://mcseedr.grimtech.co.uk/download/> (no files there yet) |
| Releases | <https://github.com/PatrickJnr/MCSEEDR/releases> |
| Privacy page | <https://mcseedr.grimtech.co.uk/privacy/> |
| Repository | <https://github.com/PatrickJnr/MCSEEDR> |
| Problems and ideas | <https://github.com/PatrickJnr/MCSEEDR/issues> |
| Support, privacy and security | <admin@grimtech.co.uk> |

An address that is not in this table is not official.

## Links to seeds

A link such as `mcseedr://seed/2638?x=1051&z=65&dim=end&v=1.21.1` opens a world in MCSEEDR. It works from a website, a chat or a document. The rest of this page describes the format, what a link can and cannot do, and how Windows finds the app.

### Copying a link

The button with the chain copies one. It is in the bar of the open world if the window is at least 800 points wide, under This world, beside saved, recently opened and famous worlds, in the results of the seed search and in the summary of a Minecraft world. Ctrl+K knows it as "Copy a link to this world". The link contains the seed, the dimension, the version and where you are. It contains nothing else: no name, no folder, no number that could be traced.

The seed of a Minecraft world of your own is in the link too. MCSEEDR never sends it anywhere, but whoever gets the link can read it.

Snapshots and Bedrock have no links yet, and the button says so.

### Format

```text
mcseedr://seed/<seed>?x=<x>&z=<z>&dim=<dimension>&v=<version>
```

| Part | Allowed | Without it |
| --- | --- | --- |
| `<seed>` | A whole number from -9223372036854775808 to 9223372036854775807 | Nothing opens |
| `x`, `z` | Whole numbers from -30000000 to 30000000, both or neither | You start at the world spawn |
| `dim` | `overworld`, `nether`, `end` | Overworld |
| `v` | The name of a Java release that MCSEEDR has, such as `1.21.1` | The version MCSEEDR starts with |

A seed is always the number. MCSEEDR turns a word such as `dasboot` into its number before it writes a link.

Every value can be percent-encoded. Unknown names are ignored, so that later versions can add some. If a name appears twice, the first one counts.

### Links that are wrong

| Link | What happens |
| --- | --- |
| Unknown version | The default version opens, and a notice says so |
| Unknown dimension, or a version without a map of it | The Overworld opens, with a notice |
| Only `x` or only `z`, a fraction, a number out of range | The world opens at its spawn, with a notice |
| No seed, or a seed that is not a whole number in range | Nothing opens, with a notice |
| Another word instead of `seed` | Nothing opens, with a notice |
| Broken encoding, control characters, a user name, a port, a fragment, a second address inside, more than 512 characters | Nothing opens, with a notice |

"Nothing opens" means that the world on the screen stays. If MCSEEDR was not running, it starts as usual and shows the notice. A notice closes by itself or with its button and never blocks the window.

### What a link can do

Anyone can write a link, so MCSEEDR trusts none of them. It can choose a seed, a place, a dimension and a version. It cannot do anything else:

- It downloads nothing. If the files of a version are missing, the app offers the download and waits for a click.
- It opens none of your files and folders, changes no setting, starts no update and runs no command. The world appears under your recently opened worlds.
- It does not touch the statistics or the Discord status. Both follow the settings, and a seed from a link is treated like one that was typed.

`crates/core/src/link.rs` is the only place that reads links. It knows the four parts above and drops the rest. Its tests feed it 200,000 damaged links besides the known tricks, and every one either gives a valid world or an error.

### Which copy opens links

Windows asks the registry who opens `mcseedr://`. The entry is `HKEY_CURRENT_USER\Software\Classes\mcseedr`, for one user, without administrator rights.

- **Setup:** makes the entry while it installs. Uninstalling removes it, unless another copy has taken it over.
- **Portable zip and own builds:** make no entry by themselves. Settings, View, has the switch **Open mcseedr:// links with this copy**. It shows who opens links now and names the other copy, or says that the copy is gone.
- **Updates:** leave the entry alone. It points to `current\mcseedr-ui.exe`, and an update exchanges the content of `current` but not its path. If you have switched links off, they stay off.

Switching it off, or uninstalling, removes the whole key. By hand: `reg delete HKCU\Software\Classes\mcseedr`.

Most browsers ask before they open another program. That question comes from the browser, and a website cannot skip it.

### One window

A link goes to the window that is open. The app that Windows starts for the click writes the link into the folder `links` beside the settings, waits until the first window has taken it, and ends. If that takes longer than five seconds, it opens a window of its own. The first window comes to the front and opens the world. A link also arrives if the first window is still starting. If no window is open, the app starts directly with the world of the link.

Starting MCSEEDR again without a link still opens a second window.

### Command line

The app takes the same parts as words. They go through the same check.

```bat
mcseedr-ui.exe --seed 2638 --x 1051 --z 65 --dim end --v 1.21.1
mcseedr-ui.exe "mcseedr://seed/2638?dim=end"
```

### Linux

The app understands links and the words above, but it does not register itself. A desktop entry with `MimeType=x-scheme-handler/mcseedr;` and `Exec=mcseedr-ui %u` does that. This has not been tried.
