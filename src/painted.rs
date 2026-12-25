//! Painted places: somewhere to walk about whose every side was painted
//! beforehand, light and all.
//!
//! The apartment is a grid of tiles clad in a few bytes of recipe. A
//! painted place is the other way about: each wall, floor and thing in it
//! is a picture hung where it belongs, at any place and of any size. All
//! that is left to do for a frame is to find which sides each column of
//! the screen looks at, and where on them.
//!
//! Lengths are in metres. In the plan, x and y run as the grid's do, so a
//! body faces and turns alike in both; z is up from the floor.
//!
//! - `picture.rs`: pictures, and the smaller sizes of them to draw from
//! - `file.rs`: reading a place from a file, and writing one
//! - `ground.rs`: where a body can stand, and its way back in
//! - `cast.rs`: drawing

use crate::space::Vec2;
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

mod cast;
mod file;
mod ground;
mod picture;
#[cfg(test)]
mod tried;
#[cfg(test)]
mod tried_again;

pub use cast::View;
pub use file::{read, write};
pub use picture::Picture;
use file::Packed;
use picture::{Seen, Sizes};

/// How high above the floor a body looks from.
pub const EYE: f32 = 1.6;
/// How far a body reaches from its middle: the nearest it comes to a wall.
pub const GIRTH: f32 = 0.35;
/// Nothing in a place is further than this from where its plan starts,
const FAR: f32 = 10_000.0;
/// and nothing is smaller than this.
const LEAST: f32 = 0.001;

/// Something flat that stands. Seen from in front, `a` is the left end of
/// its foot.
#[derive(Debug, Clone, PartialEq)]
pub struct Upright {
    pub a: Vec2,
    pub b: Vec2,
    pub bottom: f32,
    pub top: f32,
    /// How much further back its top is than its foot: nothing for a wall,
    /// and something for a ladder or a slope.
    pub lean: f32,
    /// Whether it is there from behind as well.
    pub both_ways: bool,
    pub picture: usize,
}

/// Something level: a floor, the top of a thing, or the underside of one.
/// Its picture has y across and x down.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub from: Vec2,
    pub to: Vec2,
    pub z: f32,
    /// Seen from below, and not from above.
    pub underside: bool,
    pub picture: usize,
}

/// Something with no flat sides: a cut-out, painted from several ways
/// round. The picture shown is the one painted from nearest to where the
/// eye is, and stands facing the way it was painted from. About half way
/// between two, the one goes over into the other, and the last into the
/// first where they were painted from all the way round: when there are
/// more than two and their steps add up to a full turn. A cut-out with
/// one picture turns to face the eye.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutout {
    pub at: Vec2,
    pub wide: f32,
    pub bottom: f32,
    pub top: f32,
    /// How far in front of the thing's middle its pictures stand. Where
    /// they stand at its middle, the outline of something round stays put
    /// from one to the next.
    pub reach: f32,
    /// The first of its pictures, which lie one after another.
    pub picture: usize,
    pub ways: usize,
    /// The way round the first was painted from, and how much further
    /// round each of the rest was, as angles in the plan.
    pub first_way: f32,
    pub step: f32,
}

/// The color that distance turns things, and how far off a thing is when
/// about two thirds of what is seen is that.
#[derive(Debug, Clone, PartialEq)]
pub struct Air {
    pub color: [f32; 3],
    pub thick: f32,
}

/// The way back in: a door in a wall from `a` to `b`, and where a body
/// that has just come out of it stands and faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub a: Vec2,
    pub b: Vec2,
    pub stand: Vec2,
    pub facing: f32,
}

/// Everything about a place but its pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub air: Air,
    pub uprights: Vec<Upright>,
    pub levels: Vec<Level>,
    pub cutouts: Vec<Cutout>,
    /// The pictures of the sky and all that is far off, looking along
    /// +x, +y, -x and -y. Each is flat and a quarter of the way round, with
    /// the horizon across its middle.
    pub far: [usize; 4],
    /// What a body cannot walk through, from corner to corner. The edges
    /// of the place are boxes too.
    pub boxes: Vec<(Vec2, Vec2)>,
    /// Where the ground a body stands on lies lower than 0, which is as high
    /// as it gets: from corner to corner, and how high it is there. Of two
    /// that lie over one another, the later counts.
    pub grounds: Vec<(Vec2, Vec2, f32)>,
    pub door: Door,
}

/// A place, ready to be drawn and walked about in.
///
/// One that was read from a file has its pictures packed away, and
/// unpacks each only as large as the eye can make use of from where it
/// is: so how much room its pictures take goes by what is near, and not by
/// how big the place is. Whatever is not here yet is drawn from a smaller
/// copy until it is. The file itself stays in memory as it came, packed,
/// and so does the smallest level of every picture.
pub struct Painted {
    plan: Plan,
    /// How high the ground is under each of its upright sides and under
    /// each of its level ones: the highest it is under any corner of one
    /// or under its middle.
    under: (Vec<f32>, Vec<f32>),
    /// How many threads draw it.
    hands: usize,
    held: Arc<Held>,
    /// Whoever unpacks its pictures while it is walked about in: nobody,
    /// where there is only the one thread.
    helper: Option<std::thread::JoinHandle<()>>,
}

/// A place's pictures: as large as they are here just now, and what the
/// rest of each is unpacked from.
struct Held {
    now: Mutex<Arc<Vec<Arc<Sizes>>>>,
    /// The file they came in and where in it each one's levels lie:
    /// nothing, for a place that did not come in one.
    file: Vec<u8>,
    packed: Vec<Packed>,
    short: Mutex<Short>,
    more: Condvar,
    /// Rung by a picture that was drawn from another copy than the one it
    /// wanted, which it has asked for.
    bell: Arc<AtomicBool>,
}

/// What the eye is short of.
#[derive(Default)]
struct Short {
    /// Pictures, and every level of each to unpack: the most wanted last,
    /// so of one picture the level to unpack next comes after its others.
    of: Vec<(usize, usize)>,
    /// Pictures, and a copy of each that it was asked for while it was
    /// drawn, where its table has it; how many have been asked for since
    /// that was last looked into; and whether one is being made just now.
    make: Vec<(usize, usize)>,
    asked: usize,
    making: bool,
    /// Where that was worked out from, and how sharp the screen was.
    from: Option<(Vec2, f32)>,
    /// Where the eye was when it last looked out.
    last: Option<Vec2>,
    /// Whether nothing was missing there.
    settled: bool,
    /// Pictures of which a level is damaged, and which level: that one and
    /// the larger ones stay packed away.
    spoilt: BTreeMap<usize, usize>,
    /// The sharpest screen that pictures are unpacked for, if there is
    /// less room than the screen itself would take.
    sharpest: Option<f32>,
    /// How many pictures of it have been drawn since its copies were last
    /// looked over.
    drawn: usize,
    /// The most room its pictures are given, if that is not `MOST_ROOM`.
    room: Option<usize>,
    /// The place is done with.
    over: bool,
}

/// The most room the pictures of a place are given unless it is told
/// otherwise, in bytes. A place painted in pieces of a sensible size comes
/// nowhere near it; one that is not stays soft where it would go past it.
const MOST_ROOM: usize = 1 << 30;
/// How far the eye goes before what it is short of is worked out afresh.
const A_FEW_STEPS: f32 = 0.5;
/// How much nearer the eye may come to a picture before more of it is
/// unpacked than is kept for it now.
const A_STEP_NEARER: f32 = 0.8;
/// How many pictures are drawn between one look over the copies that have
/// not been drawn from and the next, where the eye stands still.
const A_WHILE: usize = 90;
/// How much of a wall a metre off the game's screen shows from top to
/// bottom, in metres: what a screen is taken to show where only its scale
/// is told.
const TOP_TO_BOTTOM: f32 = 0.72;

impl Painted {
    /// A place from its plan and its pictures. Refuses one that does not
    /// hang together: a picture that is not there, a wall of no height, a
    /// door that opens into a wall.
    pub fn new(plan: Plan, pictures: Vec<Picture>) -> Result<Painted, String> {
        let sizes = pictures.iter().map(Picture::size).collect::<Result<Vec<_>, _>>()?;
        plan.check(&sizes)?;
        let seen = plan.seen(pictures.len());
        let hands = hands();
        let pictures = in_parallel(hands, pictures.into_iter().zip(seen).collect(), |(p, seen)| Arc::new(Sizes::new(p, seen)));
        let held = Held { now: Mutex::new(Arc::new(pictures)), file: Vec::new(), packed: Vec::new(), short: Mutex::default(), more: Condvar::new(), bell: Arc::default() };
        Ok(Painted { under: plan.under(), plan, hands, held: Arc::new(held), helper: None })
    }

    /// A place whose pictures are still packed in its file: the smallest
    /// of each is unpacked now, so that there is something of everything to
    /// draw, and the rest as the eye comes to need it.
    fn kept(plan: Plan, file: Vec<u8>, packed: Vec<Packed>) -> Result<Painted, String> {
        let seen = plan.seen(packed.len());
        let hands = hands();
        let bell = Arc::new(AtomicBool::new(false));
        let least = in_parallel(hands, packed.iter().zip(seen).collect(), |(p, seen)| {
            let last = picture::levels(seen, p.wide, p.tall) - 1;
            Ok(Arc::new(Sizes::least(p.unpack(&file, last)?, (p.wide, p.tall), p.each == 4, seen, Some(bell.clone()))))
        });
        let pictures = least.into_iter().collect::<Result<Vec<_>, String>>()?;
        let held = Arc::new(Held { now: Mutex::new(Arc::new(pictures)), file, packed, short: Mutex::default(), more: Condvar::new(), bell });
        let helper = std::thread::Builder::new().spawn({
            let held = held.clone();
            move || held.keep_unpacking()
        });
        Ok(Painted { under: plan.under(), plan, hands, held, helper: helper.ok() })
    }

    pub fn plan(&self) -> &Plan { &self.plan }

    /// Unpacks all of every picture, wherever the eye is.
    #[cfg(test)]
    fn unpack_all(&self) {
        for i in 0..self.held.packed.len() {
            for level in (0..self.pictures()[i].from()).rev() { self.held.unpack((i, level)); }
        }
    }

