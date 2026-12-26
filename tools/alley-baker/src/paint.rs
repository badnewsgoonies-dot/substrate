//! Painting flat rectangles of the film's world with the film's own painter and lamps.
use crate::sheet::*;
use crate::unfold::{lying, WallAt};
use std::sync::Arc;
use street::base::*;
use street::buildings::Made;
use street::lamps::Lighting;
use street::raster::Canvas;
use substrate::painted::Picture;

pub type Town = [Made];
pub type Stuff = [Box<dyn Thing>];
/// Puts something on a picture.
pub type Draw = Arc<dyn Fn(&mut Pic, &Town, &Stuff) + Send + Sync>;
/// Says which of the shapes on a picture are wanted.
pub type Keep = Arc<dyn Fn(&Pic) -> Vec<bool> + Send + Sync>;

/// Where a sheet is painted from: straight in front of the middle of it, so far off, or from one spot in the world.
#[derive(Clone, Copy, Debug)]
pub enum From {
    InFront(f64),
    Spot(V3),
}

/// The middle and the reach of the film's canvas, in dots.
const MID: (f64, f64) = (WS as f64 / 2.0, HS as f64 / 2.0);
/// How many dots of the canvas a metre takes up, a metre off, through the film's sixty degree lens. How much the film
/// draws of a thing goes by how many dots it has for it, so what is painted at this looks as it does in the film.
const FILM: f64 = 3325.5;

fn lens(f: f64) -> f64 {
    2.0 * (MID.0 / f).atan().to_degrees()
}

/// The camera that paints a sheet, filling its picture with it as far as that is any use. `wanted`: how many dots of
/// the game's screen a metre of it can take up.
pub fn camera(from: From, s: &Sheet, per: [f64; 2], wanted: f64) -> Eye {
    let mid = s.at(0.5 * s.wide, 0.5 * s.tall);
    match from {
        From::InFront(off) => {
            let (a, b) = if s.is_level() { (s.wide.max(s.tall), s.wide.min(s.tall)) } else { (s.wide, s.tall) };
            let room = (0.97 * WS as f64 / a).min(0.97 * HS as f64 / b);
            let dots = (wanted * FILM / 692.8).clamp(1.5 * per[0].max(per[1]), 520.0).min(room);
            let mut at = add(mid, s.n, off);
            if s.is_level() {
                // no camera of the film's can look straight down; the longer side goes across the picture
                if s.wide > s.tall { at[0] -= 1e-4 * off } else { at[2] -= 1e-4 * off }
            }
            Eye::new(at, mid, lens(dots * off))
        }
        From::Spot(at) => {
            // turned until the sheet is in the middle of the picture, and then as near as shows all of it
            let mut to = mid;
            let (mut f, mut eye) = (FILM, Eye::new(at, to, lens(FILM)));
            for _ in 0..6 {
                let c: Vec<P2> = s.corners().iter().map(|p| eye.see(*p)).map(|p| p.map_or((f64::NAN, 0.0), |p| (p.0, p.1))).collect();
                assert!(c.iter().all(|p| p.0.is_finite()), "part of a sheet is behind the camera that paints it");
                let (x0, x1) = (c.iter().map(|p| p.0).fold(f64::MAX, f64::min), c.iter().map(|p| p.0).fold(f64::MIN, f64::max));
                let (y0, y1) = (c.iter().map(|p| p.1).fold(f64::MAX, f64::min), c.iter().map(|p| p.1).fold(f64::MIN, f64::max));
                to = add(at, eye.way(0.5 * (x0 + x1), 0.5 * (y0 + y1)), 10.0);
                let room = (0.96 * WS as f64 / (x1 - x0)).min(0.96 * HS as f64 / (y1 - y0));
                // enough for the picture it is for, and at least what the film would have
                let short = s.corners().iter().filter_map(|p| {
                    let q = eye.see(*p)?;
                    let step = |d: V3| eye.see(add(*p, d, 0.01)).map_or(1.0, |r| (r.0 - q.0).hypot(r.1 - q.1) * 100.0);
                    Some((per[0] * 1.5 / step(s.along)).max(per[1] * 1.5 / step(s.down)))
                }).fold(0.0, f64::max);
                f = (f * room).min((f * short).max(FILM));
                eye = Eye::new(at, to, lens(f));
            }
            eye
        }
    }
}

