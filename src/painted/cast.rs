//! Drawing a painted place.
//!
//! One ray for each column of the screen goes out over the plan. The solid
//! walls it meets are drawn first, nearest first; then the level sides;
//! then the far picture, wherever there is nothing yet; and over all that,
//! furthest first, whatever leans or can be seen through or round.

use std::ops::Range;
use std::sync::Arc;

use super::{dot, in_parallel, Cutout, Level, Painted, Picture, Sizes, Upright};
use crate::space::Vec2;

/// Where a place is looked at from.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub at: Vec2,
    /// How high the eye is above where z is 0 in the plan: on ground that
    /// lies higher or lower, that much more or less than `EYE`.
    pub height: f32,
    pub angle: f32,
    /// How far to the side the edge of the screen looks, a metre ahead.
    pub fov_tan: f32,
    /// The row of the screen that is level with the eye.
    pub horizon: f32,
}

/// Nothing nearer than this is drawn.
const NEAR: f32 = 0.12;
/// How many columns a thread takes at a time.
const STRIP: usize = 16;
/// How far off there is nothing at all.
const NOTHING: f32 = f32::INFINITY;
/// How far off a floor counts as, where one has been drawn: there is
/// nothing under it, so it hides nothing that stands on it.
const UNDERFOOT: f32 = f32::MAX;
/// Over how much of the way from one picture of a cut-out to the next the one
/// goes over into the other.
const GOES_OVER: f32 = 0.3;
/// A dot more solid than this lets nothing through.
const SOLID: f32 = 254.5;
/// How far past its ends a wall is still met, as a part of its length: so
/// that no column falls between two that share an end.
const JOIN: f32 = 1e-4;

impl Painted {
    /// Draws the place on a screen `wide` dots across, a row at a time.
    /// Then it looks out from where the eye is: what it was short of is
    /// unpacked for the frames to come, and what it has no more use for is
    /// let go.
    pub fn draw(&self, view: &View, wide: usize, pixels: &mut [u32]) {
        let tall = pixels.len() / wide;
        let shot = Shot::new(self, self.pictures(), *view, wide, tall);
        let mut columns = vec![0u32; wide * tall];
        let strips = columns.chunks_mut(STRIP * tall).enumerate().collect();
        in_parallel(self.hands, strips, |(i, strip)| shot.strip(i * STRIP, strip));
        for (y, row) in pixels.chunks_exact_mut(wide).enumerate() {
            for (x, p) in row.iter_mut().enumerate() { *p = columns[x * tall + y]; }
        }
        self.look_out(view.at, view.height, shot.scale, tall);
    }
}

/// One frame's worth of a place: what is the same for every column.
struct Shot<'a> {
    place: &'a Painted,
    /// Its pictures, as large as they are here when the frame begins.
    pictures: Arc<Vec<Arc<Sizes>>>,
    view: View,
    wide: usize,
    tall: usize,
    forward: Vec2,
    right: Vec2,
    /// How many dots a metre takes up on the screen, a metre off.
    scale: f32,
    /// The columns that each part could be seen in.
    uprights: Vec<Range<usize>>,
    levels: Vec<Range<usize>>,
    sheets: Vec<Range<usize>>,
    cutouts: Vec<Sheet>,
    /// For each height there is a level side at: how far off each row of
    /// the screen meets it, and how much of its color gets here.
    rows: Vec<(f32, Vec<(f32, f32)>)>,
}

/// One picture of a cut-out, standing where it belongs.
struct Sheet {
    a: Vec2,
    b: Vec2,
    bottom: f32,
    top: f32,
    /// The middle of the thing and half its width.
    at: Vec2,
    half: f32,
    /// Which way it is, and how far off that way.
    toward: Vec2,
    far: f32,
    picture: usize,
    /// From 0, not there at all, to 1.
    strength: f32,
    /// How much of the thing is this picture of it, from 0 to 1.
    much: f32,
}

/// Where a ray meets something upright.
struct Hit {
    /// How far off, straight ahead.
    t: f32,
    /// How far along it, from 0 to 1, and how much further along the next
    /// column falls.
    along: f32,
    step: f32,
    which: usize,
}

