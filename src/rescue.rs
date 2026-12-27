//! Recovering damaged disks: reads the bad tracks again and again, then joins the
//! turns of the disk that hold good sectors into one flux file. Only real reads are
//! used, and the finished file is decoded again before anyone calls it good.
use crate::gw::{self, Grid, State, TrackLine};
use crate::plan::{self, Layout};
use crate::scp::raw::{join, Raw, Rev};
use crate::scp::Scp;
use crate::settings::Drive;
use crate::task::{Ctx, Res, Stop};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Track = (u32, u32);
type Sectors = BTreeSet<usize>;

/// Reads of a track with nothing readable, for each 5 minutes allowed. Such tracks are
/// often just unformatted, so they don't get all of the time.
const TRIES_EMPTY: u32 = 3;

/// How long to keep trying.
struct Limit {
    start: Instant,
    longest: Duration,
    /// When something new last turned up.
    news: Instant,
}

impl Limit {
    fn new(longest: Duration) -> Self {
        let start = Instant::now();
        Limit { start, longest, news: start }
    }
    /// Half the time without a new sector means more is unlikely.
    fn over(&self) -> bool {
        self.start.elapsed() >= self.longest || self.news.elapsed() >= self.longest / 2
    }
    fn tries_empty(&self) -> u32 {
        TRIES_EMPTY.saturating_mul((self.longest.as_secs() / 300).clamp(1, 1 << 20) as u32)
    }
}
/// Ways to join turns of one track, tried until one keeps every sector: with complete reads
/// rather than the fewest turns, and by how much of a turn to move the index in between.
const WAYS: [(bool, f64); 5] = [(false, 0.0), (false, 0.02), (true, 0.0), (true, 0.02), (true, 0.05)];
/// Cylinders per command, so that stopping doesn't take long.
const CHUNK: usize = 8;

/// One read of some tracks, and the sectors its flux really contains.
struct Pass {
    flux: Raw,
    good: Grid,
}

/// Everything read from one disk so far. Cheap to clone, so another round can start from it.
#[derive(Clone)]
pub struct Rescue {
    pub layout: Layout,
    pub drive: Drive,
    revs: u32,
    passes: Vec<Arc<Pass>>,
    finished: Option<Arc<Raw>>,
    /// Sectors the first read missed.
    first_missing: u32,
    /// Tracks with a clean recording that has no sectors of this format. That is how some
    /// copy protection looks, and reading them again changes nothing.
    odd: BTreeSet<Track>,
}

/// Ways to put the head over a track. A worn or misaligned disk may only read one way.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Approach {
    Below,
    Above,
    /// Between two 80-track positions, where a 40-track drive writes its wider tracks.
    Beside,
    /// From track 0, with more turns.
    Fresh,
}

fn set(v: &[bool]) -> Sectors {
    v.iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect()
}

fn all_cyls(l: &Layout) -> Vec<u32> {
    (l.first()..l.cyls).collect()
}

impl Rescue {
    /// The first full read of the disk.
    pub fn first_read(ctx: &Ctx, layout: Layout, drive: Drive, revs: u32, tmp: &Path) -> Res<Self> {
        let file = tmp.join("first.scp");
        let text = ctx.gw(&plan::read_flux(Some(&layout), &drive, revs, true, &file.to_string_lossy()))?;
        let good = gw::parse_grid(&text, &all_cyls(&layout));
        let mut r = Rescue { layout, drive, revs, passes: vec![Arc::new(Pass { flux: Raw::load(&file)?, good })], finished: None, first_missing: 0, odd: BTreeSet::new() };
        r.odd = r.find_odd(&file);
        let _ = std::fs::remove_file(&file);
        r.first_missing = r.missing();
        Ok(r)
    }

    fn find_odd(&self, file: &Path) -> BTreeSet<Track> {
        let none: Vec<Track> = self.tracks().into_iter().filter(|&t| self.total(t) > 0 && self.known(t).is_empty()).collect();
        // A disk full of them is more likely the wrong format.
        if none.is_empty() || none.len() > 8 {
            return BTreeSet::new();
        }
        let Ok(scp) = Scp::load(file) else { return BTreeSet::new() };
        none.into_iter().filter(|t| scp.tracks.get(t).is_some_and(|t| t.is_steady())).collect()
    }

