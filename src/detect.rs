//! Works out what drive is connected and what kind of disk is in it.
use crate::formats::{self, Format, Media, Sig, FORMATS};
use crate::gw;
use crate::plan;
use crate::scp::{Cbm, Decoded, Scp};
use crate::settings::Drive;
use crate::task::{Ctx, Res, Stop};
use std::path::Path;

pub fn drive(ctx: &Ctx, media: Media) -> Res<Drive> {
    let mut seen_without_disk = None;
    let mut last = String::new();
    for unit in ["A", "B", "0", "1", "2", "3"] {
        ctx.stage(format!("Looking for a drive at position {unit}"));
        let (text, _) = ctx.gw_raw(&[plan::args(["rpm", "--nr=2"]), vec![format!("--drive={unit}")]].concat())?;
        if let Some(rpm) = gw::parse_rpm(&text) {
            let rpm = if (330.0..400.0).contains(&rpm) { 360.0 } else if (270.0..330.0).contains(&rpm) { 300.0 } else { rpm };
            let tracks = match media {
                Media::Three | Media::Any => 80,
                Media::Eight => 77,
                // Every 360 rpm 5.25" drive is the 80-track, 1.2 MB kind.
                Media::Five if rpm > 330.0 => 80,
                Media::Five => count_tracks(ctx, unit)?,
            };
            return Ok(Drive { unit: unit.into(), media, tracks, rpm: Some(rpm), known: true });
        }
        let msg = gw::failure(&text).unwrap_or_default();
        if msg.contains("Cannot find") || msg.contains("ould not open") {
            return Err(Stop::Failed(gw::explain(&msg)));
        }
        // No spinning disk seen. A drive that can find track 0 is still there.
        if msg.contains("No Index") && seen_without_disk.is_none() {
            let (t, _) = ctx.gw_raw(&[plan::args(["seek"]), vec![format!("--drive={unit}")], plan::args(["0"])].concat())?;
            if gw::failure(&t).is_none() {
                seen_without_disk = Some(unit);
            }
        }
        last = msg;
    }
    Err(Stop::Failed(match seen_without_disk {
        Some(u) => format!("There is a drive at position {u}, but it can't see a disk. Put a disk in, close the lever or door, and try again."),
        None => format!("No drive answered. Check the ribbon cable, the drive's power, and that a disk is in the drive.\n\nDetails: {last}"),
    }))
}

/// Tells a 40-track drive from an 80-track one without needing a readable disk.
///
/// The head is sent to cylinder 60, then 50 steps back. A 40-track drive stops
/// at its end stop on the way in, so the way back brings it all the way to
/// track 0, which the drive reports on pin 26.
fn count_tracks(ctx: &Ctx, unit: &str) -> Res<u32> {
    ctx.stage("Checking whether the drive has 40 or 80 tracks");
    let d = format!("--drive={unit}");
    for c in ["0", "60", "10"] {
        ctx.gw(&["seek".into(), d.clone(), c.into()])?;
    }
    let text = ctx.gw(&["pin".into(), "get".into(), d.clone(), "26".into()])?;
    let forty = gw::parse_pin_low(&text).unwrap_or(false);
    // gw still believes a 40-track head is at 10, so this also puts its count right again.
    ctx.gw(&["seek".into(), d, "0".into()])?;
    Ok(if forty { 40 } else { 80 })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Clone, Debug)]
pub struct FormatReport {
    pub id: &'static str,
    pub step: u32,
    /// Tracks actually recorded, when that is fewer than the format allows.
    pub cyls: u32,
    pub confidence: Confidence,
    pub why: String,
    /// Other formats with the same layout on disk.
    pub alternatives: Vec<&'static str>,
    /// Set when the underside is a disk of its own, meant to be turned over. See `Layout::under`.
    pub under: Option<i32>,
}

