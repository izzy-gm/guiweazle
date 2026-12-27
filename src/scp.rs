//! SuperCard Pro flux files: reading, pulse statistics and IBM/Amiga sector recognition.
use std::collections::{BTreeMap, BTreeSet};

#[path = "scp_raw.rs"]
pub mod raw;

#[derive(Default, Clone)]
pub struct Track {
    /// Time between flux reversals in nanoseconds, all revolutions joined.
    pub intervals: Vec<u32>,
    pub rev_ns: Vec<u64>,
}

pub struct Scp {
    /// Keyed by (cylinder, head).
    pub tracks: BTreeMap<(u32, u32), Track>,
    pub revs: u8,
}

fn u32le(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}

impl Scp {
    pub fn parse(d: &[u8]) -> Result<Scp, String> {
        if d.get(..3) != Some(b"SCP") || d.len() < 0x2b0 {
            return Err("This is not an SCP flux file.".into());
        }
        let revs = d[5];
        let tick = 25 * (u32::from(d[11]) + 1);
        let mut tracks = BTreeMap::new();
        for i in 0..168usize {
            let Some(off) = u32le(d, 16 + 4 * i).filter(|&o| o != 0) else { continue };
            let mut t = Track::default();
            let mut carry = 0u32;
            for r in 0..usize::from(revs) {
                let h = off + 4 + 12 * r;
                let (Some(dur), Some(n), Some(o)) = (u32le(d, h), u32le(d, h + 4), u32le(d, h + 8)) else { break };
                let start = off + o;
                let Some(raw) = n.checked_mul(2).and_then(|b| start.checked_add(b)).and_then(|e| d.get(start..e)) else { break };
                t.rev_ns.push(dur as u64 * u64::from(tick));
                for c in raw.as_chunks::<2>().0 {
                    let v = u32::from(u16::from_be_bytes([c[0], c[1]]));
                    if v == 0 {
                        carry += 65536;
                    } else {
                        t.intervals.push((carry + v).saturating_mul(tick));
                        carry = 0;
                    }
                }
            }
            tracks.insert((i as u32 / 2, i as u32 % 2), t);
        }
        Ok(Scp { tracks, revs })
    }

