//! The Standard-mode jobs: several `gw` commands joined into one button.
use crate::detect::{self, FormatReport};
use crate::formats::Format;
use crate::gw;
use crate::plan::{self, Layout};
use crate::settings::{Drive, Save};
use crate::task::{Ctx, Res, Stop};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A scratch folder that cleans up after itself.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Result<Self, String> {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("guiweazle-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&d).map_err(|e| format!("Could not make a temporary folder: {e}"))?;
        Ok(Scratch(d))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct BackupJob {
    pub drive: Drive,
    /// `None` asks for detection first.
    pub layout: Option<Layout>,
    /// Save flux without knowing the format.
    pub unknown_ok: bool,
    pub save: Save,
    pub revs: u32,
    pub folder: PathBuf,
    pub name: String,
    pub overwrite: bool,
}

#[derive(Debug)]
pub struct Backup {
    pub files: Vec<(PathBuf, u64)>,
    pub found: Option<(u32, u32)>,
    pub drive: Drive,
    pub report: Option<FormatReport>,
    pub format: Option<&'static Format>,
}

pub fn output_files(folder: &Path, name: &str, save: Save, f: Option<&Format>) -> Vec<PathBuf> {
    let mut v = vec![];
    if save != Save::Image {
        v.push(folder.join(format!("{name}.scp")));
    }
    if let Some(f) = f.filter(|_| save != Save::Flux) {
        v.push(folder.join(format!("{name}.{}", f.ext)));
    }
    v
}

pub fn detect_all(ctx: &Ctx, drive: Drive) -> Res<(Drive, FormatReport)> {
    let drive = if drive.known { drive } else { detect::drive(ctx, drive.media)? };
    let tmp = Scratch::new()?;
    let r = detect::format(ctx, &drive, &tmp.0)?;
    Ok((drive, r))
}

pub fn backup(ctx: &Ctx, j: BackupJob) -> Res<Backup> {
    let mut drive = j.drive;
    if !drive.known {
        drive = detect::drive(ctx, drive.media)?;
    }
    let mut report = None;
    let layout = match j.layout {
        // The step depends on the drive, which may only just have been identified.
        Some(l) => Some(Layout { step: plan::step_for(l.format, &drive), ..l }),
        None if j.unknown_ok => None,
        None => {
            let (_, r) = detect_all(ctx, drive.clone())?;
            let l = r.layout();
            report = Some(r);
            l
        }
    };
    let format = layout.map(|l| l.format);
    if format.is_none() && j.save == Save::Image {
        return Err(Stop::Failed("An image needs a disk format. Pick one, or save flux instead.".into()));
    }
    let files = output_files(&j.folder, &j.name, j.save, format);
    if let Some(f) = files.iter().find(|f| f.exists()).filter(|_| !j.overwrite) {
        return Err(Stop::Failed(format!("\"{}\" already exists. Choose another name, or delete it first.", f.file_name().unwrap_or_default().to_string_lossy())));
    }
    std::fs::create_dir_all(&j.folder).map_err(|e| format!("Could not use that folder: {e}"))?;

    let (cyls, heads) = layout.map_or((drive.tracks, 2), |l| (l.cyls, l.format.heads));
    ctx.map(cyls, heads);
    ctx.stage("Copying the disk");
    let path = |p: &PathBuf| p.to_string_lossy().into_owned();
    let text = match (&layout, j.save) {
        (Some(l), Save::Image) => ctx.gw(&plan::read_image(l, &drive, j.overwrite, &path(&files[0])))?,
        (l, _) => ctx.gw(&plan::read_flux(l.as_ref(), &drive, j.revs, j.overwrite, &path(&files[0])))?,
    };
    let found = text.lines().filter_map(gw::parse_found).next_back();
    if let (Some(l), Save::Both) = (&layout, j.save) {
        ctx.stage("Making the image");
        ctx.gw(&plan::convert(l, j.overwrite, &path(&files[0]), &path(&files[1])))?;
    }
    let files = files.into_iter().map(|f| std::fs::metadata(&f).map(|m| (f.clone(), m.len())).map_err(|_| format!("{} was not created.", f.display()))).collect::<Result<_, _>>()?;
    Ok(Backup { files, found, drive, report, format })
}

pub struct Written {
    /// False when gw had no way to check what it wrote, as with flux files.
    pub verified: bool,
    pub drive: Drive,
}

pub fn write(ctx: &Ctx, drive: Drive, f: Option<&'static Format>, input: &Path) -> Res<Written> {
    let drive = if drive.known { drive } else { detect::drive(ctx, drive.media)? };
    let l = f.map(|f| Layout::new(f, &drive));
    ctx.map(l.map_or(drive.tracks, |l| l.cyls), l.map_or(2, |l| l.format.heads));
    ctx.stage("Writing the disk");
    let text = ctx.gw(&plan::write(l.as_ref(), &drive, &input.to_string_lossy()))?;
    Ok(Written { verified: text.contains("All tracks verified"), drive })
}

/// Suggests the name for the next disk in a set: "Disk 1 of 4" becomes "Disk 2 of 4".
pub fn next_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let digits_at = |from: usize| -> Option<(usize, usize)> {
        let start = from + name[from..].find(|c: char| !c.is_whitespace() && c != '#')?;
        let len = name[start..].chars().take_while(char::is_ascii_digit).count();
        (len > 0).then_some((start, start + len))
    };
    let span = ["disk", "disc", "side", "part"].iter().find_map(|w| lower.rfind(w).and_then(|i| digits_at(i + w.len()))).or_else(|| {
        let n = name.chars().rev().take_while(char::is_ascii_digit).count();
        (n > 0).then_some((name.len() - n, name.len()))
    });
    match span.and_then(|(a, b)| name[a..b].parse::<u64>().ok().map(|v| (a, b, v))) {
        Some((a, b, v)) => format!("{}{:0w$}{}", &name[..a], v.saturating_add(1), &name[b..], w = b - a),
        None if name.is_empty() => String::new(),
        None => format!("{name} 2"),
    }
}

/// Keeps names usable on every system and free of gw's "::" option marker.
pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    t.trim().trim_start_matches(['.', '-']).trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(next_name("Paint Program 360K Disk 1 of 4"), "Paint Program 360K Disk 2 of 4");
        assert_eq!(next_name("Games 09"), "Games 10");
        assert_eq!(next_name("Backup"), "Backup 2");
        assert_eq!(next_name("Diskette"), "Diskette 2");
        assert_eq!(next_name("Música disk 3"), "Música disk 4");
        assert_eq!(clean_name(" a/b::c. "), "a-b--c");
    }
}