    /// How much room its pictures take just now, in bytes: as far as they
    /// are unpacked, without the file they came in.
    pub fn bytes(&self) -> usize { self.pictures().iter().map(|p| p.bytes()).sum() }

    /// Its pictures, as large as they are here just now.
    fn pictures(&self) -> Arc<Vec<Arc<Sizes>>> { self.held.now.lock().unwrap().clone() }

    /// Unpacks what an eye at `at` is short of, all of it, before going on:
    /// `scale` is how many dots of the screen a metre takes up a metre off.
    /// A place that did not come in a file has nothing packed away.
    pub fn settle(&self, at: Vec2, scale: f32) {
        if self.held.packed.is_empty() { return; }
        loop {
            self.held.short.lock().unwrap().from = None;
            self.look_from(at, scale);
            if self.held.short.lock().unwrap().settled { return; }
            self.unpack(usize::MAX);
        }
    }

    /// Unpacks no more of any picture than a screen needs on which a metre
    /// takes up so many dots a metre off, however sharp the screen it is
    /// drawn on: for where there is little room. On a sharper screen it is
    /// then drawn a little soft.
    pub fn no_sharper_than(&self, scale: f32) {
        let mut short = self.held.short.lock().unwrap();
        (short.sharpest, short.from) = (Some(scale), None);
    }

    /// Unpacks nothing more while its pictures take up so many bytes: what
    /// is nearest comes first, and the rest stays soft until the eye has
    /// gone on and let go of enough. For where there is little room.
    pub fn no_more_room_than(&self, bytes: usize) {
        let mut short = self.held.short.lock().unwrap();
        (short.room, short.from) = (Some(bytes), None);
    }

    /// Works out what an eye at `at` would be short of, for `unpack` to
    /// see to: for where the eye is about to be, as outside a door that is
    /// still shut. What an eye there has no use for is let go. It goes by
    /// the game's own screen, sixty degrees wide and five eighths as tall,
    /// and by an eye at its own height over the ground there: `settle` does
    /// as well. A view that is much wider, or looks up or down, may find
    /// some of what it shows still soft.
    pub fn look_from(&self, at: Vec2, scale: f32) {
        self.look_out(at, EYE + self.plan.ground(at), scale, (scale * TOP_TO_BOTTOM) as usize);
    }

    /// Unpacks some of what the eye was last short of, the most wanted
    /// first, until about `most` dots are done: for where there is only the
    /// one thread, a little every frame. Says whether it stopped with some
    /// of that still to do: when it did not, the next frame may yet find
    /// the eye short of more.
    pub fn unpack(&self, most: usize) -> bool {
        let mut dots = 0;
        while dots < most {
            // A copy that was asked for comes before any more unpacking:
            // something is being drawn without it.
            let asked = self.held.short.lock().unwrap().make.pop();
            if let Some(asked) = asked {
                dots += self.held.make(asked).max(1);
                continue;
            }
            let Some(next) = self.held.short.lock().unwrap().of.pop() else { return false };
            dots += self.held.unpack(next).max(1);
        }
        let short = self.held.short.lock().unwrap();
        !(short.make.is_empty() && short.of.is_empty())
    }

    /// Sees that every copy is there that the pictures drawn so far asked
    /// for, and says whether there was any since this was last called: for
    /// whoever needs the next picture to be as it will stay.
    pub fn make_what_was_asked_for(&self) -> bool {
        self.hear_the_bell();
        loop {
            let (asked, making) = {
                let mut short = self.held.short.lock().unwrap();
                (std::mem::take(&mut short.make), short.making)
            };
            for copy in &asked { self.held.make(*copy); }
            if asked.is_empty() && !making { break; }
            // Whoever unpacks it has one in hand: until that is done.
            if asked.is_empty() { std::thread::yield_now(); }
        }
        std::mem::take(&mut self.held.short.lock().unwrap().asked) > 0
    }

    /// Notes which copies have been asked for since the bell last rang.
    fn hear_the_bell(&self) {
        if !self.held.bell.swap(false, Ordering::Relaxed) { return; }
        let asked: Vec<(usize, usize)> = self.pictures().iter().enumerate().flat_map(|(i, p)| p.asked().into_iter().map(move |copy| (i, copy))).collect();
        if asked.is_empty() { return; }
        let mut short = self.held.short.lock().unwrap();
        short.asked += asked.len();
        short.make.extend(asked);
        drop(short);
        self.held.more.notify_all();
    }

    /// Works out what an eye is short of, when it has gone a few steps or
    /// has been given what it was short of before, and lets go of what it
    /// has no more use for.
    fn look_out(&self, at: Vec2, height: f32, scale: f32, rows: usize) {
        if self.held.packed.is_empty() { return; }
        self.hear_the_bell();
        let mut short = self.held.short.lock().unwrap();
        // How far off the top and the foot of the screen meet a thing goes by
        // the screen itself, however sharp the pictures for it may be.
        let screen = scale;
        let scale = short.sharpest.map_or(scale, |most| scale.min(most));
        // Gone a few steps, or come to a stand somewhere else than where
        // this was last worked out: what it sees there is then its own.
        let stands = short.last.replace(at) == Some(at);
        let gone = short.from.is_none_or(|(from, sharp)| (at - from).length() > A_FEW_STEPS || sharp != scale || stands && from != at);
        short.drawn += 1;
        if gone || short.drawn >= A_WHILE {
            short.drawn = 0;
            // Copies made for a slant that nothing has been seen at for a
            // while are let go of.
            let less: Vec<(usize, Sizes)> = self.pictures().iter().enumerate().filter_map(|(i, p)| Some((i, p.without_the_idle()?))).collect();
            if !less.is_empty() {
                let mut now = self.held.now.lock().unwrap();
                let all = Arc::make_mut(&mut now);
                // Unless more of it has been unpacked meanwhile: then its turn comes again.
                for (i, less) in less { if all[i].from() == less.from() { all[i] = Arc::new(less); } }
            }
        }
        if !gone && (short.settled || !short.of.is_empty()) { return; }

        // How many times each picture can be halved before it shows, how
        // many times it could be if the eye were a step nearer, and how far
        // off it is.
        let now = self.pictures();
        let mut spare: Vec<(usize, usize, f32)> = vec![(usize::MAX, usize::MAX, f32::MAX); now.len()];
        let mut seen = |picture: usize, dots: f32, off: f32| {
            let halvings = |off: f32| picture::halvings(dots * off.max(0.1) / scale);
            let s = &mut spare[picture];
            *s = (s.0.min(halvings(off)), s.1.min(halvings(off * A_STEP_NEARER)), s.2.min(off));
        };
        // What is nearest is seen at the edge of the screen, where it
        // counts as nearer still.
        const AT_THE_EDGE: f32 = 0.86;
        // Looked at cornerwise, the dots of a side that is level or leans
        // are closer together by half again.
        const CORNERWISE: f32 = 0.7;
        // What is above the screen or below it from near by is seen from
        // no nearer than where it comes on to it.
        let comes_on = |bottom: f32, top: f32| (bottom - height).max(height - top).max(0.0) * screen / (0.62 * rows as f32);
        for u in &self.plan.uprights {
            let (along, p) = (u.b - u.a, &now[u.picture]);
            let on = (dot(at - u.a, along) / dot(along, along)).clamp(0.0, 1.0);
            let off = ((at - (u.a + along * on)).length() - u.lean.abs()).max(comes_on(u.bottom, u.top));
            // One that leans is longer from foot to top than it is high, and
            // is looked at as a level side is.
            let (up, turned) = if u.lean == 0.0 { (u.top - u.bottom, 1.0) } else { ((u.top - u.bottom).hypot(u.lean), CORNERWISE) };
            seen(u.picture, (p.wide() as f32 / along.length()).min(p.tall() as f32 / up), off * AT_THE_EDGE * turned);
        }
        for l in &self.plan.levels {
            let (size, p) = (l.to - l.from, &now[l.picture]);
            let nearest = Vec2::new(at.x.clamp(l.from.x, l.to.x), at.y.clamp(l.from.y, l.to.y));
            // No nearer than where the foot of the screen meets it.
            let under = (height - l.z).abs() * screen / (0.6 * rows as f32);
            seen(l.picture, (p.wide() as f32 / size.y).min(p.tall() as f32 / size.x), ((at - nearest).length() * AT_THE_EDGE).max(under) * CORNERWISE);
        }
        for c in &self.plan.cutouts {
            let p = &now[c.picture];
            let off = ((at - c.at).length() - 0.5 * c.wide - c.reach.abs()).max(comes_on(c.bottom, c.top)) * AT_THE_EDGE;
            let dots = (p.wide() as f32 / c.wide).min(p.tall() as f32 / (c.top - c.bottom));
            // Only the pictures round about the way it is looked at from,
            // or may be before this is worked out again.
            for k in cast::ways_about(c, at, A_FEW_STEPS) { seen(c.picture + k, dots, off); }
        }
        // What is far off is drawn from all of its picture, whatever else
        // that hangs on.
        for far in self.plan.far { spare[far] = (0, 0, 0.0); }
        // No more of a picture is wanted than is whole in the file.
        for (&picture, &level) in &short.spoilt { spare[picture].0 = spare[picture].0.max(level + 1); }

        let mut of: Vec<(usize, f32, usize, usize)> = vec![];
        let mut too_many: Vec<(usize, usize)> = vec![];
        for (i, p) in now.iter().enumerate() {
            let (wanted, may_stay, off) = (spare[i].0.min(p.levels() - 1), spare[i].1.min(p.levels() - 1), spare[i].2);
            if p.from() > wanted { of.push((p.from() - wanted, off, i, p.from() - 1)); }
            // What a step nearer would call for may stay, so that a step
            // back and forth costs nothing.
            if p.from() < may_stay { too_many.push((i, may_stay)); }
        }
        // No more than there is room for once what is let go has gone. The
        // nearest picture is given room first, down to the level it wants
        // or as far as the room goes, and so on outwards.
        // Where nothing more is wanted, what is held is not added up.
        let held: usize = if of.is_empty() { 0 } else { now.iter().map(|p| p.bytes()).sum() };
        let let_go: usize = too_many.iter().map(|&(i, from)| now[i].bytes() - now[i].without(from).bytes()).sum();
        let mut room = short.room.unwrap_or(MOST_ROOM).saturating_add(let_go).saturating_sub(held);
        let mut outwards: Vec<usize> = (0..of.len()).collect();
        outwards.sort_by(|a, b| of[*a].1.total_cmp(&of[*b].1));
        let mut fits = vec![0; of.len()];
        for k in outwards {
            let (short_by, _, i, next) = of[k];
            for level in (next + 1 - short_by..=next).rev() {
                if now[i].room_for(level) > room { break; }
                room -= now[i].room_for(level);
                fits[k] += 1;
            }
        }
        // Every level there is room for, so that one look does for them all:
        // with each, how many of its picture's come before it, and how far
        // from sharp the picture is until it is here.
        let mut of: Vec<(usize, usize, f32, usize, usize)> = of.iter().zip(fits).flat_map(|(&(short_by, off, i, next), fits)| {
            (0..fits).map(move |before| (before, short_by - before, off, i, next - before))
        }).collect();
        // The most wanted last: the next level of every picture before the
        // one after it of any; of those whatever is furthest from sharp, and
        // of that the nearest.
        of.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(b.2.total_cmp(&a.2)));
        short.settled = of.is_empty();
        short.of = of.into_iter().map(|(_, _, _, picture, level)| (picture, level)).collect();
        short.from = Some((at, scale));
        drop(short);
        if !too_many.is_empty() {
            let mut now = self.held.now.lock().unwrap();
            let all = Arc::make_mut(&mut now);
            for (i, from) in too_many { all[i] = Arc::new(all[i].without(from)); }
        }
        self.held.more.notify_all();
    }
}