    pub fn load(p: &std::path::Path) -> Result<Scp, String> {
        Scp::parse(&std::fs::read(p).map_err(|e| format!("Could not open {}: {e}", p.display()))?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Id {
    pub c: u8,
    pub h: u8,
    pub r: u8,
    pub n: u8,
}

/// What Commodore headers on a track say.
#[derive(Debug, Clone, PartialEq)]
pub struct Cbm {
    /// Counted from 1. The second side of a 1571 disk continues at 36.
    pub track: u8,
    pub id: [u8; 2],
    pub sectors: usize,
}

#[derive(Default, Debug, Clone)]
pub struct Decoded {
    pub fm: bool,
    pub cell_ns: u32,
    /// Average timing mismatch; the right bit rate has the smallest.
    pub strain: f64,
    pub ids: Vec<Id>,
    /// Data of the sector with the lowest number, when it read cleanly.
    pub data: BTreeMap<u8, Vec<u8>>,
    /// Sector numbers from AmigaDOS headers.
    pub amiga: Vec<u8>,
    pub amiga_track: Option<u8>,
}

impl Track {
    pub fn rpm(&self) -> Option<f64> {
        let ns = *self.rev_ns.first()?;
        (ns > 0).then(|| 60e9 / ns as f64)
    }

    /// Pulse-spacing histogram with 100 ns buckets, for the Flux view.
    pub fn histogram(&self) -> Vec<u32> {
        let mut h = vec![0; 120];
        for &i in &self.intervals {
            if let Some(b) = h.get_mut(i as usize / 100) {
                *b += 1;
            }
        }
        h
    }

    /// True when the spacing is random, as on a blank or never-formatted track.
    pub fn looks_blank(&self) -> bool {
        if self.intervals.len() < 5000 {
            return true;
        }
        let h = self.histogram();
        let total: u32 = h.iter().sum();
        let mut sorted = h.clone();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        let top: u32 = sorted.iter().take(16).sum();
        total == 0 || f64::from(top) / f64::from(total) < 0.55
    }

    /// Recovers bit cells, and how far pulses fell from their ideal spots on average.
    fn bits(&self, cell_ns: u32) -> (Vec<u8>, f64) {
        let nominal = f64::from(cell_ns);
        let (mut clock, mut phase) = (nominal, 0.0);
        let mut out = Vec::with_capacity(self.intervals.len() * 3);
        let mut strain = 0.0;
        for &i in &self.intervals {
            let t = f64::from(i) + phase;
            let n = (t / clock).round().clamp(1.0, 64.0);
            let err = t - n * clock;
            strain += (f64::from(i) - n * nominal).abs() / (n * nominal);
            if n <= 8.0 {
                clock = (clock + err / n * 0.05).clamp(nominal * 0.9, nominal * 1.1);
                phase = err * 0.4;
            } else {
                phase = 0.0;
            }
            out.resize(out.len() + n as usize - 1, 0);
            out.push(1);
        }
        let strain = strain / self.intervals.len().max(1) as f64;
        (out, strain)
    }

    /// True for a clean, regular recording of any kind. Noise and mixed-up signals aren't.
    /// Real tracks stay under 0.05 here, and unrecorded ones above 0.10.
    pub fn is_steady(&self) -> bool {
        let some = &self.intervals[..self.intervals.len().min(40_000)];
        if some.len() < 5000 {
            return false;
        }
        (900..4300).step_by(25).any(|cell| {
            let n = f64::from(cell);
            let off: f64 = some
                .iter()
                .map(|&i| {
                    let m = (f64::from(i) / n).round();
                    if (1.0..=6.0).contains(&m) { (f64::from(i) - m * n).abs() / n } else { 0.5 }
                })
                .sum();
            off / (some.len() as f64) < 0.07
        })
    }

    /// Commodore sector headers, which name their own track. `reversed` plays the track
    /// backwards, as on the flip side of a disk that was turned over.
    pub fn commodore(&self, reversed: bool) -> Option<Cbm> {
        let turn = *self.rev_ns.first()? as f64 / 200e6;
        let back;
        let t = if reversed {
            back = Track { intervals: self.intervals.iter().rev().copied().collect(), rev_ns: vec![] };
            &back
        } else {
            self
        };
        // The bit rate depends on the track. gw's names for the four zones, at 300 rpm:
        [3250.0, 3500.0, 3750.0, 4000.0]
            .into_iter()
            .filter_map(|cell: f64| {
                let (bits, _) = t.bits((cell * turn) as u32);
                let mut seen: BTreeMap<(u8, [u8; 2]), BTreeSet<u8>> = BTreeMap::new();
                let mut w = 0u32;
                for (i, &b) in bits.iter().enumerate() {
                    w = w << 1 | u32::from(b);
                    if w & 0xf_ffff == 0xf_fd49 {
                        if let Some(h) = gcr_bytes::<6>(&bits, i - 9).filter(|h| h[1] == h[2] ^ h[3] ^ h[4] ^ h[5] && h[2] < 21 && (1..=70).contains(&h[3])) {
                            seen.entry((h[3], [h[5], h[4]])).or_default().insert(h[2]);
                        }
                    }
                }
                seen.into_iter().map(|((track, id), s)| Cbm { track, id, sectors: s.len() }).max_by_key(|c| c.sectors)
            })
            .max_by_key(|c| c.sectors)
            .filter(|c| c.sectors > 2)
    }

    /// Looks for sector headers at one bit rate and encoding.
    pub fn decode(&self, cell_ns: u32, fm: bool) -> Decoded {
        let (bits, strain) = self.bits(cell_ns);
        let mut out = Decoded { fm, cell_ns, strain, ..Default::default() };
        let byte = |p: usize| -> Option<u8> {
            let s = bits.get(p..p + 16)?;
            Some((0..8).fold(0, |v, k| v << 1 | s[k * 2 + 1]))
        };
        let bytes = |p: usize, n: usize| -> Option<Vec<u8>> { (0..n).map(|k| byte(p + 16 * k)).collect() };
        let mut w = 0u64;
        let mut last: Option<Id> = None;
        for (i, &b) in bits.iter().enumerate() {
            w = w << 1 | u64::from(b);
            let next = i + 1;
            let (mark, body, crc0) = if fm {
                match w & 0xffff {
                    0xf57e => (0xfe, next, crc(0xffff, &[0xfe])),
                    0xf56f => (0xfb, next, crc(0xffff, &[0xfb])),
                    0xf56a => (0xf8, next, crc(0xffff, &[0xf8])),
                    _ => continue,
                }
            } else {
                if w & 0xffff_ffff != 0x4489_4489 {
                    continue;
                }
                if w & 0xffff_ffff_ffff == 0x4489_4489_4489 {
                    let Some(m) = byte(next) else { continue };
                    (m, next + 16, crc(0xffff, &[0xa1, 0xa1, 0xa1, m]))
                } else {
                    if let Some((track, sector)) = amiga_header(&bits, next) {
                        out.amiga.push(sector);
                        out.amiga_track = Some(track);
                    }
                    continue;
                }
            };
            match mark {
                0xfe => {
                    let Some(h) = bytes(body, 6) else { continue };
                    if crc(crc0, &h) == 0 {
                        let id = Id { c: h[0], h: h[1], r: h[2], n: h[3] };
                        out.ids.push(id);
                        last = Some(id);
                    }
                }
                0xfb | 0xf8 => {
                    let Some(id) = last.take().filter(|i| i.n <= 6) else { continue };
                    let Some(mut b) = bytes(body, (128usize << id.n) + 2) else { continue };
                    if crc(crc0, &b) == 0 {
                        b.truncate(b.len() - 2);
                        out.data.insert(id.r, b);
                    }
                }
                _ => {}
            }
        }
        out.ids.sort_unstable();
        out.ids.dedup();
        out.amiga.sort_unstable();
        out.amiga.dedup();
        out
    }

    /// Tries every common bit rate and returns the one that finds most sectors.
    pub fn best_decode(&self) -> Option<Decoded> {
        const TRIES: &[(u32, bool)] = &[(2000, false), (1000, false), (1667, false), (4000, true), (2000, true), (3333, true), (500, false), (1000, true)];
        let found = |d: &Decoded| d.ids.len() + d.amiga.len();
        TRIES
            .iter()
            .map(|&(cell, fm)| self.decode(cell, fm))
            .filter(|d| found(d) > 0)
            .max_by(|a, b| found(a).cmp(&found(b)).then(b.strain.total_cmp(&a.strain)))
    }
}

/// Decodes Commodore's code, where five bits stand for four.
fn gcr_bytes<const N: usize>(bits: &[u8], at: usize) -> Option<[u8; N]> {
    const CODE: [u8; 16] = [0b01010, 0b01011, 0b10010, 0b10011, 0b01110, 0b01111, 0b10110, 0b10111, 0b01001, 0b11001, 0b11010, 0b11011, 0b01101, 0b11101, 0b11110, 0b10101];
    let mut out = [0; N];
    for (k, o) in out.iter_mut().enumerate() {
        for half in 0..2 {
            let p = at + 5 * (2 * k + half);
            let v = bits.get(p..p + 5)?.iter().fold(0, |v, &b| v << 1 | b);
            *o = *o << 4 | CODE.iter().position(|&c| c == v)? as u8;
        }
    }
    Some(out)
}

fn amiga_header(bits: &[u8], p: usize) -> Option<(u8, u8)> {
    let long = |k: usize| -> Option<u32> { Some(bits.get(p + 32 * k..p + 32 * k + 32)?.iter().fold(0, |v, &b| v << 1 | u32::from(b))) };
    const M: u32 = 0x5555_5555;
    let pair = |k: usize| -> Option<u32> { Some((long(k)? & M) << 1 | (long(k + 1)? & M)) };
    let info = pair(0)?;
    let mut sum = 0;
    for k in 0..10 {
        sum ^= long(k)? & M;
    }
    let [fmt, track, sector, _] = info.to_be_bytes();
    (fmt == 0xff && track < 168 && sector < 22 && sum == pair(10)?).then_some((track, sector))
}

pub fn crc(mut c: u16, d: &[u8]) -> u16 {
    for &x in d {
        c ^= u16::from(x) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { c << 1 ^ 0x1021 } else { c << 1 };
        }
    }
    c
}
