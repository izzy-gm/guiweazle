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
        if std::env::var_os("SHOW_GW").is_some() {
            for e in t.rx.try_iter() {
                match e {
                    guiweazle::task::Event::Command(c) => eprintln!("$ {c}"),
                    guiweazle::task::Event::Line(l) if l.starts_with("Found") || l.contains(". ") && l.contains(": ") && l.len() < 60 => eprintln!("  {l}"),
                    guiweazle::task::Event::Stage(l) => eprintln!("- {l}"),
                    _ => {}
                }
            }
        }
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
        patience: Duration::from_secs(60),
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

/// A pretend 360K disk with weak spots in a 1.2 MB drive.
struct Damaged {
    dir: tempfile::TempDir,
    data: Vec<u8>,
    gw: PathBuf,
}

impl Damaged {
    fn new(gw: PathBuf, seed: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let f = find("ibm.360").unwrap();
        let data: Vec<u8> = (seed..seed + f.bytes as usize).map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let d = Damaged { dir, data, gw };
        std::fs::write(d.path("in.img"), &d.data).unwrap();
        // Three turns, like a real read.
        output(&d.gw, &plan::convert(&plan::Layout::new(f, &Drive::default()), true, &d.path("in.img").to_string_lossy(), &format!("{}::revs=3", d.path("disk.scp").to_string_lossy())));
        for (k, v) in [("REAL_GW", d.gw.to_str().unwrap()), ("FAKE_DISK", d.path("disk.scp").to_str().unwrap()), ("FAKE_STEP", "2"), ("FAKE_RPM", "360"), ("FAKE_TRACKS", "80"), ("FAKE_UNIT", "A")] {
            std::env::set_var(k, v);
        }
        d
    }
    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn job(&self, save: guiweazle::settings::Save) -> guiweazle::flow::BackupJob {
        let drive = Drive { media: Media::Five, tracks: 80, known: true, ..Default::default() };
        guiweazle::flow::BackupJob {
            layout: Some(plan::Layout::new(find("ibm.360").unwrap(), &drive)),
            drive,
            unknown_ok: false,
            save,
            revs: 3,
            folder: self.path("out"),
            name: "Worn disk".into(),
            overwrite: true,
            patience: Duration::from_secs(120),
        }
    }
    /// Decodes a flux file from scratch, the way any other program would.
    fn decoded(&self, scp: &Path) -> Vec<u8> {
        let out = self.path("again.img");
        output(&self.gw, &plan::convert(&plan::Layout::new(find("ibm.360").unwrap(), &Drive::default()), true, &scp.to_string_lossy(), &out.to_string_lossy()));
        std::fs::read(out).unwrap()
    }
}

/// Where a track's data sits in a 360K image.
fn span(c: usize, h: usize) -> std::ops::Range<usize> {
    let at = (c * 2 + h) * 9 * 512;
    at..at + 9 * 512
}

#[test]
fn recovers_weak_sectors_into_both_files() {
    use guiweazle::flow::backup;
    use guiweazle::settings::Save;
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw, 0);
    std::env::set_var("FAKE_DAMAGE", "5.0=0.6;5.1@3=0.85;20.1=0.6;39.0@8=0.85");
    for save in [Save::Both, Save::Flux, Save::Image] {
        let j = d.job(save);
        let b = run(&fake(), move |c| backup(c, j)).ok().unwrap();
        eprintln!("{save:?}: found {:?}, recovered {}, gaps {:?}, files {:?}", b.found, b.recovered, b.gaps, b.files);
        assert_eq!(b.found, Some((720, 720)));
        assert!(b.recovered > 0 && b.unfinished.is_none() && b.gaps.is_empty());
        for (f, _) in &b.files {
            let got = if f.extension().unwrap() == "scp" { d.decoded(f) } else { std::fs::read(f).unwrap() };
            assert!(got == d.data, "{} differs from the disk", f.display());
        }
    }
    // Nothing but the finished files is left behind.
    let mut left: Vec<_> = std::fs::read_dir(d.path("out")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["Worn disk.img", "Worn disk.scp"]);
    std::env::remove_var("FAKE_DAMAGE");
}

