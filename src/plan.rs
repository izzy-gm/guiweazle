//! Turns choices into `gw` command lines.
use crate::formats::{Format, Media};
use crate::settings::Drive;
use std::collections::BTreeMap;

pub fn args<const N: usize>(a: [&str; N]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// 1 for a normal drive, 2 when a 40-track disk sits in an 80-track 5.25" drive.
pub fn step_for(f: &Format, drive: &Drive) -> u32 {
    if f.is_40_track() && drive.media == Media::Five && drive.tracks > 42 {
        2
    } else {
        1
    }
}

pub fn tracks(cyls: u32, heads: u32, step: u32) -> String {
    let h = if heads > 1 { "0-1" } else { "0" };
    let s = if step > 1 { format!(":step={step}") } else { String::new() };
    format!("c=0-{}:h={h}{s}", cyls.max(1) - 1)
}

/// A format plus how it sits in this particular drive.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub format: &'static Format,
    pub step: u32,
    pub cyls: u32,
    /// Reads the underside of a disk that is meant to be turned over, with the head this many
    /// steps from where the track would be on the upper side. Everything runs backwards there.
    pub under: Option<i32>,
}

impl Layout {
    pub fn new(format: &'static Format, drive: &Drive) -> Self {
        let cyls = if format.id == "commodore.1541" { 35 } else { format.cyls };
        Layout { format, step: step_for(format, drive), cyls, under: None }
    }
    pub fn tracks(&self) -> String {
        format!("c={}-{}:h={}{}", self.first(), self.cyls.max(1) - 1, if self.heads() > 1 { "0-1" } else { "0" }, self.place(false))
    }
    pub fn heads(&self) -> u32 {
        if self.under.is_some() { 1 } else { self.format.heads }
    }
    /// The underside's head sits further in, so the outermost tracks are out of its reach.
    pub fn first(&self) -> u32 {
        self.under.map_or(0, |o| (-o).max(0) as u32).div_ceil(self.step.max(1))
    }
    /// Where the head goes for a track.
    pub fn position(&self, cyl: u32) -> u32 {
        (cyl * self.step).saturating_add_signed(self.under.unwrap_or(0))
    }
    /// The part of a track list that maps the disk's tracks to head positions.
    fn place(&self, beside: bool) -> String {
        let mut s = String::new();
        if self.step > 1 {
            s += &format!(":step={}", self.step);
        }
        if self.under.is_some() {
            s += ":hswap";
        }
        let off = self.under.unwrap_or(0) + i32::from(beside);
        if off != 0 {
            s += &format!(":h0.off={off:+}");
            if self.under.is_none() {
                s += &format!(":h1.off={off:+}");
            }
        }
        s
    }
}

pub fn read_flux(l: Option<&Layout>, drive: &Drive, revs: u32, overwrite: bool, out: &str) -> Vec<String> {
    let mut a = args(["read"]);
    if !overwrite {
        a.push("--no-clobber".into());
    }
    a.push(format!("--drive={}", drive.unit));
    a.push(format!("--revs={revs}"));
    match l {
        Some(l) => {
            a.push("--raw".into());
            a.push(format!("--format={}", l.format.id));
            // Damaged tracks are read again afterwards, see rescue.rs. gw's own retries
            // report sectors that its SCP files don't keep.
            a.push("--retries=0".into());
            if l.under.is_some() {
                a.push("--reverse".into());
            }
            a.push(format!("--tracks={}", l.tracks()));
        }
        // Unknown disk: keep everything the drive can reach.
        None => a.push(format!("--tracks={}", tracks(drive.tracks + u32::from(drive.tracks == 80), 2, 1))),
    }
    a.push(out.into());
    a
}

pub fn convert(l: &Layout, overwrite: bool, input: &str, out: &str) -> Vec<String> {
    let mut a = args(["convert"]);
    if !overwrite {
        a.push("--no-clobber".into());
    }
    a.push(format!("--format={}", l.format.id));
    a.push(format!("--tracks={}", format_args!("c={}-{}:h={}", l.first(), l.cyls.max(1) - 1, if l.heads() > 1 { "0-1" } else { "0" })));
    a.push(input.into());
    a.push(out.into());
    a
}