    fn total(&self, t: Track) -> usize {
        self.passes.iter().filter_map(|p| p.good.get(&t)).map(Vec::len).max().unwrap_or(0)
    }
    fn known(&self, t: Track) -> Sectors {
        self.passes.iter().filter_map(|p| p.good.get(&t)).flat_map(|v| set(v)).collect()
    }
    fn tracks(&self) -> Vec<Track> {
        self.passes.iter().flat_map(|p| p.good.keys().copied()).collect::<BTreeSet<_>>().into_iter().collect()
    }
    fn bad_tracks(&self) -> Vec<Track> {
        self.tracks().into_iter().filter(|&t| self.known(t).len() < self.total(t)).collect()
    }
    fn missing(&self) -> u32 {
        self.tracks().iter().map(|&t| (self.total(t) - self.known(t).len()) as u32).sum()
    }

    fn show(&self, ctx: &Ctx, t: Track) {
        let (good, total) = (self.known(t).len() as u32, self.total(t) as u32);
        let state = match good {
            g if g == total => State::Good,
            0 => State::Bad,
            _ => State::Partial,
        };
        ctx.track(TrackLine { cyl: t.0, head: t.1, state, good, total, retry: true });
    }

    /// Reads bad tracks until they are complete, nothing new turns up, time runs out or the
    /// user has had enough. Returns a note when a device error ended it early.
    fn reread(&mut self, ctx: &Ctx, tmp: &Path, limit: &mut Limit) -> Res<Option<String>> {
        let mut idle: BTreeMap<Track, u32> = BTreeMap::new();
        let mut round = 0;
        let mut errors = 0;
        loop {
            let bad = self.bad_tracks();
            let bad: Vec<Track> = bad.into_iter().filter(|t| !self.odd.contains(t)).collect();
            let empty = bad.iter().filter(|&&t| self.known(t).is_empty()).count();
            let todo: Vec<Track> = bad
                .into_iter()
                .filter(|t| {
                    let most = if empty > 10 { 1 } else { limit.tries_empty() };
                    !self.known(*t).is_empty() || idle.get(t).copied().unwrap_or(0) < most
                })
                .collect();
            if todo.is_empty() {
                return Ok(None);
            }
            let ways: &[Approach] = match self.layout.step {
                2 => &[Approach::Below, Approach::Above, Approach::Beside, Approach::Fresh],
                _ => &[Approach::Below, Approach::Above, Approach::Fresh],
            };
            let mut way = ways[round % ways.len()];
            // One command per track is too slow with many of them.
            if way == Approach::Above && todo.len() > CHUNK {
                way = Approach::Below;
            }
            round += 1;
            for (cyls, heads) in chunks(&todo, if way == Approach::Above { 1 } else { CHUNK }) {
                if ctx.finish_asked() || limit.over() {
                    return Ok(None);
                }
                let left = self.missing();
                let s = if left == 1 { "" } else { "s" };
                ctx.stage(format!("Recovering {left} sector{s}, attempt {round}"));
                match self.reread_chunk(ctx, tmp, way, &cyls, &heads) {
                    Ok(new) => {
                        errors = 0;
                        if !new.is_empty() {
                            limit.news = Instant::now();
                        }
                        for t in cyls.iter().flat_map(|&c| heads.iter().map(move |&h| (c, h))).filter(|t| todo.contains(t)) {
                            *idle.entry(t).or_default() += 1;
                            if new.contains(&t) {
                                idle.insert(t, 0);
                            }
                        }
                    }
                    Err(Stop::Cancelled) => return Err(Stop::Cancelled),
                    // What was read before a loose cable is still worth keeping.
                    Err(Stop::Failed(e)) => {
                        errors += 1;
                        if errors == 2 {
                            return Ok(Some(e));
                        }
                    }
                }
            }
        }
    }