#[test]
fn another_round_adds_to_the_first() {
    use guiweazle::flow::{backup, resume};
    use guiweazle::settings::Save;
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw.clone(), 0);
    // Track 7 can't be read at all; one spot on track 12 is gone.
    std::env::set_var("FAKE_DAMAGE", "7.1=1;12.0@4=1;30.0=0.6");
    let mut j = d.job(Save::Both);
    // Something is always missing, so this ends after half of the time without news.
    j.patience = Duration::from_secs(40);
    let start = std::time::Instant::now();
    let b = run(&fake(), move |c| backup(c, j)).ok().unwrap();
    assert!((20..75).contains(&start.elapsed().as_secs()), "took {:?}", start.elapsed());
    eprintln!("found {:?}, recovered {}, gaps {:?}", b.found, b.recovered, b.gaps);
    let (good, total) = b.found.unwrap();
    assert_eq!(total, 720);
    assert_eq!(b.gaps.iter().map(|g| (g.0, g.1)).collect::<Vec<_>>(), [(7, 1), (12, 0)]);
    assert_eq!(good, 720 - b.gaps.iter().map(|g| g.2).sum::<u32>());
    let img = std::fs::read(&b.files[1].0).unwrap();
    for t in 0..80 {
        let same = img[span(t / 2, t % 2)] == d.data[span(t / 2, t % 2)];
        assert_eq!(same, ![(7, 1), (12, 0)].contains(&(t / 2, t % 2)), "track {}.{}", t / 2, t % 2);
    }
    let before: Vec<_> = b.files.iter().map(|f| std::fs::read(&f.0).unwrap()).collect();
    let u = b.unfinished.unwrap();

    // A different disk must not be mixed in.
    let other = Damaged::new(gw.clone(), 999);
    let v = u.clone();
    let Err(Stop::Failed(m)) = run(&fake(), move |c| resume(c, &v, Duration::from_secs(60))) else { panic!("a different disk was accepted") };
    assert!(m.contains("different disk"), "{m}");
    for (f, old) in b.files.iter().zip(&before) {
        assert!(&std::fs::read(&f.0).unwrap() == old, "{} changed", f.0.display());
    }
    drop(other);

    // The same disk after a clean: now the rest can be read, and earlier good tracks no longer matter.
    std::env::set_var("FAKE_DISK", d.path("disk.scp"));
    std::env::set_var("FAKE_DAMAGE", "7.1=0.6;30.0=1");
    let b = run(&fake(), move |c| resume(c, &u, Duration::from_secs(120))).ok().unwrap();
    assert_eq!(b.found, Some((720, 720)));
    assert!(std::fs::read(&b.files[1].0).unwrap() == d.data);
    assert!(d.decoded(&b.files[0].0) == d.data);
    std::env::remove_var("FAKE_DAMAGE");
}