impl FormatReport {
    pub fn layout(&self) -> Option<plan::Layout> {
        formats::find(self.id).map(|format| plan::Layout { format, step: self.step, cyls: self.cyls, under: None })
    }
    /// The disk on the underside.
    pub fn underside(&self) -> Option<plan::Layout> {
        self.under.and_then(|o| Some(plan::Layout { under: Some(o), ..self.layout()? }))
    }
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub blank: bool,
    pub step: Option<u32>,
    pub double_sided: bool,
    pub summary: String,
    /// Best first.
    pub candidates: Vec<(&'static Format, i32)>,
    /// Something on the disk itself names the system, not just its geometry.
    pub signed: bool,
    pub under: Option<i32>,
}

/// Cylinders sampled for detection: enough to see the layout, quick to read.
pub fn sample_cyls(tracks: u32) -> &'static [u32] {
    match tracks {
        0..=42 => &[0, 1, 2, 3, 4, 10, 20, 30, 34],
        43..=77 => &[0, 1, 2, 3, 4, 20, 40, 60, 76],
        _ => &[0, 1, 2, 3, 4, 20, 40, 60, 68, 76],
    }
}

fn within(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= b * tol
}

pub fn analyse(scp: &Scp, media: Media, drive_tracks: u32) -> Analysis {
    let mut a = Analysis::default();
    let written: Vec<_> = scp.tracks.iter().filter(|(_, t)| !t.looks_blank()).map(|(&k, t)| (k, t)).collect();
    if written.is_empty() {
        a.blank = true;
        return a;
    }
    if media == Media::Five || media == Media::Any {
        if let Some(c) = commodore(scp) {
            return c;
        }
    }
    let decoded: Vec<((u32, u32), Decoded)> = written.iter().filter_map(|&(k, t)| Some((k, t.best_decode()?))).collect();
    let rpm = written.iter().find_map(|(_, t)| t.rpm()).unwrap_or(300.0);

    // Headers name their own cylinder; comparing that with where the head was gives the step.
    let (mut one, mut two) = (0, 0);
    for ((c, _), d) in &decoded {
        let named = d.ids.first().map(|i| u32::from(i.c)).or(d.amiga_track.map(|t| u32::from(t) / 2));
        if let Some(n) = named.filter(|_| *c > 0) {
            one += i32::from(n == *c);
            two += i32::from(c % 2 == 0 && n == c / 2);
        }
    }
    a.step = if one > two || drive_tracks <= 42 { Some(1) } else if two > 0 { Some(2) } else { None };

    let count = |d: &Decoded| d.ids.len() + d.amiga.len();
    let side = |h: u32| decoded.iter().filter(|((c, s), _)| *s == h && (a.step != Some(2) || c % 2 == 0)).map(|(_, d)| d).max_by_key(|d| count(d));
    let Some(main) = side(0).or_else(|| side(1)) else {
        a.summary = "The recording isn't PC style.".into();
        return a;
    };
    a.double_sided = side(1).is_some_and(|b| count(b) * 2 > count(main) && b.fm == main.fm && within(f64::from(b.cell_ns), f64::from(main.cell_ns), 0.1));
    let far = decoded.iter().any(|((c, _), _)| c / a.step.unwrap_or(1) >= 45);
    let forty = drive_tracks <= 42 || a.step == Some(2) || !far;

    if main.amiga.len() >= 5 {
        let hd = main.amiga.iter().any(|&s| s >= 11);
        a.summary = format!("Found AmigaDOS tracks with {} sectors.", if hd { 22 } else { 11 });
        a.signed = true;
        a.candidates = formats::find(if hd { "amiga.amigados_hd" } else { "amiga.amigados" }).map(|f| (f, 100)).into_iter().collect();
        return a;
    }

    let lowest = main.ids.iter().map(|i| i.r).min().unwrap_or(1);
    let sectors = main.ids.len();
    let n = main.ids.first().map_or(2, |i| i.n);
    a.summary = format!(
        "Found {} {}-byte sectors per track, {}, {} sided.",
        sectors,
        128u32 << n.min(6),
        if main.fm { "single density" } else { "double or high density" },
        if a.double_sided { "double" } else { "single" }
    );
    let boot = scp.tracks.get(&(0, 0)).and_then(|t| t.decode(main.cell_ns, main.fm).data.remove(&1));
    let hint = boot.as_deref().and_then(boot_hint);
    a.signed = hint.is_some();

    for f in FORMATS.iter().filter(|f| f.fits(media) && f.weight > 0) {
        let Sig::Ibm { fm, sectors: want, first, n: fsize, cell_ns } = f.sig else { continue };
        let expected = f64::from(cell_ns) * f64::from(f.rpm) / rpm;
        if fm != main.fm || fsize != n || first != lowest || !within(f64::from(main.cell_ns), expected, 0.12) {
            continue;
        }
        let missing = i32::from(want) - sectors as i32;
        if !(0..=2).contains(&missing) || f.is_40_track() != forty {
            continue;
        }
        let mut score = i32::from(f.weight) - missing * 15;
        if (f.heads > 1) != a.double_sided {
            score -= 12;
        }
        if let Some(h) = &hint {
            if f.id.starts_with(h.family) {
                score += 20;
                // The boot sector states the disk's exact size.
                if h.sectors == f.sectors {
                    score += 20;
                }
            }
        }
        a.candidates.push((f, score));
    }
    // Near misses only matter when nothing matches exactly.
    let exact = |f: &Format| matches!(f.sig, Sig::Ibm { sectors: s, .. } if usize::from(s) == sectors);
    if a.candidates.iter().any(|c| exact(c.0)) {
        a.candidates.retain(|c| exact(c.0));
    }
    a.candidates.sort_by_key(|c| -c.1);
    a
}