    /// Returns the tracks where this read found something new.
    fn reread_chunk(&mut self, ctx: &Ctx, tmp: &Path, way: Approach, cyls: &[u32], heads: &[u32]) -> Res<Vec<Track>> {
        let (first, last) = (self.layout.position(cyls[0]), self.drive.tracks.max(self.layout.cyls * self.layout.step).saturating_sub(1));
        let from = match way {
            Approach::Below | Approach::Beside => first.saturating_sub(8),
            Approach::Above => (first + 8).min(last),
            Approach::Fresh => 0,
        };
        ctx.gw(&plan::seek(&self.drive, from))?;
        let revs = self.revs.max(3) + if way == Approach::Fresh { 2 } else { 0 };
        let file = tmp.join("again.scp");
        let text = ctx.gw_quiet(&plan::reread(&self.layout, &self.drive, revs, cyls, heads, way == Approach::Beside, &file.to_string_lossy()))?;
        let news = |g: &Grid| -> Vec<Track> { g.iter().filter(|(t, v)| !set(v).is_subset(&self.known(**t))).map(|(t, _)| *t).collect() };
        if news(&gw::parse_grid(&text, cyls)).is_empty() {
            return Ok(vec![]);
        }
        // gw decodes a little more than it saves, so ask what the file itself holds.
        let flux = Raw::load(&file)?;
        let good = self.contents(ctx, tmp, &file, cyls, heads)?;
        let new = news(&good);
        if !new.is_empty() {
            self.passes.push(Arc::new(Pass { flux, good }));
            for &t in &new {
                self.show(ctx, t);
            }
        }
        Ok(new)
    }

    fn contents(&self, ctx: &Ctx, tmp: &Path, file: &Path, cyls: &[u32], heads: &[u32]) -> Res<Grid> {
        let out = tmp.join("check.img");
        let text = ctx.gw_quiet(&plan::convert_some(&self.layout, cyls, heads, &file.to_string_lossy(), &out.to_string_lossy()))?;
        Ok(gw::parse_grid(&text, cyls))
    }

    /// Builds the finished flux. `ways` has the way to join each track, when not the first.
    fn merge(&self, ctx: &Ctx, tmp: &Path, ways: &BTreeMap<Track, usize>, turns: &mut BTreeMap<Track, Vec<(Rev, Sectors)>>) -> Res<(Raw, BTreeSet<Track>)> {
        let mut out = self.passes[0].flux.clone();
        let base = out.revs();
        let mut joined: BTreeMap<Track, Vec<Rev>> = BTreeMap::new();
        // Pass and track pairs whose separate turns need a closer look.
        let mut look: BTreeMap<usize, Vec<Track>> = BTreeMap::new();
        let mut plans: BTreeMap<Track, Vec<usize>> = BTreeMap::new();
        for t in self.tracks() {
            let sets: Vec<Sectors> = self.passes.iter().map(|p| p.good.get(&t).map(|v| set(v)).unwrap_or_default()).collect();
            let picks = cover(&sets, &self.known(t));
            if picks.is_empty() || picks == [0] {
                continue;
            }
            if picks.len() == 1 && self.passes[picks[0]].flux.track(t).len() <= base {
                out.set_track(t, self.passes[picks[0]].flux.track(t).to_vec());
                continue;
            }
            if WAYS[ways.get(&t).copied().unwrap_or(0)].0 {
                let reads: Vec<Vec<Rev>> = picks.iter().map(|&p| self.passes[p].flux.track(t).to_vec()).collect();
                joined.insert(t, join(&reads, WAYS[ways[&t]].1));
            } else {
                if !turns.contains_key(&t) {
                    for &p in &picks {
                        look.entry(p).or_default().push(t);
                    }
                }
                plans.insert(t, picks);
            }
        }
        // What each turn holds by itself, so the file doesn't grow more than it must.
        for (p, ts) in look {
            let flux = &self.passes[p].flux;
            for r in 0..flux.revs() {
                let some: BTreeMap<Track, Vec<Rev>> = ts.iter().filter_map(|&t| Some((t, vec![flux.track(t).get(r)?.clone()]))).collect();
                if some.is_empty() {
                    continue;
                }
                let one = flux.with_tracks(some.clone());
                let file = tmp.join("turn.scp");
                one.save(&file)?;
                let cyls: Vec<u32> = some.keys().map(|t| t.0).collect::<BTreeSet<_>>().into_iter().collect();
                let good = self.contents(ctx, tmp, &file, &cyls, &[0, 1])?;
                for (t, mut v) in some {
                    let has = good.get(&t).map(|v| set(v)).unwrap_or_default();
                    turns.entry(t).or_default().push((v.remove(0), has));
                }
            }
        }
        for (t, picks) in plans {
            let known = self.known(t);
            let turns = turns.get(&t).map(Vec::as_slice).unwrap_or_default();
            let sets: Vec<Sectors> = turns.iter().map(|x| x.1.clone()).collect();
            let single = cover(&sets, &known);
            let mut left: Sectors = known.iter().filter(|s| !single.iter().any(|&i| sets[i].contains(s))).copied().collect();
            let mut v: Vec<Vec<Rev>> = single.iter().map(|&i| vec![turns[i].0.clone()]).collect();
            // Sectors written across the index only survive in neighbouring turns.
            for p in picks {
                let has = self.passes[p].good.get(&t).map(|v| set(v)).unwrap_or_default();
                if left.iter().any(|s| has.contains(s)) {
                    left.retain(|s| !has.contains(s));
                    v.push(self.passes[p].flux.track(t).to_vec());
                }
            }
            joined.insert(t, join(&v, WAYS[ways.get(&t).copied().unwrap_or(0)].1));
        }
        let done = joined.keys().copied().collect();
        for (t, v) in joined {
            out.set_track(t, v);
        }
        // Every track in the file must have the same number of turns.
        out.level(base);
        Ok((out, done))
    }

