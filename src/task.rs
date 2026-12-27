//! Background work. One task runs at a time because the Greaseweazle can only do one thing at once.
use crate::gw::{self, TrackLine};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Event {
    /// A plain-language description of the current step.
    Stage(String),
    /// Clears the disk map; the numbers are the expected cylinders and heads.
    Map(u32, u32),
    /// The same for a disk on the flip side, with its first track within reach.
    MapUnder(u32, u32),
    Command(String),
    Line(String),
    Track(TrackLine),
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(s: String) -> Self {
        Stop::Failed(s)
    }
}

/// Empty reads in a row that show the drive isn't sending anything.
const SILENT: u32 = 4;
const NO_SIGNAL: &str = "The drive isn't sending any signal, so the read was stopped. Take the disk out: some drives keep spinning for as long as they can't see its index hole. This happens when a disk is in upside down. Put it back with the label up.";

pub type Res<T> = Result<T, Stop>;

#[derive(Clone)]
pub struct Ctx {
    pub gw: PathBuf,
    pub device: String,
    tx: Sender<Event>,
    cancel: Arc<AtomicBool>,
    finish: Arc<Finish>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// Lets the user end a long job early and keep its results.
#[derive(Default)]
struct Finish {
    allowed: AtomicBool,
    asked: AtomicBool,
}

pub struct Task<T> {
    pub rx: Receiver<Event>,
    pub started: Instant,
    cancel: Arc<AtomicBool>,
    finish: Arc<Finish>,
    result: Arc<Mutex<Option<Res<T>>>>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(gw: PathBuf, device: String, wake: impl Fn() + Send + Sync + 'static, f: impl FnOnce(&Ctx) -> Res<T> + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let finish = Arc::new(Finish::default());
        let result = Arc::new(Mutex::new(None));
        let ctx = Ctx { gw, device, tx, cancel: cancel.clone(), finish: finish.clone(), wake: Arc::new(wake) };
        let slot = result.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&ctx)))
                .unwrap_or_else(|_| Err(Stop::Failed("Something went wrong inside GUIWeazle. The console has the last output.".into())));
            if let Ok(mut s) = slot.lock() {
                *s = Some(r);
            }
            (ctx.wake)();
        });
        Task { rx, started: Instant::now(), cancel, finish, result }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// True while "Finish now" makes sense.
    pub fn can_finish(&self) -> bool {
        self.finish.allowed.load(Ordering::Relaxed)
    }
    pub fn finish(&self) {
        self.finish.asked.store(true, Ordering::Relaxed);
    }
    pub fn finishing(&self) -> bool {
        self.finish.asked.load(Ordering::Relaxed)
    }
    pub fn finished(&self) -> Option<Res<T>> {
        self.result.lock().ok()?.take()
    }
}

pub fn shell_line(prog: &str, args: &[String]) -> String {
    let quote = |s: &str| {
        let safe = !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c));
        if safe {
            s.to_string()
        } else {
            format!("'{}'", s.replace('\'', "'\\''"))
        }
    };
    std::iter::once(prog).chain(args.iter().map(String::as_str)).map(quote).collect::<Vec<_>>().join(" ")
}

