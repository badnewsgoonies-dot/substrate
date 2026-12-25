//! From a list of what there is to what the game wants: sheets are cut, painted, trimmed and hung in the game's own axes.
use crate::paint::*;
use crate::sheet::*;
use crate::unfold::WallAt;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use street::base::*;
use substrate::painted::{Cutout, Level, Picture, Upright};
use substrate::space::Vec2;

/// Something flat to paint and hang.
#[derive(Clone)]
pub struct Job {
    pub name: String,
    pub from: From,
    pub sheet: Sheet,
    pub draw: Draw,
    pub keep: Option<Keep>,
    /// Whether it is there from behind as well.
    pub both: bool,
    /// Whether nothing shows through it.
    pub solid: bool,
    /// The most dots a metre it is worth.
    pub cap: f64,
    /// About how big the cells are that it is cut along the lines of.
    pub cells: (f64, f64),
    /// Where across it those lines are, if not evenly spread.
    pub lines: Option<Vec<f64>>,
    /// The wall it is, if whatever is let into that is to be cut out of it.
    pub wall: Option<WallAt>,
    /// The opening it is seen through, if it is behind a wall.
    pub hole: Option<Hole>,
    /// Whether its edges meet those of other sides.
    pub tight: bool,
}

/// Something round: painted from several ways round it.
#[derive(Clone)]
pub struct Round {
    pub name: String,
    pub at: [f64; 2],
    pub wide: f64,
    pub y: (f64, f64),
    pub reach: f64,
    /// The way round it is first painted from, how much further round each next one is, in degrees, and how many.
    pub ways: (f64, f64, usize),
    /// How far off it is painted from, and how far across the alley at the most.
    pub off: f64,
    pub across: f64,
    pub draw: Draw,
    pub keep: Option<Keep>,
    pub cap: f64,
    /// Whether it has a glow or steam, that is lit as whatever is behind it is.
    pub behind: bool,
}

#[derive(Default)]
pub struct Made {
    pub uprights: Vec<Upright>,
    pub levels: Vec<Level>,
    pub cutouts: Vec<Cutout>,
    pub pictures: Vec<Picture>,
    /// What of the street's things stands in a body's way, in the film's metres: from x to x and from z to z.
    pub feet: Vec<[f64; 4]>,
}

/// A dot no more solid than this can hardly be seen.
const FAINT: u8 = 8;

/// What a thing fences in is no ground to walk on. Where what stands in a body's way of one thing runs along three
/// sides or more of all the ground it takes up, there is a stair down in it or a hole, and the whole of that ground is
/// in a body's way: but not where it is too small for a body to get into in any case.
fn fenced_in(feet: &[[f64; 4]]) -> Option<[f64; 4]> {
    let all = feet.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |a, f| [a[0].min(f[0]), a[1].max(f[1]), a[2].min(f[2]), a[3].max(f[3])]);
    if all[1] - all[0] < 0.9 || all[3] - all[2] < 0.9 {
        return None;
    }
    // how much of an edge is taken up by what lies along it and is thin across it: `k` is the edge, by which of the
    // four numbers it is
    let fenced = |k: usize| {
        let (across, along) = if k < 2 { (0, 2) } else { (2, 0) };
        let mut runs: Vec<(f64, f64)> = feet.iter().filter(|f| (f[k] - all[k]).abs() < 0.25 && f[across + 1] - f[across] < 0.5).map(|f| (f[along], f[along + 1])).collect();
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut covered, mut upto) = (0.0, f64::MIN);
        for (a, b) in runs {
            covered += (b - a.max(upto)).max(0.0);
            upto = upto.max(b);
        }
        covered > 0.8 * (all[along + 1] - all[along])
    };
    ((0..4).filter(|k| fenced(*k)).count() >= 3).then_some(all)
}