/// Something that can be seen through or round,
/// or that leans, with how far off it is.
struct Sheer { off: f32, what: What }

enum What {
    Upright(Hit),
    Cutout(Hit),
    /// A level side or a leaning one, and the part of the ray that is over
    /// it.
    Level(usize, Span),
    Leaning(usize, Span),
}

/// Part of a ray: from how far off to how far.
type Span = (f32, f32);

/// What a strip is drawn with: one column of the screen, and lists to reuse.
struct Brush {
    color: Vec<[f32; 3]>,
    off: Vec<f32>,
    solid: Vec<Hit>,
    sheer: Vec<Sheer>,
}

impl Brush {
    fn new(tall: usize) -> Self {
        Self { color: vec![[0.0; 3]; tall], off: vec![NOTHING; tall], solid: vec![], sheer: vec![] }
    }
}

impl<'a> Shot<'a> {
    fn new(place: &'a Painted, pictures: Arc<Vec<Arc<Sizes>>>, view: View, wide: usize, tall: usize) -> Self {
        let forward = Vec2::from_angle(view.angle);
        let scale = wide as f32 * 0.5 / view.fov_tan;
        let mut shot = Shot {
            place, pictures, view, wide, tall, forward, scale,
            right: Vec2::new(-forward.y, forward.x),
            uprights: vec![], levels: vec![], sheets: vec![], cutouts: vec![], rows: vec![],
        };
        let plan = &place.plan;
        shot.uprights = plan.uprights.iter().map(|u| {
            // Which side of it the eye is on.
            let back = u.back();
            let front = (view.height - u.bottom) * u.lean > dot(view.at - u.a, back) * (u.top - u.bottom);
            if !front && !u.both_ways { return 0..0; }
            shot.reaches(&[u.a, u.b, u.b + back * u.lean, u.a + back * u.lean])
        }).collect();
        shot.levels = plan.levels.iter().map(|l| {
            if (view.height > l.z) == l.underside { return 0..0; }
            shot.reaches(&[l.from, Vec2::new(l.to.x, l.from.y), l.to, Vec2::new(l.from.x, l.to.y)])
        }).collect();
        shot.cutouts = plan.cutouts.iter().flat_map(|c| shot.turned(c)).flatten().collect();
        shot.sheets = shot.cutouts.iter().map(|s| shot.reaches(&[s.a, s.b])).collect();
        for (l, columns) in plan.levels.iter().zip(&shot.levels) {
            if columns.is_empty() || shot.rows.iter().any(|(z, _)| *z == l.z) { continue; }
            let drop = (view.height - l.z) * scale;
            shot.rows.push((l.z, (0..tall).map(|r| {
                let t = drop / (r as f32 + 0.5 - view.horizon);
                if t > NEAR && t.is_finite() { (t, (-t / plan.air.thick).exp()) } else { (NOTHING, 0.0) }
            }).collect()));
        }
        shot
    }

    /// The columns that a shape in the plan reaches over.
    fn reaches(&self, corners: &[Vec2]) -> Range<usize> {
        let place = |p: Vec2| { let to = p - self.view.at; (dot(to, self.right), dot(to, self.forward)) };
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut seen = |x: f32| { lo = lo.min(x); hi = hi.max(x); };
        for i in 0..corners.len() {
            let ((ax, at), (bx, bt)) = (place(corners[i]), place(corners[(i + 1) % corners.len()]));
            if at >= NEAR { seen(ax / at); }
            if (at >= NEAR) != (bt >= NEAR) { seen((ax + (bx - ax) * (NEAR - at) / (bt - at)) / NEAR); }
        }
        if lo > hi { return 0..0; }
        let column = |x: f32| (self.wide as f32 * 0.5 + x * self.scale).clamp(-1.0, self.wide as f32 + 1.0);
        let first = (column(lo) - 1.0).max(0.0) as usize;
        let last = ((column(hi) + 2.0).max(0.0) as usize).min(self.wide);
        first..last.max(first)
    }

