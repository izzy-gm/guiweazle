//! SCP files as stored: used to swap turns of the disk between files without touching the flux.
use std::collections::BTreeMap;
use std::path::Path;

const TABLE: usize = 16 + 168 * 4;

/// One turn of the disk.
#[derive(Clone, PartialEq, Debug)]
pub struct Rev {
    ticks: u32,
    data: Vec<u8>,
}

#[derive(Clone)]
pub struct Raw {
    head: [u8; 16],
    tracks: BTreeMap<(u32, u32), Vec<Rev>>,
}

fn num(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}

impl Raw {
    pub fn load(p: &Path) -> Result<Raw, String> {
        Raw::parse(&std::fs::read(p).map_err(|e| format!("Could not open the flux that was just read: {e}"))?)
    }

    pub fn parse(d: &[u8]) -> Result<Raw, String> {
        if d.get(..3) != Some(b"SCP") || d.len() < TABLE {
            return Err("The flux file is damaged.".into());
        }
        let mut head = [0; 16];
        head.copy_from_slice(&d[..16]);
        let mut tracks = BTreeMap::new();
        for i in 0..168 {
            let Some(at) = num(d, 16 + 4 * i).filter(|&o| o != 0) else { continue };
            let rev = |r: usize| -> Option<Rev> {
                let h = at + 4 + 12 * r;
                let (ticks, n, o) = (num(d, h)?, num(d, h + 4)?, num(d, h + 8)?);
                Some(Rev { ticks: ticks as u32, data: d.get(at + o..at + o + 2 * n)?.to_vec() })
            };
            let revs = (0..usize::from(d[5])).map(rev).collect::<Option<Vec<_>>>().ok_or("The flux file is cut short.")?;
            tracks.insert((i as u32 / 2, i as u32 % 2), revs);
        }
        Ok(Raw { head, tracks })
    }

    /// Cued at the index, normal timing, nothing empty and nothing in an old layout.
    pub fn is_plain(&self) -> bool {
        let full = |v: &Vec<Rev>| !v.is_empty() && v.iter().all(|r| r.ticks > 0 && !r.data.is_empty());
        self.head[8] & 1 == 1 && self.head[9] == 0 && self.head[11] == 0 && self.head[10] == self.side_byte() && self.tracks.values().all(full) && !self.tracks.is_empty()
    }
    pub fn cylinders(&self) -> u32 {
        self.tracks.keys().map(|t| t.0 + 1).max().unwrap_or(0)
    }
    pub fn only(&self, cyls: &[u32]) -> Raw {
        Raw { head: self.head, tracks: self.tracks.iter().filter(|(t, _)| cyls.contains(&t.0)).map(|(t, v)| (*t, v.clone())).collect() }
    }
    /// Turns a double-stepped recording into one entry per track.
    pub fn every_other(&self) -> Raw {
        Raw { head: self.head, tracks: self.tracks.iter().filter(|(t, _)| t.0 % 2 == 0).map(|(t, v)| ((t.0 / 2, t.1), v.clone())).collect() }
    }
    fn side_byte(&self) -> u8 {
        let side = |h| self.tracks.keys().any(|t| t.1 == h);
        match (side(0), side(1)) {
            (true, false) => 1,
            (false, true) => 2,
            _ => 0,
        }
    }

    pub fn revs(&self) -> usize {
        self.head[5].into()
    }
    pub fn track(&self, t: (u32, u32)) -> &[Rev] {
        self.tracks.get(&t).map_or(&[], Vec::as_slice)
    }
    pub fn set_track(&mut self, t: (u32, u32), v: Vec<Rev>) {
        self.tracks.insert(t, v);
    }
    pub fn with_tracks(&self, tracks: BTreeMap<(u32, u32), Vec<Rev>>) -> Raw {
        let mut r = Raw { head: self.head, tracks };
        r.level(1);
        r
    }

    /// Repeats turns so that every track has as many as the longest one, and at least `min`.
    pub fn level(&mut self, min: usize) {
        self.tracks.retain(|_, v| !v.is_empty());
        let n = self.tracks.values().map(Vec::len).max().unwrap_or(0).max(min).min(255);
        for v in self.tracks.values_mut() {
            let had = v.len();
            for i in had..n {
                v.push(v[i % had].clone());
            }
            v.truncate(n);
        }
        self.head[5] = n as u8;
    }

