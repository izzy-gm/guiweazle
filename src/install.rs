//! Installs a private copy of the Greaseweazle tools into the app's own folder.
use crate::gw;
use crate::task::{Ctx, Res, Stop};
use std::path::PathBuf;
use std::process::Command;

/// Release installed by default. Users with a newer `gw` keep using their own.
pub const VERSION: &str = "1.23";

fn ok(c: &mut Command) -> bool {
    c.stdin(std::process::Stdio::null()).output().is_ok_and(|o| o.status.success())
}

/// On a Mac without Apple's command line tools, `/usr/bin/python3` is only a
/// placeholder that pops up a dialog, so it must not be run before this check.
pub fn have_compiler() -> bool {
    if cfg!(target_os = "macos") {
        ok(Command::new("/usr/bin/xcode-select").arg("-p"))
    } else {
        true
    }
}

pub fn open_compiler_installer() -> Result<(), String> {
    Command::new("/usr/bin/xcode-select").arg("--install").spawn().map(drop).map_err(|e| e.to_string())
}

fn python() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).filter(|d| d.is_absolute()).collect()).unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    let names: &[&str] = if cfg!(windows) { &["python.exe"] } else { &["python3"] };
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| {
        p.is_file() && ok(gw::quiet(Command::new(p)).args(["-c", "import sys, venv, ensurepip; sys.exit(sys.version_info < (3, 8))"]))
    })
}

pub fn install(ctx: &Ctx) -> Res<gw::Tool> {
    if !have_compiler() {
        return Err(Stop::Failed("Apple's command line tools are needed first. Click \"Get Apple's tools\", finish that installer, then try again.".into()));
    }
    ctx.stage("Looking for Python");
    let py = python().ok_or_else(|| "Python 3.8 or newer is needed. Install it from python.org, then try again.".to_string())?;
    let dir = gw::support_dir().join("tools");
    std::fs::create_dir_all(gw::support_dir()).map_err(|e| format!("Could not create the app's folder: {e}"))?;

    ctx.stage("Making a private folder for the tools");
    let mut c = gw::quiet(Command::new(py));
    c.args(["-m", "venv", "--clear"]).arg(&dir);
    step(ctx, c, "Could not prepare Python.")?;

    ctx.stage(format!("Downloading Greaseweazle tools {VERSION}"));
    let pip = gw::private_gw().with_file_name(if cfg!(windows) { "python.exe" } else { "python" });
    let mut c = gw::quiet(Command::new(pip));
    c.args(["-m", "pip", "install", "--disable-pip-version-check", "--no-input"])
        .arg(format!("https://github.com/keirf/greaseweazle/archive/refs/tags/v{VERSION}.tar.gz"))
        .env("SETUPTOOLS_SCM_PRETEND_VERSION", VERSION);
    step(ctx, c, "The download or build didn't finish. Check your internet connection and try again.")?;

    ctx.stage("Checking the installation");
    gw::probe(&gw::private_gw()).ok_or_else(|| Stop::Failed("The tools were installed but don't start. See the console for details.".into()))
}

fn step(ctx: &Ctx, c: Command, msg: &str) -> Res<()> {
    match ctx.run(c)? {
        (_, true) => Ok(()),
        _ => Err(Stop::Failed(format!("{msg} The console has the details."))),
    }
}