fn some(cyls: &[u32], heads: &[u32]) -> String {
    let list = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    format!("--tracks=c={}:h={}", list(cyls), list(heads))
}

pub fn seek(drive: &Drive, cyl: u32) -> Vec<String> {
    vec!["seek".into(), format!("--drive={}", drive.unit), cyl.to_string()]
}

/// Another read of a few tracks. `beside` shifts the head one step on a double-stepped disk.
pub fn reread(l: &Layout, drive: &Drive, revs: u32, cyls: &[u32], heads: &[u32], beside: bool, out: &str) -> Vec<String> {
    let t = some(cyls, heads) + &l.place(beside);
    let mut a: Vec<String> = vec!["read".into(), format!("--drive={}", drive.unit), format!("--revs={revs}"), "--raw".into(), format!("--format={}", l.format.id), "--retries=0".into()];
    if l.under.is_some() {
        a.push("--reverse".into());
    }
    a.push(t);
    a.push(out.into());
    a
}

pub fn convert_some(l: &Layout, cyls: &[u32], heads: &[u32], input: &str, out: &str) -> Vec<String> {
    vec!["convert".into(), format!("--format={}", l.format.id), some(cyls, heads), input.into(), out.into()]
}

pub fn write(l: Option<&Layout>, drive: &Drive, input: &str) -> Vec<String> {
    let mut a = args(["write"]);
    a.push(format!("--drive={}", drive.unit));
    if let Some(l) = l {
        a.push(format!("--format={}", l.format.id));
        a.push(format!("--tracks={}", l.tracks()));
    }
    a.push(input.into());
    a
}

// ---------------------------------------------------------------------------
// Advanced mode: one description per option drives both the form and the command.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flag,
    Text(&'static str),
    Number(&'static str),
    Choice(&'static [&'static str]),
    Format,
    Tracks,
    DriveUnit,
    Open(&'static str),
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Disk,
    Drive,
    Reading,
    Signal,
    Timing,
    Other,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Disk => "Disk and files",
            Group::Drive => "Drive",
            Group::Reading => "Passes and retries",
            Group::Signal => "Signal",
            Group::Timing => "Delays",
            Group::Other => "Options",
        }
    }
}

pub struct Opt {
    /// The `gw` flag, or a name without dashes for a positional value.
    pub flag: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub group: Group,
}

impl Opt {
    pub fn positional(&self) -> bool {
        !self.flag.starts_with('-')
    }
}

const fn o(flag: &'static str, label: &'static str, kind: Kind, group: Group, help: &'static str) -> Opt {
    Opt { flag, label, help, kind, group }
}

pub struct Action {
    /// Words that start the command, for example `pin get`.
    pub cmd: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub opts: &'static [Opt],
    /// Shown for confirmation when the command can destroy something.
    pub danger: Option<&'static str>,
}

use Group::*;
use Kind::*;

const LEVEL: &[&str] = &["H", "L"];
const DRIVE: Opt = o("--drive", "Drive", DriveUnit, Group::Drive, "A or B on a PC cable, 0 to 3 on a Shugart cable");
const FORMAT: Opt = o("--format", "Format", Kind::Format, Disk, "Disk format. Leave empty to work with raw flux only");
const DEFS: Opt = o("--diskdefs", "Extra definitions", Open("cfg"), Disk, "Your own disk definitions file, for formats gw doesn't know");
const TRACKS: Opt = o("--tracks", "Tracks", Tracks, Disk, "For example c=0-39:h=0-1:step=2. Also accepts hswap and h0.off=+1");
const FAKE: Opt = o("--fake-index", "Fake index speed", Text("300rpm"), Signal, "Pretend index pulses at this speed, for flippy disks or drives without an index signal");
const HARD: Opt = o("--hard-sectors", "Hard-sectored disk", Flag, Signal, "The disk has an index hole for each sector");
const REVERSE: Opt = o("--reverse", "Reverse (flippy)", Flag, Signal, "Reverse the track data, for the back of a flippy disk");
const DENSEL: Opt = o("--densel", "Density pin (2)", Choice(LEVEL), Signal, "Drive pin 2 high (H) or low (L) to select density. Same as --dd");
const TG43: Opt = o("--gen-tg43", "TG43 signal", Flag, Signal, "Generate the TG43 signal some 8\" drives need on pin 2");
const SPEED: Opt = o("--adjust-speed", "Adjust speed", Text("300rpm"), Signal, "Rescale track data to this drive speed");
const PLL: Opt = o("--pll", "PLL", Text("period=5:phase=60"), Signal, "Tune data recovery: period, phase and lowpass");
const CLOBBER: Opt = o("--no-clobber", "Never overwrite", Flag, Disk, "Stop if the output file already exists");