/// A painted picture before anything has been lifted out of it: its colours multiplied by how solid they are.
pub struct Shot {
    pub eye: Eye,
    px: Vec<f32>,
    a: Vec<f32>,
    /// How much of each dot is an opening in the wall.
    holes: Option<Vec<f32>>,
    air: [f32; 3],
    thick: f64,
}

/// The whole of the film's picture from where something with no surface of its own is painted, a glow or steam: with
/// it and without it. What such a thing comes to goes by what is behind it: a glow lightens a dark thing more than a
/// pale one, and the lamps light what it has lightened by how much light the surface behind it takes. So its colours
/// are taken from the film's own picture, as the difference it makes there.
struct Behind {
    /// The surface that is seen at each dot.
    on: Vec<u32>,
    scene: Pic,
    with: Vec<f32>,
    without: Vec<f32>,
    /// Whether every one of the marks was found in the film's picture.
    found: bool,
}

/// Whether two marks with no edge are the same mark.
fn same_mark(a: &Op, b: &Op) -> bool {
    match (a, b) {
        (Op::Soft { marks: m, colour: c, blur: l, strength: s, glow: g }, Op::Soft { marks: m2, colour: c2, blur: l2, strength: s2, glow: g2 }) => m == m2 && c == c2 && l == l2 && s == s2 && g == g2,
        _ => false,
    }
}

/// What is no further behind it than this stays behind the same part of it from wherever it is looked at, nearly.
const CLOSE_BEHIND: f64 = 2.5;

impl Behind {
    /// `own`: the marks that are being painted.
    fn new(eye: Eye, own: &[&Op]) -> Behind {
        let (mut scene, town, stuff) = alley::set_up_for(eye, "night", true, true).expect("a night");
        alley::paint(&mut scene, &town, &stuff);
        let mut with = street::paint::canvas_for(&scene);
        street::paint::onto(&mut with, &scene, 0..scene.ops.len());
        let mut without = street::paint::canvas_for(&scene);
        let (mut from, mut found) = (0, 0);
        for i in 0..scene.ops.len() {
            if own.iter().any(|o| same_mark(o, &scene.ops[i])) {
                if from < i {
                    street::paint::onto(&mut without, &scene, from..i);
                }
                (from, found) = (i + 1, found + 1);
            }
        }
        street::paint::onto(&mut without, &scene, from..scene.ops.len());
        if let Some(lamps) = Lighting::new(&scene, WS, HS) {
            lamps.rows(&with.on, &mut with.px, 0);
            lamps.rows(&without.on, &mut without.px, 0);
        }
        Behind { on: with.on, with: with.px, without: without.px, found: found >= own.len(), scene }
    }

    /// Gives what has no surface of its own the colours that make the film's picture of it over what is behind it
    /// here. `a`: how much of what is behind each dot it hides, which is all a picture in the game can say, where a
    /// glow hides a different share of each colour. `deep`: how far off it is. Its colour is taken evenly, weighed by
    /// how much of it there is, as far as `near` dots each way where what is behind it is close to it, and as far as
    /// `far` dots where that is far off: for what is far behind is behind another part of it from every step aside,
    /// and must leave no outline of itself. Where it makes no difference to the film's picture, something is in front
    /// of it, or what is behind it is as light as can be: there it is as it is round about.
    fn lay(&self, own: &[u32], px: &mut [f32], a: &[f32], deep: f64, near: usize, far: usize) {
        let eye = self.scene.eye;
        let its = |i: usize| own[i] == 0 && a[i] > 0.0;
        // 0: not its, or it makes no difference there; 1: what is behind is far off; 2: it is close
        let mut kind = vec![0u8; own.len()];
        for i in (0..own.len()).filter(|i| its(*i)) {
            if (0..3).all(|k| (self.with[3 * i + k] - self.without[3 * i + k]).abs() < 0.5 / 255.0) {
                continue;
            }
            kind[i] = 1;
            if self.on[i] != 0 {
                let plane = &self.scene.planes[self.on[i] as usize];
                let d = (plane.d - dot(plane.n, eye.at)) / dot(plane.n, eye.way((i % WS) as f64 + 0.5, (i / WS) as f64 + 0.5));
                if d.is_finite() && d > 0.05 && d < deep + CLOSE_BEHIND {
                    kind[i] = 2;
                }
            }
        }
        let much = |i: usize| if kind[i] != 0 { a[i] } else { 0.0 };
        let (much_near, much_far) = (spread(&much, near), spread(&much, far));
        let all: f64 = (0..own.len()).map(|i| much(i) as f64).sum();
        for k in 0..3 {
            // what the game must add to what is behind it, of which it hides so much, to make the film's picture
            let is = |i: usize| if kind[i] != 0 { self.with[3 * i + k] - (1.0 - a[i]) * self.without[3 * i + k] } else { 0.0 };
            let (near, far) = (spread(&is, near), spread(&is, far));
            let whole = ((0..own.len()).map(|i| is(i) as f64).sum::<f64>() / all.max(1e-9)) as f32;
            for i in (0..own.len()).filter(|i| its(*i)) {
                let colour = if kind[i] == 2 && much_near[i] > 1e-4 { near[i] / much_near[i] } else if much_far[i] > 1e-4 { far[i] / much_far[i] } else { whole };
                px[3 * i + k] = (a[i] * colour).max(0.0);
            }
        }
    }

