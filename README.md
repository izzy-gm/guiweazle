# GUIWeazle

A friendly app for the [Greaseweazle](https://github.com/keirf/greaseweazle), the USB adapter that reads and writes floppy disks at the magnetic flux level. GUIWeazle runs the official `gw` program for you, so you get the same results without the command line.

## Two modes

**Standard** is for anyone with a box of old disks. Choose the disk size, type a name, and click **Back up this disk**. GUIWeazle finds the drive, works out the disk format, copies the disk and checks every sector. It saves an exact flux copy, an everyday disk image, or both. It can also write an image back to a floppy.

**Advanced** puts every `gw` command and option on screen, with a live track map, a console, a hex viewer and a pulse-timing graph. It always shows the exact command it is about to run, so you can copy it into a terminal.

## What it needs

- A Greaseweazle with a floppy drive
- macOS 13 or newer. The code is portable, but Windows and Linux are not tested yet
- `gw`. If you don't have it, GUIWeazle offers to install version 1.23 into its own folder. On a Mac that needs Apple's free command line tools

## Building

You need [Rust](https://rustup.rs) 1.95 or newer.

```
cargo run --release
```

### A signed Mac app

1. Copy `macos/Local.xcconfig.example` to `macos/Local.xcconfig` and enter your team ID. Git ignores that file. If you choose a team inside Xcode instead, Xcode writes your team ID into the project file, so check before you commit.
2. Open `GUIWeazle.xcodeproj` in Xcode.
3. Choose **Product > Archive**, then **Distribute App**.

Rust from Homebrew only builds for the kind of Mac you are using, so Xcode shows a warning and skips the other kind. Use Rust from rustup.rs to make one app for both Intel and Apple Silicon.

The app is not sandboxed, because it has to start `gw` and reach the USB port. It can be notarized for direct download, but not sold in the Mac App Store.

## How detection works

**Drive.** GUIWeazle tries each drive position and measures the speed. A 5.25" drive turning at 300 rpm could have 40 or 80 tracks, so the head is sent to cylinder 60 and then 50 steps back. A 40-track drive hits its end stop on the way in, so it arrives back at track 0, which the drive reports. The disk size can't be measured, which is why the app asks.

**Disk format.** A few tracks are read on both sides. GUIWeazle decodes the sector headers, compares the layout with a table of the formats `gw` supports, and looks for a DOS, Atari ST or MSX boot sector. The best matches are then checked by asking `gw` to decode the sample. Formats without PC-style headers, such as Commodore, Apple and Macintosh, are recognised by trying them. Some systems share the same layout, so the app lists the alternatives.

## Tests

```
cargo test --release
```

Tests that need the real `gw` are skipped if it isn't installed. `tests/fake_gw.py` stands in for the hardware, and uses the real `gw` to encode and decode.

## Credits

Greaseweazle and its host tools are by Keir Fraser and are in the public domain. The format table was generated from their disk definitions. The Inter and JetBrains Mono fonts are used under the SIL Open Font License; see `assets/fonts`.

GUIWeazle is an independent project and is not affiliated with Greaseweazle.