pub const ACTIONS: &[Action] = &[
    Action {
        cmd: "read",
        label: "Read disk",
        help: "Copy a floppy to a file",
        danger: None,
        opts: &[
            FORMAT,
            DEFS,
            o("file", "Save to", Save, Disk, "The extension picks the file type: .scp for flux, .img, .adf, .d64 and so on. Options can follow the name, such as disk.hfe::version=3"),
            CLOBBER,
            TRACKS,
            DRIVE,
            o("--raw", "Keep raw flux", Flag, Reading, "Save the original signal; the format is only used to check the read"),
            o("--revs", "Revolutions", Number("3"), Reading, "How many turns of the disk to record per track"),
            o("--retries", "Retries", Number("3"), Reading, "Extra tries when sectors are missing"),
            o("--seek-retries", "Seek retries", Number("0"), Reading, "Move the head away and back this many times before giving up"),
            DENSEL,
            FAKE,
            SPEED,
            PLL,
            HARD,
            REVERSE,
            TG43,
        ],
    },
    Action {
        cmd: "write",
        label: "Write disk",
        help: "Copy a file to a floppy",
        danger: Some("Everything on the floppy in the drive will be replaced."),
        opts: &[
            o("file", "Image file", Open(""), Disk, "The disk image or flux file to write"),
            FORMAT,
            DEFS,
            TRACKS,
            DRIVE,
            o("--no-verify", "Skip checking", Flag, Reading, "Don't read each track back after writing"),
            o("--retries", "Retries", Number("3"), Reading, "Extra tries when a track doesn't verify"),
            o("--pre-erase", "Erase first", Flag, Reading, "Erase each track before writing it"),
            o("--erase-empty", "Erase empty tracks", Flag, Reading, "Erase tracks that are empty in the image instead of skipping them"),
            DENSEL,
            o("--precomp", "Precompensation", Text("type=mfm:0=0:40=125"), Signal, "Write precompensation, as type and cylinder=nanoseconds pairs"),
            FAKE,
            HARD,
            REVERSE,
            TG43,
        ],
    },
    Action {
        cmd: "convert",
        label: "Convert file",
        help: "Change one kind of disk image into another. No floppy needed",
        danger: None,
        opts: &[
            o("in_file", "From", Open(""), Disk, "The file to convert"),
            FORMAT,
            DEFS,
            o("out_file", "Save to", Save, Disk, "The extension picks the new file type"),
            CLOBBER,
            o("--tracks", "Tracks to read", Tracks, Disk, "Which tracks to take from the input file"),
            o("--out-tracks", "Tracks to write", Tracks, Disk, "Which tracks to put in the output file, if different"),
            SPEED,
            PLL,
            HARD,
            REVERSE,
        ],
    },
    Action {
        cmd: "erase",
        label: "Erase disk",
        help: "Wipe a floppy completely",
        danger: Some("Everything on the floppy in the drive will be wiped. This can't be undone."),
        opts: &[
            DRIVE,
            TRACKS,
            o("--revs", "Passes per track", Number("1"), Reading, "How many turns of the disk to erase for"),
            o("--hfreq", "High-frequency erase", Flag, Signal, "Erase by writing a very fast signal instead of a steady one"),
            FAKE,
        ],
    },
    Action {
        cmd: "rpm",
        label: "Drive speed",
        help: "Measure how fast the drive turns. Needs a disk in the drive",
        danger: None,
        opts: &[DRIVE, o("--nr", "Measurements", Number("1"), Reading, "How many times to measure")],
    },
    Action {
        cmd: "align",
        label: "Alignment",
        help: "Read one track over and over while you adjust the drive",
        danger: None,
        opts: &[
            FORMAT,
            DEFS,
            TRACKS,
            DRIVE,
            o("--reads", "Reads", Number("10"), Reading, "How many times to read the track"),
            o("--revs", "Revolutions", Number("3"), Reading, "Turns of the disk per read"),
            o("--raw", "Raw flux", Flag, Reading, "Use whole index-to-index revolutions"),
            DENSEL,
            FAKE,
            SPEED,
            PLL,
            HARD,
            REVERSE,
            TG43,
        ],
    },
    Action {
        cmd: "clean",
        label: "Clean heads",
        help: "Sweep the heads across a cleaning disk",
        danger: Some("Only continue with a head-cleaning disk in the drive. An ordinary floppy could be damaged."),
        opts: &[
            DRIVE,
            o("--cyls", "Cylinders", Number("80"), Reading, "How many cylinders the drive has"),
            o("--passes", "Passes", Number("3"), Reading, "How many sweeps to make"),
            o("--linger", "Pause (ms)", Number("100"), Reading, "Time to stay at each position"),
        ],
    },
    Action {
        cmd: "seek",
        label: "Move head",
        help: "Move the head to a cylinder",
        danger: None,
        opts: &[
            o("cylinder", "Cylinder", Number("0"), Reading, "Where to move the head"),
            DRIVE,
            o("--motor-on", "Motor on", Flag, Other, "Spin the disk while moving"),
            o("--force", "Allow extreme cylinders", Flag, Other, "Needed beyond cylinder 83. This can push the head against its end stop"),
        ],
    },
    Action {
        cmd: "info",
        label: "Device info",
        help: "Show the connected Greaseweazle and its firmware",
        danger: None,
        opts: &[o("--bootloader", "Bootloader info", Flag, Other, "Show bootloader details (F7 only)")],
    },
    Action { cmd: "bandwidth", label: "USB speed", help: "Check that the USB connection is fast enough", danger: None, opts: &[] },
    Action {
        cmd: "delays",
        label: "Drive delays",
        help: "Show or change timing. Leave everything empty to only show the current values",
        danger: None,
        opts: &[
            o("--select", "Select (µs)", Number(""), Timing, "Wait after selecting the drive"),
            o("--step", "Step (µs)", Number(""), Timing, "Wait between head steps"),
            o("--settle", "Settle (ms)", Number(""), Timing, "Wait after the head arrives"),
            o("--motor", "Motor (ms)", Number(""), Timing, "Wait for the motor to reach speed"),
            o("--watchdog", "Watchdog (ms)", Number(""), Timing, "Switch the drive off after this long without commands"),
            o("--pre-write", "Before write (µs)", Number(""), Timing, "Shortest time from track change to writing"),
            o("--post-write", "After write (µs)", Number(""), Timing, "Shortest time from writing to track change"),
            o("--index-mask", "Index mask (µs)", Number(""), Timing, "Ignore further index pulses for this long"),
        ],
    },
    Action {
        cmd: "pin get",
        label: "Read pin",
        help: "Read the level of an interface pin",
        danger: None,
        opts: &[o("pin", "Pin", Number("26"), Other, "Pin number, for example 26 for track 0"), DRIVE],
    },
    Action {
        cmd: "pin set",
        label: "Set pin",
        help: "Change the level of an interface pin",
        danger: None,
        opts: &[o("pin", "Pin", Number("2"), Other, "Pin number, for example 2 for density"), o("level", "Level", Choice(LEVEL), Other, "H is high (5 V), L is low (0 V)")],
    },
    Action {
        cmd: "reset",
        label: "Reset device",
        help: "Put the Greaseweazle back to its power-on state",
        danger: None,
        opts: &[o("--delays", "Reset delays too", Flag, Other, "Also restore the default drive delays")],
    },
    Action {
        cmd: "update",
        label: "Update firmware",
        help: "Install new firmware on the Greaseweazle",
        danger: Some("Don't unplug the Greaseweazle until the update has finished."),
        opts: &[
            o("--file", "Firmware file", Open("upd"), Other, "Use a file you downloaded instead of the latest release"),
            o("--tag", "Release", Text("v1.6"), Other, "Install one specific release"),
            o("--force", "Allow older firmware", Flag, Other, "Install even if it is older than the current one"),
            o("--bootloader", "Update bootloader", Flag, Other, "Rarely needed. If this fails the device may need repair"),
        ],
    },
];