    /// The same by another way, for when the film's picture does not have the marks as they were painted alone:
    /// lights whatever has no surface of its own, evenly as far as `reach` dots each way, as what is behind it is
    /// lit. A lamp's bulb is as bright as it is.
    fn light(&self, own: &[u32], px: &mut [f32], a: &[f32], reach: usize) {
        let (eye, l) = (self.scene.eye, self.scene.light);
        let mut on = vec![0u32; own.len()];
        let mut air = vec![0.0f32; own.len()];
        let before = px.to_vec();
        for i in 0..own.len() {
            if own[i] != 0 || self.on[i] == 0 || a[i] <= 0.0 {
                continue;
            }
            let plane = &self.scene.planes[self.on[i] as usize];
            let deep = (plane.d - dot(plane.n, eye.at)) / dot(plane.n, eye.way((i % WS) as f64 + 0.5, (i / WS) as f64 + 0.5));
            if deep > 0.05 && deep < 4000.0 {
                // what is not covered shows the air in front of what is behind
                on[i] = self.on[i];
                air[i] = (1.0 - (-deep / l.thick).exp()) as f32 * (1.0 - a[i]);
                for k in 0..3 {
                    px[3 * i + k] += l.air[k] as f32 * air[i];
                }
            }
        }
        if let Some(lamps) = Lighting::new(&self.scene, WS, HS) {
            lamps.rows(&on, px, 0);
        }
        for i in 0..own.len() {
            for k in 0..3 {
                px[3 * i + k] -= l.air[k] as f32 * air[i];
            }
        }
        // how many times as bright it comes out, on average, where a small bright patch counts for no more than its size
        let its = |i: usize| own[i] == 0 && a[i] > 0.0;
        let much = spread(&|i| if its(i) { a[i] } else { 0.0 }, reach);
        for k in 0..3 {
            let times = |i: usize| (px[3 * i + k] / before[3 * i + k].max(1e-6)).clamp(0.02, 50.0);
            let logs = spread(&|i| if its(i) { a[i] * times(i).ln() } else { 0.0 }, reach);
            for i in (0..own.len()).filter(|i| its(*i)) {
                let lit = (logs[i] / much[i].max(1e-9)).exp();
                let bulb = ((a[i] - 0.4) / 0.4).clamp(0.0, 1.0);
                px[3 * i + k] = before[3 * i + k] * (lit + (1.0 - lit) * bulb);
            }
        }
    }
}

/// The sum of something over a square round each dot of the canvas.
fn spread(of: &dyn Fn(usize) -> f32, reach: usize) -> Vec<f32> {
    let mut sums = vec![0.0f64; (WS + 1) * (HS + 1)];
    for y in 0..HS {
        let mut row = 0.0;
        for x in 0..WS {
            row += of(y * WS + x) as f64;
            sums[(y + 1) * (WS + 1) + x + 1] = sums[y * (WS + 1) + x + 1] + row;
        }
    }
    (0..WS * HS).map(|i| {
        let (x, y) = (i % WS, i / WS);
        let (x0, x1, y0, y1) = (x.saturating_sub(reach), (x + reach + 1).min(WS), y.saturating_sub(reach), (y + reach + 1).min(HS));
        (sums[y1 * (WS + 1) + x1] - sums[y0 * (WS + 1) + x1] - sums[y1 * (WS + 1) + x0] + sums[y0 * (WS + 1) + x0]) as f32
    }).collect()
}