/// What stands in a body's way of one thing, where all of it is so near together that a body could not get in
/// between, is one thing to walk round: a post on a foot of eight sides, the two rails of a ladder. As many little
/// boxes it would have a nook wherever two of them meet.
fn small(feet: &[[f64; 4]]) -> Option<[f64; 4]> {
    let all = feet.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |a, f| [a[0].min(f[0]), a[1].max(f[1]), a[2].min(f[2]), a[3].max(f[3])]);
    (feet.len() > 1 && all[1] - all[0] < 0.9 && all[3] - all[2] < 0.9).then_some(all)
}

/// The boxes of one thing, gathered into those that touch one another.
fn touching(feet: &[[f64; 4]]) -> Vec<Vec<[f64; 4]>> {
    let near = |a: &[f64; 4], b: &[f64; 4]| a[0] <= b[1] + 0.02 && b[0] <= a[1] + 0.02 && a[2] <= b[3] + 0.02 && b[2] <= a[3] + 0.02;
    let mut parts: Vec<Vec<[f64; 4]>> = vec![];
    for f in feet {
        let (mut with, apart): (Vec<_>, Vec<_>) = std::mem::take(&mut parts).into_iter().partition(|p| p.iter().any(|g| near(f, g)));
        let mut all: Vec<[f64; 4]> = with.drain(..).flatten().collect();
        all.push(*f);
        parts = apart;
        parts.push(all);
    }
    parts
}

/// A body is stopped by whatever is solid between the height of its knee and the top of its head.
const KNEE: f64 = 0.3;
const HEAD: f64 = 1.7;

fn floor_at(x: f64, z: f64) -> f64 {
    if crate::city::is_paved(x, z) { alley::Y } else { 0.0 }
}

/// What of a painted side stands in a body's way: as much of it as is solid at a body's height, or all of it if it lies
/// well below the ground, where there is a hole to fall into.
fn foot_of(s: &Sheet, p: &Picture, out: &mut Vec<[f64; 4]>) {
    let mid = s.at(0.5 * s.wide, 0.5 * s.tall);
    let floor = floor_at(mid[0], mid[2]);
    let hole = s.is_level() && mid[1] < floor - KNEE;
    let solid = |x: usize, y: usize| p.dots[x * p.tall + y][3] > 128;
    let rows: Vec<usize> = (0..p.tall).filter(|y| {
        let high = s.o[1] + s.down[1] * s.tall * (*y as f64 + 0.5) / p.tall as f64;
        hole || (!s.is_level() && high > floor + KNEE && high < floor + HEAD)
    }).collect();
    let columns: Vec<usize> = (0..p.wide).filter(|x| rows.iter().any(|y| solid(*x, *y))).collect();
    let rows: Vec<usize> = rows.into_iter().filter(|y| columns.iter().any(|x| solid(*x, *y))).collect();
    let (Some(x0), Some(x1), Some(y0), Some(y1)) = (columns.first(), columns.last(), rows.first(), rows.last()) else { return };
    // not a speck, and not a sliver that only just reaches up to a knee
    if !hole && ((y1 + 1 - y0) as f64 * s.tall / p.tall as f64) < 0.2 {
        return;
    }
    let (u, v) = ((s.wide * *x0 as f64 / p.wide as f64, s.wide * (x1 + 1) as f64 / p.wide as f64), (s.tall * *y0 as f64 / p.tall as f64, s.tall * (y1 + 1) as f64 / p.tall as f64));
    let corners = [s.at(u.0, v.0), s.at(u.1, v.0), s.at(u.0, v.1), s.at(u.1, v.1)];
    let most = |k: usize| corners.iter().map(|c| c[k]).fold(f64::MIN, f64::max);
    let least = |k: usize| corners.iter().map(|c| c[k]).fold(f64::MAX, f64::min);
    out.push([least(0) - 0.01, most(0) + 0.01, least(2) - 0.01, most(2) + 0.01]);
}