    /// Draws some neighbouring columns, one after another in `out`.
    fn strip(&self, first: usize, out: &mut [u32]) {
        let mut brush = Brush::new(self.tall);
        let ours = first..first + out.len() / self.tall;
        let near = |all: &[Range<usize>]| -> Vec<usize> {
            (0..all.len()).filter(|&i| all[i].start < ours.end && all[i].end > ours.start).collect()
        };
        let (uprights, levels, cutouts) = (near(&self.uprights), near(&self.levels), near(&self.sheets));
        for (c, column) in ours.zip(out.chunks_exact_mut(self.tall)) {
            self.column(c, &uprights, &levels, &cutouts, &mut brush);
            for (p, color) in column.iter_mut().zip(&brush.color) {
                // What glows can add up to more than there is.
                let [r, g, b] = color.map(|v| (v + 0.5).min(255.0) as u32);
                *p = r << 16 | g << 8 | b;
            }
        }
    }

    fn column(&self, c: usize, uprights: &[usize], levels: &[usize], cutouts: &[usize], brush: &mut Brush) {
        let (plan, pictures) = (&self.place.plan, &self.pictures);
        let ray = self.forward + self.right * ((c as f32 + 0.5 - self.wide as f32 * 0.5) / self.scale);
        brush.off.fill(NOTHING);
        brush.solid.clear();
        brush.sheer.clear();
        for &i in uprights {
            let u = &plan.uprights[i];
            if u.lean != 0.0 {
                if let Some(span) = over_leaning(self.view.at, ray, u) {
                    brush.sheer.push(Sheer { off: 0.5 * (span.0 + span.1), what: What::Leaning(i, span) });
                }
                continue;
            }
            let Some(hit) = self.meet(ray, u.a, u.b, i) else { continue };
            if pictures[u.picture].has_holes() {
                brush.sheer.push(Sheer { off: hit.t, what: What::Upright(hit) });
            } else {
                brush.solid.push(hit);
            }
        }
        brush.solid.sort_unstable_by(|a, b| a.t.total_cmp(&b.t));
        // A wall from the floor to the top of the screen hides whatever is
        // behind it.
        let mut shut = NOTHING;
        // The nearest thing that stands on the floor and lets nothing through
        // at its foot: what is behind it does not show below it either. It
        // goes by the copy the thing is drawn from here, so that what is
        // seen of its foot and what is seen below it agree.
        let mut stood = UNDERFOOT;
        for s in &brush.sheer {
            let What::Upright(hit) = &s.what else { continue };
            let (u, sizes) = (&plan.uprights[hit.which], &pictures[plan.uprights[hit.which].picture]);
            if !self.stands(hit.which) { continue; }
            let share = hit.t / self.scale / (u.top - u.bottom);
            let drawn = sizes.copy(sizes.pick(hit.step * sizes.wide() as f32, share * sizes.tall() as f32));
            if Pair::at(drawn, hit.along).dot(drawn.tall as f32)[3] > SOLID { stood = stood.min(hit.t); }
        }
        for hit in &brush.solid {
            let u = &plan.uprights[hit.which];
            if self.stands(hit.which) { stood = stood.min(hit.t); }
            let top = self.upright(hit, u, &mut brush.color, &mut brush.off);
            if top <= 0.0 && self.stands(hit.which) { shut = hit.t; break; }
        }
        for &i in levels {
            let l = &plan.levels[i];
            let Some(span) = over_level(self.view.at, ray, l) else { continue };
            if span.0 >= shut { continue; }
            if pictures[l.picture].has_holes() {
                // What stands on it is drawn after it.
                let off = if self.lies(i) { UNDERFOOT } else { 0.5 * (span.0 + span.1) };
                brush.sheer.push(Sheer { off, what: What::Level(i, span) });
            } else {
                self.level(i, ray, span, stood, &mut brush.color, &mut brush.off);
            }
        }
        self.beyond(ray, &mut brush.color, &brush.off);
        for &i in cutouts {
            let s = &self.cutouts[i];
            if let Some(hit) = self.meet(ray, s.a, s.b, i) {
                // Along the ray, so that it is the same whichever way the eye
                // is turned.
                let along = dot(ray, s.toward);
                let mut off = if along > 0.0 { s.far / along } else { hit.t };
                // It is before a wall close behind its middle, even where the
                // wall is nearer than that: by less than half its width, as
                // the ray goes.
                let least = off - s.half / ray.length();
                let walls = brush.sheer.iter().filter_map(|w| if let What::Upright(hit) = &w.what { Some(hit) } else { None });
                for wall in brush.solid.iter().chain(walls) {
                    let w = &plan.uprights[wall.which];
                    // One that is shorter than the thing is wide is the side
                    // of a box next to it, and can hide it.
                    let long = (w.b - w.a).length() >= 2.0 * s.half;
                    if wall.t < off && wall.t > least && long && self.before(s.at, w) { off = wall.t; }
                }
                brush.sheer.push(Sheer { off, what: What::Cutout(hit) });
            }
        }
        // Of two that are as far off as each other, the first stays first.
        brush.sheer.sort_by(|a, b| b.off.total_cmp(&a.off));
        for Sheer { off, what } in &brush.sheer {
            let (color, offs) = (&mut brush.color, &mut brush.off);
            match what {
                What::Upright(hit) if hit.t < shut => {
                    let u = &plan.uprights[hit.which];
                    self.veil(hit, hit.t, (u.bottom, u.top), &pictures[u.picture], (1.0, 1.0), color, offs);
                }
                What::Cutout(hit) if off.min(hit.t) <= shut => {
                    let s = &self.cutouts[hit.which];
                    self.veil(hit, *off, (s.bottom, s.top), &pictures[s.picture], (s.strength, s.much), color, offs);
                }
                What::Leaning(i, span) if span.0 < shut => self.leaning(&plan.uprights[*i], ray, *span, color, offs),
                What::Level(i, span) if span.0 < shut => self.level(*i, ray, *span, stood, color, offs),
                _ => {}
            }
        }
    }