/// Paints some of what `draw` puts on the picture from this camera, and lights it. `wall`: the wall that openings are
/// to be cut into, wherever something is let into it. `behind`: what has no surface is lit as what is behind it is, evenly
/// for so many dots each way.
pub fn shoot(eye: Eye, draw: &Draw, keep: Option<&Keep>, wall: Option<WallAt>, behind: Option<(usize, usize, f64)>) -> Shot {
    shoot_in(eye, draw, keep, wall, behind, None)
}

/// Whether a shape lies wholly outside a part of the canvas, so that it leaves nothing there.
fn outside(op: &Op, w: [f64; 4]) -> bool {
    let (form, by) = match op {
        Op::Fill(_, form) => (form, 0.0),
        Op::Stroke { form, width, .. } => (form, *width + 1.0),
        _ => return false,
    };
    let mut r = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    for run in street::raster::runs(form) {
        for p in run {
            r = [r[0].min(p.0), r[1].max(p.0), r[2].min(p.1), r[3].max(p.1)];
        }
    }
    r[0] > r[1] || r[1] + by < w[0] || r[0] - by > w[1] || r[3] + by < w[2] || r[2] - by > w[3]
}

/// The same, when only a part of the canvas will be looked at afterwards: from which dot to which across, and down.
/// Nothing is painted or lit that leaves no mark there, which is most of what there is.
/// `behind`: what has no surface of its own is as it is in the film over what is behind it from here: for how many dots
/// each way its colour is taken evenly where that is close to it, and where it is far behind; and how far off it is
/// itself.
pub fn shoot_in(eye: Eye, draw: &Draw, keep: Option<&Keep>, wall: Option<WallAt>, behind: Option<(usize, usize, f64)>, window: Option<[usize; 4]>) -> Shot {
    let (mut pic, town, stuff) = alley::set_up_for(eye, "night", true, true).expect("a night");
    draw(&mut pic, &town, &stuff);
    let mut wanted = keep.map(|k| k(&pic));
    if let Some(w) = window {
        let part = w.map(|v| v as f64);
        let mut all = wanted.take().unwrap_or_else(|| vec![true; pic.ops.len()]);
        for (i, k) in all.iter_mut().enumerate() {
            *k = *k && !outside(&pic.ops[i], part);
        }
        wanted = Some(all);
    }
    // only the rows that will be looked at are ever touched: a canvas nobody has written on costs nothing
    let rows = window.map_or((0, HS), |w| (w[2], w[3]));
    let holes = wall.map(|wall| {
        let mut c = Canvas::of(WS, HS, 0.0);
        let from = pic.ops.len();
        for w in wall.sunk(&pic, &lying(&pic)) {
            let corners = [(w.u.0, w.y.0), (w.u.1, w.y.0), (w.u.1, w.y.1), (w.u.0, w.y.1)].map(|(u, y)| wall.at(u, y, 0.0));
            pic.fill(&corners, [1.0; 3], 1.0);
        }
        street::paint::onto(&mut c, &pic, from..pic.ops.len());
        pic.ops.truncate(from);
        let mut open = vec![0.0f32; WS * HS];
        for i in rows.0 * WS..rows.1 * WS {
            open[i] = c.px[3 * i];
        }
        open
    });
    let paint = |c: &mut Canvas| {
        let mut from = 0;
        let mut go = |c: &mut Canvas, upto: usize, next: usize| {
            if from < upto {
                street::paint::onto(c, &pic, from..upto);
            }
            from = next;
        };
        if let Some(wanted) = &wanted {
            for (i, w) in wanted.iter().enumerate() {
                // what limits the shapes after it counts whether or not they are wanted
                if !w && !matches!(pic.ops[i], Op::Save | Op::Clip(_) | Op::Restore) {
                    go(c, i, i + 1);
                }
            }
        }
        go(c, pic.ops.len(), 0);
    };
    let mut c = street::paint::canvas_for(&pic);
    paint(&mut c);
    // painted over black and over white, what shows through is the difference
    let mut white = Canvas::of(WS, HS, 0.0);
    white.px[rows.0 * WS * 3..rows.1 * WS * 3].fill(1.0);
    paint(&mut white);
    let mut a = vec![0.0f32; WS * HS];
    for i in rows.0 * WS..rows.1 * WS {
        let (w, b) = (&white.px[3 * i..3 * i + 3], &c.px[3 * i..3 * i + 3]);
        a[i] = (1.0 - ((w[0] - b[0]) + (w[1] - b[1]) + (w[2] - b[2])) / 3.0).clamp(0.0, 1.0);
    }
    drop(white);
    if let Some(l) = Lighting::new(&pic, WS, HS) {
        l.rows(&c.on, &mut c.px[rows.0 * WS * 3..rows.1 * WS * 3], rows.0);
    }
    if let Some((near, far, deep)) = behind {
        let own: Vec<&Op> = pic.ops.iter().enumerate().filter(|(i, op)| matches!(op, Op::Soft { .. }) && wanted.as_ref().is_none_or(|w| w[*i])).map(|(_, op)| op).collect();
        let behind = Behind::new(eye, &own);
        if behind.found {
            behind.lay(&c.on, &mut c.px, &a, deep, near, far);
        } else {
            eprintln!("  the film's own picture does not have the marks of something with no edge as they are alone: it is lit as what is behind it");
            behind.light(&c.on, &mut c.px, &a, near);
        }
    }
    Shot { eye, px: c.px, a, holes, air: pic.light.air.map(|v| v as f32), thick: pic.light.thick }
}