impl Held {
    /// Makes a copy that a picture asked for, and says how many dots that
    /// was.
    fn make(&self, (picture, copy): (usize, usize)) -> usize {
        let sizes = self.now.lock().unwrap()[picture].clone();
        sizes.make(copy)
    }

    /// Unpacks one level of one picture, if that is still the next it is
    /// short of, and says how many dots that was.
    fn unpack(&self, (picture, level): (usize, usize)) -> usize {
        let sizes = self.now.lock().unwrap()[picture].clone();
        if sizes.from() != level + 1 { return 0; }
        match self.packed[picture].unpack(&self.file, level) {
            Ok(unpacked) => {
                let dots = unpacked.dots.len();
                let more = Arc::new(sizes.with(unpacked));
                let mut now = self.now.lock().unwrap();
                // Only if nothing has been done to it meanwhile: it may have been
                // unpacked by another, or let go of because the eye has gone on.
                if Arc::ptr_eq(&now[picture], &sizes) { Arc::make_mut(&mut now)[picture] = more; }
                dots
            }
            Err(wrong) => {
                // Said to whoever listens: with nowhere to say it, it still goes on.
                let _ = writeln!(std::io::stderr(), "A picture of the place stays blurred: {wrong}.");
                self.short.lock().unwrap().spoilt.insert(picture, level);
                0
            }
        }
    }

    /// Unpacks whatever the eye is short of, as it comes to be short of
    /// it, until the place is done with.
    fn keep_unpacking(&self) {
        loop {
            let (asked, next) = {
                let mut short = self.short.lock().unwrap();
                loop {
                    if short.over { return; }
                    // A copy that was asked for first: something is being
                    // drawn without it.
                    if let Some(asked) = short.make.pop() {
                        short.making = true;
                        break (Some(asked), None);
                    }
                    if let Some(next) = short.of.pop() { break (None, Some(next)); }
                    short = self.more.wait(short).unwrap();
                }
            };
            if let Some(asked) = asked {
                self.make(asked);
                self.short.lock().unwrap().making = false;
            }
            if let Some(next) = next { self.unpack(next); }
        }
    }
}

impl Drop for Painted {
    fn drop(&mut self) {
        if let Ok(mut short) = self.held.short.lock() { short.over = true; }
        self.held.more.notify_all();
        if let Some(helper) = self.helper.take() { let _ = helper.join(); }
    }
}

fn dot(a: Vec2, b: Vec2) -> f32 { a.x * b.x + a.y * b.y }

impl Upright {
    /// The way from in front of it to behind it.
    fn back(&self) -> Vec2 {
        let along = self.b - self.a;
        Vec2::new(along.y, -along.x) * (1.0 / along.length())
    }
}

impl Plan {
    /// How each of its pictures is looked at, which says what copies of it
    /// are worth the room.
    fn seen(&self, pictures: usize) -> Vec<Seen> {
        let mut seen = vec![Seen::FarOff; pictures];
        for c in &self.cutouts { seen[c.picture..c.picture + c.ways].fill(Seen::SquareOn); }
        for u in &self.uprights {
            let how = if u.lean == 0.0 { Seen::Upright } else { Seen::Level };
            seen[u.picture] = seen[u.picture].max(how);
        }
        for l in &self.levels { seen[l.picture] = seen[l.picture].max(Seen::Level); }
        seen
    }

    /// How high the ground is that a body at `at` stands on.
    pub fn ground(&self, at: Vec2) -> f32 {
        let over = |(lo, hi, _): &&(Vec2, Vec2, f32)| at.x >= lo.x && at.x <= hi.x && at.y >= lo.y && at.y <= hi.y;
        self.grounds.iter().rev().find(over).map_or(0.0, |ground| ground.2)
    }

    /// How high the ground is under each upright side and under each level
    /// one: the highest it is under any corner of one or under its middle.
    fn under(&self) -> (Vec<f32>, Vec<f32>) {
        let highest = |spots: &[Vec2]| spots.iter().map(|at| self.ground(*at)).fold(f32::MIN, f32::max);
        let across = |l: &Level| [l.from, Vec2::new(l.to.x, l.from.y), l.to, Vec2::new(l.from.x, l.to.y), (l.from + l.to) * 0.5];
        (self.uprights.iter().map(|u| highest(&[u.a, (u.a + u.b) * 0.5, u.b])).collect(), self.levels.iter().map(|l| highest(&across(l))).collect())
    }

    /// Whether it all hangs together, given how wide and tall its pictures
    /// are: so that a place that can be read can be drawn and walked in.
    fn check(&self, pictures: &[(usize, usize)]) -> Result<(), String> {
        let sure = |fine: bool, what: &str| if fine { Ok(()) } else { Err(what.to_string()) };
        let hung = |first: usize, many: usize| {
            let all = first.checked_add(many).and_then(|end| pictures.get(first..end)).unwrap_or(&[]);
            sure(all.len() == many && many > 0, "a picture is missing")?;
            sure(all.iter().all(|size| *size == all[0]), "a thing's pictures differ in size")
        };
        let near = |numbers: &[f32]| sure(numbers.iter().all(|n| n.abs() <= FAR), "a number is out of reach");
        near(&self.air.color)?;
        sure(self.air.thick > 0.0 && self.air.thick.is_finite(), "the air is none that could be")?;
        for u in &self.uprights {
            hung(u.picture, 1)?;
            near(&[u.a.x, u.a.y, u.b.x, u.b.y, u.bottom, u.top, u.lean])?;
            sure(u.top - u.bottom > LEAST && (u.b - u.a).length() > LEAST, "an upright side has no size")?;
            sure(u.lean == 0.0 || u.lean.abs() > LEAST, "a side leans by next to nothing")?;
        }
        for l in &self.levels {
            hung(l.picture, 1)?;
            near(&[l.from.x, l.from.y, l.to.x, l.to.y, l.z])?;
            sure(l.to.x - l.from.x > LEAST && l.to.y - l.from.y > LEAST, "a level side has no size")?;
        }
        for c in &self.cutouts {
            hung(c.picture, c.ways)?;
            near(&[c.at.x, c.at.y, c.wide, c.bottom, c.top, c.reach, c.first_way, c.step])?;
            sure(c.top - c.bottom > LEAST && c.wide > LEAST, "a cut-out has no size")?;
            sure(c.ways == 1 || c.step != 0.0, "a cut-out's pictures are all from the same way")?;
        }
        for first in self.far { hung(first, 1)?; }
        for (lo, hi) in &self.boxes {
            near(&[lo.x, lo.y, hi.x, hi.y])?;
            sure(lo.x < hi.x && lo.y < hi.y, "a box has no size")?;
        }
        for (lo, hi, z) in &self.grounds {
            near(&[lo.x, lo.y, hi.x, hi.y, *z])?;
            sure(lo.x < hi.x && lo.y < hi.y, "a piece of ground has no size")?;
            // What stands or lies at 0 is drawn as standing or lying on the
            // ground: so no ground is higher.
            sure(*z <= 0.0, "a piece of ground lies higher than 0")?;
        }
        let Door { a, b, stand, facing } = &self.door;
        near(&[a.x, a.y, b.x, b.y, stand.x, stand.y, *facing])?;
        sure((*b - *a).length() > LEAST, "the door has no width")?;
        sure(self.push(*stand, GIRTH).is_none(), "whoever comes out of the door is stuck")
    }
}

/// Does the same to every one of some things, on `hands` threads.
fn in_parallel<T: Send, U: Send>(hands: usize, all: Vec<T>, each: impl Fn(T) -> U + Sync) -> Vec<U> {
    let mut done: Vec<Option<U>> = all.iter().map(|_| None).collect();
    let todo = std::sync::Mutex::new(all.into_iter().zip(&mut done));
    let work = || loop {
        let next = todo.lock().unwrap().next();
        let Some((thing, place)) = next else { break };
        *place = Some(each(thing));
    };
    std::thread::scope(|s| {
        for _ in 1..hands { s.spawn(work); }
        work();
    });
    done.into_iter().map(|d| d.unwrap()).collect()
}