    /// Whether an upright side stands on the ground there, or in it.
    fn stands(&self, which: usize) -> bool { self.place.plan.uprights[which].bottom <= self.place.under.0[which] }

    /// Whether a level side lies on the ground there or below it, and not
    /// over it as a shelf does.
    fn lies(&self, which: usize) -> bool {
        let l = &self.place.plan.levels[which];
        !l.underside && l.z <= self.place.under.1[which]
    }

    /// Whether something is on the same side of a wall as the eye.
    fn before(&self, at: Vec2, wall: &Upright) -> bool {
        let side = |p: Vec2| cross(wall.b - wall.a, p - wall.a);
        side(at) * side(self.view.at) > 0.0
    }

    /// Where a ray meets the line from `a` to `b` in the plan.
    #[inline]
    fn meet(&self, ray: Vec2, a: Vec2, b: Vec2, which: usize) -> Option<Hit> {
        let (e, to) = (b - a, a - self.view.at);
        let den = cross(ray, e);
        if den == 0.0 { return None; }
        let (t, num) = (cross(to, e) / den, cross(to, ray));
        let along = num / den;
        if !(t >= NEAR && (-JOIN..=1.0 + JOIN).contains(&along)) { return None; }
        // How `along` changes as the ray swings to the right.
        let swing = (cross(to, self.right) * den - num * cross(self.right, e)) / (den * den);
        Some(Hit { t, along, step: (swing / self.scale).abs(), which })
    }

    /// The row at which something `z` high is seen, `t` off.
    #[inline]
    fn row(&self, z: f32, t: f32) -> f32 { self.view.horizon - (z - self.view.height) * self.scale / t }

    /// The rows whose middles lie from `top` to `bottom`: none, if that is
    /// the wrong way up.
    #[inline]
    fn between(&self, top: f32, bottom: f32) -> Range<usize> {
        let row = |y: f32| (y - 0.5).ceil().clamp(0.0, self.tall as f32) as usize;
        let first = row(top);
        first..row(bottom).max(first)
    }