    /// Joins what was read, writes the flux and image files, and returns what they really hold.
    pub(crate) fn finish(&mut self, ctx: &Ctx, tmp: &Path, flux: &Path, image: &Path) -> Res<Grid> {
        let mut ways: BTreeMap<Track, usize> = BTreeMap::new();
        let mut turns = BTreeMap::new();
        let mut kept: BTreeMap<Track, Vec<usize>> = BTreeMap::new();
        let has = |g: &Grid, t: &Track| g.get(t).map(|v| set(v)).unwrap_or_default();
        loop {
            let (m, joined) = self.merge(ctx, tmp, &ways, &mut turns)?;
            m.save(flux)?;
            self.finished = Some(Arc::new(m));
            // Tracks that were joined are checked first, and joined another way if that lost something.
            let todo: Vec<Track> = joined.into_iter().filter(|t| kept.get(t).is_none_or(|k| k.len() <= WAYS.len())).collect();
            let mut again = false;
            if !todo.is_empty() {
                let cyls: Vec<u32> = todo.iter().map(|t| t.0).collect::<BTreeSet<_>>().into_iter().collect();
                let held = self.contents(ctx, tmp, flux, &cyls, &[0, 1])?;
                for t in todo {
                    let k = kept.entry(t).or_default();
                    k.push(has(&held, &t).len());
                    if k.len() > WAYS.len() || self.known(t).is_subset(&has(&held, &t)) {
                        k.resize(WAYS.len() + 1, 0); // settled
                    } else if k.len() < WAYS.len() {
                        ways.insert(t, k.len());
                        again = true;
                    } else {
                        // None was perfect, so go back to the best.
                        let best = (0..k.len()).rev().max_by_key(|&i| k[i]).unwrap_or(0);
                        again |= ways.insert(t, best) != Some(best);
                        k.resize(WAYS.len() + 1, 0);
                    }
                }
            }
            if !again {
                let text = ctx.gw(&plan::convert(&self.layout, true, &flux.to_string_lossy(), &image.to_string_lossy()))?;
                return Ok(gw::parse_grid(&text, &all_cyls(&self.layout)));
            }
        }
    }

    /// Different floppies with the same contents, the most complete first.
    pub(crate) fn of_copies(layout: Layout, copies: Vec<(Raw, Grid)>) -> Self {
        let revs = copies.iter().map(|c| c.0.revs()).max().unwrap_or(1) as u32;
        let passes = copies.into_iter().map(|(flux, good)| Arc::new(Pass { flux, good })).collect();
        let mut r = Rescue { layout, drive: Drive::default(), revs, passes, finished: None, first_missing: 0, odd: BTreeSet::new() };
        r.first_missing = r.missing();
        r
    }