/// How many threads to share work out over.
fn hands() -> usize { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::body::PlayerBody;

    const RED: [u8; 4] = [200, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 200, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 200, 255];
    const GREY: [u8; 4] = [90, 90, 90, 255];
    const GOLD: [u8; 4] = [180, 150, 0, 255];
    const SKY: [u8; 4] = [10, 20, 60, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    fn at(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

    /// A yard six metres square, with a wall on each side, a post, a crate,
    /// and a door in the wall at y = 6.
    pub fn yard() -> Plan {
        let wall = |a, b, picture| Upright { a, b, bottom: 0.0, top: 3.0, lean: 0.0, both_ways: false, picture };
        Plan {
            air: Air { color: [0.0; 3], thick: 1.0e6 },
            uprights: vec![
                wall(at(6.0, 0.0), at(6.0, 6.0), 0),
                wall(at(6.0, 6.0), at(0.0, 6.0), 1),
                wall(at(0.0, 6.0), at(0.0, 0.0), 2),
                wall(at(0.0, 0.0), at(6.0, 0.0), 3),
            ],
            levels: vec![Level { from: at(0.0, 0.0), to: at(6.0, 6.0), z: 0.0, underside: false, picture: 4 }],
            cutouts: vec![Cutout {
                at: at(2.0, 4.5), wide: 0.5, bottom: 0.0, top: 1.5, reach: 0.0,
                picture: 5, ways: 4, first_way: 0.0, step: std::f32::consts::FRAC_PI_2,
            }],
            far: [9; 4],
            boxes: vec![
                (at(-1.0, -1.0), at(7.0, 0.0)), (at(-1.0, 6.0), at(7.0, 7.0)),
                (at(-1.0, -1.0), at(0.0, 7.0)), (at(6.0, -1.0), at(7.0, 7.0)),
                (at(4.3, 4.2), at(5.0, 4.8)), (at(1.8, 4.3), at(2.2, 4.7)),
            ],
            grounds: vec![],
            door: Door { a: at(3.5, 6.0), b: at(2.5, 6.0), stand: at(3.0, 5.2), facing: -std::f32::consts::FRAC_PI_2 },
        }
    }

    /// The +x wall is red on its left half and blue on its right, the +y
    /// one is green, and the others are grey, as is the floor but for its
    /// corner at x = 6, y = 0. The post is another color each way round.
    pub fn pictures() -> Vec<Picture> {
        let mut floor = Picture::plain(6, 6, GREY);
        floor.dots[5] = GOLD; // y = 0 to 1 is its first column, and x = 5 to 6 the last of its rows
        let halves = Picture { wide: 8, tall: 1, dots: [[RED; 4], [BLUE; 4]].concat() };
        vec![
            halves, Picture::plain(4, 4, GREEN), Picture::plain(4, 4, GREY), Picture::plain(4, 4, GREY),
            floor,
            Picture::plain(2, 2, RED), Picture::plain(2, 2, GREEN), Picture::plain(2, 2, BLUE), Picture::plain(2, 2, GREY),
            Picture::plain(8, 8, SKY),
        ]
    }

    pub fn painted_yard() -> Painted { Painted::new(yard(), pictures()).unwrap() }

    const W: usize = 160;
    const H: usize = 100;

    /// What is seen of a place, once every copy that drawing it asks for is
    /// there.
    fn seen(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> {
        let view = View { at: from, height: EYE, angle, fov_tan: 0.577, horizon: H as f32 * 0.5 };
        loop {
            let mut pixels = vec![0xff00ff; W * H];
            place.draw(&view, W, &mut pixels);
            if !place.make_what_was_asked_for() { return pixels; }
        }
    }

    fn color(dot: [u8; 4]) -> u32 { u32::from_be_bytes([0, dot[0], dot[1], dot[2]]) }

    const EAST: f32 = 0.0;
    const SOUTH: f32 = std::f32::consts::FRAC_PI_2;
    const WEST: f32 = std::f32::consts::PI;
    const NORTH: f32 = -std::f32::consts::FRAC_PI_2;

    #[test]
    fn each_wall_is_where_it_should_be_and_the_right_way_round() {
        let yard = painted_yard();
        let level = H / 2 * W;
        let east = seen(&yard, at(3.0, 3.0), EAST);
        assert_eq!((east[level + 40], east[level + 120]), (color(RED), color(BLUE)), "looking east, y runs to the right");
        assert_eq!(seen(&yard, at(3.0, 3.0), SOUTH)[level + 80], color(GREEN));
        assert_eq!(seen(&yard, at(3.0, 3.0), WEST)[level + 80], color(GREY));
        assert_eq!(seen(&yard, at(3.0, 3.0), NORTH)[level + 80], color(GREY));
    }

    #[test]
    fn a_step_or_a_turn_to_the_right_brings_what_is_on_the_right_ahead() {
        let yard = painted_yard();
        let ahead = |body: &PlayerBody| seen(&yard, body.pos, body.angle)[H / 2 * W + 80];
        let mut body = PlayerBody::new(at(3.0, 3.0), EAST);
        body.walk(&yard, 0.0, 0.5, GIRTH, 1.0);
        assert_eq!(ahead(&body), color(BLUE));
        body.walk(&yard, 0.0, -1.0, GIRTH, 1.0);
        assert_eq!(ahead(&body), color(RED));
        body.turn(0.6);
        assert_eq!(ahead(&body), color(BLUE));
    }

    #[test]
    fn a_wall_is_as_tall_as_it_is_far() {
        // Five metres off, a metre is this many dots: the wall's top is
        // 1.4 of them over the horizon, and its foot 1.6 under it.
        let metre = W as f32 * 0.5 / 0.577 / 5.0;
        let from = seen(&painted_yard(), at(3.5, 1.0), SOUTH);
        let green = |y: usize| from[y * W + 80] == color(GREEN);
        let (top, foot) = ((0..H).find(|&y| green(y)).unwrap(), (0..H).rfind(|&y| green(y)).unwrap());
        assert!((top as f32 - (50.0 - 1.4 * metre)).abs() <= 1.0, "top at {top}");
        assert!((foot as f32 + 1.0 - (50.0 + 1.6 * metre)).abs() <= 1.0, "foot at {foot}");
        assert_eq!(from[80], color(SKY), "and over it is the sky");
    }

    #[test]
    fn the_floor_lies_the_right_way_round() {
        // From x = 1, y = 5, the corner at x = 6, y = 0 is straight ahead.
        let gold = |angle: f32| seen(&painted_yard(), at(1.0, 5.0), angle).iter().filter(|&&p| p == color(GOLD)).count();
        assert!(gold(-SOUTH * 0.5) > 20, "only {} dots of it", gold(-SOUTH * 0.5));
        assert_eq!((gold(SOUTH * 0.5), gold(WEST)), (0, 0), "and it is nowhere else");
    }

    #[test]
    fn a_cut_out_shows_whichever_way_round_it_is_looked_at() {
        let yard = painted_yard();
        let post = at(2.0, 4.5);
        for (way, dot) in [(EAST, RED), (SOUTH, GREEN), (WEST, BLUE), (NORTH, GREY)] {
            // From that way, a metre off, looking back at it.
            let from = seen(&yard, post + Vec2::from_angle(way), way + WEST);
            assert_eq!(from[(H / 2 + 20) * W + 80], color(dot), "from {way}");
        }
    }

    #[test]
    fn one_picture_of_a_cut_out_goes_over_into_the_next() {
        // Part of the way round from where it is red to where it is green.
        let yard = painted_yard();
        let post = at(2.0, 4.5);
        let from = |part: f32| {
            let way = part * SOUTH;
            seen(&yard, post + Vec2::from_angle(way), way + WEST)[(H / 2 + 20) * W + 80]
        };
        assert_eq!((from(0.3), from(0.7)), (color(RED), color(GREEN)), "one or the other, most of the way");
        let [_, red, green, blue] = from(0.425).to_be_bytes();
        assert!((95..=105).contains(&red) && (95..=105).contains(&green), "half of each between them: {red} and {green}");
        assert_eq!(blue, 0, "and nothing of the wall behind, where both are solid");
    }

    #[test]
    fn what_lies_on_a_mat_is_not_under_it() {
        // Something low and wide, turned a little away from the eye, so that
        // one end of its picture is nearer than its middle. The mat goes on
        // behind it.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let how_much_shows = |mat: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(2.0, 5.0), wide: 2.0, top: 0.3, first_way: -1.92, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, PINK));
            if mat {
                plan.levels.push(Level { from: at(0.5, 3.0), to: at(3.5, 6.0), z: 0.0, underside: false, picture: pictures.len() });
                let mut woven = Picture::plain(4, 4, GOLD);
                woven.dots[0] = CLEAR;
                pictures.push(woven);
            }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(2.0, 0.3), SOUTH);
            from.iter().filter(|&&p| p == color(PINK)).count()
        };
        assert!(how_much_shows(false) > 300, "it is in sight");
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn a_cut_out_fades_away_as_the_eye_comes_to_its_middle() {
        let mut plan = yard();
        plan.cutouts[0].wide = 3.0;
        let yard = Painted::new(plan, pictures()).unwrap();
        // It is grey from this side, and the wall behind it has no red.
        let red = |near: f32| seen(&yard, at(2.0, 4.5 - near), SOUTH)[(H / 2 + 25) * W + 80] >> 16 & 255;
        assert_eq!((red(1.6), red(0.7)), (90, 0), "all there from outside it, and gone inside");
        assert!((30..60).contains(&red(1.1)), "half there in between: {}", red(1.1));
    }

    #[test]
    fn whatever_is_nearer_hides_what_is_behind_it() {
        let yard = painted_yard();
        // The post's top is a little below the eye.
        let low = (H / 2 + 20) * W + 80;
        assert_eq!(seen(&yard, at(2.0, 3.0), SOUTH)[low], color(GREY), "the post, in front of the wall");
        assert_eq!(seen(&yard, at(2.0, 5.2), SOUTH)[low], color(GREEN), "the wall, with the post behind");
    }

    #[test]
    fn a_wall_does_not_cut_off_a_cut_out_that_stands_beside_it() {
        // Its picture is turned a little away from the eye, so its edge by
        // the wall is nearer than the wall there, though its middle is not.
        let how_much_shows = |wall: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 0.76, first_way: 0.7, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            if !wall { plan.uprights.remove(1); }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 5.3), EAST);
            from.iter().filter(|&&p| p == color(GOLD)).count()
        };
        assert!(how_much_shows(false) > 500);
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn nor_does_a_wall_with_a_hole_in_it() {
        // The same, with a dot of the wall's picture clear, far off.
        let how_much_shows = |wall: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 0.76, first_way: 0.7, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            pictures[1] = Picture::plain(64, 64, GREEN);
            pictures[1].dots[63 * 64] = CLEAR;
            if !wall { plan.uprights.remove(1); }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 5.3), EAST);
            from.iter().filter(|&&p| p == color(GOLD)).count()
        };
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn what_stands_against_a_wall_is_whole_whichever_way_the_eye_is_turned() {
        // Something wide and close to the wall, as a glow is: the far end of
        // its picture is behind the wall, though the thing itself is not.
        let towards_it = 0.656;
        for with_a_hole in [false, true] {
            for turned in [-0.3, 0.0, 0.3] {
                let how_much_shows = |wall: bool| {
                    let (mut plan, mut pictures) = (yard(), pictures());
                    plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 1.6, first_way: -2.31, ..plan.cutouts[0].clone() };
                    pictures[5..9].fill(Picture::plain(2, 2, GOLD));
                    pictures[1] = Picture::plain(64, 64, GREEN);
                    if with_a_hole { pictures[1].dots[63 * 64] = CLEAR; }
                    if !wall { plan.uprights.remove(1); }
                    let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 3.0), towards_it + turned);
                    from.iter().filter(|&&p| p == color(GOLD)).count()
                };
                assert!(how_much_shows(false) > 300, "it is in sight, turned {turned}");
                assert_eq!(how_much_shows(true), how_much_shows(false), "turned {turned}, a hole in the wall: {with_a_hole}");
            }
        }
    }

    #[test]
    fn which_of_two_things_is_in_front_does_not_change_as_the_eye_turns() {
        // Two that each face the eye, one a little nearer and to the right
        // of the other, and overlapping straight to the east.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let (mut plan, mut pictures) = (yard(), pictures());
        let facing = |at, picture| Cutout { at, wide: 1.2, ways: 1, picture, ..plan.cutouts[0].clone() };
        plan.cutouts = vec![facing(at(4.584, 2.643), 5), facing(at(4.485, 3.349), pictures.len())];
        pictures.push(Picture::plain(2, 2, PINK));
        let yard = Painted::new(plan, pictures).unwrap();
        for turned in [-0.4f32, 0.0, 0.4] {
            let east = (W as f32 * 0.5 - turned.tan() * W as f32 * 0.5 / 0.577) as usize;
            assert_eq!(seen(&yard, at(0.5, 3.0), EAST + turned)[(H / 2 + 20) * W + east], color(PINK), "turned {turned}");
        }
    }

    #[test]
    fn a_box_hides_what_stands_past_the_end_of_it() {
        // Before the line its front lies on, but beyond where that ends, as
        // a sack beside a box is.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let how_much_of_the_box_shows = |sack: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 4.2), wide: 0.8, first_way: -3.08, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            if !sack { plan.cutouts.clear(); }
            plan.uprights.push(Upright { a: at(3.9, 4.5), b: at(3.3, 4.5), top: 1.5, picture: pictures.len(), ..plan.uprights[1].clone() });
            pictures.push(Picture::plain(2, 2, PINK));
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 4.0), EAST);
            from.iter().filter(|&&p| p == color(PINK)).count()
        };
        assert!(how_much_of_the_box_shows(false) > 100, "it is in sight");
        assert_eq!(how_much_of_the_box_shows(true), how_much_of_the_box_shows(false));
    }

    #[test]
    fn what_is_behind_a_wall_does_not_show_below_its_foot() {
        // Behind the wall lies a slab, sunk into the ground as doorsteps are.
        let slab = |hole: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts.clear();
            pictures[1] = Picture::plain(64, 64, GREEN);
            if hole { pictures[1].dots[63 * 64] = CLEAR; }
            plan.uprights.push(Upright {
                a: at(6.0, 6.1), b: at(0.0, 6.1), bottom: -0.16, top: 0.0, lean: 0.0, both_ways: true, picture: pictures.len(),
            });
            pictures.push(Picture { wide: 1, tall: 4, dots: vec![RED, RED, RED, [200, 0, 0, 254]] });
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 1.0), SOUTH);
            from.iter().filter(|&&p| p >> 16 > 150 && p & 0xffff == 0).count()
        };
        assert_eq!((slab(false), slab(true)), (0, 0));
    }

    #[test]
    fn what_shows_below_the_foot_of_a_wall_with_holes_goes_by_the_copy_it_is_drawn_from() {
        // The green wall has a slit just over its foot, which is solid: from
        // across the yard the two are one row of the copy it is drawn from.
        // Behind it lies the slab again.
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.cutouts.clear();
        let mut wall = Picture::plain(512, 512, GREEN);
        for x in 0..512 { wall.dots[x * 512 + 510] = CLEAR; }
        pictures[1] = wall;
        plan.uprights.push(Upright {
            a: at(6.0, 6.1), b: at(0.0, 6.1), bottom: -0.16, top: 0.0, lean: 0.0, both_ways: true, picture: pictures.len(),
        });
        pictures.push(Picture { wide: 1, tall: 4, dots: vec![RED, RED, RED, [200, 0, 0, 254]] });
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        for from in [at(3.0, 1.0), at(3.0, 3.5), at(3.0, 5.4)] {
            kept.settle(from, W as f32 * 0.5 / 0.577);
            assert!(seen(&kept, from, SOUTH) == seen(&whole, from, SOUTH), "from {from:?}: whether it was read from a file or not");
        }
        let red = |from| seen(&whole, from, SOUTH).iter().filter(|&&p| p >> 16 > 150 && p & 0xffff == 0).count();
        assert_eq!(red(at(3.0, 5.4)), 0, "from near by, where the foot is drawn solid, nothing shows below it");
    }

    /// The yard with one more side in it, two metres east of its middle and
    /// a metre tall.
    fn yard_with(lean: f32, picture: Picture) -> Painted {
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.uprights.push(Upright {
            a: at(5.0, 1.0), b: at(5.0, 5.0), bottom: 0.0, top: 1.0, lean, both_ways: false, picture: pictures.len(),
        });
        pictures.push(picture);
        Painted::new(plan, pictures).unwrap()
    }

    #[test]
    fn what_is_behind_shows_through_the_holes_in_a_fence() {
        let halves = Picture { wide: 8, tall: 1, dots: [[GOLD; 4], [CLEAR; 4]].concat() };
        let from = seen(&yard_with(0.0, halves), at(3.0, 3.0), EAST);
        let low = (H / 2 + 45) * W;
        assert_eq!((from[low + 40], from[low + 120]), (color(GOLD), color(BLUE)));
    }

    #[test]
    fn a_fence_is_as_tall_as_a_wall_in_its_place() {
        // The one hole is at its far end, out of sight; where it is looked
        // at, it is as solid as the wall.
        let mut holed = Picture::plain(8, 8, GOLD);
        holed.dots[0] = CLEAR;
        let wall = seen(&yard_with(0.0, Picture::plain(8, 8, GOLD)), at(3.0, 3.0), EAST);
        let fence = seen(&yard_with(0.0, holed), at(3.0, 3.0), EAST);
        let rows = |from: &[u32]| (0..H).filter(|y| from[y * W + 100] == color(GOLD)).collect::<Vec<_>>();
        assert!(rows(&wall).len() > 5, "its top is in sight");
        assert_eq!(rows(&fence), rows(&wall));
    }

    #[test]
    fn a_light_over_something_bright_is_white_and_no_other_color() {
        // All but clear, and far brighter than that: a glow in the air.
        let glow = |dot| seen(&yard_with(0.0, Picture::plain(4, 4, dot)), at(3.0, 3.0), EAST)[(H / 2 + 45) * W + 40];
        assert_eq!(glow([255, 255, 255, 10]), 0xffffff);
        assert_eq!(glow([255, 0, 0, 10]), 0xff0000, "red over red is red");
        assert_eq!(glow([0, 90, 0, 10]), 0xc05a00, "and there is room for this one");
    }

    #[test]
    fn a_slope_goes_up_as_it_goes_back() {
        // Its foot is two metres off, and its top half a metre further back.
        let metre = W as f32 * 0.5 / 0.577;
        let slope = yard_with(0.5, Picture::plain(4, 4, GOLD));
        let from = seen(&slope, at(3.0, 3.0), EAST);
        let gold = |y: usize| from[y * W + 80] == color(GOLD);
        let (top, foot) = ((0..H).find(|&y| gold(y)).unwrap(), (0..H).rfind(|&y| gold(y)));
        assert!((top as f32 - (50.0 + (EYE - 1.0) * metre / 2.5)).abs() <= 1.0, "top at {top}");
        assert_eq!(foot, Some(H - 1), "its foot is below the screen");
        assert!(from.iter().filter(|&&p| p == color(GOLD)).count() > W * H / 8);
        assert!(!seen(&slope, at(5.9, 3.0), WEST).contains(&color(GOLD)), "nothing of it shows from behind");
    }

    #[test]
    fn a_wall_that_hardly_leans_looks_like_one_that_does_not() {
        let numbered = |i: usize| [(i * 37 % 200) as u8, (i * 59 % 200) as u8, (i * 83 % 200) as u8, 255];
        let picture = Picture { wide: 12, tall: 5, dots: (0..60).map(numbered).collect() };
        for (from, angle) in [(at(3.0, 3.0), 0.0), (at(2.0, 4.4), -0.5), (at(4.0, 1.0), 1.1)] {
            let looks = [0.0, 0.002, -0.002].map(|lean| seen(&yard_with(lean, picture.clone()), from, angle));
            for other in &looks[1..] {
                let far_apart = |(a, b): &(&u32, &u32)| (0..3).any(|k| (*a >> (8 * k) & 255).abs_diff(*b >> (8 * k) & 255) > 24);
                let off = looks[0].iter().zip(other).filter(far_apart).count();
                assert!(off < W * H / 50, "{off} dots differ from {from:?}");
            }
        }
    }

    #[test]
    fn a_wall_in_two_parts_has_no_gap_between_them() {
        let mut plan = yard();
        let join = at(6.0, 2.3);
        let whole = plan.uprights[0].clone();
        plan.uprights[0].b = join;
        plan.uprights.push(Upright { a: join, ..whole });
        let mut pictures = pictures();
        pictures[0] = Picture::plain(4, 4, RED);
        let yard = Painted::new(plan, pictures).unwrap();
        // The middle of the screen is between two columns: turned by half of one, the 81st looks straight at the join.
        let half_a_column = (0.577 / W as f32).atan();
        for i in 0..400 {
            let from = at(0.4 + 0.013 * i as f32, 0.5 + 0.011 * i as f32);
            let to = join - from;
            let level = &seen(&yard, from, to.y.atan2(to.x) - half_a_column)[H / 2 * W..][..W];
            assert!(!level.contains(&color(SKY)), "the sky shows through it from {from:?}");
        }
    }

    #[test]
    fn the_floor_does_not_cut_off_the_feet_of_what_stands_on_it() {
        // The post's picture goes on below its middle's foot, as a round
        // thing's does where it bulges towards the eye.
        let mut plan = yard();
        plan.cutouts[0].bottom = -0.2;
        let yard = Painted::new(plan, pictures()).unwrap();
        let away = 5.1;
        let from = seen(&yard, at(2.0 - away, 4.5), EAST);
        let below = (50.0 + (EYE + 0.15) * W as f32 * 0.5 / 0.577 / away) as usize * W;
        assert_eq!((from[below + 80], from[below + 60]), (color(BLUE), color(GREY)));
    }

    #[test]
    fn a_wall_hides_a_cut_out_behind_it() {
        let mut plan = yard();
        plan.cutouts[0].at = at(3.0, 6.5);
        let yard = Painted::new(plan, pictures()).unwrap();
        // From near by the wall fills the screen up to its top, and from further off it does not.
        for y in [4.0, 1.0] {
            assert_eq!(seen(&yard, at(3.0, y), SOUTH)[(H / 2 + 10) * W + 80], color(GREEN), "from y = {y}");
        }
    }

    #[test]
    fn a_low_wall_hides_the_floor_behind_it() {
        let from = seen(&yard_with(0.0, Picture::plain(4, 4, GOLD)), at(1.0, 3.0), EAST);
        assert_eq!(from[97 * W + 80], color(GOLD));
    }

    #[test]
    fn of_two_panes_the_nearer_lies_over_the_further() {
        let (mut plan, mut pictures) = (yard(), pictures());
        for (x, picture) in [(5.0, 10), (5.5, 11)] {
            plan.uprights.push(Upright { a: at(x, 1.0), b: at(x, 5.0), top: 1.0, picture, ..plan.uprights[0].clone() });
        }
        pictures.extend([[100, 0, 0, 128], [0, 0, 100, 128]].map(|glass| Picture::plain(4, 4, glass)));
        let both = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST)[95 * W + 40];
        assert_eq!(both, 0x960032, "half of it the red pane, and a quarter each the blue one and the red wall");
    }

    #[test]
    fn a_side_that_can_be_seen_from_both_ways_is_there_from_behind() {
        for both_ways in [false, true] {
            let mut plan = yard();
            plan.uprights[0].both_ways = both_ways;
            let from = seen(&Painted::new(plan, pictures()).unwrap(), at(8.0, 3.0), WEST);
            assert_eq!(from.contains(&color(BLUE)), both_ways);
        }
    }

    #[test]
    fn a_shelf_has_a_top_and_an_underside_and_hides_what_is_behind_it() {
        let shelf_at = |z: f32| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0].at = at(5.5, 3.0); // the post, behind it
            let side = |underside, picture| Level { from: at(4.0, 2.0), to: at(5.0, 4.0), z, underside, picture };
            plan.levels.extend([side(false, 10), side(true, 11)]);
            pictures.extend([Picture::plain(2, 2, GOLD), Picture::plain(2, 2, GREEN)]);
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST);
            move |y: usize| from[y * W + 80]
        };
        let (low, high) = (shelf_at(1.2), shelf_at(2.0));
        assert_eq!((low(65), low(90)), (color(BLUE), color(GOLD)), "the post, and the top of the shelf before it");
        assert_eq!((high(10), high(90)), (color(GREEN), color(BLUE)), "the shelf's underside, and the post below it");
    }

    #[test]
    fn a_beam_overhead_does_not_cut_off_what_is_under_it() {
        let mut yard = yard_with(0.0, Picture::plain(4, 4, GOLD));
        (yard.plan.uprights[4].bottom, yard.plan.uprights[4].top) = (2.0, 3.0);
        let from = seen(&yard, at(3.0, 3.0), EAST);
        assert_eq!((from[10 * W + 40], from[40 * W + 40]), (color(GOLD), color(RED)));
    }

    #[test]
    fn a_cut_out_with_one_picture_turns_to_face_the_eye() {
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.cutouts[0].ways = 1;
        pictures[5] = Picture::plain(2, 2, PINK);
        let yard = Painted::new(plan, pictures).unwrap();
        for way in [EAST, SOUTH, WEST, NORTH, 0.7] {
            let from = seen(&yard, at(2.0, 4.5) + Vec2::from_angle(way), way + WEST);
            let wide = from[(H / 2 + 20) * W..][..W].iter().filter(|&&p| p == color(PINK)).count();
            assert!((68..=70).contains(&wide), "half a metre of it, a metre off, is {wide} dots wide from {way}");
        }
    }

    #[test]
    fn the_pictures_of_a_cut_out_stand_its_reach_in_front_of_its_middle() {
        let wide = |reach: f32| {
            let mut plan = yard();
            plan.cutouts[0].reach = reach;
            let from = seen(&Painted::new(plan, pictures()).unwrap(), at(2.0, 3.0), SOUTH);
            from[(H / 2 + 20) * W..][..W].iter().filter(|&&p| p == color(GREY)).count()
        };
        assert_eq!((wide(0.0), wide(0.5)), (46, 70), "half a metre wide, a metre and a half off and a metre off");
    }

    #[test]
    fn a_post_on_a_slope_hides_what_is_behind_it_and_no_more() {
        // The slope goes up from x = 3 to x = 5, a metre to the metre.
        let post_at = |x: f32| {
            let mut yard = yard_with(2.0, Picture::plain(4, 4, GOLD));
            let slope = &mut yard.plan.uprights[4];
            (slope.a.x, slope.b.x, slope.bottom, slope.top) = (3.0, 3.0, 0.4, 2.4);
            (yard.plan.cutouts[0].at, yard.plan.cutouts[0].top) = (at(x, 3.0), 2.6);
            let from = seen(&yard, at(0.5, 3.0), EAST);
            move |y: usize| from[y * W + 80]
        };
        let (near, far) = (post_at(3.5), post_at(4.5));
        assert_eq!((near(63), near(92)), (color(BLUE), color(GOLD)), "the post, and the slope before its foot");
        assert_eq!((far(29), far(53)), (color(BLUE), color(GOLD)), "and the same further up");
    }

    #[test]
    fn a_fine_pattern_far_off_is_neither_one_color_nor_the_other() {
        let fine = Picture { wide: 512, tall: 512, dots: (0..512 * 512).map(|i| [((i / 512 + i) % 2 * 200) as u8; 3]).map(|[r, g, b]| [r, g, b, 255]).collect() };
        let mut pictures = pictures();
        (pictures[1], pictures[4]) = (fine.clone(), fine);
        let from = seen(&Painted::new(yard(), pictures).unwrap(), at(3.0, 1.0), SOUTH);
        for (row, what) in [(40, "the wall"), (95, "the floor")] {
            assert!(from[row * W + 60..][..40].iter().all(|p| *p == 0x646464), "{what}");
        }
    }

    #[test]
    fn what_is_far_off_lies_each_its_own_way() {
        let mut plan = yard();
        plan.uprights.clear();
        plan.far = [0, 1, 9, 2];
        let yard = Painted::new(plan, pictures()).unwrap();
        let sky = |angle: f32| { let from = seen(&yard, at(3.0, 3.0), angle); (from[20 * W + 40], from[20 * W + 120]) };
        assert_eq!(sky(EAST), (color(RED), color(BLUE)), "y runs to the right");
        assert_eq!(sky(SOUTH), (color(GREEN), color(GREEN)));
        assert_eq!(sky(WEST), (color(SKY), color(SKY)));
        assert_eq!(sky(NORTH), (color(GREY), color(GREY)));
    }

    #[test]
    fn the_air_takes_over_with_distance() {
        let mut plan = yard();
        plan.air = Air { color: [250.0, 0.0, 0.0], thick: 5.0 };
        let from = seen(&Painted::new(plan, pictures()).unwrap(), at(3.0, 1.0), SOUTH);
        let red = |y: usize| from[y * W + 80] >> 16;
        // The wall is as far off as the air is thick, and has no red of its own. The floor is grey.
        assert!((157..=159).contains(&red(50)), "about two thirds of 250, not {}", red(50));
        assert!((180..=192).contains(&red(97)), "and more on the floor, not {}", red(97));
    }

    #[test]
    fn every_dot_is_drawn_from_anywhere_looking_any_way() {
        let yard = painted_yard();
        let mut from = vec![at(3.0, 3.0), at(0.3, 0.3), at(5.7, 5.7), at(2.0, 4.5), at(6.0, 6.0), at(-4.0, 9.0)];
        from.extend((0..12).map(|i| at(0.5 * i as f32, 3.0)));
        for from in from {
            for i in 0..16 {
                let all = seen(&yard, from, i as f32 * SOUTH * 0.25);
                assert!(!all.contains(&0xff00ff), "a dot left out from {from:?}, way {i}");
            }
        }
    }

    #[test]
    fn a_side_too_small_to_make_out_is_left_out() {
        // A fraction of a row tall and with only its foot filled: rounding
        // would have its first row come after its last.
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.uprights = vec![Upright {
            a: at(3344.0, -8192.0), b: at(3344.0, 8192.0), bottom: -396.0, top: -395.998, lean: 0.0, both_ways: true, picture: pictures.len(),
        }];
        pictures.push(Picture { wide: 1, tall: 8192, dots: [vec![CLEAR; 8064], vec![GOLD; 128]].concat() });
        let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST);
        assert!(!from.contains(&color(GOLD)));
    }

    /// The yard with a fine pattern on its walls, its floor and its post.
    fn fine_yard() -> (Plan, Vec<Picture>) {
        let fine = |seed: usize| Picture {
            wide: 512, tall: 512,
            dots: (0..512 * 512).map(|i| [(i * 7 + seed) as u8, (i / 512 * 5 + seed) as u8, (i * 13 % 251) as u8, 255]).collect(),
        };
        let mut pictures = pictures();
        for (i, p) in pictures.iter_mut().enumerate().take(9) { *p = fine(40 * i); }
        (yard(), pictures)
    }

    /// The same place with nobody to unpack its pictures behind its back, as
    /// where there is only the one thread.
    pub fn alone(mut place: Painted) -> Painted {
        place.held.short.lock().unwrap().over = true;
        place.held.more.notify_all();
        if let Some(helper) = place.helper.take() { helper.join().unwrap(); }
        place.held.short.lock().unwrap().over = false;
        place
    }

    #[test]
    fn a_place_from_a_file_looks_the_same_as_soon_as_what_the_eye_needs_is_unpacked() {
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        let sharp = W as f32 * 0.5 / 0.577;
        let mut held = vec![];
        // Near one wall, near the one across from it, and about the place.
        let spots = [
            (at(0.6, 3.0), EAST), (at(0.6, 3.0), WEST), (at(5.4, 3.0), WEST), (at(3.0, 0.5), SOUTH), (at(3.0, 5.5), 0.7),
            (at(2.1, 3.3), SOUTH), (at(1.0, 1.0), 0.8), (at(5.0, 1.2), 2.5), (at(0.6, 3.0), 0.3),
        ];
        for (from, angle) in spots {
            kept.settle(from, sharp);
            assert!(seen(&kept, from, angle) == seen(&whole, from, angle), "from {from:?}, looking {angle}");
            held.push(kept.bytes());
        }
        assert!(held.iter().all(|b| *b * 10 < whole.bytes() * 7), "never all of it: {held:?} of {}", whole.bytes());
    }

    #[test]
    fn a_side_that_leans_looks_the_same_too_once_it_is_unpacked() {
        let (mut plan, mut pictures) = fine_yard();
        // A slope near the wall at x = 6: half a metre back for a metre up.
        plan.uprights.push(Upright { a: at(5.0, 1.0), b: at(5.0, 2.5), bottom: 0.0, top: 1.0, lean: 0.5, both_ways: false, picture: pictures.len() });
        pictures.push(Picture { wide: 512, tall: 256, dots: (0..512 * 256).map(|i| [(i * 7) as u8, (i / 256 * 5) as u8, (i * 13 % 251) as u8, 255]).collect() });
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        // From before it and from past either end, looking along it.
        for (from, angle) in [(at(4.2, 0.7), 0.25 * SOUTH), (at(4.2, 2.8), -0.25 * SOUTH), (at(4.8, 3.1), -0.5 * SOUTH), (at(4.8, 0.4), 0.5 * SOUTH), (at(3.0, 1.75), EAST)] {
            kept.settle(from, W as f32 * 0.5 / 0.577);
            assert!(seen(&kept, from, angle) == seen(&whole, from, angle), "from {from:?}, looking {angle}");
        }
    }

    #[test]
    fn a_wall_is_unpacked_when_the_eye_comes_up_to_it_and_let_go_of_when_it_goes() {
        // The wall at x = 6 has the first picture: here a finer one yet.
        let (plan, mut pictures) = fine_yard();
        pictures[0] = Picture { wide: 1024, tall: 1024, dots: (0..1024 * 1024).map(|i| [i as u8, (i / 1024) as u8, 0, 255]).collect() };
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        let sharp = W as f32 * 0.5 / 0.577;
        let (first_level, held) = (|| kept.pictures()[0].from(), || kept.pictures()[0].bytes());
        assert!(first_level() > 2, "only a small copy of it to begin with");
        kept.settle(at(5.4, 3.0), sharp);
        let all = held();
        assert_eq!(first_level(), 0, "all of it from near by");
        kept.settle(at(0.6, 3.0), sharp);
        assert_eq!(first_level(), 2, "a sixteenth of it will do from across the yard");
        assert!(held() * 12 < all, "{} of {all} bytes", held());
        kept.settle(at(1.6, 3.0), sharp);
        assert_eq!(first_level(), 2, "and from a step nearer");
        kept.settle(at(3.4, 3.0), sharp);
        assert_eq!(first_level(), 1, "but not from half way");
        kept.settle(at(2.9, 3.0), sharp);
        assert_eq!(first_level(), 1, "which stays for a step back");
    }

    #[test]
    fn where_there_is_little_room_no_more_is_unpacked_than_a_coarser_screen_needs() {
        let (plan, pictures) = fine_yard();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        let sharp = W as f32 * 0.5 / 0.577;
        kept.settle(at(3.0, 3.0), sharp);
        let all = kept.bytes();
        kept.no_sharper_than(sharp * 0.25);
        kept.settle(at(3.0, 3.0), sharp);
        assert!(kept.bytes() * 2 < all, "{} of {all} bytes", kept.bytes());
        assert!(!seen(&kept, at(3.0, 3.0), EAST).contains(&0xff00ff), "and it is all there, if soft");
    }

    #[test]
    fn a_screen_told_to_be_no_sharper_holds_what_a_coarser_screen_would() {
        let (plan, pictures) = fine_yard();
        let file = write(&plan, &pictures).unwrap();
        let sharp = W as f32 * 0.5 / 0.577;
        let levels = |place: &Painted| place.pictures().iter().map(|p| p.from()).collect::<Vec<_>>();
        for spot in [at(3.0, 3.0), at(1.0, 1.0)] {
            // A screen a quarter as sharp, and the sharp one told to unpack
            // no more than that one needs: of the floor under the eye too.
            let coarse = read(file.clone()).unwrap();
            coarse.settle(spot, sharp * 0.25);
            let told = read(file.clone()).unwrap();
            told.no_sharper_than(sharp * 0.25);
            told.settle(spot, sharp);
            assert_eq!(levels(&told), levels(&coarse), "from {spot:?}");
        }
    }

    #[test]
    fn no_more_is_unpacked_than_there_is_room_for_and_what_is_nearest_comes_first() {
        let (plan, pictures) = fine_yard();
        let sharp = W as f32 * 0.5 / 0.577;
        // Up against the wall at x = 6, which has the first picture. With
        // nobody unpacking behind its back, the room is counted to the byte.
        let near = at(5.4, 3.0);
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        kept.settle(near, sharp);
        let all = kept.bytes();
        // The same with room for half of that.
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        kept.no_more_room_than(all / 2);
        kept.settle(near, sharp);
        assert!(kept.bytes() <= all / 2 && kept.bytes() * 4 > all, "{} bytes of {all}", kept.bytes());
        let first_level = |picture: usize| kept.pictures()[picture].from();
        assert_eq!(first_level(0), 0, "the wall the eye is up against is all there");
        assert!(first_level(2) > 1, "and the one across the yard is left soft");
        assert!(!seen(&kept, near, EAST).contains(&0xff00ff), "but there");
        // With room again, the rest follows.
        kept.no_more_room_than(usize::MAX);
        kept.settle(near, sharp);
        assert_eq!(kept.bytes(), all);
    }

    #[test]
    fn what_is_not_unpacked_yet_is_drawn_from_a_smaller_copy() {
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        let (from, angle) = (at(1.0, 3.0), EAST);
        let blurred = seen(&kept, from, angle);
        assert!(!blurred.contains(&0xff00ff), "something of everything is there at once");
        assert!(blurred != seen(&whole, from, angle) && seen(&kept, from, angle) == blurred, "and no more, while nobody unpacks any");
        // With only the one thread, a little is unpacked after every frame,
        // and soon it is all there.
        let mut frames = 0;
        while seen(&kept, from, angle) != seen(&whole, from, angle) {
            kept.unpack(100_000);
            frames += 1;
            assert!(frames < 200, "still not what it should be");
        }
        assert!(frames > 2, "and not all in one go: {frames} frames");
    }

    #[test]
    fn one_look_is_enough_for_all_that_an_eye_is_short_of() {
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        // Close to a wall of which only a small copy is here: it is short of
        // several levels, and the one look lists them all.
        let (from, angle) = (at(5.4, 3.0), WEST);
        kept.look_from(from, W as f32 * 0.5 / 0.577);
        while kept.unpack(100_000) {}
        assert!(seen(&kept, from, angle) == seen(&whole, from, angle), "sharp without another look");
    }

    #[test]
    fn where_there_are_threads_a_helper_unpacks_what_the_eye_is_short_of() {
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        assert!(kept.helper.is_some());
        // Nothing is asked of the place but to be drawn.
        let (from, angle) = (at(1.0, 3.0), EAST);
        let should = seen(&whole, from, angle);
        let start = std::time::Instant::now();
        while seen(&kept, from, angle) != should {
            assert!(start.elapsed().as_secs() < 30, "still not what it should be");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_wall_is_unpacked_as_the_eye_walks_up_to_it() {
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        let first_level = || kept.pictures()[0].from();
        // A frame, and then what the eye was short of in it.
        let frame = |x: f32| {
            seen(&kept, at(x, 3.0), EAST);
            kept.unpack(usize::MAX);
        };
        for _ in 0..8 { frame(0.6); }
        assert_eq!(first_level(), 1, "a quarter of the wall at x = 6 will do from across the yard");
        // Over to it, with a frame every few steps and two more where the
        // eye stops.
        for steps in [1, 2, 3, 4, 5, 6, 7, 8, 8, 8] { frame(0.6 + 0.6 * steps as f32); }
        assert_eq!(first_level(), 0, "and all of it is there when the eye is");
        assert!(seen(&kept, at(5.4, 3.0), EAST) == seen(&whole, at(5.4, 3.0), EAST));
    }

    #[test]
    fn a_thing_painted_once_or_from_part_of_the_way_round_is_unpacked_from_near_by() {
        let (mut plan, pictures) = fine_yard();
        // The post, painted from three ways round and no more, and beside it
        // a thing that was painted once.
        plan.cutouts[0] = Cutout { ways: 3, step: 1.0, ..plan.cutouts[0].clone() };
        plan.cutouts.push(Cutout { at: at(4.0, 2.0), ways: 1, picture: 8, ..plan.cutouts[0].clone() });
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        for (thing, way) in [(at(2.0, 4.5), 0.2), (at(2.0, 4.5), 1.1), (at(2.0, 4.5), 2.4), (at(2.0, 4.5), -2.0), (at(4.0, 2.0), 0.5), (at(4.0, 2.0), 3.0)] {
            // From that way, a metre off, looking back at it.
            let from = thing + Vec2::from_angle(way);
            kept.settle(from, W as f32 * 0.5 / 0.577);
            assert!(seen(&kept, from, way + WEST) == seen(&whole, from, way + WEST), "{thing:?} from {way}");
        }
    }

    #[test]
    fn of_a_thing_painted_from_all_round_only_the_pictures_that_face_the_eye_are_unpacked() {
        let (mut plan, mut pictures) = fine_yard();
        // The post, painted from eight ways round.
        plan.cutouts[0] = Cutout { picture: pictures.len(), ways: 8, step: std::f32::consts::FRAC_PI_4, ..plan.cutouts[0].clone() };
        let one = pictures[5].clone();
        pictures.extend(vec![one; 8]);
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        // From the way the first was painted from, a metre off.
        kept.settle(at(3.0, 4.5), W as f32 * 0.5 / 0.577);
        let first_level = |way: usize| kept.pictures()[10 + way].from();
        assert!(first_level(0) < 3, "the one in front from level {}", first_level(0));
        assert_eq!(first_level(4), 7, "and of the one behind, the least there is");
    }

    #[test]
    fn a_beam_overhead_is_unpacked_only_as_far_as_it_ever_shows() {
        let (mut plan, mut pictures) = fine_yard();
        // Across the yard, from 2.4 metres up to 2.8.
        plan.uprights.push(Upright { a: at(0.0, 3.0), b: at(6.0, 3.0), bottom: 2.4, top: 2.8, lean: 0.0, both_ways: true, picture: pictures.len() });
        pictures.push(Picture { wide: 1920, tall: 128, dots: (0..1920 * 128).map(|i| [(i * 7) as u8, (i / 128 * 5) as u8, (i * 13 % 251) as u8, 255]).collect() });
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        let sharp = W as f32 * 0.5 / 0.577;
        // Right under it, it is over the top of the screen whichever way the
        // eye turns.
        kept.settle(at(3.0, 3.0), sharp);
        assert_eq!(kept.pictures()[10].from(), 2, "no more of it than from where it comes on to the screen");
        // From where it has just come on to the screen, and from further off.
        for (y, angle) in [(0.7, SOUTH), (0.4, SOUTH), (5.4, NORTH)] {
            kept.settle(at(3.0, y), sharp);
            let (looks, should) = (seen(&kept, at(3.0, y), angle), seen(&whole, at(3.0, y), angle));
            assert!(looks == should, "from y = {y}");
            assert!(should[..2 * W] != seen(&painted_yard(), at(3.0, y), angle)[..2 * W], "and it is in sight from there");
        }
    }

    #[test]
    fn on_lower_ground_more_of_the_floor_is_unpacked() {
        let (mut plan, pictures) = fine_yard();
        plan.grounds.push((at(0.0, 0.0), at(6.0, 6.0), -0.9));
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let from = at(3.0, 3.0);
        let view = View { at: from, height: EYE - 0.9, angle: EAST, fov_tan: 0.577, horizon: H as f32 * 0.5 };
        let looks = |place: &Painted| loop {
            let mut pixels = vec![0; W * H];
            place.draw(&view, W, &mut pixels);
            if !place.make_what_was_asked_for() { break pixels; }
        };
        // Told where the eye is about to be,
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        kept.settle(from, W as f32 * 0.5 / 0.577);
        assert_eq!(kept.pictures()[4].from(), 0, "all of the floor, so little under the eye");
        assert!(looks(&kept) == looks(&whole));
        // and left to see it for itself.
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        for _ in 0..10 {
            looks(&kept);
            kept.unpack(usize::MAX);
        }
        assert!(looks(&kept) == looks(&whole));
    }

    #[test]
    fn a_picture_is_not_kept_waiting_for_a_copy_that_is_not_there_yet() {
        // Along the wall at x = 6, from close by it: seen at a slant, it wants
        // a copy that is narrower than it is tall.
        let (plan, pictures) = fine_yard();
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
        let (from, angle) = (at(5.6, 0.6), SOUTH);
        let view = View { at: from, height: EYE, angle, fov_tan: 0.577, horizon: H as f32 * 0.5 };
        let draw = |place: &Painted| { let mut pixels = vec![0xff00ff; W * H]; place.draw(&view, W, &mut pixels); pixels };
        kept.settle(from, W as f32 * 0.5 / 0.577);
        let levels = kept.bytes();
        // The first picture is drawn from what is there, and makes nothing.
        let first = draw(&kept);
        assert_eq!(kept.bytes(), levels, "nothing is made while it is drawn");
        assert!(!first.contains(&0xff00ff), "but all of it is drawn");
        assert!(first != seen(&whole, from, angle), "from the copies that were there");
        // What it asked for is made before the next, which is as it stays.
        assert!(kept.unpack(1), "the copies it asked for are there to be made");
        while kept.unpack(usize::MAX) {}
        assert!(kept.bytes() > levels);
        assert!(draw(&kept) == seen(&whole, from, angle));
    }

    #[test]
    fn a_place_that_did_not_come_in_a_file_has_nothing_to_unpack() {
        let yard = painted_yard();
        let all = yard.bytes();
        yard.settle(at(3.0, 3.0), W as f32 * 0.5 / 0.577);
        assert!(!yard.unpack(usize::MAX), "and nothing is left to do");
        assert_eq!(yard.bytes(), all);
    }

    #[test]
    fn the_ground_is_as_high_as_the_last_piece_that_says_so() {
        let mut plan = yard();
        plan.grounds = vec![(at(0.0, 0.0), at(6.0, 3.0), -0.25), (at(2.0, 2.0), at(4.0, 4.0), -0.1)];
        assert_eq!((plan.ground(at(1.0, 1.0)), plan.ground(at(3.0, 2.5)), plan.ground(at(3.0, 3.5)), plan.ground(at(1.0, 5.0))), (-0.25, -0.1, -0.1, 0.0));
        let refused = |change: fn(&mut Plan)| { let mut plan = plan.clone(); change(&mut plan); Painted::new(plan, pictures()).is_err() };
        assert!(refused(|plan| plan.grounds[0].1 = plan.grounds[0].0), "a piece of no size");
        assert!(refused(|plan| plan.grounds[1].2 = 0.2), "and one that lies higher than the ground does anywhere");
    }

    #[test]
    fn a_cut_out_painted_from_all_the_way_round_goes_from_its_last_picture_to_its_first() {
        // The post's four pictures are a quarter turn apart: together they
        // go right round it. So many quarter turns round from the first, a
        // metre off, looking back at it.
        let yard = painted_yard();
        let post = at(2.0, 4.5);
        let from = |turns: f32| {
            let way = turns * SOUTH;
            seen(&yard, post + Vec2::from_angle(way), way + WEST)[(H / 2 + 20) * W + 80]
        };
        assert_eq!((from(3.0), from(4.0)), (color(GREY), color(RED)), "the last, and a full turn on the first again");
        assert_eq!((from(3.3), from(3.7)), (color(GREY), color(RED)), "one or the other, most of the way");
        let between: Vec<[u8; 4]> = (0..=40).map(|i| from(3.3 + 0.01 * i as f32).to_be_bytes()).collect();
        assert!(between.iter().all(|c| c[2] == c[3] && c[1] >= c[2]), "nothing but those two on the way: {between:?}");
        assert!(between.iter().any(|c| (30..=60).contains(&c[2])), "and about half of each between them: {between:?}");
    }

    #[test]
    fn it_looks_the_same_however_many_draw_it() {
        let mut yard = painted_yard();
        let looks: Vec<Vec<u32>> = [1, 2, 7].map(|hands| {
            yard.hands = hands;
            seen(&yard, at(1.2, 1.7), 0.9)
        }).into();
        assert!(looks[0] == looks[1] && looks[0] == looks[2]);
    }

    #[test]
    fn a_place_that_does_not_hang_together_is_refused() {
        let refused = |change: &dyn Fn(&mut Plan)| {
            let mut plan = yard();
            change(&mut plan);
            Painted::new(plan, pictures()).is_err()
        };
        assert!(!refused(&|_| {}));
        assert!(refused(&|p| p.uprights[0].picture = 10), "a picture that is not there");
        assert!(refused(&|p| p.cutouts[0].ways = usize::MAX), "more of them than there are");
        assert!(refused(&|p| p.cutouts[0].ways = 0), "none at all");
        assert!(refused(&|p| p.cutouts[0].picture = 2), "pictures of different sizes for one thing");
        assert!(refused(&|p| p.uprights[1].top = 0.0), "a wall of no height");
        assert!(refused(&|p| p.uprights[1].b = p.uprights[1].a), "a wall of no width");
        assert!(refused(&|p| p.uprights[1].lean = 1e-6), "a wall that all but leans");
        assert!(refused(&|p| p.levels[0].to.x = 0.0), "a floor of no width");
        assert!(refused(&|p| p.boxes[0].1.x = -2.0), "a box that is inside out");
        assert!(refused(&|p| p.air.thick = 0.0), "no air");
        assert!(refused(&|p| p.uprights[2].top = f32::INFINITY));
        assert!(refused(&|p| p.cutouts[0].at.y = f32::NAN));
        assert!(refused(&|p| p.door.stand = at(4.7, 4.5)), "coming out inside the crate");
        assert!(refused(&|p| p.door.b = p.door.a), "a door that nobody could come back in by");
        let short = Picture { wide: 2, tall: 2, dots: vec![RED; 3] };
        let mut all = pictures();
        all[5] = short;
        assert!(Painted::new(yard(), all).is_err(), "a picture with a dot missing");
        let mut all = pictures();
        all[0] = Picture { wide: 8, tall: 0, dots: vec![] };
        assert!(Painted::new(yard(), all).is_err(), "a picture of no height");
    }
}