    pub fn bytes(&self, now: u64) -> Vec<u8> {
        let mut out = vec![0; TABLE];
        out[..16].copy_from_slice(&self.head);
        out[6] = 0;
        out[7] = self.tracks.keys().map(|t| t.0 * 2 + t.1).max().unwrap_or(0) as u8;
        out[8] |= 1 << 5; // has a footer
        out[10] = self.side_byte();
        for (&(c, h), revs) in &self.tracks {
            let i = (c * 2 + h) as usize;
            let at = out.len() as u32;
            out[16 + 4 * i..20 + 4 * i].copy_from_slice(&at.to_le_bytes());
            out.extend(b"TRK");
            out.push(i as u8);
            let mut o = 4 + 12 * revs.len();
            for r in revs {
                for v in [r.ticks, (r.data.len() / 2) as u32, o as u32] {
                    out.extend(v.to_le_bytes());
                }
                o += r.data.len();
            }
            for r in revs {
                out.extend(&r.data);
            }
        }
        let name = format!("GUIWeazle {}", env!("CARGO_PKG_VERSION"));
        let at = out.len() as u32;
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.push(0);
        for v in [0, 0, 0, 0, at, 0] {
            out.extend(v.to_le_bytes());
        }
        out.extend(now.to_le_bytes());
        out.extend(now.to_le_bytes());
        out.extend([0, 0, 0, 0x24]);
        out.extend(b"FPCS");
        let sum = out[16..].iter().fold(0u32, |a, &b| a.wrapping_add(b.into()));
        out[12..16].copy_from_slice(&sum.to_le_bytes());
        out
    }

    pub fn save(&self, p: &Path) -> Result<(), String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        std::fs::write(p, self.bytes(now)).map_err(|e| format!("Could not save the flux: {e}"))
    }
}

/// Joins reads one after another. Every read after the first gets its index mark moved by
/// `shift` of a turn. gw takes sectors that start at the same place in different turns for
/// one, which goes wrong with floppies whose sectors don't line up. All flux is kept.
pub fn join(reads: &[Vec<Rev>], shift: f64) -> Vec<Rev> {
    let mut ticks: Vec<i64> = vec![];
    let mut seams = 0;
    let move_by = reads.iter().flatten().next().map_or(0, |r| (f64::from(r.ticks) * shift) as i64);
    for (i, r) in reads.iter().enumerate() {
        ticks.extend(r.iter().map(|r| i64::from(r.ticks)));
        if let Some(t) = ticks.last_mut().filter(|_| i + 1 < reads.len()) {
            *t += move_by;
            seams += 1;
        }
    }
    let whole = || reads.iter().flatten().cloned().collect();
    match ticks.last_mut() {
        Some(t) if move_by > 0 && *t > move_by * (seams + 1) => *t -= move_by * seams,
        _ => return whole(),
    }
    let mut out: Vec<Rev> = vec![];
    let (mut data, mut at, mut long) = (vec![], 0i64, 0i64);
    let mut held: Vec<u8> = vec![];
    for r in reads.iter().flatten() {
        for w in r.data.as_chunks::<2>().0 {
            held.extend(w);
            let v = i64::from(u16::from_be_bytes(*w));
            if v == 0 {
                long += 65536;
                continue;
            }
            let v = v + std::mem::take(&mut long);
            // As in gw, the interval that crosses the index opens the next turn.
            while out.len() + 1 < ticks.len() && at + v > ticks[out.len()] {
                at -= ticks[out.len()];
                out.push(Rev { ticks: ticks[out.len()] as u32, data: std::mem::take(&mut data) });
            }
            at += v;
            data.append(&mut held);
        }
    }
    data.append(&mut held);
    if out.len() + 1 != ticks.len() {
        return whole();
    }
    out.push(Rev { ticks: ticks[out.len()] as u32, data });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_keeps_all_flux() {
        let turn = |n: u16| Rev { ticks: 1000 * u32::from(n), data: (0..1000).flat_map(|_| n.to_be_bytes()).collect() };
        let reads = [vec![turn(80), turn(80)], vec![turn(81), turn(81)], vec![turn(79)]];
        let all = |v: &[Rev]| v.iter().flat_map(|r| r.data.clone()).collect::<Vec<u8>>();
        let plain = join(&reads, 0.0);
        assert_eq!(plain, reads.concat());
        let j = join(&reads, 0.02);
        assert_eq!(all(&j), all(&plain));
        assert_eq!(j.iter().map(|r| r.ticks).collect::<Vec<_>>(), [80000, 81600, 81000, 82600, 79000 - 3200]);
        for r in &j[..4] {
            let t: i64 = r.data.as_chunks::<2>().0.iter().map(|w| i64::from(u16::from_be_bytes(*w))).sum();
            assert!((t - i64::from(r.ticks)).abs() < 200, "{t} in {}", r.ticks);
        }
    }

    #[test]
    fn round_trip() {
        let rev = |n: u8| Rev { ticks: 100 + u32::from(n), data: vec![0, n, 1, n] };
        let mut head = [0; 16];
        head[..3].copy_from_slice(b"SCP");
        let mut r = Raw { head, tracks: BTreeMap::from([((0, 0), vec![rev(1), rev(2)]), ((3, 1), vec![rev(3), rev(4), rev(5)])]) };
        r.level(2);
        let d = r.bytes(1);
        let b = Raw::parse(&d).unwrap();
        assert_eq!(b.revs(), 3);
        assert_eq!(b.track((0, 0)), [rev(1), rev(2), rev(1)]);
        assert_eq!(b.track((3, 1)), [rev(3), rev(4), rev(5)]);
        assert_eq!(crate::scp::Scp::parse(&d).unwrap().tracks.len(), 2);
        assert!(Raw::parse(&d[..800.min(d.len() - 90)]).is_err());
    }
}