impl Shot {
    /// The colour of a spot on the canvas, mixed from the four dots round it, and last how much of it is an opening.
    fn dot(&self, x: f64, y: f64) -> [f32; 5] {
        let (x, y) = (x - 0.5, y - 0.5);
        if x < -0.5 || y < -0.5 || x > WS as f64 - 0.5 || y > HS as f64 - 0.5 {
            return [0.0; 5];
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let mut out = [0.0f32; 5];
        for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
            for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
                let i = ((y0 + dy).clamp(0.0, HS as f64 - 1.0) as usize) * WS + (x0 + dx).clamp(0.0, WS as f64 - 1.0) as usize;
                let w = wx * wy;
                for k in 0..3 {
                    out[k] += self.px[i * 3 + k] * w;
                }
                out[3] += self.a[i] * w;
                out[4] += self.holes.as_ref().map_or(0.0, |h| h[i]) * w;
            }
        }
        out
    }

    /// The picture of a sheet, so many dots wide and tall, with the air that is in front of it taken out again.
    /// `solid`: nothing is to show through it. `tight`: its edges meet those of other sides, and must leave no gap there.
    pub fn lift(&self, s: &Sheet, (w, h): (usize, usize), solid: bool, tight: bool) -> Picture {
        let (sx, sy) = (s.wide / w as f64, s.tall / h as f64);
        // how many of the canvas's dots each of the picture's covers, at the most
        let spots = [s.corners().as_slice(), &[s.at(0.5 * s.wide, 0.5 * s.tall)]].concat();
        let covers = |d: V3, by: f64| {
            let most = spots.iter().filter_map(|p| {
                let (a, b) = (self.eye.see(add(*p, d, -0.5 * by))?, self.eye.see(add(*p, d, 0.5 * by))?);
                Some((a.0 - b.0).hypot(a.1 - b.1))
            }).fold(0.0, f64::max);
            (most - 0.1).ceil().clamp(1.0, 16.0) as usize
        };
        let (n, m) = (covers(s.along, sx), covers(s.down, sy));
        let mut dots = vec![[0.0f32; 4]; w * h];
        let mut opens = vec![0.0f32; w * h];
        for x in 0..w {
            for y in 0..h {
                let mut sum = [0.0f32; 5];
                for i in 0..n {
                    for j in 0..m {
                        let p = s.at((x as f64 + (i as f64 + 0.5) / n as f64) * sx, (y as f64 + (j as f64 + 0.5) / m as f64) * sy);
                        if let Some(q) = self.eye.see(p) {
                            let c = self.dot(q.0, q.1);
                            for k in 0..5 {
                                sum[k] += c[k];
                            }
                        }
                    }
                }
                let deep = self.eye.depth(s.at((x as f64 + 0.5) * sx, (y as f64 + 0.5) * sy)).max(0.0);
                let kept = (-deep / self.thick).exp() as f32;
                let [r, g, b, a, hole] = sum.map(|v| v / (n * m) as f32);
                let mut c = [r, g, b, a];
                for k in 0..3 {
                    c[k] = ((c[k] - c[3] * self.air[k] * (1.0 - kept)) / kept).clamp(0.0, 1.0);
                }
                if solid && c[3] > 0.02 {
                    c = [c[0] / c[3], c[1] / c[3], c[2] / c[3], 1.0];
                }
                // what is all but solid is solid: a wall with a hair's breadth of nothing in it would be drawn as a veil
                if c[3] > 0.99 {
                    c[3] = 1.0;
                }
                opens[x * h + y] = hole;
                dots[x * h + y] = c;
            }
        }
        if self.holes.is_some() {
            let open = |x: usize, y: usize| (x.saturating_sub(1)..(x + 2).min(w)).all(|i| (y.saturating_sub(1)..(y + 2).min(h)).all(|j| opens[i * h + j] > 0.5));
            for x in 0..w {
                for y in 0..h {
                    if open(x, y) { dots[x * h + y] = [0.0; 4]; }
                }
            }
        }
        if tight {
            // a dot that is half covered is where the edge of something solid is: the next side's is only half covered
            // there as well
            let before = dots.clone();
            let solid = |x: usize, y: usize| (x.saturating_sub(1)..(x + 2).min(w)).any(|i| (y.saturating_sub(1)..(y + 2).min(h)).any(|j| before[i * h + j][3] > 0.97));
            for x in 0..w {
                for y in 0..h {
                    let d = &mut dots[x * h + y];
                    if d[3] > 0.0 && d[3] < 1.0 && solid(x, y) {
                        let more = (2.0 * d[3]).min(1.0) / d[3];
                        *d = d.map(|v| v * more);
                    }
                }
            }
        }
        Picture { wide: w, tall: h, dots: dots.into_iter().map(|d| d.map(|v| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8)).collect() }
    }

    /// The middle of the canvas as the game's screen would show it: sixty degrees across, a row at a time.
    pub fn screen(&self, w: usize, h: usize) -> Vec<u8> {
        let step = 2.0 * self.eye.f * 0.57735 / w as f64;
        let n = step.ceil() as usize;
        let mut out = vec![];
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0.0f32; 3];
                for i in 0..n * n {
                    let (dx, dy) = ((i % n) as f64 + 0.5, (i / n) as f64 + 0.5);
                    let c = self.dot(MID.0 + (x as f64 - 0.5 * w as f64 + dx / n as f64) * step, MID.1 + (y as f64 - 0.5 * h as f64 + dy / n as f64) * step);
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
                out.extend(sum.map(|v| (v * 255.0 / (n * n) as f32 + 0.5).clamp(0.0, 255.0) as u8));
            }
        }
        out
    }

    /// What is painted round a spot of the canvas, mixed from so many dots each way, and how much of the spot it covers:
    /// or nothing, where the spot is off the canvas.
    pub fn about(&self, x: f64, y: f64, across: f64) -> Option<[f32; 4]> {
        if x < 0.0 || y < 0.0 || x > WS as f64 || y > HS as f64 {
            return None;
        }
        let n = across.ceil().max(1.0) as usize;
        let mut sum = [0.0f32; 4];
        for i in 0..n * n {
            let (dx, dy) = (((i % n) as f64 + 0.5) / n as f64 - 0.5, ((i / n) as f64 + 0.5) / n as f64 - 0.5);
            let c = self.dot(x + dx * across, y + dy * across);
            for k in 0..4 {
                sum[k] += c[k];
            }
        }
        Some(sum.map(|v| v / (n * n) as f32))
    }

    /// The whole canvas as it is, so many times smaller, air and all: for what is too far off to lie on any side.
    pub fn whole(&self, by: usize) -> Picture {
        let (w, h) = (WS / by, HS / by);
        let mut dots = vec![[0u8; 4]; w * h];
        for x in 0..w {
            for y in 0..h {
                let mut sum = [0.0f32; 3];
                for i in 0..by * by {
                    let at = ((by * y + i / by) * WS + by * x + i % by) * 3;
                    for k in 0..3 {
                        sum[k] += self.px[at + k];
                    }
                }
                let [r, g, b] = sum.map(|v| (v * 255.0 / (by * by) as f32 + 0.5).clamp(0.0, 255.0) as u8);
                dots[x * h + y] = [r, g, b, 255];
            }
        }
        Picture { wide: w, tall: h, dots }
    }
}