/// Recognises Commodore disks by their sector headers. They name their track, which tells how
/// the disk sits in the drive and what the second side is: more of the same disk, as the 1571
/// writes it, or another disk recorded upside down for drives with one head.
fn commodore(scp: &Scp) -> Option<Analysis> {
    let read = |head: u32, reversed: bool| -> Vec<(u32, Cbm)> { scp.tracks.iter().filter(|(k, _)| k.1 == head).filter_map(|(k, t)| Some((k.0, t.commodore(reversed)?))).collect() };
    let top = read(0, false);
    let fits = |step: u32| top.iter().filter(|(c, h)| u32::from(h.track - 1) * step == *c).count();
    let step = if fits(2) > fits(1) { 2 } else { 1 };
    if fits(step) < 2 {
        return None;
    }
    let second = read(1, false).iter().filter(|(c, h)| u32::from(h.track) == 36 + c / step).count();
    let (mut under, mut id) = (None, "commodore.1541");
    if second >= 2 {
        id = "commodore.1571";
    } else {
        // Most tracks have to agree on how far the lower head is from the upper one.
        let mut offsets = std::collections::BTreeMap::new();
        for (c, h) in read(1, true) {
            *offsets.entry(c as i32 - i32::from(h.track - 1) * step as i32).or_insert(0) += 1;
        }
        under = offsets.into_iter().max_by_key(|o| o.1).filter(|o| o.1 >= 2 && (-12..=0).contains(&o.0)).map(|o| o.0);
    }
    let name = top.iter().map(|t| t.1.id).find(|i| i.iter().all(u8::is_ascii_alphanumeric)).map_or(String::new(), |i| format!(" with disk ID {}{}", i[0] as char, i[1] as char));
    Some(Analysis {
        step: Some(step),
        double_sided: id == "commodore.1571",
        summary: format!("Found Commodore sector headers{name}."),
        candidates: formats::find(id).map(|f| (f, 100)).into_iter().collect(),
        signed: true,
        under,
        ..Default::default()
    })
}

#[derive(Debug, PartialEq)]
pub struct Boot {
    pub family: &'static str,
    pub sectors: u32,
}

