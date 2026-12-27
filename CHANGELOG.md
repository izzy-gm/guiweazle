# Changelog

Notable changes to GUIWeazle are listed here, newest first. The layout follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.2] - 2026-12-26

### Fixed

- The text about side B of flippy disks named the wrong head. Side B is read by the drive's upper head, not from below. Nothing changes in how disks are read

## [0.5.1] - 2026-12-26

### Added

- Right-click any text field to cut, copy, paste or select all

### Fixed

- Copy and paste work with other apps, including the **Copy** and **Copy all** buttons in Advanced mode. They only worked inside GUIWeazle
- Web links in the About window open
- Side B of a flippy disk fills in the lower disk of the diagram, and the two are labelled Side A and Side B
- **Back up side B** is no longer offered after side B was backed up
- A name that already has "Side A" in it becomes "Side B" for the second side, instead of getting a second label

## [0.5.0] - 2026-12-26

### Added

- **Combine copies** in Standard mode. If you have the same disk more than once and each one is damaged, choose a flux file from each and GUIWeazle joins the good parts into one flux file and image. No Greaseweazle is needed
- The copies are compared first. Different disks are refused, and small differences, such as saved scores, are listed
- Commodore disks are recognised by their own sector headers instead of by trial. A Commodore 64 disk is no longer confused with a Commodore 128 / 1571 one
- "Flippy" disks, which hold a separate disk on each side for one-headed drives, are recognised. Choose **Side A** or **Side B**. Side B is read by the drive's upper head, so the disk stays in with its label up
- Tracks recorded in an unusual way, as some copy protection is, are reported as such instead of as damage, and no time is spent trying to recover them

### Changed

- Joined tracks are checked as they are made. If a sector is lost because the reads don't line up, the track is joined another way
- Stopping a job, or quitting during one, resets the Greaseweazle so that the drive's motor is switched off
- A read stops within seconds if the drive sends no signal, and says to take the disk out

### Fixed

- The detection result could say that every sample track read correctly when some hadn't

## [0.4.0] - 2026-12-26

### Added

- Choose how long Standard mode keeps trying to recover unreadable sectors. The default is still 5 minutes, there's no upper limit, and 0 skips recovery

### Changed

- Recovery is more persistent. It used to give up on a track after 18 reads with nothing new, usually in about a minute. Now it stops early only when half of the chosen time passes with nothing new

## [0.3.0] - 2026-12-26

### Added

- Standard mode recovers damaged disks. It reads bad tracks again for up to 5 minutes, approaching them from both directions, and joins every good sector it finds into the finished flux file and image
- **Finish now** ends recovery early and saves what was found
- **Try to recover more** starts another round after cleaning the disk or drive, and adds to what was already recovered. It checks first that the same disk is in the drive

### Changed

- Sector counts come from the finished files, not from what was seen while reading
- Backups are put in place only when they're complete, so stopping one no longer leaves partial files, and replacing one keeps the old files until the new ones are ready

### Fixed

- Sectors that `gw` only got on a retry could be missing from the flux file, and from the image when saving both, even though the backup was reported as perfect. **If a disk needed retries with an earlier version, back it up again.** Disks that read cleanly the first time, and backups saved as **Image only**, aren't affected

## [0.2.0] - 2026-12-26

### Added

- Updates from inside the app. GUIWeazle checks once a day and asks before installing anything. You can also check yourself, or turn the daily check off, in the Settings menu
- An update that is ready while a disk is being read or written waits until the job is finished

Versions 0.1.0 and 0.1.1 can't update themselves, so download this one by hand.

## [0.1.1] - 2026-12-26

### Fixed

- The app no longer contains folder paths from the computer it was built on

### Changed

- The release script can publish to GitHub as well as Gitea

## [0.1.0] - 2026-12-26

First version.

### Added

**Standard mode**

- One-button backup that finds the drive, recognises the disk format, copies the disk and checks every sector
- A choice of flux (`.scp`), a disk image, or both
- Writing an image back to a floppy, with a confirmation before anything is erased
- Automatic naming for the next disk in a set, so "Disk 1 of 4" becomes "Disk 2 of 4"
- A warning before an existing backup is replaced
- The option to save flux when the format can't be recognised

**Detection**

- Drive position and speed, and whether a 300 rpm 5.25" drive has 40 or 80 tracks
- Disk format, from a few sample tracks, with a confidence level and a list of formats that share the same layout
- Double stepping for 40-track disks in 80-track drives

**Advanced mode**

- Every command and option in `gw` 1.23, with a preview of the exact command
- The `align` command, enabled when the installed `gw` includes it
- A box for typing any `gw` command
- Console, hex viewer and pulse-timing graph

**Everywhere**

- Live track map of both sides of the disk
- Installation of a private copy of the Greaseweazle tools when `gw` isn't found
- Plain-language explanations of common `gw` errors
- Light, dark and automatic appearance
- About window, with credits for Beta Design and the Greaseweazle project
- Xcode project, and an Installer scheme that makes a disk image
- Apache License 2.0, with attribution and third-party license files