/// The game's plan: x from the alley's mouth inwards, y from the loft's wall across to the brownstone's, and the
/// alley's floor at no height at all. To a tenth of a millimetre, so that two pieces that share an edge have it in the
/// very same place, however it was come by.
pub fn game(p: V3) -> (Vec2, f32) {
    let near = |v: f64| ((v * 1e4).round() / 1e4) as f32;
    (Vec2::new(near(p[0] - alley::X0), near(alley::Z1 - p[2])), near(p[1] - alley::Y))
}

struct Task {
    name: String,
    from: From,
    sheet: Sheet,
    per: [f64; 2],
    wanted: f64,
    draw: Draw,
    keep: Option<Keep>,
    solid: bool,
    tight: bool,
    behind: bool,
    wall: Option<WallAt>,
    size: (usize, usize),
    /// A number for which shapes go on it: see `rule`.
    rule: u64,
}

/// Goes up whenever what is painted before is no longer good: when the way something is painted or lit has changed.
/// Which shapes go on a sheet is told by the sheet's own `rule`, and needs no new number here.
const PAINTED: u32 = 7;

/// A number for which shapes are painted on a sheet, as they are from one camera: another number whenever what draws
/// it or what is kept of it changes. What has been painted before is kept under it, so that nothing painted by an old
/// rule is taken for what a new rule would paint.
fn rule(eye: Eye, draw: &Draw, keep: Option<&Keep>) -> u64 {
    let (mut pic, town, stuff) = alley::set_up_for(eye, "night", true, true).expect("a night");
    draw(&mut pic, &town, &stuff);
    let wanted = keep.map(|k| k(&pic));
    let mut sum = 0xcbf29ce484222325u64;
    let mut add = |v: f64| sum = (sum ^ (v * 64.0).round() as i64 as u64).wrapping_mul(0x100000001b3);
    for (i, op) in pic.ops.iter().enumerate() {
        // what limits the shapes after it counts whether or not it is wanted
        if wanted.as_ref().is_some_and(|w| !w[i]) && !matches!(op, Op::Save | Op::Clip(_) | Op::Restore) {
            continue;
        }
        add(i as f64);
        match op {
            Op::Fill(_, form) | Op::Clip(form) => street::raster::runs(form).concat().iter().for_each(|p| { add(p.0); add(p.1) }),
            Op::Stroke { form, width, .. } => { add(*width); street::raster::runs(form).concat().iter().for_each(|p| { add(p.0); add(p.1) }) }
            Op::Soft { marks, blur, strength, .. } => { add(*blur); add(*strength); marks.iter().for_each(|m| { add(m.0); add(m.1); add(m.2) }) }
            _ => {}
        }
    }
    sum
}

/// A round number of dots, so that a picture halves evenly.
fn dots(long: f64, per: f64) -> usize {
    let n = (long * per).max(1.0);
    let step = if n > 96.0 { 16.0 } else if n > 24.0 { 8.0 } else if n > 6.0 { 2.0 } else { 1.0 };
    ((n / step).ceil() * step) as usize
}

/// How far round each dot of a glow or of steam its colour is taken evenly where what is behind it is far behind, in
/// metres: that is somewhere else behind it from every step aside, and must leave no outline of itself.
const FAR_BEHIND: f64 = 0.35;

impl Task {
    fn key(&self) -> String {
        let behind = if self.behind { format!("as in the film over what is behind, 4, within {} and {FAR_BEHIND}", self.evenly()) } else { "false".into() };
        format!("{PAINTED}|{:016x}|{}|{:?}|{:?}|{:?}|{:.3}|{}|{}|{behind}|{:?}|{:?}", self.rule, self.name, self.from, self.sheet, self.per, self.wanted, self.solid, self.tight, self.wall, self.size)
            + if self.wall.is_some() { "|up to its openings" } else if self.name == "pipe" || self.name.ends_with(", pipe") { "|without its clips" } else { "" }
    }

