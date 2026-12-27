//! Finding the `gw` program and understanding what it prints.
use std::path::{Path, PathBuf};
use std::process::Command;

pub const EXE: &str = if cfg!(windows) { "gw.exe" } else { "gw" };

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The app's own folder for settings and its private copy of the tools.
pub fn support_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("GUIWEAZLE_HOME") {
        return d.into();
    }
    let h = home().unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        h.join("Library/Application Support/GUIWeazle")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map_or(h, PathBuf::from).join("GUIWeazle")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map_or(h.join(".config"), PathBuf::from).join("guiweazle")
    }
}

pub fn private_gw() -> PathBuf {
    support_dir().join("tools").join(if cfg!(windows) { "Scripts" } else { "bin" }).join(EXE)
}

/// Places to look, most trusted first. Apps opened from Finder get a very short
/// PATH, so the usual install folders are listed explicitly.
pub fn candidates(custom: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = custom.into_iter().map(Path::to_path_buf).collect();
    if let Some(p) = std::env::var_os("PATH") {
        v.extend(std::env::split_paths(&p).filter(|d| d.is_absolute()).map(|d| d.join(EXE)));
    }
    if let Some(h) = home() {
        v.push(h.join(".local/bin").join(EXE));
        v.push(h.join(".local/pipx/venvs/greaseweazle/bin").join(EXE));
        v.push(h.join("Library/Application Support/pipx/venvs/greaseweazle/bin").join(EXE));
    }
    v.push(Path::new("/opt/homebrew/bin").join(EXE));
    v.push(Path::new("/usr/local/bin").join(EXE));
    v.push(private_gw());
    v
}

#[derive(Clone, Debug, Default)]
pub struct Tool {
    pub path: PathBuf,
    pub version: String,
    /// Commands this version offers, so newer ones light up by themselves.
    pub actions: Vec<String>,
    pub formats: Vec<String>,
}