/// Reads the size table that DOS, Atari ST and MSX keep in the first sector.
pub fn boot_hint(b: &[u8]) -> Option<Boot> {
    if b.len() < 512 {
        return None;
    }
    let w = |o: usize| u32::from(b[o]) | u32::from(b[o + 1]) << 8;
    let (bps, spc, total, media, spt, heads) = (w(11), b[13], w(19), b[21], w(24), w(26));
    let sane = bps == 512 && spc.is_power_of_two() && (300..=5760).contains(&total) && (8..=36).contains(&spt) && (1..=2).contains(&heads);
    if !sane {
        return None;
    }
    let pc_jump = matches!(b[0], 0xeb | 0xe9);
    let msx = b[0] == 0xeb && b[1] == 0xfe && b[2] == 0x90;
    let family = if msx {
        "msx."
    } else if pc_jump && media >= 0xf0 || b[510..512] == [0x55, 0xaa] {
        "ibm."
    } else {
        "atarist."
    };
    Some(Boot { family, sectors: total })
}

pub fn format(ctx: &Ctx, drive: &Drive, dir: &Path) -> Res<FormatReport> {
    ctx.stage("Reading a few sample tracks");
    ctx.map(drive.tracks, 2);
    let cyls = sample_cyls(drive.tracks);
    let list = cyls.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let sample = dir.join("sample.scp");
    let sample_s = sample.to_string_lossy().into_owned();
    ctx.gw(&["read".into(), format!("--drive={}", drive.unit), "--revs=2".into(), format!("--tracks=c={list}:h=0-1"), sample_s])?;
    ctx.stage("Working out the format");
    let scp = Scp::load(&sample)?;
    from_sample(ctx, &scp, &sample, drive.media, drive.tracks, dir)
}

struct Hit {
    good: u32,
    total: u32,
    /// Sample tracks with a clean recording but no sectors.
    odd: u32,
    ratio: f64,
    score: i32,
    f: &'static Format,
    step: u32,
    cyls: u32,
}

/// Commodore disks normally stop at track 35 although drives can go to 40.
/// Asking for the missing five would report false errors.
fn recorded_cyls(text: &str, f: &Format) -> u32 {
    if f.id != "commodore.1541" {
        return f.cyls;
    }
    let extra = text.lines().filter_map(gw::parse_track).any(|t| t.cyl >= 35 && t.good > 0);
    if extra { 40 } else { 35 }
}