    /// How far round each dot of a glow or of steam its colour is taken evenly where what is behind it is close behind,
    /// in metres. A lamp in the alley glows against one wall, and about as far as its glow goes from its middle will
    /// do. A glow in the street has dark things and pale ones behind it side by side, and is another colour on each.
    fn evenly(&self) -> f64 {
        if self.name.starts_with("the glow of ") { 0.1 } else { 0.35 }
    }

    fn paint(&self) -> Picture {
        let eye = camera(self.from, &self.sheet, self.per, self.wanted);
        let deep = eye.depth(self.sheet.at(0.5 * self.sheet.wide, 0.5 * self.sheet.tall));
        let dots = |m: f64| (m * eye.f / deep) as usize;
        let evenly = self.behind.then(|| (dots(self.evenly()), dots(FAR_BEHIND), deep));
        // the only part of the canvas that the sheet is lifted from, with three dots to spare: a glow or steam is lit
        // by what is round it, and has the whole of it
        let window = (!self.behind && std::env::var("BAKER_WHOLE").is_err()).then(|| {
            let c: Vec<(f64, f64, f64)> = self.sheet.corners().iter().filter_map(|p| eye.see(*p)).collect();
            (c.len() == 4).then(|| {
                let (x0, x1) = (c.iter().map(|p| p.0).fold(f64::MAX, f64::min), c.iter().map(|p| p.0).fold(f64::MIN, f64::max));
                let (y0, y1) = (c.iter().map(|p| p.1).fold(f64::MAX, f64::min), c.iter().map(|p| p.1).fold(f64::MIN, f64::max));
                let low = |v: f64, n: usize| (v.floor() - 3.0).clamp(0.0, n as f64) as usize;
                let high = |v: f64, n: usize| (v.ceil() + 3.0).clamp(0.0, n as f64) as usize;
                [low(x0, WS), high(x1, WS), low(y0, HS), high(y1, HS)]
            })
        }).flatten().filter(|w| w[0] < w[1] && w[2] < w[3]);
        shoot_in(eye, &self.draw, self.keep.as_ref(), self.wall, evenly, window).lift(&self.sheet, self.size, self.solid, self.tight)
    }
}

/// Where what has been painted before is kept, by what it was painted from.
fn kept(key: &str) -> PathBuf {
    let hash = key.bytes().fold((0xcbf29ce484222325u64, 0x84222325cbf29ce4u64), |h, b| ((h.0 ^ b as u64).wrapping_mul(0x100000001b3), (h.1 ^ b as u64).wrapping_mul(0x1b3000001)));
    PathBuf::from(std::env::var("BAKER_KEEPS").unwrap_or("kept".into())).join(format!("{:016x}{:016x}", hash.0, hash.1))
}

fn painted(tasks: &[Task]) -> Vec<Picture> {
    let (next, fresh) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let done: Vec<Mutex<Option<Picture>>> = tasks.iter().map(|_| Mutex::new(None)).collect();
    let hands = std::env::var("BAKER_HANDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(t) = tasks.get(i) else { break };
                let file = kept(&t.key());
                let before = std::fs::read(&file).ok().filter(|b| b.len() == t.size.0 * t.size.1 * 4);
                let p = match before {
                    Some(b) => Picture { wide: t.size.0, tall: t.size.1, dots: b.chunks_exact(4).map(|d| [d[0], d[1], d[2], d[3]]).collect() },
                    None => {
                        fresh.fetch_add(1, Ordering::Relaxed);
                        let p = t.paint();
                        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                        std::fs::File::create(&file).unwrap().write_all(p.dots.as_flattened()).unwrap();
                        p
                    }
                };
                *done[i].lock().unwrap() = Some(p);
            });
        }
    });
    eprintln!("{} pictures, {} of them painted now", tasks.len(), fresh.load(Ordering::Relaxed));
    done.into_iter().map(|d| d.into_inner().unwrap().expect("it was painted")).collect()
}

