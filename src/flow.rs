//! The Standard-mode jobs: several `gw` commands joined into one button.
use crate::detect::{self, FormatReport};
use crate::formats::Format;
use crate::gw::{State, TrackLine};
use crate::plan::{self, Layout};
use crate::rescue::{Finished, Rescue};
use crate::settings::{Drive, Save};
use crate::task::{Ctx, Res, Stop};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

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
    /// How long to spend on damaged tracks.
    pub patience: Duration,
}

pub struct Backup {
    pub files: Vec<(PathBuf, u64)>,
    /// Good sectors and total, counted in the finished files.
    pub found: Option<(u32, u32)>,
    /// Sectors the first read missed and later ones got.
    pub recovered: u32,
    /// Track, side and number of sectors still missing.
    pub gaps: Vec<(u32, u32, u32)>,
    /// Tracks recorded in some other way, often for copy protection.
    pub odd: Vec<(u32, u32)>,
    /// Tracks the drive couldn't reach at the start of the disk, when reading the underside.
    pub unreachable: u32,
    /// Why recovery ended early, if something went wrong.
    pub note: Option<String>,
    /// What another round needs, when something is missing.
    pub unfinished: Option<Arc<Unfinished>>,
    pub drive: Drive,
    pub report: Option<FormatReport>,
}

/// A backup with gaps, and everything read for it so far.
pub struct Unfinished {
    rescue: Rescue,
    files: Vec<PathBuf>,
    save: Save,
    pub name: String,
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

    let (cyls, heads) = layout.map_or((drive.tracks, 2), |l| (l.cyls, l.heads()));
    match layout.filter(|l| l.under.is_some()) {
        Some(l) => ctx.map_under(cyls, l.first()),
        None => ctx.map(cyls, heads),
    }
    ctx.stage("Copying the disk");
    let tmp = Scratch::new()?;
    let Some(l) = layout else {
        let flux = tmp.0.join("disk.scp");
        ctx.gw(&plan::read_flux(None, &drive, j.revs, true, &flux.to_string_lossy()))?;
        let files = publish(&[(flux, files[0].clone())], j.overwrite)?;
        return Ok(Backup { files, found: None, recovered: 0, gaps: vec![], odd: vec![], unreachable: 0, note: None, unfinished: None, drive, report });
    };
    let rescue = Rescue::first_read(ctx, l, drive, j.revs, &tmp.0)?;
    let u = Unfinished { rescue, files, save: j.save, name: j.name };
    complete(ctx, u, &tmp, j.patience, j.overwrite, report)
}

/// Another round on a disk that still had gaps, adding to what was read before.
pub fn resume(ctx: &Ctx, u: &Unfinished, patience: Duration) -> Res<Backup> {
    let tmp = Scratch::new()?;
    u.rescue.check_same_disk(ctx, &tmp.0)?;
    let u = Unfinished { rescue: u.rescue.clone(), files: u.files.clone(), name: u.name.clone(), ..*u };
    complete(ctx, u, &tmp, patience, true, None)
}

fn complete(ctx: &Ctx, mut u: Unfinished, tmp: &Scratch, patience: Duration, overwrite: bool, report: Option<FormatReport>) -> Res<Backup> {
    let ext = u.rescue.layout.format.ext;
    let (flux, image) = (tmp.0.join("disk.scp"), tmp.0.join(format!("disk.{ext}")));
    let Finished { total, gaps, odd, recovered, note } =
        if u.save == Save::Flux && u.rescue.clean() { u.rescue.save_first(&flux)? } else { u.rescue.run(ctx, &tmp.0, patience, &flux, &image)? };
    let made: Vec<_> = u.files.iter().map(|f| (if f.extension().is_some_and(|e| e == "scp") { flux.clone() } else { image.clone() }, f.clone())).collect();
    let files = publish(&made, overwrite)?;
    for &(cyl, head) in &odd {
        ctx.track(TrackLine { cyl, head, state: State::Done, good: 0, total: 0, retry: false });
    }
    let lost: u32 = gaps.iter().map(|g| g.2).sum();
    let drive = u.rescue.drive.clone();
    Ok(Backup { files, found: (total > 0).then_some((total - lost, total)), recovered, unreachable: u.rescue.layout.first(), unfinished: (lost > 0).then(|| Arc::new(u)), gaps, odd, note, drive, report })
}

/// Moves finished files into place. Until all of them are copied, older ones stay as they were.
pub(crate) fn publish(files: &[(PathBuf, PathBuf)], overwrite: bool) -> Result<Vec<(PathBuf, u64)>, String> {
    let part = |to: &Path| to.with_file_name(format!(".{}.part", to.file_name().unwrap_or_default().to_string_lossy()));
    let clean = |e: String| {
        for (_, to) in files {
            let _ = std::fs::remove_file(part(to));
        }
        e
    };
    for (from, to) in files {
        if !overwrite && to.exists() {
            return Err(clean(format!("\"{}\" already exists. Choose another name, or delete it first.", to.file_name().unwrap_or_default().to_string_lossy())));
        }
        std::fs::copy(from, part(to)).map_err(|e| clean(format!("Could not save {}: {e}", to.display())))?;
    }
    let mut done = vec![];
    for (_, to) in files {
        std::fs::rename(part(to), to).map_err(|e| clean(format!("Could not save {}: {e}", to.display())))?;
        done.push((to.clone(), std::fs::metadata(to).map_or(0, |m| m.len())));
    }
    Ok(done)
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

/// Changes which side of a disk a name is for: "Game Side A" becomes "Game Side B". Without a
/// side in the name, one is added for side B.
pub fn name_for_side(name: &str, b: bool) -> String {
    let (from, to) = if b { ('a', 'B') } else { ('b', 'A') };
    let name = if b { name } else { name.trim_end().trim_end_matches("[side B]") };
    let name = name.trim_end();
    let v: Vec<char> = name.chars().collect();
    let edge = |i: Option<&char>| i.is_none_or(|c| !c.is_alphanumeric());
    let find = |x: char| (0..v.len().saturating_sub(5)).find(|&i| v[i..i + 5].iter().collect::<String>().eq_ignore_ascii_case("side ") && v[i + 5].eq_ignore_ascii_case(&x) && edge(i.checked_sub(1).map(|j| &v[j])) && edge(v.get(i + 6)));
    if let Some(i) = find(from) {
        let c = if v[i + 5].is_lowercase() { to.to_ascii_lowercase() } else { to };
        return v[..i + 5].iter().chain([&c]).chain(&v[i + 6..]).collect();
    }
    if b && find('b').is_none() {
        return format!("{name} [side B]");
    }
    name.to_string()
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
        assert_eq!(name_for_side("Game Side A Disk 1 of 2", true), "Game Side B Disk 1 of 2");
        assert_eq!(name_for_side("Game Side B Disk 1 of 2", true), "Game Side B Disk 1 of 2");
        assert_eq!(name_for_side("Game Side B Disk 1 of 2", false), "Game Side A Disk 1 of 2");
        assert_eq!(name_for_side("Inside Adventure 1", true), "Inside Adventure 1 [side B]");
        assert_eq!(name_for_side("Inside Adventure 1 [side B]", false), "Inside Adventure 1");
        assert_eq!(name_for_side("side a", true), "side b");
        assert_eq!(name_for_side("Señal side", true), "Señal side [side B]");
    }
}