pub fn from_sample(ctx: &Ctx, scp: &Scp, sample: &Path, media: Media, drive_tracks: u32, dir: &Path) -> Res<FormatReport> {
    let a = analyse(scp, media, drive_tracks);
    if a.blank {
        return Err(Stop::Failed("This disk looks blank or unformatted: there is no recording on the tracks sampled. If you expected data, check that the disk is the right way up, or try cleaning the drive heads.".into()));
    }
    if !a.summary.is_empty() {
        ctx.line(a.summary.clone());
    }
    // Layouts without PC-style headers can only be recognised by trying them.
    let trial = a.candidates.is_empty();
    let list: Vec<(&'static Format, i32)> = if trial {
        FORMATS
            .iter()
            .filter(|f| f.fits(media) && f.weight > 0 && matches!(f.sig, Sig::Gcr | Sig::Special) && !(drive_tracks <= 42 && !f.is_40_track()))
            .map(|f| (f, i32::from(f.weight)))
            .collect()
    } else {
        a.candidates.iter().copied().take(5).collect()
    };
    let mut list = list;
    list.sort_by_key(|c| -c.1);

    let have: Vec<u32> = scp.tracks.keys().map(|k| k.0).collect();
    let mut best: Option<Hit> = None;
    let mut equals: Vec<&'static str> = vec![];
    for (f, score) in &list {
        let step = if f.is_40_track() && drive_tracks > 42 && media == Media::Five { 2 } else { a.step.unwrap_or(1) };
        let mut cyls: Vec<u32> = have.iter().filter(|c| **c % step == 0).map(|c| c / step).filter(|c| *c < f.cyls).collect();
        cyls.dedup();
        if cyls.is_empty() {
            continue;
        }
        ctx.stage(format!("Checking {}", f.label));
        let t = format!(
            "--tracks=c={}:h={}{}",
            cyls.iter().map(u32::to_string).collect::<Vec<_>>().join(","),
            if f.heads > 1 { "0-1" } else { "0" },
            if step > 1 { ":step=2" } else { "" }
        );
        let out = dir.join(format!("test.{}", f.ext));
        let (text, _) = ctx.gw_raw(&["convert".into(), format!("--format={}", f.id), t, sample.to_string_lossy().into_owned(), out.to_string_lossy().into_owned()])?;
        let Some((good, total)) = text.lines().find_map(gw::parse_found).filter(|x| x.1 > 0) else { continue };
        // Tracks the disk never had, or that hold something else on purpose, say nothing about
        // how well the format fits.
        let cyls = recorded_cyls(&text, f);
        let lines: Vec<_> = text.lines().filter_map(gw::parse_track).filter(|t| t.cyl < cyls).collect();
        let is_odd = |t: &gw::TrackLine| t.good == 0 && scp.tracks.get(&(t.cyl * step, t.head)).is_some_and(|x| x.is_steady());
        let odd = if a.signed { lines.iter().filter(|t| is_odd(t)).count() as u32 } else { 0 };
        let fair: u32 = lines.iter().filter(|t| !(a.signed && is_odd(t))).map(|t| t.total).sum();
        let hit = Hit { good, total, odd, ratio: f64::from(good) / f64::from(fair.max(good).max(1)), score: *score, f, step, cyls };
        // Prefer the format that explains most of the disk, then the more popular one.
        let better = best.as_ref().is_none_or(|b| if (hit.ratio - b.ratio).abs() > 0.15 { hit.ratio > b.ratio } else { hit.good > b.good });
        if hit.ratio > 0.3 && better {
            equals.clear();
            best = Some(hit);
        } else if best.as_ref().is_some_and(|b| b.good == good && b.total == total) {
            equals.push(f.id);
        }
        // Layouts identified from their headers can stop at the first full match.
        if !trial && best.as_ref().is_some_and(|b| b.ratio > 0.97) {
            break;
        }
    }
    let Some(Hit { ratio, score, f, step, cyls, odd, .. }) = best else {
        return Err(Stop::Failed(format!(
            "{} GUIWeazle couldn't match it to a format it knows. You can still save a flux copy, which keeps everything on the disk, or pick the format yourself.",
            if a.summary.is_empty() { "The disk has a recording on it." } else { &a.summary }
        )));
    };
    let alternatives: Vec<_> = if trial { equals } else { a.candidates.iter().filter(|c| c.0.id != f.id && c.0.heads == f.heads).map(|c| c.0.id).take(6).collect() };
    let rival = a.candidates.iter().filter(|c| c.0.id != f.id).map(|c| c.1).max().unwrap_or(-99);
    let confidence = if ratio < 0.8 {
        Confidence::Low
    } else if cyls < f.cyls || a.signed || trial && alternatives.is_empty() || !trial && score - rival >= 5 {
        Confidence::High
    } else {
        Confidence::Medium
    };
    let checked = if odd > 0 && ratio > 0.995 {
        "The normal sample tracks read correctly. One or more hold something else, which is often copy protection.".to_string()
    } else if ratio > 0.995 {
        "Every recorded sample track read correctly.".to_string()
    } else {
        format!("{:.0}% of the sample sectors read correctly.", ratio * 100.0)
    };
    Ok(FormatReport { id: f.id, step, cyls, confidence, why: format!("{} {checked}", a.summary).trim().to_string(), alternatives, under: a.under })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_sectors() {
        let mut b = vec![0u8; 512];
        b[..3].copy_from_slice(&[0xeb, 0x28, 0x90]);
        b[11..14].copy_from_slice(&[0, 2, 2]);
        b[19..22].copy_from_slice(&[0xd0, 2, 0xfd]);
        b[24..28].copy_from_slice(&[9, 0, 2, 0]);
        assert_eq!(boot_hint(&b), Some(Boot { family: "ibm.", sectors: 720 }));
        b[0] = 0x60;
        assert_eq!(boot_hint(&b).unwrap().family, "atarist.");
        assert_eq!(boot_hint(&[0; 512]), None);
    }
}