pub type Values = BTreeMap<String, String>;

pub fn key(a: &Action, opt: &Opt) -> String {
    // The drive choice is shared by every command.
    if opt.flag == "--drive" { "drive".into() } else { format!("{} {}", a.cmd, opt.flag) }
}

/// Builds the command, or explains which required field is empty.
pub fn compose(a: &Action, v: &Values) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = a.cmd.split(' ').map(str::to_string).collect();
    let mut last = vec![];
    for opt in a.opts {
        let val = v.get(&key(a, opt)).map(|s| s.trim()).unwrap_or("");
        if opt.positional() {
            if val.is_empty() {
                return Err(format!("Fill in \"{}\" first.", opt.label));
            }
            last.push(val.to_string());
        } else if val.is_empty() {
            continue;
        } else if opt.kind == Flag {
            out.push(opt.flag.into());
        } else {
            out.push(format!("{}={val}", opt.flag));
        }
    }
    let has = |f: &str| out.iter().any(|a| a.split('=').next() == Some(f));
    if has("--densel") && has("--gen-tg43") {
        return Err("Choose either the density pin or the TG43 signal: both use pin 2.".into());
    }
    out.extend(last);
    Ok(out)
}

/// Splits a typed command line, honouring quotes and backslashes.
pub fn split_line(s: &str) -> Result<Vec<String>, String> {
    let (mut out, mut cur, mut open, mut quote) = (vec![], String::new(), false, None);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => cur.push(c),
            (_, '\\') if !cfg!(windows) => {
                cur.extend(it.next());
                open = true;
            }
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                open = true;
            }
            (None, c) if c.is_whitespace() => {
                if open || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                open = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if quote.is_some() {
        return Err("A quote is missing its partner.".into());
    }
    if open || !cur.is_empty() {
        out.push(cur);
    }
    if out.first().is_some_and(|f| f == "gw") {
        out.remove(0);
    }
    if out.is_empty() { Err("Type a gw command first.".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::find;

    fn five_inch_hd() -> Drive {
        Drive { media: Media::Five, tracks: 80, known: true, rpm: Some(360.0), ..Default::default() }
    }

    #[test]
    fn underside_tracks() {
        let d = Drive { media: Media::Five, tracks: 80, known: true, ..Default::default() };
        let l = Layout { under: Some(-8), ..Layout::new(crate::formats::find("commodore.1541").unwrap(), &d) };
        assert_eq!((l.first(), l.position(4), l.position(34)), (4, 0, 60));
        assert_eq!(l.tracks(), "c=4-34:h=0:step=2:hswap:h0.off=-8");
        let a = reread(&l, &d, 3, &[5], &[0], true, "x.scp").join(" ");
        assert!(a.ends_with("--reverse --tracks=c=5:h=0:step=2:hswap:h0.off=-7 x.scp"), "{a}");
        let n = Layout::new(crate::formats::find("ibm.360").unwrap(), &d);
        assert!(reread(&n, &d, 3, &[5], &[0], true, "x.scp").join(" ").contains("c=5:h=0:step=2:h0.off=+1:h1.off=+1"));
    }

    #[test]
    fn double_steps_only_when_needed() {
        let d = five_inch_hd();
        assert_eq!(step_for(find("ibm.360").unwrap(), &d), 2);
        assert_eq!(step_for(find("ibm.1200").unwrap(), &d), 1);
        assert_eq!(step_for(find("ibm.360").unwrap(), &Drive { tracks: 40, ..d }), 1);
        assert_eq!(step_for(find("ibm.1440").unwrap(), &Drive::default()), 1);
    }

    #[test]
    fn backup_command() {
        let f = find("ibm.360").unwrap();
        let l = Layout::new(f, &five_inch_hd());
        let a = read_flux(Some(&l), &five_inch_hd(), 3, false, "x.scp").join(" ");
        assert_eq!(a, "read --no-clobber --drive=A --revs=3 --raw --format=ibm.360 --retries=0 --tracks=c=0-39:h=0-1:step=2 x.scp");
    }

    #[test]
    fn typed_lines() {
        assert_eq!(split_line("gw read 'my disk.scp' --raw").unwrap(), ["read", "my disk.scp", "--raw"]);
        assert!(split_line("read 'oops").is_err());
    }
}