    pub(crate) fn result(&self, held: &Grid) -> Finished {
        let lacks = |t: Track| held.get(&t).is_none_or(|v| set(v).is_empty());
        let odd: Vec<Track> = self.odd.iter().copied().filter(|&t| lacks(t)).collect();
        let total: usize = self.tracks().iter().filter(|t| !odd.contains(t)).map(|&t| self.total(t)).sum();
        let gaps: Vec<(u32, u32, u32)> = self
            .tracks()
            .into_iter()
            .filter(|t| !odd.contains(t))
            .map(|t| (t.0, t.1, (self.total(t) - held.get(&t).map_or(0, |v| set(v).len()).min(self.total(t))) as u32))
            .filter(|g| g.2 > 0)
            .collect();
        let lost: u32 = gaps.iter().map(|g| g.2).sum();
        let not_odd = self.first_missing - odd.iter().map(|&t| self.total(t) as u32).sum::<u32>().min(self.first_missing);
        Finished { total: total as u32, gaps, odd, recovered: not_odd.saturating_sub(lost), note: None }
    }

    /// Recovers what it can and leaves the finished files in `flux` and `image`.
    pub fn run(&mut self, ctx: &Ctx, tmp: &Path, patience: Duration, flux: &Path, image: &Path) -> Res<Finished> {
        let mut limit = Limit::new(patience);
        let mut note = None;
        for last in [false, true] {
            if self.bad_tracks().iter().any(|t| !self.odd.contains(t)) && !patience.is_zero() {
                ctx.allow_finish(true);
                let r = self.reread(ctx, tmp, &mut limit);
                ctx.allow_finish(false);
                note = r?;
                ctx.stage("Joining the recovered sectors");
            } else {
                ctx.stage("Making the finished files");
            }
            let held = self.finish(ctx, tmp, flux, image)?;
            // Rarely, gw saw a sector in the first read that its file doesn't hold.
            let wrong: Vec<Track> = self.tracks().into_iter().filter(|t| !self.known(*t).is_subset(&held.get(t).map(|v| set(v)).unwrap_or_default())).collect();
            if !wrong.is_empty() && !last {
                let mut first = Pass { flux: self.passes[0].flux.clone(), good: self.passes[0].good.clone() };
                for t in wrong {
                    first.good.insert(t, held.get(&t).cloned().unwrap_or_else(|| vec![false; self.total(t)]));
                }
                self.passes[0] = Arc::new(first);
                self.first_missing = self.first_missing.max(self.missing());
                continue;
            }
            return Ok(Finished { note, ..self.result(&held) });
        }
        unreachable!("the second pass always returns")
    }

    /// True when the first read was complete, so the flux needs no work.
    pub fn clean(&self) -> bool {
        self.missing() == 0
    }
    pub fn save_first(&self, flux: &Path) -> Result<Finished, String> {
        self.passes[0].flux.save(flux)?;
        Ok(Finished { total: self.tracks().iter().map(|&t| self.total(t) as u32).sum(), gaps: vec![], odd: vec![], recovered: 0, note: None })
    }