fn output(path: &Path, args: &[&str]) -> Option<String> {
    let o = quiet(Command::new(path)).args(args).stdin(std::process::Stdio::null()).output().ok()?;
    Some(format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

pub fn quiet(mut c: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.env("PYTHONUNBUFFERED", "1").env("PYTHONIOENCODING", "utf-8");
    c
}

/// Runs a candidate to make sure it really is the Greaseweazle tool. Several
/// unrelated programs are also called `gw`.
pub fn probe(path: &Path) -> Option<Tool> {
    if !path.is_file() {
        return None;
    }
    let usage = output(path, &["--help"])?;
    let actions = parse_actions(&usage);
    if !["read", "write", "rpm", "convert"].iter().all(|a| actions.iter().any(|b| b == a)) {
        return None;
    }
    let formats = output(path, &["read", "--help"]).map(|h| parse_formats(&h)).unwrap_or_default();
    Some(Tool { path: path.to_path_buf(), version: String::new(), actions, formats })
}

pub fn locate(custom: Option<&Path>) -> Option<Tool> {
    candidates(custom).iter().find_map(|p| probe(p))
}

pub fn parse_actions(usage: &str) -> Vec<String> {
    let Some((_, list)) = usage.split_once("Actions:") else { return vec![] };
    list.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

pub fn parse_formats(help: &str) -> Vec<String> {
    let Some((_, rest)) = help.split_once("FORMAT options:") else { return vec![] };
    rest.split("Supported file suffixes").next().unwrap_or("").split_whitespace().filter(|w| w.contains('.')).map(str::to_string).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub host_tools: String,
    pub connected: bool,
    pub model: String,
    pub firmware: String,
    pub port: String,
    pub new_firmware: Option<String>,
}

pub fn parse_info(text: &str) -> Info {
    let mut i = Info::default();
    for l in text.lines() {
        if let Some((_, v)) = l.split_once("*** New firmware version ") {
            i.new_firmware = v.split_whitespace().next().map(str::to_string);
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim().to_string();
        match k.trim() {
            "Host Tools" => i.host_tools = v,
            "Model" => {
                i.model = v;
                i.connected = true;
            }
            "Firmware" => i.firmware = v,
            "Port" => i.port = v,
            _ => {}
        }
    }
    i
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    Partial,
    Bad,
    /// Captured or written, but not checked against a format.
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackLine {
    pub cyl: u32,
    pub head: u32,
    pub state: State,
    pub good: u32,
    pub total: u32,
    pub retry: bool,
}

pub fn parse_track(line: &str) -> Option<TrackLine> {
    let rest = line.strip_prefix('T')?;
    let (addr, msg) = rest.split_once(':')?;
    let (c, h) = addr.split_whitespace().next()?.split_once('.')?;
    let (cyl, head) = (c.parse().ok()?, h.parse().ok()?);
    let (mut good, mut total) = (0, 0);
    let mut state = State::Done;
    if let Some((frac, _)) = msg.split_once(" sectors)") {
        let (g, t) = frac.rsplit_once('(')?.1.split_once('/')?;
        (good, total) = (g.parse().ok()?, t.parse().ok()?);
        state = match (good, total) {
            (_, 0) => State::Done,
            (g, t) if g == t => State::Good,
            (0, _) => State::Bad,
            _ => State::Partial,
        };
    } else if msg.contains("Giving up") {
        return None;
    }
    Some(TrackLine { cyl, head, state, good, total, retry: msg.contains("Retry #") })
}

/// Which sectors were good, by (cylinder, head).
pub type Grid = std::collections::BTreeMap<(u32, u32), Vec<bool>>;

/// Reads the table gw prints at the end: a row per sector, a column per cylinder in `cyls`.
pub fn parse_grid(text: &str, cyls: &[u32]) -> Grid {
    let mut g = Grid::new();
    let rows = text.lines().skip_while(|l| !l.starts_with("H. S: ")).skip(1);
    for l in rows {
        let Some((head, cells)) = l.split_once(": ").and_then(|(a, b)| Some((a.split_once('.')?.0.parse().ok()?, b))) else { break };
        for (&c, x) in cyls.iter().zip(cells.chars()) {
            if x == '.' || x == 'X' {
                g.entry((c, head)).or_default().push(x == '.');
            }
        }
    }
    g
}

/// "Found 720 sectors of 720 (100%)"
pub fn parse_found(line: &str) -> Option<(u32, u32)> {
    let mut w = line.strip_prefix("Found ")?.split_whitespace();
    let a = w.next()?.parse().ok()?;
    let b = w.nth(2)?.parse().ok()?;
    Some((a, b))
}

pub fn parse_rpm(text: &str) -> Option<f64> {
    text.lines().filter_map(|l| l.trim().strip_prefix("Rate:")?.split_whitespace().next()?.parse().ok()).next_back()
}

/// Pin levels are printed as "Pin 26 is Low (0v)".
pub fn parse_pin_low(text: &str) -> Option<bool> {
    let l = text.lines().find(|l| l.starts_with("Pin "))?;
    Some(l.contains("Low"))
}

/// `gw` exits successfully after some device errors, so the text decides.
pub fn failure(text: &str) -> Option<String> {
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if let Some((_, m)) = l.split_once("Command Failed: ") {
            return Some(m.trim().to_string());
        }
        if l.contains("** FATAL ERROR:") {
            let rest: Vec<_> = lines.map(str::trim).filter(|l| !l.is_empty()).take(4).collect();
            return Some(rest.join(" "));
        }
        if l.starts_with("ERROR: ") || l.starts_with("** UPDATE FAILED") {
            return Some(l.to_string());
        }
        if l.starts_with("gw ") && l.contains(": error: ") {
            return l.split_once(": error: ").map(|x| x.1.to_string());
        }
    }
    None
}

/// Turns `gw`'s terse messages into something a newcomer can act on.
pub fn explain(msg: &str) -> String {
    let m = msg.to_ascii_lowercase();
    let hint = if m.contains("cannot find the greaseweazle") || m.contains("could not open port") {
        "The Greaseweazle isn't answering. Check the USB cable, and close any other floppy program that may be using it."
    } else if m.contains("no index") {
        "The drive didn't see a spinning disk. Check that a disk is in, the lever or door is closed, and the drive has power. If you turned a disk over to read its other side, take it out and put it back with the label up. Many drives can't read a disk that way and may keep spinning, and GUIWeazle can read the other side without turning it."
    } else if m.contains("track 0 not found") {
        "No drive answered. Check the ribbon cable and drive power, or pick another drive position."
    } else if m.contains("write protected") {
        "This disk is write protected. Slide the tab (3.5\") or uncover the notch (5.25\") if you really want to write to it."
    } else if m.contains("failed to verify") {
        "The disk didn't hold what was written. Try another disk, or clean the drive heads."
    } else if m.contains("flux overflow") || m.contains("flux underflow") {
        "The USB connection couldn't keep up. Plug the Greaseweazle straight into the computer instead of a hub."
    } else if m.contains("missing sectors in input image") {
        "The file you chose has unreadable sectors, so gw won't write it."
    } else {
        return msg.to_string();
    };
    format!("{hint}\n\nDetails: {msg}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_lines() {
        let t = parse_track("T39.1 <- Drive 78.1: IBM MFM (9/9 sectors) from Raw Flux (196719 flux in 834.21ms)").unwrap();
        assert_eq!((t.cyl, t.head, t.state, t.good), (39, 1, State::Good, 9));
        let t = parse_track("T3.0: IBM MFM (4/9 sectors) from Raw Flux (1 flux in 2ms) (Retry #1.2)").unwrap();
        assert_eq!((t.state, t.retry), (State::Partial, true));
        assert_eq!(parse_track("T3.0: Raw Flux (1 flux in 2ms)").unwrap().state, State::Done);
        assert_eq!(parse_track("T5.1 -> Drive 10.1: Writing Track (IBM MFM (9/9 sectors))").unwrap().cyl, 5);
        assert!(parse_track("T3.0: Giving up: 5 sectors missing").is_none());
        assert!(parse_track("Track 5: hello").is_none());
    }

    #[test]
    fn sector_table() {
        let g = parse_grid("T1.0: x\nCyl-> 0\nH. S: 57\n0. 0: .X\n0. 1: ..\n1. 0: . \nFound 4 sectors of 5 (80%)\n", &[5, 7]);
        assert_eq!(g[&(7, 0)], [false, true]);
        assert_eq!(g[&(5, 1)], [true]);
        assert!(!g.contains_key(&(7, 1)));
    }

    #[test]
    fn messages() {
        assert_eq!(parse_found("Found 719 sectors of 720 (99%)"), Some((719, 720)));
        assert_eq!(parse_rpm("Rate: 359.790 rpm ; Period: 166.764 ms\n"), Some(359.79));
        assert_eq!(parse_pin_low("Pin 26 is Low (0v)"), Some(true));
        assert_eq!(failure("x\nCommand Failed: GetFluxStatus: No Index\n").unwrap(), "GetFluxStatus: No Index");
        assert_eq!(failure("** FATAL ERROR:\nCannot find the Greaseweazle device\n").unwrap(), "Cannot find the Greaseweazle device");
        assert!(failure("Found 720 sectors of 720 (100%)").is_none());
        assert!(explain("GetFluxStatus: No Index").contains("spinning disk"));
    }

    #[test]
    fn device_info() {
        let i = parse_info("Host Tools: 1.23\nDevice:\n  Port:     /dev/cu.usbmodem1\n  Model:    Greaseweazle V4.1\n  Firmware: 1.6\n\n*** New firmware version 1.7 is available\n");
        assert!(i.connected);
        assert_eq!((i.model.as_str(), i.new_firmware.as_deref()), ("Greaseweazle V4.1", Some("1.7")));
        assert!(!parse_info("Host Tools: 1.23\nDevice:\n  Not found\n").connected);
    }
}