/// The parts of a picture that have anything on them, as from column to column and from row to row.
fn filled(p: &Picture, c: (usize, usize), r: (usize, usize), out: &mut Vec<[usize; 4]>) {
    let any = |x: usize, y: usize| p.dots[x * p.tall + y][3] > 0;
    let columns: Vec<bool> = (c.0..c.1).map(|x| (r.0..r.1).any(|y| any(x, y))).collect();
    let rows: Vec<bool> = (r.0..r.1).map(|y| (c.0..c.1).any(|x| any(x, y))).collect();
    let (Some(x0), Some(x1)) = (columns.iter().position(|v| *v), columns.iter().rposition(|v| *v)) else { return };
    let (y0, y1) = (rows.iter().position(|v| *v).unwrap(), rows.iter().rposition(|v| *v).unwrap());
    // the widest gap in it
    let gap = |v: &[bool], from: usize, to: usize| {
        let (mut best, mut at, mut since) = (0, 0, from);
        for (i, full) in v.iter().enumerate().take(to + 1).skip(from) {
            if *full { since = i + 1 } else if i + 1 - since > best { (best, at) = (i + 1 - since, since) }
        }
        (best, at)
    };
    let ((gx, ax), (gy, ay)) = (gap(&columns, x0, x1), gap(&rows, y0, y1));
    let (saves_x, saves_y) = (gx * (y1 + 1 - y0), gy * (x1 + 1 - x0));
    if saves_x.max(saves_y) > 6000 {
        if saves_x >= saves_y {
            filled(p, (c.0 + x0, c.0 + ax), r, out);
            filled(p, (c.0 + ax + gx, c.0 + x1 + 1), r, out);
        } else {
            filled(p, c, (r.0 + y0, r.0 + ay), out);
            filled(p, c, (r.0 + ay + gy, r.0 + y1 + 1), out);
        }
        return;
    }
    // an empty dot all round, where there is one, so that its edge stays soft
    out.push([(c.0 + x0).saturating_sub(1), (c.0 + x1 + 2).min(p.wide), (r.0 + y0).saturating_sub(1), (r.0 + y1 + 2).min(p.tall)]);
}

fn part(p: &Picture, [x0, x1, y0, y1]: [usize; 4]) -> Picture {
    Picture { wide: x1 - x0, tall: y1 - y0, dots: (x0..x1).flat_map(|x| p.dots[x * p.tall + y0..x * p.tall + y1].iter().copied()).collect() }
}

fn hang(made: &mut Made, s: &Sheet, both: bool, picture: Picture) {
    let which = made.pictures.len();
    made.pictures.push(picture);
    if s.is_level() {
        let (from, z) = game(s.o);
        let (to, _) = game(s.at(s.wide, s.tall));
        made.levels.push(Level { from, to, z, underside: s.n[1] < 0.0, picture: which });
        return;
    }
    let (a, bottom) = game(s.at(0.0, s.tall));
    let (b, _) = game(s.at(s.wide, s.tall));
    let (_, top) = game(s.o);
    let flat = s.n[0].hypot(s.n[2]);
    let lean = s.tall * (s.down[0] * s.n[0] + s.down[2] * s.n[2]) / flat;
    made.uprights.push(Upright { a, b, bottom, top, lean: if lean.abs() < 0.002 { 0.0 } else { lean as f32 }, both_ways: both, picture: which });
}