    /// Before adding to earlier reads, makes sure the disk in the drive is the one they came from.
    pub fn check_same_disk(&self, ctx: &Ctx, tmp: &Path) -> Res<()> {
        ctx.stage("Checking that it's the same disk");
        let Some(old) = &self.finished else { return Ok(()) };
        let bad = self.bad_tracks();
        let mid = self.layout.cyls / 2;
        let mut refs: Vec<u32> = vec![];
        for c in [0, 17, mid, 1, 2, mid + 1, 5, 10, 30].into_iter().chain(0..self.layout.cyls) {
            if refs.len() < 3 && c < self.layout.cyls && !refs.contains(&c) && self.total((c, 0)) > 0 && !bad.contains(&(c, 0)) {
                refs.push(c);
            }
        }
        refs.sort_unstable();
        if refs.is_empty() {
            return Err(Stop::Failed("There isn't one complete track to compare, so GUIWeazle can't tell if this is the same disk. Back it up again from the start instead.".into()));
        }
        let (now, before) = (tmp.join("now.scp"), tmp.join("before.scp"));
        old.save(&before)?;
        let mut compared = 0;
        for _ in 0..3 {
            ctx.gw_quiet(&plan::reread(&self.layout, &self.drive, self.revs.max(3), &refs, &[0], false, &now.to_string_lossy()))?;
            for &c in &refs {
                let data = |file: &Path| -> Res<Option<Vec<u8>>> {
                    let out = tmp.join("same.img");
                    let _ = std::fs::remove_file(&out);
                    let text = ctx.gw_quiet(&plan::convert_some(&self.layout, &[c], &[0], &file.to_string_lossy(), &out.to_string_lossy()))?;
                    let full = gw::parse_grid(&text, &[c]).get(&(c, 0)).is_some_and(|v| v.iter().all(|&g| g));
                    Ok(std::fs::read(&out).ok().filter(|d| full && !d.is_empty()))
                };
                if let (Some(a), Some(b)) = (data(&before)?, data(&now)?) {
                    if a != b {
                        return Err(Stop::Failed("This looks like a different disk, so nothing was added. Put the damaged disk back in and try again.".into()));
                    }
                    compared += 1;
                }
            }
            if compared > 0 {
                return Ok(());
            }
        }
        Err(Stop::Failed("GUIWeazle couldn't read enough to tell if this is the same disk, so nothing was added. Check that it's in properly and try again.".into()))
    }
}

pub struct Finished {
    pub total: u32,
    /// Track, side and how many sectors are still missing.
    pub gaps: Vec<(u32, u32, u32)>,
    /// Tracks recorded in some other way, often for copy protection. Not counted in the total.
    pub odd: Vec<(u32, u32)>,
    pub recovered: u32,
    pub note: Option<String>,
}

/// Picks few sets that together hold everything in `want` that any of them has, best first.
fn cover(sets: &[Sectors], want: &Sectors) -> Vec<usize> {
    let mut left = want.clone();
    let mut picks = vec![];
    loop {
        // The earliest wins a tie, which prefers the first read.
        let best = sets.iter().enumerate().map(|(i, s)| (s.intersection(&left).count(), i)).max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        match best {
            Some((n, i)) if n > 0 => {
                left.retain(|s| !sets[i].contains(s));
                picks.push(i);
            }
            _ => return picks,
        }
    }
}

/// Groups tracks into commands that read the same sides.
fn chunks(todo: &[Track], size: usize) -> Vec<(Vec<u32>, Vec<u32>)> {
    let mut sides: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &(c, h) in todo {
        sides.entry(c).or_default().push(h);
    }
    let mut groups: BTreeMap<Vec<u32>, Vec<u32>> = BTreeMap::new();
    for (c, h) in sides {
        groups.entry(h).or_default().push(c);
    }
    groups.into_iter().flat_map(|(h, c)| c.chunks(size).map(|c| (c.to_vec(), h.clone())).collect::<Vec<_>>()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_few_reads() {
        let s = |v: &[usize]| v.iter().copied().collect::<Sectors>();
        let sets = [s(&[0, 1, 2]), s(&[2, 3]), s(&[3, 4]), s(&[4])];
        assert_eq!(cover(&sets, &s(&[0, 1, 2, 3, 4])), [0, 2]);
        assert_eq!(cover(&[s(&[1]), s(&[1])], &s(&[1])), [0]);
        assert!(cover(&sets, &s(&[])).is_empty());
    }

    #[test]
    fn any_limit_works() {
        for m in [1, 5, 600, u64::from(u32::MAX)] {
            let l = Limit::new(Duration::from_secs(m * 60));
            assert!(!l.over() && l.tries_empty() >= TRIES_EMPTY);
        }
        assert!(Limit::new(Duration::ZERO).over());
        assert_eq!(Limit::new(Duration::from_secs(1800)).tries_empty(), 18);
    }

    #[test]
    fn groups_by_side() {
        assert_eq!(chunks(&[(1, 0), (2, 0), (2, 1), (5, 0), (6, 0)], 2), [(vec![1, 5], vec![0]), (vec![6], vec![0]), (vec![2], vec![0, 1])]);
    }
}
