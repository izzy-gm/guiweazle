//! Combines flux files of the same disk, read from different floppies, so that each one
//! fills the gaps of the others. The copies are compared first: joining two disks that
//! aren't the same would make a broken one.
use crate::detect;
use crate::flow::{publish, Scratch};
use crate::formats::{Format, Media};
use crate::gw::{self, Grid};
use crate::plan::{self, Layout};
use crate::rescue::Rescue;
use crate::scp::{raw::Raw, Scp};
use crate::settings::{Drive, Save};
use crate::task::{Ctx, Res, Stop};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What gw writes into an image where a sector couldn't be read.
const GAP: &[u8] = b"-=[BAD SECTOR]=-";
/// Copies are refused when more than this share of what both can read is different.
const TOLERANCE: f64 = 0.05;
/// Pieces with real contents that two copies must have in common.
const ENOUGH: usize = 12;

pub struct CombineJob {
    pub files: Vec<PathBuf>,
    /// `None` works it out from the first file.
    pub format: Option<&'static Format>,
    pub save: Save,
    pub folder: PathBuf,
    pub name: String,
    pub overwrite: bool,
}

#[derive(Debug)]
pub struct Combined {
    pub files: Vec<(PathBuf, u64)>,
    pub format: &'static Format,
    /// Good sectors and total, counted in the finished files.
    pub found: (u32, u32),
    /// Each copy's name and good sectors, most complete first.
    pub copies: Vec<(String, u32)>,
    /// Sectors the most complete copy didn't have.
    pub filled: u32,
    /// Track, side and number of sectors no copy has.
    pub gaps: Vec<(u32, u32, u32)>,
    /// Sectors that read well in several copies but aren't the same.
    pub different: u32,
    /// How many of those didn't come from the most complete copy.
    pub from_others: u32,
    /// Tracks with such sectors, when they can be told.
    pub different_tracks: Vec<(u32, u32)>,
}

struct Copy {
    name: String,
    flux: Raw,
    good: Grid,
    data: Vec<u8>,
}

