# GUIWeazle

**Back up and write floppy disks with a [Greaseweazle](https://github.com/keirf/greaseweazle), without the command line.**

Made by [Beta Design](https://www.betagrafico.com).

The Greaseweazle is a USB adapter that reads and writes floppy disks at the magnetic flux level. GUIWeazle is an app for it, written in Rust. It runs the official `gw` program for you, so the results are the same as typing the commands yourself.

![Standard mode after a successful backup](docs/standard.png)

> **Early version.** GUIWeazle works with real Greaseweazle hardware, but there are many kinds of drives and disks out there. Try writing and erasing on a floppy you don't need first.

## Contents

- [Features](#features)
- [Requirements](#requirements)
- [Getting started](#getting-started)
- [Standard mode](#standard-mode)
- [Advanced mode](#advanced-mode)
- [Supported disks](#supported-disks)
- [How detection works](#how-detection-works)
- [Updates](#updates)
- [Troubleshooting](#troubleshooting)
- [Building](#building)
- [Project layout](#project-layout)
- [Tests](#tests)
- [Contributing](#contributing)
- [License](#license)
- [Credits](#credits)

## Features

- **One-button backup.** GUIWeazle finds the drive, recognises the disk, copies it and checks every sector.
- **Flux, image or both.** Keep an exact copy of the disk's signal, an everyday file for emulators, or both from a single read.
- **Two modes.** Standard asks three questions. Advanced has every `gw` 1.23 command and option.
- **Live track map.** See both sides of the disk fill in as each track is read.
- **Careful with your disks.** Writing and erasing always ask first, and existing backups aren't replaced without a warning.
- **Keeps itself up to date.** GUIWeazle checks for new versions once a day and asks before installing one.
- **Sets itself up.** If `gw` isn't on your computer, GUIWeazle offers to install a private copy.

## Requirements

- A Greaseweazle with a floppy drive connected and powered
- macOS 13 or newer. The code is written to be portable, but Windows and Linux builds aren't tested yet
- `gw`, the Greaseweazle host tools. GUIWeazle uses the copy you already have, or installs version 1.23 in its own folder

Installing the private copy needs Python 3.8 or newer and an internet connection. On a Mac, Apple's free command line tools are also required, and GUIWeazle can open their installer.

## Getting started

1. Download [GUIWeazle.dmg](https://github.com/izzy-gm/guiweazle/releases/latest/download/GUIWeazle.dmg), open it, and drag GUIWeazle to your Applications folder.
2. Connect the Greaseweazle and the drive, then open GUIWeazle.
3. If it asks to set up the tools, click **Install the tools**.
4. Check that the top right corner says your Greaseweazle is connected. If you plug it in later, click **Check again**.
5. Put a disk in the drive and follow the steps below.

If the disk matters, write protect it before you start. Slide the tab open on a 3.5" disk, or cover the notch on a 5.25" disk.

## Standard mode

### Back up a disk

1. Choose the disk size.
2. Leave the format on **Detect automatically**, or pick it yourself if you know it.
3. Type a name, choose a folder, and choose what to save.
4. Click **Back up this disk**.

| Save | What you get | Good for |
|---|---|---|
| **Both** | A `.scp` flux file and a disk image | Archiving. This is the default |
| **Flux only** | An exact copy of the disk's signal (`.scp`) | Copy-protected, damaged or unknown disks |
| **Image only** | The disk's sectors, such as `.img`, `.adf` or `.d64` | Everyday use in emulators |

When it finishes, **Perfect copy** means every sector read correctly. **Next disk** clears the way for another one and counts the name up, so "Disk 1 of 4" becomes "Disk 2 of 4".

#### Disks with a separate disk on each side

Many Commodore 64 disks were made for drives with one head: you turn the disk over to use the other side. GUIWeazle recognises these "flippy" disks and lets you choose **Side A** or **Side B**. **Leave the label up for both.** Side B is read by the drive's upper head, and played backwards.

The upper head of a normal drive sits four tracks further in, so tracks 1 to 4 of side B are out of its reach, and the result says so. Turning the disk over doesn't usually help: most drives need to see the disk's index hole, which is then in the wrong place. A drive modified for flippy disks can read all of side B, with the label up or down, using Advanced mode.

#### Copy protection

Some tracks were recorded in an unusual way on purpose, often as copy protection. If a track has a clean signal but no normal sectors, GUIWeazle lists it separately and doesn't treat it as damage. The flux file keeps such tracks. An image such as `.d64` can't, so a protected program may not start from the image.

#### Damaged disks

If some sectors can't be read, GUIWeazle reads those tracks again by itself. It moves the head in from both directions, and on a 40-track disk in an 80-track drive it also tries half a track to the side. Every good piece is joined into the same files:

- The flux file gets the turns of the disk that hold the recovered sectors. They are real reads, with nothing filled in or guessed. The file grows if a track needs more turns than the others.
- The image is made from that flux file, so both have the same sectors.
- The finished files are checked again before the result is shown.

Step 3 has the longest time to spend on this. It starts at 5 minutes and can be as long as you like, though more reading also wears a fragile disk. Recovery stops early once everything is recovered, or if half of that time passes with nothing new. Tracks where nothing can be read get fewer tries, because they are often just unformatted.

Set it to 0 to skip recovery. You can still start it from the result with **Try to recover more**, which then takes up to 5 minutes.

**Finish now** saves what has been recovered so far. **Stop** ends without saving.

| Result | Meaning |
|---|---|
| **Perfect copy** | Every sector read correctly the first time |
| **Good copy** | Every normal sector read correctly, but some tracks are protected. They are listed |
| **Saved, but not complete** | Everything the drive could reach read correctly, but some tracks of side B were out of reach |
| **Fully recovered** | Some sectors needed more reads, and the files are complete |
| **Saved, with gaps** | Some sectors are still missing. The tracks are listed |

After **Saved, with gaps**, try cleaning the disk or the drive heads, put the same disk back in, and click **Try to recover more**. New reads are added to what was already recovered. This is possible until you start another backup, click **Next disk**, or quit.

### Combine copies

If you have the same disk more than once, each one may be damaged in a different place. **Combine copies** joins the good parts into one flux file and image. It works with flux files you already have, so no Greaseweazle is needed.

1. Click **Add flux files…** and choose an `.scp` file from each disk.
2. Leave the format on **Detect automatically**, or pick it yourself.
3. Check the name and folder, then click **Combine the copies**.

The most complete copy is the starting point, and the others fill its gaps. Only real reads are used, and your files are never changed.

GUIWeazle compares everything the copies have in common before it joins them:

- **Different disks are refused.** If more than 5% of the data doesn't match, nothing is saved.
- **Small differences are listed.** They can happen when one of the disks was saved to. The most complete copy's version is kept where possible, and the result says so if not. Check these before you rely on the result, because the data around them may belong together.

Disk images can't be combined, because they don't record which sectors were read properly.

### Write a disk

Switch to **Write a disk**, choose an image file, and check the format. GUIWeazle asks you to confirm before it replaces what's on the floppy, and `gw` checks each track after writing when the file type allows it.

A 40-track disk written in an 80-track 5.25" drive may not read reliably in an original 40-track drive, because the newer drive writes narrower tracks.

## Advanced mode

![Advanced mode](docs/advanced.png)

Choose a command along the top, fill in its options on the left, and run it from the bottom bar. The bar always shows the exact command, and **Copy** puts it on the clipboard for use in a terminal. Hold the pointer over any option to see what it does and which `gw` flag it sets.

| Group | Commands |
|---|---|
| Disks and files | Read, write, convert, erase |
| Drive | Measure speed, align, clean heads, move head |
| Greaseweazle | Device info, USB speed, delays, read pin, set pin, reset, update firmware |
| Anything else | **Type a command** runs `gw` exactly as you type it |

**Alignment** is only available if your version of `gw` includes it.

The middle of the window has three views:

- **Console** shows everything `gw` prints
- **Image** shows the bytes of a disk image
- **Flux** graphs the pulse timing of a track in an `.scp` file. Clean disks show a few sharp peaks

## Supported disks

GUIWeazle can read and write every format that your version of `gw` supports. These include:

- **PC:** 160 KB to 2.88 MB, including DMF
- **Amiga:** 880 KB and 1.76 MB
- **Atari:** ST and 8-bit
- **Commodore:** 1541, 1571, 1581 and CMD FD series
- **Apple:** Apple II, and Macintosh 400 KB and 800 KB
- **Acorn:** DFS and ADFS
- **Others:** MSX, ZX Spectrum, PC-98, TRS-80 CoCo, Kaypro, Osborne, DEC, and several samplers and keyboards

A disk in an unknown format can still be saved as flux.

## How detection works

### Drive

GUIWeazle tries each drive position and measures the speed. A 5.25" drive turning at 300 rpm could have 40 or 80 tracks. To tell which, the head is sent to cylinder 60 and then 50 steps back. A 40-track drive reaches its end stop on the way in, so it arrives back at track 0, which the drive reports.

The hardware has no way to report the size of the disk, which is why the app asks.

### Disk format

1. A few tracks are read from both sides.
2. The sector headers are decoded and compared with a table of known formats.
3. The first sector is checked for the details that DOS, Atari ST and MSX disks keep there.
4. The best matches are confirmed by asking `gw` to decode the sample.

Formats without PC-style headers, such as Commodore 1541, Apple II and Macintosh, are recognised by trying each one.

Some systems use exactly the same layout, so detection is a best guess. The app shows how sure it is and lists the other formats that fit. For disks like these, the flux copy is the same whichever one you pick.

## Updates

GUIWeazle looks for a new version once a day and shows you what changed. Nothing is installed until you say so. To check yourself, choose **GUIWeazle > Check for Updates…** or use the Settings menu, where you can also turn the daily check off.

If a disk is being read or written when you install an update, the app waits for the job to finish before it restarts. Every update is signed, and copies that don't match the signature are refused.

## Troubleshooting

| What you see | What to try |
|---|---|
| **Greaseweazle not connected** | Check the USB cable, close other floppy programs, then click **Check again** |
| **The drive didn't see a spinning disk** | Check that the disk is in, the lever or door is closed, and the drive has power |
| **No drive answered** | Check the ribbon cable and drive power. Under **Set the drive myself**, try another position |
| **This disk looks blank or unformatted** | Check that the disk is the right way up, then try cleaning the drive heads |
| **The format wasn't recognised** | Click **Save flux anyway**, or choose the format yourself |
| **Saved, with gaps** | Clean the disk or the drive heads, then click **Try to recover more**. If you have another copy of the disk, back it up too and use **Combine copies** |
| **This looks like a different disk** | Put the damaged disk back in. Nothing was changed |
| **Not connected, with more than one Greaseweazle** | Enter the port under **Settings > Device port** |

The console in Advanced mode has the full `gw` output from the last job, including jobs started in Standard mode.

### Where settings are kept

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/GUIWeazle` |
| Windows | `%APPDATA%\GUIWeazle` |
| Linux | `~/.config/guiweazle` |

The private copy of `gw` is in the `tools` folder there. Deleting the whole folder resets the app and doesn't touch your backups.

GUIWeazle doesn't collect any information about you. It goes online to look for updates on GitHub once a day, which you can turn off, and to install the tools. `gw` itself checks for new firmware, and downloads it if you choose to update.

## Building

You need [Rust](https://rustup.rs) 1.95 or newer.

```
cargo run --release
```

### Mac app

1. Install Xcode and open `GUIWeazle.xcodeproj`.
2. Select the GUIWeazle target. Under **Signing & Capabilities**, choose your own team and bundle identifier. The ones in the project belong to Beta Design.
3. Choose **Product > Run**.

### Publishing a release

```
sh macos/version.sh 1.2.3    # set the version, raise the build number, start a changelog entry
# describe the changes in CHANGELOG.md, then commit
sh macos/release.sh          # build, sign, notarize and publish
```

`release.sh` publishes to GitHub, where installed copies look for updates, and to the project's Gitea server. It needs:

- a paid Apple developer account, signed in under **Xcode > Settings > Accounts**
- the [`gh`](https://cli.github.com) program, signed in with `gh auth login`
- the update signing key, in the login keychain under the account name `guiweazle`

Each GitHub release has three files:

| File | Purpose |
|---|---|
| `GUIWeazle.dmg` | The installer. The name never changes, so websites can link to the latest version |
| `GUIWeazle.dmg.sha256` | Its checksum |
| `appcast.xml` | Tells installed copies the current version, what changed, and the installer's signature |

To make only the disk image, build the **Installer** scheme in Xcode. It uses the notarized app in `dist` if there is one, or the app Xcode has just built.

#### The update key

Updates are handled by [Sparkle](https://sparkle-project.org). `macos/setup-updates.sh` creates the signing key once and puts its public half in `macos/Info.plist`. **Keep a private backup of the key, and never put it in the repository.** Installed copies only accept updates signed with it, so if it's lost they can't be updated. Don't change `SUPublicEDKey` or `SUFeedURL` for the same reason.

If you publish your own version of GUIWeazle, use your own feed address and key.

Rust from Homebrew only builds for the kind of Mac you're using, so Xcode shows a warning and skips the other kind. Use Rust from rustup.rs to make one app for both Intel and Apple Silicon.

The app isn't sandboxed, because it has to start `gw` and reach the USB port. It can be signed and notarized for direct download, but the Mac App Store requires sandboxing.

## Project layout

| Path | Contents |
|---|---|
| `src/gw.rs` | Finds `gw` and reads its output |
| `src/task.rs` | Runs jobs in the background, with cancelling |
| `src/plan.rs` | Builds `gw` commands and describes every Advanced option |
| `src/flow.rs` | The Standard mode backup and write jobs |
| `src/rescue.rs` | Recovers damaged disks and joins the good reads |
| `src/combine.rs` | Compares and joins copies of the same disk |
| `src/detect.rs` | Drive and format detection |
| `src/scp.rs`, `src/scp_raw.rs` | Read flux files, decode sectors, and write joined flux |
| `src/formats/` | Format names, layouts and detection signatures |
| `src/install.rs` | Installs the private copy of `gw` |
| `src/update.rs` | App updates |
| `src/ui/` | The interface, built with [egui](https://github.com/emilk/egui) |
| `macos/` | Mac app settings, icon, and the build and release scripts |
| `tests/` | Integration tests and the simulated hardware |
| `tools/make_icon.py` | Draws the app icon |
| `tools/third_party.py` | Lists the licenses of the libraries in the app |

## Tests

```
cargo test --release
```

Tests that need the real `gw` are skipped if it isn't installed. `tests/fake_gw.py` stands in for the Greaseweazle, the drive and the floppy, and uses the real `gw` to encode and decode. It needs Python 3.

The tests check that:

- Advanced mode has every option that `gw` offers, and `gw` accepts the commands it builds
- 30 combinations of disk and drive are recognised
- a one-button backup matches the original disk byte for byte
- cancelling stops a job quickly

## Contributing

Bug reports and changes are welcome. For a disk that isn't recognised or doesn't read, please include:

- the console output, using **Copy all** in Advanced mode
- your drive type and Greaseweazle model
- what you expected the disk to be

Before sending a change, run `cargo test --release` and `cargo clippy --all-targets`, and add a line to an **Unreleased** section at the top of [CHANGELOG.md](CHANGELOG.md). Unless you say otherwise, contributions are covered by the license below.

## License

Copyright 2026 [Beta Design](https://www.betagrafico.com).

GUIWeazle is available under the [Apache License 2.0](LICENSE). You can use, change and share it, including commercially. If you pass it on, you need to include the license, keep the copyright and [NOTICE](NOTICE) attributions, and say which files you changed.

## Credits

- GUIWeazle is made by [Beta Design](https://www.betagrafico.com)
- [Greaseweazle](https://github.com/keirf/greaseweazle) and its host tools are by Keir Fraser and are in the public domain. The format table was generated from their disk definitions
- [Inter](https://github.com/rsms/inter) and [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) are used under the SIL Open Font License. See `assets/fonts`
- [Sparkle](https://sparkle-project.org) installs updates
- The Rust libraries built into the app are listed in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)

GUIWeazle is an independent project and isn't affiliated with Greaseweazle.