impl Ctx {
    /// The same task, talking to a different copy of `gw`.
    pub fn with_gw(&self, gw: &std::path::Path) -> Ctx {
        Ctx { gw: gw.to_path_buf(), ..self.clone() }
    }
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.wake)();
    }
    pub fn stage(&self, s: impl Into<String>) {
        self.send(Event::Stage(s.into()));
    }
    pub fn map(&self, cyls: u32, heads: u32) {
        self.send(Event::Map(cyls, heads));
    }
    pub fn map_under(&self, cyls: u32, first: u32) {
        self.send(Event::MapUnder(cyls, first));
    }
    pub fn line(&self, s: impl Into<String>) {
        self.send(Event::Line(s.into()));
    }

    pub fn track(&self, t: TrackLine) {
        self.send(Event::Track(t));
    }
    pub fn allow_finish(&self, on: bool) {
        self.finish.allowed.store(on, Ordering::Relaxed);
        (self.wake)();
    }
    pub fn finish_asked(&self) -> bool {
        self.finish.asked.load(Ordering::Relaxed)
    }

    /// Runs `gw` and returns everything it printed. Device errors become `Stop::Failed`.
    pub fn gw(&self, args: &[String]) -> Res<String> {
        Self::checked(self.gw_raw(args)?)
    }

    /// The same, leaving the disk map alone.
    pub fn gw_quiet(&self, args: &[String]) -> Res<String> {
        Self::checked(self.gw_with(args, false)?)
    }

    fn checked(text: (String, bool)) -> Res<String> {
        match gw::failure(&text.0) {
            Some(m) => Err(Stop::Failed(gw::explain(&m))),
            None if !text.1 => Err(Stop::Failed("gw stopped unexpectedly. See the console for details.".into())),
            None => Ok(text.0),
        }
    }

    pub fn gw_raw(&self, args: &[String]) -> Res<(String, bool)> {
        self.gw_with(args, true)
    }

    fn gw_with(&self, args: &[String], map: bool) -> Res<(String, bool)> {
        let mut args = args.to_vec();
        // Every command that talks to hardware accepts --device; convert doesn't need it.
        if !self.device.is_empty() && args.first().is_some_and(|a| a != "convert") && !args.iter().any(|a| a.starts_with("--device")) {
            let at = if args[0] == "pin" { 2 } else { 1 };
            args.insert(at.min(args.len()), format!("--device={}", self.device));
        }
        self.send(Event::Command(shell_line("gw", &args)));
        let mut c = gw::quiet(Command::new(&self.gw));
        c.args(&args);
        let hardware = args.first().is_some_and(|a| !matches!(a.as_str(), "convert" | "info" | "update"));
        let r = self.run_with(c, map, hardware);
        if hardware && (matches!(r, Err(Stop::Cancelled)) || matches!(&r, Err(Stop::Failed(m)) if m == NO_SIGNAL)) {
            self.release_drive();
        }
        r
    }

    /// An interrupted gw can't always switch the motor off itself. Resetting the device does,
    /// for whichever drive was in use. Its delay settings are kept.
    fn release_drive(&self) {
        let mut c = gw::quiet(Command::new(&self.gw));
        c.arg("reset").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if !self.device.is_empty() {
            c.arg(format!("--device={}", self.device));
        }
        self.send(Event::Command("gw reset".into()));
        let Ok(mut child) = c.spawn() else { return };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Runs any program with live output and cancellation.
    pub fn run(&self, c: Command) -> Res<(String, bool)> {
        self.run_with(c, true, false)
    }

    fn run_with(&self, mut c: Command, map: bool, hardware: bool) -> Res<(String, bool)> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        let mut child = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", c.get_program().to_string_lossy()))?;
        let (tx, rx) = channel::<String>();
        let pipes: [Option<Box<dyn Read + Send>>; 2] =
            [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
        for p in pipes.into_iter().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || lines(p, &tx));
        }
        drop(tx);
        let mut text = String::new();
        let mut asked: Option<Instant> = None;
        // Some drives send nothing at all when they can't see the index hole.
        let mut silent = 0;
        let mut take = |l: String| {
            silent = if l.ends_with("(0 flux in 0.00ms)") { silent + 1 } else { 0 };
            if let Some(t) = gw::parse_track(&l).filter(|_| map) {
                self.send(Event::Track(t));
            }
            text.push_str(&l);
            text.push('\n');
            self.send(Event::Line(l));
            silent >= SILENT
        };
        let mut dead = false;
        let status = loop {
            while let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
                dead |= take(l) && hardware;
                if dead || self.cancel.load(Ordering::Relaxed) {
                    break;
                }
            }
            if dead || self.cancel.load(Ordering::Relaxed) {
                match asked {
                    // Ctrl-C lets gw stop the motor and release the drive.
                    None => {
                        interrupt(&mut child);
                        asked = Some(Instant::now());
                    }
                    Some(t) if t.elapsed() > Duration::from_secs(4) => {
                        let _ = child.kill();
                    }
                    _ => {}
                }
            }
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
        };
        while let Ok(l) = rx.recv_timeout(Duration::from_millis(300)) {
            let _ = take(l);
        }
        if dead && !self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Failed(NO_SIGNAL.into()));
        }
        if asked.is_some() {
            return Err(Stop::Cancelled);
        }
        Ok((text, status.success()))
    }
}

#[cfg(unix)]
fn interrupt(child: &mut std::process::Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: plain signal to a child we own and have not yet reaped.
        unsafe { libc::kill(pid, libc::SIGINT) };
    }
}
#[cfg(not(unix))]
fn interrupt(child: &mut std::process::Child) {
    let _ = child.kill();
}

fn lines(mut p: Box<dyn Read + Send>, tx: &Sender<String>) {
    let (mut buf, mut line) = ([0u8; 4096], Vec::new());
    while let Ok(n) = p.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !(b == b'\r' && line.is_empty()) {
                    let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
                }
                line.clear();
            } else {
                line.push(b);
            }
        }
    }
    if !line.is_empty() {
        let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quoting() {
        let a = ["read".to_string(), "--tracks=c=0-39:h=0-1:step=2".into(), "My Disk 1's.scp".into()];
        assert_eq!(super::shell_line("gw", &a), "gw read --tracks=c=0-39:h=0-1:step=2 'My Disk 1'\\''s.scp'");
    }
}