    /// Draws a solid upright side where nothing nearer has been, and says
    /// at which row its top is.
    fn upright(&self, hit: &Hit, u: &Upright, color: &mut [[f32; 3]], off: &mut [f32]) -> f32 {
        let top = self.row(u.top, hit.t);
        let rows = self.between(top, self.row(u.bottom, hit.t));
        if rows.is_empty() { return top; }
        let sizes = &self.pictures[u.picture];
        let share = hit.t / self.scale / (u.top - u.bottom); // how much of its height a row is
        let copy = sizes.copy(sizes.pick(hit.step * sizes.wide() as f32, share * sizes.tall() as f32));
        let pair = Pair::at(copy, hit.along);
        let (left, air) = self.air(hit.t);
        let step = share * copy.tall as f32;
        let mut y = (rows.start as f32 + 0.5 - top) * step - 0.5;
        for (c, o) in color[rows.clone()].iter_mut().zip(&mut off[rows]) {
            if hit.t < *o {
                let p = pair.dot(y);
                *c = std::array::from_fn(|k| p[k] * left + air[k]);
                *o = hit.t;
            }
            y += step;
        }
        top
    }

    /// Draws something upright that can be seen through over whatever is
    /// further than `off`, or than the part of it that is met.
    #[allow(clippy::too_many_arguments)]
    fn veil(
        &self, hit: &Hit, off: f32, (bottom, top): Span, sizes: &Sizes, (strength, much): (f32, f32),
        color: &mut [[f32; 3]], offs: &mut [f32],
    ) {
        let share = hit.t / self.scale / (top - bottom);
        let which = sizes.pick(hit.step * sizes.wide() as f32, share * sizes.tall() as f32);
        let copy = sizes.copy(which);
        let step = share * copy.tall as f32;
        let (top, foot) = (self.row(top, hit.t), self.row(bottom, hit.t));
        let pair = Pair::at(copy, hit.along);
        // Only the rows with something on them, and none beyond its ends.
        let (first, last) = pair.filled(sizes, which);
        if first >= last { return; }
        let rows = self.between(
            (top + (first as f32 - 1.0) / step).max(top),
            (top + (last as f32 + 1.0) / step).min(foot),
        );
        let (left, air) = self.air(hit.t);
        let near = off.min(hit.t);
        let mut y = (rows.start as f32 + 0.5 - top) * step - 0.5;
        for (c, o) in color[rows.clone()].iter_mut().zip(&mut offs[rows]) {
            if near <= *o {
                // What is solid on both pictures stays solid while the one
                // goes over into the other: the one goes once the other is there.
                let p = pair.dot(y);
                let here = strength * (much + ((2.0 * much).min(1.0) - much) * p[3] / 255.0);
                let p = p.map(|v| v * here);
                if p[3] > 0.0 { lay(c, p, left, air); }
                if p[3] > SOLID { *o = off; }
            }
            y += step;
        }
    }

