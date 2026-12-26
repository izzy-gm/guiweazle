//! Tests that need the real `gw` program. They are skipped when it isn't installed.
use guiweazle::detect;
use guiweazle::formats::{find, Media};
use guiweazle::plan::{self, compose, Kind, ACTIONS};
use guiweazle::settings::Drive;
use guiweazle::task::{Res, Stop, Task};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

static ENV: Mutex<()> = Mutex::new(());

fn real_gw() -> Option<PathBuf> {
    guiweazle::gw::locate(None).map(|t| t.path)
}

macro_rules! need_gw {
    () => {
        match real_gw() {
            Some(p) => p,
            None => {
                eprintln!("skipped: gw is not installed");
                return;
            }
        }
    };
}

fn run<T: Send + 'static>(gw: &Path, f: impl FnOnce(&guiweazle::task::Ctx) -> Res<T> + Send + 'static) -> Res<T> {
    let t = Task::spawn(gw.to_path_buf(), String::new(), || {}, f);
    loop {
        if let Some(r) = t.finished() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn fake() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_gw.py")
}

fn output(gw: &Path, a: &[String]) -> String {
    let o = Command::new(gw).args(a).output().unwrap();
    String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned()
}

/// Every flag gw offers must be reachable in Advanced mode, and the other way round.
#[test]
fn advanced_mode_covers_every_option() {
    let gw = need_gw!();
    let tool = guiweazle::gw::probe(&gw).unwrap();
    for cmd in &tool.actions {
        assert!(ACTIONS.iter().any(|a| a.cmd.split(' ').next() == Some(cmd.as_str())), "gw {cmd} has no screen");
    }
    for a in ACTIONS.iter().filter(|a| tool.actions.iter().any(|c| Some(c.as_str()) == a.cmd.split(' ').next())) {
        let mut args: Vec<String> = a.cmd.split(' ').map(str::to_string).collect();
        args.push("--help".into());
        let help = output(&gw, &args);
        let opts = help.split_once("options:").unwrap().1;
        for line in opts.lines().filter(|l| l.starts_with("  -")) {
            let names: Vec<&str> = line.split([' ', ',']).filter(|w| w.starts_with("--")).collect();
            if names.iter().any(|n| ["--help", "--device"].contains(n)) || names.is_empty() {
                continue;
            }
            assert!(a.opts.iter().any(|o| names.contains(&o.flag)), "gw {}: {names:?} is missing", a.cmd);
        }
        for o in a.opts.iter().filter(|o| !o.positional()) {
            assert!(help.contains(o.flag), "gw {} doesn't have {}", a.cmd, o.flag);
        }
    }
}

/// With every field filled in, gw must accept the command line as far as looking for the device.
#[test]
fn composed_commands_are_accepted() {
    let gw = need_gw!();
    let tool = guiweazle::gw::probe(&gw).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let img = dir.path().join("in.img");
    std::fs::write(&img, vec![0u8; 1474560]).unwrap();
    for a in ACTIONS.iter().filter(|a| tool.actions.iter().any(|c| Some(c.as_str()) == a.cmd.split(' ').next())) {
        let mut v = plan::Values::new();
        for o in a.opts {
            if matches!(o.flag, "--diskdefs" | "--tag" | "--bootloader" | "--hard-sectors" | "--fake-index" | "--gen-tg43") {
                continue;
            }
            let val = match o.kind {
                Kind::Flag => "1".into(),
                Kind::Text(h) => h.into(),
                Kind::Number(h) => if h.is_empty() { "10".to_string() } else { h.to_string() },
                Kind::Choice(c) => c[0].into(),
                Kind::Format => "ibm.1440".into(),
                Kind::Tracks => "c=0-1:h=0-1".into(),
                Kind::DriveUnit => "B".into(),
                Kind::Open(_) => img.to_string_lossy().into_owned(),
                Kind::Save => dir.path().join("out file.scp").to_string_lossy().into_owned(),
            };
            v.insert(plan::key(a, o), val);
        }
        let text = output(&gw, &compose(a, &v).unwrap());
        let accepted = !text.contains("usage:") && !text.contains(": error:") && !text.contains("Traceback");
        assert!(accepted, "gw {}: {text}", a.cmd);
    }
}

struct Case {
    format: &'static str,
    media: Media,
    rpm: u32,
    reach: u32,
}

fn detect_case(gw: &Path, c: &Case, image: Option<Vec<u8>>) -> Res<detect::FormatReport> {
    let f = find(c.format).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (img, disk) = (dir.path().join(format!("in.{}", f.ext)), dir.path().join("disk.scp"));
    // Varied contents, so the tracks look like real data.
    let data = image.unwrap_or_else(|| {
        let mut x = 12345u32;
        (0..f.bytes).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
    });
    std::fs::write(&img, data).unwrap();
    let step = if f.is_40_track() && c.media == Media::Five && c.reach > 42 { 2 } else { 1 };
    let text = output(gw, &plan::convert(&plan::Layout::new(f, &Drive::default()), true, &img.to_string_lossy(), &disk.to_string_lossy()));
    assert!(disk.exists(), "{}: {text}", c.format);
    std::env::set_var("REAL_GW", gw);
    std::env::set_var("FAKE_DISK", &disk);
    std::env::set_var("FAKE_STEP", step.to_string());
    std::env::set_var("FAKE_RPM", c.rpm.to_string());
    std::env::set_var("FAKE_TRACKS", c.reach.to_string());
    let drive = Drive { media: c.media, tracks: c.reach, known: true, ..Default::default() };
    let work = dir.path().to_path_buf();
    run(&fake(), move |ctx| detect::format(ctx, &drive, &work))
}

#[test]
fn recognises_disks() {
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    use Media::*;
    let c = |format, media, rpm, reach| Case { format, media, rpm, reach };
    // The answer may be any format with the same layout; the true one must be offered.
    let cases = [
        c("ibm.1440", Three, 300, 80),
        c("ibm.720", Three, 300, 80),
        c("ibm.dmf", Three, 300, 80),
        c("ibm.2880", Three, 300, 80),
        c("amiga.amigados", Three, 300, 80),
        c("amiga.amigados_hd", Three, 300, 80),
        c("atarist.800", Three, 300, 80),
        c("acorn.adfs.800", Three, 300, 80),
        c("acorn.adfs.1600", Three, 300, 80),
        c("mac.800", Three, 300, 80),
        c("mac.400", Three, 300, 80),
        c("commodore.1581", Three, 300, 80),
        c("ibm.360", Five, 360, 80),
        c("ibm.360", Five, 300, 40),
        c("ibm.180", Five, 360, 80),
        c("ibm.320", Five, 360, 80),
        c("ibm.1200", Five, 360, 80),
        c("commodore.1541", Five, 360, 80),
        c("commodore.1541", Five, 300, 40),
        c("commodore.1571", Five, 360, 80),
        c("apple2.nofs.140", Five, 360, 80),
        c("apple2.nofs.140", Five, 300, 40),
        c("acorn.dfs.ss", Five, 360, 80),
        c("atari.90", Five, 360, 80),
        c("atari.130", Five, 300, 40),
        c("coco.decb", Five, 360, 80),
        c("kaypro.ssdd.40", Five, 360, 80),
        c("occ1.sd", Five, 300, 40),
        c("pc98.2hd", Five, 360, 80),
        c("dec.rx01", Eight, 360, 77),
    ];
    let mut bad = vec![];
    for k in &cases {
        match detect_case(&gw, k, None) {
            Ok(r) => {
                eprintln!("{:22} {:?} {}rpm {}T -> {} ({:?}) step {} | {} | also {:?}", k.format, k.media, k.rpm, k.reach, r.id, r.confidence, r.step, r.why, r.alternatives);
                if r.id != k.format && !r.alternatives.contains(&k.format) {
                    bad.push(k.format);
                }
            }
            Err(e) => {
                eprintln!("{:22} -> {e:?}", k.format);
                bad.push(k.format);
            }
        }
    }
    assert!(bad.is_empty(), "not recognised: {bad:?}");
}

#[test]
fn finds_the_drive() {
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("REAL_GW", gw);
    for (unit, rpm, reach) in [("A", 300, 40), ("B", 300, 80), ("0", 360, 80)] {
        std::env::set_var("FAKE_DISK", "present");
        std::env::set_var("FAKE_UNIT", unit);
        std::env::set_var("FAKE_RPM", rpm.to_string());
        std::env::set_var("FAKE_TRACKS", reach.to_string());
        let d = run(&fake(), |ctx| detect::drive(ctx, Media::Five)).unwrap();
        assert_eq!((d.unit.as_str(), d.tracks, d.rpm), (unit, reach, Some(f64::from(rpm))));
    }
    std::env::remove_var("FAKE_UNIT");
    std::env::set_var("FAKE_DISK", "");
    let e = run(&fake(), |ctx| detect::drive(ctx, Media::Three)).unwrap_err();
    assert!(matches!(e, Stop::Failed(m) if m.contains("position A")));
}

/// The whole Standard-mode button: find the drive, recognise the disk, save both files.
#[test]
fn one_button_backup() {
    use guiweazle::flow::{backup, BackupJob};
    use guiweazle::settings::Save;
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let f = find("ibm.360").unwrap();
    let data: Vec<u8> = (0..f.bytes).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let (img, disk) = (dir.path().join("in.img"), dir.path().join("disk.scp"));
    std::fs::write(&img, &data).unwrap();
    output(&gw, &plan::convert(&plan::Layout::new(f, &Drive::default()), true, &img.to_string_lossy(), &disk.to_string_lossy()));
    for (k, v) in [("REAL_GW", gw.to_str().unwrap()), ("FAKE_DISK", disk.to_str().unwrap()), ("FAKE_STEP", "2"), ("FAKE_RPM", "360"), ("FAKE_TRACKS", "80"), ("FAKE_UNIT", "A")] {
        std::env::set_var(k, v);
    }
    let folder = dir.path().join("My Disks");
    let job = |save, overwrite| BackupJob {
        drive: Drive { media: Media::Five, ..Default::default() },
        layout: None,
        unknown_ok: false,
        save,
        revs: 3,
        folder: folder.clone(),
        name: "Test disk 1".into(),
        overwrite,
    };
    let j = job(Save::Both, false);
    let b = run(&fake(), move |c| backup(c, j)).unwrap();
    assert_eq!((b.found, b.files.len(), b.drive.tracks), (Some((720, 720)), 2, 80));
    assert_eq!(std::fs::read(&b.files[1].0).unwrap(), data);
    // A second run must not replace the first copy unless asked.
    let j = job(Save::Image, false);
    assert!(run(&fake(), move |c| backup(c, j)).is_err());
    let j = job(Save::Image, true);
    assert!(run(&fake(), move |c| backup(c, j)).is_ok());
}

#[test]
fn cancel_stops_quickly() {
    if cfg!(windows) || !Path::new("/bin/sleep").exists() {
        return;
    }
    let t = Task::spawn("/bin/sleep".into(), String::new(), || {}, |c| c.gw_raw(&["30".into()]));
    std::thread::sleep(Duration::from_millis(200));
    t.cancel();
    let start = std::time::Instant::now();
    loop {
        if let Some(r) = t.finished() {
            assert_eq!(r, Err(Stop::Cancelled));
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
}
