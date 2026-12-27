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
        let side = |h| self.tracks.keys().any(|t| t.1 == h);
        out[6] = 0;
        out[7] = self.tracks.keys().map(|t| t.0 * 2 + t.1).max().unwrap_or(0) as u8;
        out[8] |= 1 << 5; // has a footer
        out[10] = match (side(0), side(1)) {
            (true, false) => 1,
            (false, true) => 2,
            _ => 0,
        };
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

#[cfg(test)]
mod tests {
    use super::*;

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