    /// Draws what leans along the part of the ray that is over it.
    fn leaning(&self, u: &Upright, ray: Vec2, (from, to): Span, color: &mut [[f32; 3]], off: &mut [f32]) {
        let (along, back, at) = (u.b - u.a, u.back(), self.view.at - u.a);
        let steep = (u.top - u.bottom) / u.lean;
        let lift = u.bottom - self.view.height + dot(at, back) * steep;
        // Where a ray meets it on a row: how far off, how far along it from
        // 0 to 1, and how far down it.
        let on = |ray: Vec2, row: f32| {
            let rise = (self.view.horizon - row) / self.scale;
            let t = lift / (rise - dot(ray, back) * steep);
            let down = (u.top - self.view.height - rise * t) / (u.top - u.bottom);
            (t, dot(at + ray * t, along) / dot(along, along), down)
        };
        let row = |t: f32| self.row(u.bottom + dot(at + ray * t, back) * steep, t);
        let (a, b) = (row(from), row(to));
        let rows = self.between(a.min(b), a.max(b));
        if rows.is_empty() { return; }
        // How far apart the dots round its middle fall says which copy to
        // draw from.
        let middle = 0.5 * (a + b);
        let (t, x, y) = on(ray, middle);
        let (_, x1, y1) = on(ray, middle + 1.0);
        let (_, x2, y2) = on(ray + self.right * (1.0 / self.scale), middle);
        let sizes = &self.pictures[u.picture];
        let (wide, tall) = (sizes.wide() as f32, sizes.tall() as f32);
        let copy = sizes.copy(sizes.pick((x1 - x).abs().max((x2 - x).abs()) * wide, (y1 - y).abs().max((y2 - y).abs()) * tall));
        let (left, air) = self.air(t);
        for r in rows {
            let (t, x, y) = on(ray, r as f32 + 0.5);
            if t >= off[r] { continue; }
            let p = Pair::at(copy, x).dot(y * copy.tall as f32 - 0.5);
            lay(&mut color[r], p, left, air);
            if p[3] > SOLID { off[r] = t; }
        }
    }

    /// Draws a level side along the part of the ray that is over it.
    fn level(&self, which: usize, ray: Vec2, (from, to): Span, stood: f32, color: &mut [[f32; 3]], off: &mut [f32]) {
        let (l, lies) = (&self.place.plan.levels[which], self.lies(which));
        let drop = (self.view.height - l.z) * self.scale;
        let (a, b) = (self.view.horizon + drop / to, self.view.horizon + drop / from);
        let rows = self.between(a.min(b), a.max(b));
        let Some((_, at)) = self.rows.iter().find(|(z, _)| *z == l.z) else { return };
        let sizes = &self.pictures[l.picture];
        let size = l.to - l.from;
        // Dots to a metre: x goes down its picture, and y across it.
        let (down, across) = (sizes.tall() as f32 / size.x, sizes.wide() as f32 / size.y);
        let start = self.view.at - l.from;
        for r in rows {
            let (t, left) = at[r];
            if t >= off[r] { continue; }
            // How far apart the next row's dot and the next column's fall.
            let (deeper, aside) = (t * t / drop.abs(), t / self.scale);
            let x = (ray.x.abs() * deeper).max(self.right.x.abs() * aside);
            let y = (ray.y.abs() * deeper).max(self.right.y.abs() * aside);
            let copy = sizes.copy(sizes.pick(y * across, x * down));
            let on = start + ray * t;
            let p = Pair::at(copy, on.y / size.y).dot(on.x / size.x * copy.tall as f32 - 0.5);
            lay(&mut color[r], p, left, self.place.plan.air.color.map(|c| c * (1.0 - left)));
            if p[3] > SOLID { off[r] = if !lies { t } else if t < stood { stood } else { UNDERFOOT }; }
        }
    }

    /// The picture of a cut-out that was painted from nearest to where the
    /// eye is. About half way between two, the one goes over into the other.
    fn turned(&self, c: &Cutout) -> [Option<Sheet>; 2] {
        let to = self.view.at - c.at;
        let way = to.y.atan2(to.x);
        // It is gone before the eye is in the middle of it.
        let strength = (4.0 * to.length() / c.wide - 1.0).clamp(0.0, 1.0);
        let sheet = |way: f32, k: usize, much: f32| {
            let out = Vec2::from_angle(way);
            let (middle, half) = (c.at + out * c.reach, Vec2::new(out.y, -out.x) * (0.5 * c.wide));
            Sheet {
                a: middle - half, b: middle + half, bottom: c.bottom, top: c.top,
                at: c.at, half: 0.5 * c.wide, toward: to * (-1.0 / to.length()), far: to.length() - c.reach,
                picture: c.picture + k, strength, much,
            }
        };
        if c.ways < 2 { return [Some(sheet(way, 0, 1.0)), None]; }
        let (at, last) = (way_about(c, self.view.at), c.ways as f32 - 1.0);
        // After the last comes the first again, where they go right round.
        let k = if goes_right_round(c) { at.floor() } else { at.floor().min(last - 1.0) };
        let next = ((at - k - 0.5) / GOES_OVER + 0.5).clamp(0.0, 1.0);
        let one = |k: f32, much: f32| (much > 0.0).then(|| sheet(c.first_way + c.step * k, k as usize % c.ways, much));
        [one(k, 1.0 - next), one(k + 1.0, next)]
    }