#[test]
fn reads_beside_the_track_and_survives_a_loose_cable() {
    use guiweazle::flow::backup;
    use guiweazle::settings::Save;
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw, 0);
    std::env::set_var("FAKE_DAMAGE", "9.0@2=1");
    std::env::set_var("FAKE_BESIDE", "1");
    let j = d.job(Save::Both);
    let b = run(&fake(), move |c| backup(c, j)).ok().unwrap();
    std::env::remove_var("FAKE_BESIDE");
    eprintln!("beside: found {:?}, recovered {}, gaps {:?}", b.found, b.recovered, b.gaps);
    assert_eq!(b.found, Some((720, 720)));
    assert!(std::fs::read(&b.files[1].0).unwrap() == d.data);

    // The drive stops answering once recovery starts: the first read is still saved.
    let flag = d.path("unplugged");
    std::env::set_var("FAKE_FAIL", &flag);
    let j = d.job(Save::Both);
    let t = Task::spawn(fake(), String::new(), || {}, move |c| backup(c, j));
    let b = loop {
        if t.can_finish() && !flag.exists() {
            std::fs::write(&flag, "").unwrap();
        }
        if let Some(r) = t.finished() {
            break r.ok().unwrap();
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    std::env::remove_var("FAKE_FAIL");
    assert!(b.note.is_some_and(|n| n.contains("spinning disk")));
    assert!(b.found.is_some_and(|f| f.0 < 720 && f.0 > 700) && b.unfinished.is_some());

    // No time at all skips recovery, and says what is missing.
    let mut j = d.job(Save::Both);
    j.patience = Duration::ZERO;
    let t = Task::spawn(fake(), String::new(), || {}, move |c| backup(c, j));
    let (b, commands) = loop {
        if let Some(r) = t.finished() {
            let reads = t.rx.try_iter().filter(|e| matches!(e, guiweazle::task::Event::Command(c) if c.starts_with("gw read"))).count();
            break (r.ok().unwrap(), reads);
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!((commands, b.recovered, b.files.len()), (1, 0, 2));
    assert!(b.unfinished.is_some() && !b.gaps.is_empty());

    // Finish now keeps what there is.
    std::env::set_var("FAKE_DAMAGE", "9.0@2=1");
    let j = d.job(Save::Both);
    let t = Task::spawn(fake(), String::new(), || {}, move |c| backup(c, j));
    let b = loop {
        if t.can_finish() {
            t.finish();
        }
        if let Some(r) = t.finished() {
            break r.ok().unwrap();
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(b.note.is_none() && b.files.len() == 2 && b.unfinished.is_some());
    std::env::remove_var("FAKE_DAMAGE");
}

impl Damaged {
    /// Reads the pretend disk with this damage into a flux file, and returns its good sectors.
    fn copy(&self, name: &str, damage: &str, phase: &str) -> (PathBuf, u32) {
        std::env::set_var("FAKE_DISK", self.path("disk.scp"));
        std::env::set_var("FAKE_DAMAGE", damage);
        std::env::set_var("FAKE_PHASE", phase);
        let out = self.path(name);
        let drive = Drive { media: Media::Five, tracks: 80, known: true, ..Default::default() };
        let l = plan::Layout::new(find("ibm.360").unwrap(), &drive);
        let text = output(&fake(), &plan::read_flux(Some(&l), &drive, 3, true, &out.to_string_lossy()));
        std::env::remove_var("FAKE_DAMAGE");
        std::env::remove_var("FAKE_PHASE");
        (out, text.lines().find_map(guiweazle::gw::parse_found).unwrap().0)
    }
    fn combine(&self, files: &[&Path], name: &str, format: Option<&str>) -> Res<guiweazle::combine::Combined> {
        let j = guiweazle::combine::CombineJob {
            files: files.iter().map(|f| f.to_path_buf()).collect(),
            format: format.map(|f| find(f).unwrap()),
            save: guiweazle::settings::Save::Both,
            folder: self.path("combined"),
            name: name.into(),
            overwrite: false,
        };
        run(&self.gw, move |c| guiweazle::combine::combine(c, &j))
    }
}

#[test]
fn combines_copies_of_a_disk() {
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw.clone(), 0);
    // Both have gaps on tracks 7 and 20, in different places. The second and third disks
    // were written by other drives, one of them exactly one sector out of line.
    let (a, good_a) = d.copy("a.scp", "7.1@3=1;20.0@1=1;20.0@6=1;30.1@2=1", "0");
    let (b, good_b) = d.copy("b.scp", "7.1@6=1;20.0@4=1;12.0=1;13.0=1", "0.111");
    let (c, _) = d.copy("c.scp", "7.1=1;20.0=1;12.0@2=1;40.0=1;1.1=1;2.1=1", "0.4");
    assert!(good_a < 720 && good_b < good_a);

    // The better one leads, whatever the order.
    let r = d.combine(&[&b, &a], "Two", None).unwrap();
    eprintln!("{r:?}");
    assert_eq!((r.found, r.format.id, r.filled, r.different), ((720, 720), "ibm.360", 720 - good_a, 0));
    assert_eq!(r.copies[0].0, "a.scp");
    assert!(std::fs::read(&r.files[1].0).unwrap() == d.data);
    assert!(d.decoded(&r.files[0].0) == d.data);

    let r = d.combine(&[&a, &c, &b], "Three", Some("ibm.360")).unwrap();
    assert_eq!(r.found, (720, 720));
    assert!(d.decoded(&r.files[0].0) == d.data);

    // What no copy has stays missing, and is named.
    let (e, _) = d.copy("e.scp", "7.1@3=1;12.0=1", "0.2");
    let r = d.combine(&[&a, &e], "Gap", None).unwrap();
    assert_eq!(r.gaps.iter().map(|g| (g.0, g.1)).collect::<Vec<_>>(), [(7, 1)]);
    assert_eq!(r.found.0, 720 - r.gaps[0].2);

    // Existing files and the copies themselves are safe.
    let before = std::fs::read(d.path("combined/Two.img")).unwrap();
    assert!(matches!(d.combine(&[&a, &b], "Two", None), Err(Stop::Failed(m)) if m.contains("already exists")));
    assert!(std::fs::read(d.path("combined/Two.img")).unwrap() == before);
    std::fs::copy(&a, d.path("combined/a.scp")).unwrap();
    let inside = d.path("combined/a.scp");
    assert!(matches!(d.combine(&[&inside, &b], "a", None), Err(Stop::Failed(m)) if m.contains("replace one of the copies")));
    assert!(matches!(d.combine(&[&a, &a], "x", None), Err(Stop::Failed(m)) if m.contains("twice")));
    assert!(matches!(d.combine(&[&a, &d.path("in.img")], "x", None), Err(Stop::Failed(m)) if m.contains("isn't an SCP")));
}

#[test]
fn combining_spots_differences() {
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw.clone(), 0);
    let (a, good_a) = d.copy("a.scp", "7.1@3=1", "0");
    // The same disk after someone saved a score: one sector on track 5 side 0.
    let mut used = d.data.clone();
    used[span(5, 0)][512 * 4 + 9] ^= 0xff;
    std::fs::write(d.path("in.img"), &used).unwrap();
    let f = find("ibm.360").unwrap();
    let make = |d: &Damaged| {
        output(&d.gw, &plan::convert(&plan::Layout::new(f, &Drive::default()), true, &d.path("in.img").to_string_lossy(), &format!("{}::revs=3", d.path("disk.scp").to_string_lossy())));
    };
    make(&d);
    let (b, _) = d.copy("b.scp", "12.0=1", "0.3");
    let r = d.combine(&[&a, &b], "Used", None).unwrap();
    assert_eq!((r.found, r.different, r.from_others), ((720, 720), 1, 0));
    assert_eq!(r.different_tracks, [(5, 0)]);
    assert_eq!(r.filled, 720 - good_a);
    assert!(std::fs::read(&r.files[1].0).unwrap() == d.data);

    // Another disk altogether.
    let o = Damaged::new(gw, 999);
    let (x, _) = o.copy("x.scp", "", "0");
    let Err(Stop::Failed(m)) = d.combine(&[&a, &x], "Wrong", None) else { panic!("different disks were combined") };
    assert!(m.contains("aren't the same disk"), "{m}");
    assert!(!d.path("combined/Wrong.scp").exists());
}

/// A floppy for one-headed drives: a Commodore disk on each side, the second one upside down.
#[test]
fn reads_both_disks_of_a_flippy() {
    use guiweazle::flow::{backup, detect_all, BackupJob};
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let make = |name: &str, seed: u32| -> (Vec<u8>, PathBuf) {
        let data: Vec<u8> = (0..683 * 256u32).map(|i| ((i + seed).wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let (img, scp) = (dir.path().join(format!("{name}.d64")), dir.path().join(format!("{name}.scp")));
        std::fs::write(&img, &data).unwrap();
        output(&gw, &["convert".into(), "--format=commodore.1541".into(), "--tracks=c=0-34".into(), img.to_string_lossy().into_owned(), format!("{}::revs=3", scp.to_string_lossy())]);
        (data, scp)
    };
    let ((a, top), (b, under)) = (make("a", 1), make("b", 77_777));
    for (k, v) in [("REAL_GW", gw.to_str().unwrap()), ("FAKE_DISK", top.to_str().unwrap()), ("FAKE_UNDER", under.to_str().unwrap()), ("FAKE_STEP", "2"), ("FAKE_RPM", "360"), ("FAKE_TRACKS", "80"), ("FAKE_UNIT", "A")] {
        std::env::set_var(k, v);
    }
    let drive = Drive { media: Media::Five, tracks: 80, known: true, ..Default::default() };
    let d = drive.clone();
    let (_, r) = run(&fake(), move |c| detect_all(c, d)).unwrap();
    eprintln!("{r:?}");
    assert_eq!((r.id, r.confidence, r.step, r.cyls, r.under), ("commodore.1541", detect::Confidence::High, 2, 35, Some(-8)));
    assert!(r.alternatives.is_empty());

    let folder = dir.path().join("out");
    let job = |layout, name: &str| BackupJob { drive: drive.clone(), layout, unknown_ok: false, save: guiweazle::settings::Save::Both, revs: 3, folder: folder.clone(), name: name.into(), overwrite: false, patience: Duration::ZERO };
    let j = job(r.layout(), "A");
    let x = run(&fake(), move |c| backup(c, j)).ok().unwrap();
    assert_eq!((x.found, x.unreachable), (Some((683, 683)), 0));
    assert!(std::fs::read(&x.files[1].0).unwrap()[..a.len()] == a);
    let j = job(r.underside(), "B");
    let x = run(&fake(), move |c| backup(c, j)).ok().unwrap();
    assert_eq!((x.found, x.unreachable), (Some((599, 599)), 4));
    assert!(std::fs::read(&x.files[1].0).unwrap()[84 * 256..b.len()] == b[84 * 256..]);
    std::env::remove_var("FAKE_UNDER");

    // A real 1571 disk uses both sides for one disk.
    let c = Case { format: "commodore.1571", media: Media::Five, rpm: 360, reach: 80 };
    let r = detect_case(&gw, &c, None).unwrap();
    assert_eq!((r.id, r.confidence, r.under), ("commodore.1571", detect::Confidence::High, None));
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

/// Stopping in the middle of a read must switch the drive's motor off.
#[test]
fn stopping_releases_the_drive() {
    use guiweazle::settings::Save;
    let gw = need_gw!();
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let d = Damaged::new(gw, 0);
    let log = d.path("log");
    std::env::set_var("FAKE_LOG", &log);
    std::env::set_var("FAKE_SLOW", "0.2");
    let j = d.job(Save::Both);
    let t = Task::spawn(fake(), String::new(), || {}, move |c| guiweazle::flow::backup(c, j));
    std::thread::sleep(Duration::from_secs(4));
    t.cancel();
    let start = std::time::Instant::now();
    let r = loop {
        if let Some(r) = t.finished() {
            break r;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    };
    std::env::remove_var("FAKE_LOG");
    std::env::remove_var("FAKE_SLOW");
    assert!(matches!(r, Err(Stop::Cancelled)));
    assert_eq!(std::fs::read_to_string(log).unwrap(), "reset\n");
    assert!(!d.path("out/Worn disk.scp").exists());

    // A drive that sends nothing is given up quickly, and released too.
    let log = d.path("log2");
    std::env::set_var("FAKE_LOG", &log);
    std::env::set_var("FAKE_SILENT", "1");
    let start = std::time::Instant::now();
    let r = run(&fake(), |c| c.gw(&["read".into(), "--fake-index=360rpm".into(), "x.scp".into()]));
    std::env::remove_var("FAKE_LOG");
    std::env::remove_var("FAKE_SILENT");
    assert!(matches!(r, Err(Stop::Failed(m)) if m.contains("Take the disk out")));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(std::fs::read_to_string(log).unwrap(), "reset\n");
}