impl Copy {
    fn sectors(&self) -> u32 {
        self.good.values().flatten().filter(|&&g| g).count() as u32
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Loads a file so that turns are cued, complete and one entry per track of the disk.
fn load(ctx: &Ctx, file: &Path, tmp: &Path) -> Res<Raw> {
    let name = file_name(file);
    let bytes = std::fs::read(file).map_err(|e| format!("Could not open \"{name}\": {e}"))?;
    if bytes.get(..3) != Some(b"SCP") {
        return Err(Stop::Failed(format!("\"{name}\" isn't an SCP flux file. Images can't be combined, because they don't say which sectors were read properly.")));
    }
    if let Some(r) = Raw::parse(&bytes).ok().filter(Raw::is_plain) {
        return Ok(r);
    }
    // Files from other programs come in several styles. gw understands them and writes its own.
    let (a, b) = (tmp.join("other.scp"), tmp.join("plain.scp"));
    std::fs::write(&a, &bytes).map_err(|e| e.to_string())?;
    ctx.gw_quiet(&["convert".into(), a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()])?;
    Ok(Raw::load(&b)?)
}

/// Works out the format, and whether the file has an entry for every other track only.
fn recognise(ctx: &Ctx, flux: &Raw, tmp: &Path) -> Res<(Layout, u32)> {
    ctx.stage("Working out the format");
    let tracks = flux.cylinders();
    let file = tmp.join("sample.scp");
    flux.only(detect::sample_cyls(tracks)).save(&file)?;
    let scp = Scp::load(&file)?;
    let mut r = detect::from_sample(ctx, &scp, &file, Media::Any, tracks, tmp);
    if tracks > 42 && !matches!(r, Ok(_) | Err(Stop::Cancelled)) {
        // A 40-track disk saved by an 80-track drive without knowing its format.
        r = detect::from_sample(ctx, &scp, &file, Media::Five, tracks, tmp);
    }
    let r = r.map_err(|e| match e {
        Stop::Failed(_) => Stop::Failed("GUIWeazle couldn't tell what kind of disk these are. Choose the format yourself and try again.".into()),
        e => e,
    })?;
    let l = r.layout().ok_or("GUIWeazle doesn't know this format.".to_string())?;
    Ok((Layout { step: 1, ..l }, r.step))
}

fn read_copy(ctx: &Ctx, l: &Layout, name: String, flux: Raw, tmp: &Path) -> Res<Copy> {
    let (scp, img) = (tmp.join("copy.scp"), tmp.join("copy.img"));
    flux.save(&scp)?;
    ctx.map(l.cyls, l.format.heads);
    let text = ctx.gw(&plan::convert(l, true, &scp.to_string_lossy(), &img.to_string_lossy()))?;
    let good = gw::parse_grid(&text, &(0..l.cyls).collect::<Vec<_>>());
    let data = std::fs::read(&img).map_err(|e| format!("Could not read back \"{name}\": {e}"))?;
    let c = Copy { name, flux, good, data };
    if c.sectors() == 0 {
        return Err(Stop::Failed(format!("\"{}\" has no readable {} sectors, so it can't be combined with the others.", c.name, l.format.label)));
    }
    Ok(c)
}

/// Pieces to compare. Sectors of unusual formats differ in size, but always share this unit.
fn piece(f: &Format) -> usize {
    match (f.bytes, f.sectors) {
        (b, s) if s > 0 && b % s == 0 && b / s >= 128 => (b / s) as usize,
        _ => 128,
    }
}

struct Compared {
    /// Pieces both copies have.
    both: usize,
    /// Those with something in them; empty space is the same on any disk.
    telling: usize,
    different: BTreeSet<usize>,
}

fn has_gap(p: &[u8]) -> bool {
    p.windows(GAP.len()).any(|w| w == GAP)
}

fn compare(a: &[u8], b: &[u8], size: usize) -> Compared {
    let mut c = Compared { both: 0, telling: 0, different: BTreeSet::new() };
    for (i, (x, y)) in a.chunks(size).zip(b.chunks(size)).enumerate() {
        if has_gap(x) || has_gap(y) {
            continue;
        }
        c.both += 1;
        let plain = |v: &[u8]| v.iter().all(|&b| b == v[0]);
        if !plain(x) || !plain(y) {
            c.telling += 1;
        }
        if x != y {
            c.different.insert(i);
        }
    }
    c
}

/// Which track a piece of the image belongs to. Only certain when all sectors are the same size.
fn track_of(piece: usize, l: &Layout, good: &Grid) -> Option<(u32, u32)> {
    if l.format.sectors == 0 || !l.format.bytes.is_multiple_of(l.format.sectors) {
        return None;
    }
    let mut left = piece;
    for t in (0..l.cyls).flat_map(|c| (0..l.format.heads).map(move |h| (c, h))) {
        let n = good.get(&t)?.len();
        if left < n {
            return Some(t);
        }
        left -= n;
    }
    None
}

pub fn combine(ctx: &Ctx, j: &CombineJob) -> Res<Combined> {
    let outputs = crate::flow::output_files(&j.folder, &j.name, j.save, j.format);
    if j.files.len() < 2 {
        return Err(Stop::Failed("Choose at least two files to combine.".into()));
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let sources: BTreeSet<PathBuf> = j.files.iter().map(|f| real(f)).collect();
    if sources.len() < j.files.len() {
        return Err(Stop::Failed("The same file is in the list twice.".into()));
    }
    if outputs.iter().any(|o| sources.contains(&real(o))) {
        return Err(Stop::Failed("That name would replace one of the copies you're combining. Choose another name.".into()));
    }
    let tmp = Scratch::new()?;
    let mut found: Option<(Layout, u32)> = j.format.map(|f| (Layout { step: 1, ..Layout::new(f, &Drive::default()) }, 0));
    let mut copies: Vec<Copy> = vec![];
    for (i, f) in j.files.iter().enumerate() {
        let name = file_name(f);
        let mut flux = load(ctx, f, &tmp.0)?;
        let (l, step) = match found {
            Some(x) => x,
            None => *found.insert(recognise(ctx, &flux, &tmp.0)?),
        };
        if l.format.sectors == 0 {
            return Err(Stop::Failed("Copies can only be combined in a format with a fixed layout. Choose another format.".into()));
        }
        ctx.stage(format!("Checking copy {} of {}", i + 1, j.files.len()));
        // With twice the tracks, only every other entry is the disk's own.
        if l.format.is_40_track() && (step == 2 || flux.cylinders() > 60) {
            flux = flux.every_other();
        }
        copies.push(read_copy(ctx, &l, name, flux, &tmp.0)?);
    }
    let Some((l, _)) = found else { return Err(Stop::Failed("There was nothing to combine.".into())) };
    // Stable, so of two equal copies the one listed first leads.
    copies.sort_by_key(|c| std::cmp::Reverse(c.sectors()));

    ctx.stage("Comparing the copies");
    let size = piece(l.format);
    let mut different = BTreeSet::new();
    for c in &copies[1..] {
        let x = compare(&copies[0].data, &c.data, size);
        let (a, b) = (&copies[0].name, &c.name);
        if x.telling < ENOUGH {
            return Err(Stop::Failed(format!("\"{a}\" and \"{b}\" have too little in common to tell whether they're the same disk. Nothing was saved.")));
        }
        let share = x.different.len() as f64 / x.telling as f64;
        if share > TOLERANCE {
            return Err(Stop::Failed(format!(
                "\"{a}\" and \"{b}\" aren't the same disk: {:.0}% of the data both can read is different. They may be different versions. Nothing was saved.",
                (share * 100.0).clamp(6.0, 100.0)
            )));
        }
        ctx.line(format!("{b}: {} of {} pieces the same as in {a}", x.both - x.different.len(), x.both));
        different.extend(x.different);
    }

    ctx.stage("Joining the copies");
    ctx.map(l.cyls, l.format.heads);
    let ext = l.format.ext;
    let (flux, image) = (tmp.0.join("disk.scp"), tmp.0.join(format!("disk.{ext}")));
    let lead: u32 = copies[0].sectors();
    let names: Vec<(String, u32)> = copies.iter().map(|c| (c.name.clone(), c.sectors())).collect();
    let data = std::mem::take(&mut copies[0].data);
    let mut rescue = Rescue::of_copies(l, copies.into_iter().map(|c| (c.flux, c.good)).collect());
    let held = rescue.finish(ctx, &tmp.0, &flux, &image)?;
    let mut f = rescue.result(&held);
    // Tracks that none of the files has at all, such as the underside's first ones.
    let absent: Vec<_> = (0..l.cyls).flat_map(|c| (0..l.format.heads).map(move |h| (c, h))).filter(|t| !held.contains_key(t)).collect();
    let should = if l.format.id == "commodore.1541" && l.cyls == 35 { 683 } else { l.format.sectors };
    if !absent.is_empty() && should > f.total {
        let each = ((should - f.total) / absent.len() as u32).max(1);
        f.gaps.extend(absent.iter().map(|t| (t.0, t.1, each)));
        f.gaps.sort_unstable();
        f.total += each * absent.len() as u32;
    }

    // Where copies disagree, find out which one ended up in the result.
    let mut from_others = 0;
    if !different.is_empty() {
        let img = tmp.0.join("final.img");
        ctx.gw_quiet(&plan::convert(&l, true, &flux.to_string_lossy(), &img.to_string_lossy()))?;
        let end = std::fs::read(&img).map_err(|e| e.to_string())?;
        from_others = compare(&data, &end, size).different.len() as u32;
    }
    let different_tracks: BTreeSet<_> = different.iter().filter_map(|&p| track_of(p, &l, &held)).collect();
    let outputs = crate::flow::output_files(&j.folder, &j.name, j.save, Some(l.format));
    if outputs.iter().any(|o| sources.contains(&real(o))) {
        return Err(Stop::Failed("That name would replace one of the copies you're combining. Choose another name.".into()));
    }
    std::fs::create_dir_all(&j.folder).map_err(|e| format!("Could not use that folder: {e}"))?;
    let made: Vec<_> = outputs.into_iter().map(|o| (if o.extension().is_some_and(|e| e == "scp") { flux.clone() } else { image.clone() }, o)).collect();
    let files = publish(&made, j.overwrite)?;
    let good = f.total - f.gaps.iter().map(|g| g.2).sum::<u32>();
    Ok(Combined {
        files,
        format: l.format,
        found: (good, f.total),
        copies: names,
        filled: good.saturating_sub(lead),
        gaps: f.gaps,
        different: different.len() as u32,
        from_others,
        different_tracks: different_tracks.into_iter().collect(),
    })
}

/// A name for the result: the first file's, without notes in brackets.
pub fn suggest_name(first: &Path) -> String {
    let stem = first.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut out = String::new();
    let mut depth = 0;
    for c in stem.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let words: Vec<_> = out.split_whitespace().collect();
    crate::flow::clean_name(&format!("{} [combined]", words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparing() {
        let sector = |b: u8| (0..128).map(|i| b ^ i as u8).collect::<Vec<u8>>();
        let gap = GAP.repeat(8);
        let a = [sector(1), gap.clone(), sector(3), vec![0; 128]].concat();
        let b = [sector(1), sector(2), sector(9), vec![0; 128]].concat();
        let c = compare(&a, &b, 128);
        assert_eq!((c.both, c.telling, c.different.into_iter().collect::<Vec<_>>()), (3, 2, vec![2]));
    }

    #[test]
    fn names() {
        assert_eq!(suggest_name(Path::new("/x/Game 360K Disk 1 of 4 [bad sectors disk 1].scp")), "Game 360K Disk 1 of 4 [combined]");
        assert_eq!(suggest_name(Path::new("Game.scp")), "Game [combined]");
        assert_eq!(suggest_name(Path::new("[x].scp")), "[combined]");
    }
}