    /// Draws the far picture wherever there is nothing.
    fn beyond(&self, ray: Vec2, color: &mut [[f32; 3]], off: &[f32]) {
        // Which way it looks most, and how far to the right of that.
        let (which, ahead, aside) = if ray.x.abs() >= ray.y.abs() {
            if ray.x > 0.0 { (0, ray.x, ray.y) } else { (2, -ray.x, -ray.y) }
        } else if ray.y > 0.0 {
            (1, ray.y, -ray.x)
        } else {
            (3, -ray.y, ray.x)
        };
        let far = &self.pictures[self.place.plan.far[which]];
        let copy = far.copy(far.pick(0.0, 0.0));
        let pair = Pair::at(copy, 0.5 + 0.5 * aside / ahead);
        let step = copy.wide as f32 * 0.5 / self.scale / ahead;
        let mut y = copy.tall as f32 * 0.5 + (0.5 - self.view.horizon) * step - 0.5;
        for (c, o) in color.iter_mut().zip(off) {
            if *o == NOTHING {
                let p = pair.dot(y);
                *c = [p[0], p[1], p[2]];
            }
            y += step;
        }
    }

    /// How much of its own color a thing keeps from `t` off, and what the
    /// air adds.
    #[inline]
    fn air(&self, t: f32) -> (f32, [f32; 3]) {
        let air = &self.place.plan.air;
        let left = (-t / air.thick).exp();
        (left, air.color.map(|c| c * (1.0 - left)))
    }
}

/// Two neighbouring columns of a picture, and how much of the second.
struct Pair<'a> {
    a: &'a [[u8; 4]],
    b: &'a [[u8; 4]],
    share: f32,
    which: (usize, usize),
}

impl<'a> Pair<'a> {
    #[inline]
    fn at(p: &'a Picture, along: f32) -> Self {
        let x = along * p.wide as f32 - 0.5;
        let last = p.wide as f32 - 1.0;
        let (i, j) = (x.floor().clamp(0.0, last) as usize, (x.floor() + 1.0).clamp(0.0, last) as usize);
        Pair { a: p.column(i), b: p.column(j), share: x - x.floor(), which: (i, j) }
    }

    fn filled(&self, sizes: &Sizes, copy: usize) -> (u32, u32) { sizes.filled(copy, self.which.0, self.which.1) }

    /// The color `y` dots down, mixed from the four dots round it.
    #[inline(always)]
    fn dot(&self, y: f32) -> [f32; 4] {
        let last = self.a.len() as i32 - 1;
        let top = y.floor();
        let low = y - top;
        let (i, j) = ((top as i32).clamp(0, last) as usize, (top as i32).saturating_add(1).clamp(0, last) as usize);
        let (p, q, r, s) = (self.a[i], self.b[i], self.a[j], self.b[j]);
        let (wp, wq) = ((1.0 - self.share) * (1.0 - low), self.share * (1.0 - low));
        let (wr, ws) = ((1.0 - self.share) * low, self.share * low);
        std::array::from_fn(|k| p[k] as f32 * wp + q[k] as f32 * wq + r[k] as f32 * wr + s[k] as f32 * ws)
    }
}

/// Whether a cut-out's pictures were painted from all the way round it, so
/// that the one after the last is the first.
fn goes_right_round(c: &Cutout) -> bool {
    c.ways > 2 && (c.step.abs() * c.ways as f32 - std::f32::consts::TAU).abs() < 0.02
}