pub fn bake(ground: &Ground, jobs: &[Job], rounds: &[Round]) -> Made {
    let start = std::time::Instant::now();
    let cuts: Vec<Mutex<Vec<Piece>>> = jobs.iter().map(|_| Mutex::new(vec![])).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(j) = jobs.get(i) else { break };
                let us = j.lines.clone().unwrap_or_else(|| lines(j.sheet.wide, j.cells.0));
                *cuts[i].lock().unwrap() = ground.cut(&j.sheet, j.both, j.hole.as_ref(), j.cap, &us, &lines(j.sheet.tall, j.cells.1));
            });
        }
    });
    // which shapes go on each sheet, as a number: from in front of the whole of it, and for something round from the
    // first way it is painted from
    let ways = |r: &Round| -> Vec<(V3, Sheet)> {
        (0..r.ways.2).map(|k| {
            let way = (r.ways.0 + r.ways.1 * k as f64).to_radians();
            let n = [way.cos(), way.sin()];
            let mid = [r.at[0] + n[0] * r.reach, r.at[1] + n[1] * r.reach];
            let off = r.off.min(r.across / n[1].abs().max(1e-9));
            ([r.at[0] + n[0] * off, EYE_Y, r.at[1] + n[1] * off], Sheet::upright(mid, n, 0.5 * r.wide, r.y))
        }).collect()
    };
    let rules: Vec<AtomicU64> = (0..jobs.len() + rounds.len()).map(|_| AtomicU64::new(0)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let found = match (jobs.get(i), i.checked_sub(jobs.len()).and_then(|k| rounds.get(k))) {
                    (Some(j), _) => rule(camera(j.from, &j.sheet, [1.0; 2], 60.0), &j.draw, j.keep.as_ref()),
                    (_, Some(r)) => {
                        let (at, sheet) = ways(r).remove(0);
                        rule(camera(From::Spot(at), &sheet, [1.0; 2], 60.0), &r.draw, r.keep.as_ref())
                    }
                    _ => break,
                };
                rules[i].store(found, Ordering::Relaxed);
            });
        }
    });
    let rules: Vec<u64> = rules.into_iter().map(|r| r.into_inner()).collect();
    eprintln!("the rules of {} sheets read in {:.0} s", rules.len(), start.elapsed().as_secs_f64());
    let (mut tasks, mut whose) = (vec![], vec![]);
    for (i, (j, cut)) in jobs.iter().zip(cuts).enumerate() {
        for p in cut.into_inner().unwrap() {
            let sheet = j.sheet.part(p.u, p.v);
            let size = (dots(sheet.wide, p.per[0]), dots(sheet.tall, p.per[1]));
            tasks.push(Task { name: j.name.clone(), from: j.from, sheet, per: p.per, wanted: p.wanted, draw: j.draw.clone(), keep: j.keep.clone(), solid: j.solid, tight: j.tight, behind: false, wall: j.wall, size, rule: rules[i] });
            whose.push(i);
        }
    }
    // the pictures of something round: cut into the same bands from every way, each as sharp as the sharpest needs to be
    let mut first = vec![];
    let sharpest: Vec<Mutex<Vec<Band>>> = rounds.iter().map(|_| Mutex::new(vec![])).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(r) = rounds.get(i) else { break };
                let vs = lines(r.y.1 - r.y.0, 0.3);
                let mut rows = vec![[0.0f64; 2]; vs.len() - 1];
                for (_, s) in ways(r) {
                    for (m, p) in rows.iter_mut().zip(ground.rows(&s, &lines(s.wide, 0.4), &vs)) {
                        *m = [m[0].max(p[0]), m[1].max(p[1])];
                    }
                }
                // where two bands meet they overlap a little, which would show on what can be seen through all over
                let (rows, vs) = if r.behind { (vec![rows.iter().fold([0.0f64; 2], |m, r| [m[0].max(r[0]), m[1].max(r[1])])], vec![vs[0], vs[vs.len() - 1]]) } else { (rows, vs) };
                *sharpest[i].lock().unwrap() = bands(&rows, &vs, r.wide, r.cap, r.ways.2);
            });
        }
    });
    for (k, (r, bands)) in rounds.iter().zip(sharpest).enumerate() {
        for (v, per, wanted) in bands.into_inner().unwrap() {
            let size = (dots(r.wide, per[0]), dots(v.1 - v.0, per[1]));
            first.push((r, (r.y.1 - v.1, r.y.1 - v.0), tasks.len()));
            for (at, sheet) in ways(r) {
                let sheet = sheet.part((0.0, sheet.wide), v);
                tasks.push(Task { name: r.name.clone(), from: From::Spot(at), sheet, per, wanted, draw: r.draw.clone(), keep: r.keep.clone(), solid: false, tight: false, behind: r.behind, wall: None, size, rule: rules[jobs.len() + k] });
            }
        }
    }
    eprintln!("cut in {:.0} s", start.elapsed().as_secs_f64());
    let pictures = painted(&tasks);

    let mut made = Made::default();
    // which thing each of the feet is of
    let mut of_what: Vec<String> = vec![];
    let mut sums: Vec<(String, usize, usize)> = jobs.iter().map(|j| (j.name.clone(), 0, 0)).collect();
    for ((t, p), i) in tasks.iter().zip(&pictures).zip(&whose) {
        let mut parts = vec![];
        if (t.solid && t.wall.is_none()) || p.dots.iter().all(|d| d[3] == 255) { parts.push([0, p.wide, 0, p.tall]) } else { filled(p, (0, p.wide), (0, p.tall), &mut parts) }
        for q in parts {
            let across = |x: usize| t.sheet.wide * x as f64 / p.wide as f64;
            let downwards = |y: usize| t.sheet.tall * y as f64 / p.tall as f64;
            let mut picture = part(p, q);
            sums[*i].1 += 1;
            sums[*i].2 += picture.dots.len();
            let piece = t.sheet.part((across(q[0]), across(q[1])), (downwards(q[2]), downwards(q[3])));
            if t.name.starts_with("thing ") {
                let from = made.feet.len();
                foot_of(&piece, &picture, &mut made.feet);
                of_what.extend(std::iter::repeat_n(t.name.clone(), made.feet.len() - from));
            }
            // What goes down below the alley's floor is seen over it in the film. The game draws after a floor only what
            // has a hole in it: so one dot of such a piece lets a 255th of what is behind it through.
            if !t.solid && !piece.is_level() && piece.o[1] - piece.tall < alley::Y - 1e-6 && picture.dots.iter().all(|d| d[3] == 255) {
                picture.dots.last_mut().unwrap()[3] = 254;
            }
            hang(&mut made, &piece, jobs[*i].both, picture);
        }
    }
    for (r, y, from) in first {
        let these = &pictures[from..from + r.ways.2];
        // cut them all down alike, evenly to either side
        let (w, h) = (these[0].wide, these[0].tall);
        let (mut in_x, mut top, mut low) = (w / 2, h, h);
        for p in these {
            let mut all = vec![];
            filled(p, (0, w), (0, h), &mut all);
            for [x0, x1, y0, y1] in all {
                (in_x, top, low) = (in_x.min(x0).min(w - x1), top.min(y0), low.min(h - y1));
            }
        }
        if in_x >= w / 2 {
            eprintln!("  {}: there is nothing on its picture", r.name);
            continue;
        }
        if in_x == 0 || (low == 0 && y.0 == r.y.0) || (top == 0 && y.1 == r.y.1) {
            eprintln!("  {}: its picture is cut off at an edge ({in_x} {top} {low})", r.name);
        }
        let tall = y.1 - y.0;
        // what of it stands in a body's way: as wide as it is at a body's height, from whichever way it is widest
        if ["thing ", "the foot of thing ", "what is left of thing "].iter().any(|of| r.name.starts_with(of)) || r.name.ends_with(", ladder") {
            let floor = floor_at(r.at[0], r.at[1]);
            let rows: Vec<usize> = (0..h).filter(|j| { let high = y.1 - tall * (*j as f64 + 0.5) / h as f64; high > floor + KNEE && high < floor + HEAD }).collect();
            let half = these.iter().flat_map(|p| (0..w).filter(|x| rows.iter().any(|j| p.dots[x * h + j][3] > 128)).map(|x| (x as f64 + 0.5 - 0.5 * w as f64).abs())).fold(0.0, f64::max) * r.wide / w as f64;
            if half > 0.01 && rows.len() as f64 * tall / h as f64 > 0.2 {
                made.feet.push([r.at[0] - half, r.at[0] + half, r.at[1] - half, r.at[1] + half]);
                of_what.push(r.name.trim_start_matches("the foot of ").trim_start_matches("what is left of ").to_string());
            }
        }
        let (at, _) = game([r.at[0], 0.0, r.at[1]]);
        // How far to either side of its middle each row of it reaches, from whichever way it is widest. A trunk and the
        // crown over it are hung apart, each as wide as it is: the game lets go of a cut-out as the eye comes into the
        // middle of it, and whoever walks under a tree is not in the middle of its trunk.
        // as far as it shows: a dot or two that can hardly be seen, far out, would make all of it so wide
        let reach: Vec<usize> = (0..h).map(|j| these.iter().flat_map(|p| (0..w).filter(move |x| p.dots[x * h + j][3] > FAINT).map(|x| (2 * x + 1).abs_diff(w).div_ceil(2))).max().unwrap_or(0)).collect();
        let widest = reach.iter().copied().max().unwrap_or(0);
        let thin = |j: usize| reach[j] * 3 <= widest;
        let mut runs: Vec<(usize, usize)> = vec![];
        for j in top..h - low {
            match runs.last_mut() {
                // an empty row, or one like those before it, goes with them; and so does a run too short to stand alone
                Some(run) if reach[j] == 0 || thin(j) == thin(run.1 - 1) || j - run.0 < 12 => run.1 = j + 1,
                _ => runs.push((j, j + 1)),
            }
        }
        if let [.., before, last] = &mut runs[..] {
            if last.1 - last.0 < 12 {
                before.1 = last.1;
                runs.pop();
            }
        }
        if widest < 24 || r.behind {
            runs = vec![(top, h - low)];
        }
        let mut sum = 0;
        for (j0, j1) in runs {
            let half = reach[j0..j1].iter().copied().max().unwrap_or(0);
            if half == 0 {
                continue;
            }
            // an empty dot to either side, where there is one, so that its edge stays soft
            let in_x = (w / 2).saturating_sub(half + 1);
            made.cutouts.push(Cutout {
                at, wide: (r.wide * (w - 2 * in_x) as f64 / w as f64) as f32, bottom: game([0.0, y.1 - tall * j1 as f64 / h as f64, 0.0]).1, top: game([0.0, y.1 - tall * j0 as f64 / h as f64, 0.0]).1,
                reach: r.reach as f32, picture: made.pictures.len(), ways: r.ways.2,
                first_way: -(r.ways.0.to_radians()) as f32, step: if r.ways.2 == 1 { 1.0 } else { -(r.ways.1.to_radians()) as f32 },
            });
            for p in these {
                let q = part(p, [in_x, w - in_x, j0, j1]);
                sum += q.dots.len();
                made.pictures.push(q);
            }
        }
        sums.push((r.name.clone(), r.ways.2, sum));
    }
    let mut names = of_what.clone();
    names.sort();
    names.dedup();
    for name in names {
        let its: Vec<[f64; 4]> = made.feet.iter().zip(&of_what).filter(|(_, w)| **w == name).map(|(f, _)| *f).collect();
        match fenced_in(&its).or_else(|| small(&its)) {
            Some(all) => made.feet.push(all),
            // or else whatever part of it is so: each post of a flight of steps
            None => made.feet.extend(touching(&its).iter().filter_map(|part| small(part))),
        }
    }
    if std::env::var("BAKER_SUMS").is_ok() {
        let mut by: Vec<(String, usize, usize)> = vec![];
        for (name, n, dots) in sums {
            match by.iter_mut().find(|b| b.0 == name) { Some(b) => { b.1 += n; b.2 += dots } None => by.push((name, n, dots)) }
        }
        by.sort_by_key(|b| std::cmp::Reverse(b.2));
        for (name, n, dots) in by { eprintln!("{:8.0} k dots {n:4} pictures  {name}", dots as f64 / 1e3); }
    }
    made
}