/// How many of its pictures round from the first a cut-out is looked at
/// from, whichever way round is shorter: a whole number where it is from
/// just where one of them was painted.
fn way_about(c: &Cutout, eye: Vec2) -> f32 {
    use std::f32::consts::{PI, TAU};
    let (to, last) = (eye - c.at, c.ways as f32 - 1.0);
    let way = to.y.atan2(to.x);
    if goes_right_round(c) {
        // Round from the first the way the steps go, and less than a turn:
        // steps that do not quite add up to one put it out by no more.
        let round = ((way - c.first_way) * c.step.signum()).rem_euclid(TAU);
        return (round / c.step.abs()).rem_euclid(c.ways as f32);
    }
    let round = (way - c.first_way - c.step * last * 0.5 + PI).rem_euclid(TAU) - PI;
    (round / c.step + last * 0.5).clamp(0.0, last)
}

/// The pictures of a cut-out that an eye near `eye` sees or may see next:
/// those round about the one it is looked at from, there and `aside` to
/// either side of there, where it may be quite another.
pub(super) fn ways_about(c: &Cutout, eye: Vec2, aside: f32) -> impl Iterator<Item = usize> {
    let (ways, right_round, to) = (c.ways, goes_right_round(c), eye - c.at);
    let across = Vec2::new(-to.y, to.x) * (aside / to.length().max(aside));
    let at = [eye - across, eye, eye + across].map(|eye| if ways < 2 { 0.0 } else { way_about(c, eye) });
    at.into_iter().flat_map(move |at| {
        let (from, to) = if ways < 2 {
            (0, 1)
        } else if right_round {
            (at.floor() as usize + ways - 1, at.floor() as usize + ways + 3)
        } else {
            ((at.floor() as usize).saturating_sub(1), (at.ceil() as usize + 2).min(ways))
        };
        (from..to).map(move |k| k % ways)
    })
}

fn cross(a: Vec2, b: Vec2) -> f32 { a.x * b.y - a.y * b.x }

/// Lays a dot that may be seen through over what is behind it: `left` of
/// its own color, and of the air's as much as would be in front of it if
/// it were solid.
#[inline(always)]
fn lay(over: &mut [f32; 3], dot: [f32; 4], left: f32, air: [f32; 3]) {
    let solid = if dot[3] > SOLID { 1.0 } else { dot[3] / 255.0 };
    *over = std::array::from_fn(|k| over[k] * (1.0 - solid) + dot[k] * left + air[k] * solid);
}

/// The part of a ray that is over a level side.
fn over_level(at: Vec2, ray: Vec2, l: &Level) -> Option<Span> {
    over([(at.x, ray.x, l.from.x, l.to.x), (at.y, ray.y, l.from.y, l.to.y)])
}

/// The part of a ray that is over one that leans.
fn over_leaning(at: Vec2, ray: Vec2, u: &Upright) -> Option<Span> {
    let (at, along, back) = (at - u.a, u.b - u.a, u.back());
    over([
        (dot(at, along), dot(ray, along), 0.0, dot(along, along)),
        (dot(at, back), dot(ray, back), u.lean.min(0.0), u.lean.max(0.0)),
    ])
}

/// The part of a ray that keeps between two pairs of lines. For each pair,
/// where across them it sets out, how fast it goes, and where they are.
fn over(lines: [(f32, f32, f32, f32); 2]) -> Option<Span> {
    let (mut from, mut to) = (NEAR, f32::MAX);
    for (o, d, lo, hi) in lines {
        if d == 0.0 {
            if o < lo || o > hi { return None; }
            continue;
        }
        let (a, b) = ((lo - o) / d, (hi - o) / d);
        from = from.max(a.min(b));
        to = to.min(a.max(b));
    }
    (from < to).then_some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solid_dot_hides_whatever_is_behind_it() {
        // Mixed from four solid dots, it can come out a hair less than solid.
        let dot = [10.0, 20.0, 30.0, 254.99998];
        let (mut dark, mut bright) = ([0.0; 3], [255.0; 3]);
        lay(&mut dark, dot, 0.5, [1.0, 2.0, 3.0]);
        lay(&mut bright, dot, 0.5, [1.0, 2.0, 3.0]);
        assert_eq!(dark, bright);
    }
}
