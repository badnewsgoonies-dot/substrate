//! Pictures, and the smaller sizes of them to draw from.
//!
//! A wall seen at a slant is squeezed across but not down, so one row of
//! ever smaller copies is not enough: it would come out either blurred or
//! shimmering. Each picture is therefore halved across and down
//! separately, and drawing picks the copy whose dots are about as far
//! apart as the screen's.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

/// A picture, kept a column at a time: `dots[x * tall + y]`. Its colors
/// are already multiplied by how solid they are (the fourth byte).
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub wide: usize,
    pub tall: usize,
    pub dots: Vec<[u8; 4]>,
}

impl Picture {
    /// One color all over. For tests, and for sides nobody has painted.
    pub fn plain(wide: usize, tall: usize, dot: [u8; 4]) -> Self {
        Self { wide, tall, dots: vec![dot; wide * tall] }
    }

    /// How wide and tall it is, if that is how many dots it has.
    pub(super) fn size(&self) -> Result<(usize, usize), String> {
        if !self.dots.is_empty() && self.wide.checked_mul(self.tall) == Some(self.dots.len()) {
            Ok((self.wide, self.tall))
        } else {
            Err("a picture is not the size it says".into())
        }
    }

    /// Whether anything can be seen through it.
    pub fn has_holes(&self) -> bool { self.dots.iter().any(|d| d[3] < 255) }

    pub(super) fn column(&self, x: usize) -> &[[u8; 4]] { &self.dots[x * self.tall..(x + 1) * self.tall] }

    fn half_across(&self) -> Picture {
        let wide = self.wide.div_ceil(2);
        let mut dots = Vec::with_capacity(wide * self.tall);
        for x in 0..wide {
            let a = self.column(2 * x);
            let b = self.column((2 * x + 1).min(self.wide - 1));
            dots.extend(a.iter().zip(b).map(|(a, b)| between(*a, *b)));
        }
        Picture { wide, tall: self.tall, dots }
    }

    /// Half as wide and half as tall: its next level.
    pub(super) fn halved(&self) -> Picture { self.half_across().half_down() }

    fn half_down(&self) -> Picture {
        let tall = self.tall.div_ceil(2);
        let mut dots = Vec::with_capacity(self.wide * tall);
        for x in 0..self.wide {
            let c = self.column(x);
            dots.extend(c.chunks(2).map(|two| between(two[0], two[two.len() - 1])));
        }
        Picture { wide: self.wide, tall, dots }
    }
}

fn between(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|k| (a[k] as u16 + b[k] as u16).div_ceil(2) as u8)
}

/// How a picture's side is ever looked at, which says what copies of it
/// are worth the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seen {
    /// Always from equally far off, and never smaller than it is.
    FarOff,
    /// Square on, or nearly.
    SquareOn,
    /// Upright: at a slant it narrows and never shortens.
    Upright,
    /// Level: squeezed either way.
    Level,
}

const MOST_HALVINGS: usize = 8;

/// One size of a picture, and from which row to which each of its columns
/// has anything on it: for a picture without holes, nothing.
type Size = (Picture, Vec<(u32, u32)>);

/// A picture with its smaller copies: all of them, or only those from some
/// size down, while the larger ones are still packed away.
///
/// The copies halved equally often both ways are its levels: level 0 is
/// the picture itself. Every other copy is made from the level that is as
/// large as its larger side, so a place needs only the levels kept: and it
/// is made when it is first wanted, and let go of again when it has not
/// been drawn from for a while, since from any one spot a picture is seen
/// at one slant and not at all of them.
///
/// A picture that stands by itself makes such a copy the moment it is
/// wanted. One of a place that unpacks its pictures as it goes only asks
/// for it, rings the place's bell, and is drawn from the nearest copy that
/// is here until the place has made it: a picture in the middle of being
/// drawn is not kept waiting.
pub struct Sizes {
    seen: Seen,
    wide: usize,
    tall: usize,
    holes: bool,
    /// How many times it is halved across and down, counting none as one.
    across: usize,
    down: usize,
    /// The copies, where the table has them: those that are here.
    copies: Vec<Kept>,
    /// The first level that is here.
    from: usize,
    /// The bell of the place it is a picture of, and whether it has asked
    /// for a copy since it was last heard.
    bell: Option<Arc<AtomicBool>>,
    asked: AtomicBool,
}

/// A place in the table of copies: the copy, once it is here, and how many
/// times it has been looked over since it was last drawn from, or that it
/// has been asked for.
#[derive(Default)]
struct Kept {
    held: OnceLock<Arc<Size>>,
    idle: AtomicU8,
}

impl Clone for Kept {
    fn clone(&self) -> Self {
        Kept { held: self.held.clone(), idle: AtomicU8::new(self.idle.load(Ordering::Relaxed)) }
    }
}

/// How many times a copy that is no level is looked over without having
/// been drawn from before it is let go of.
const IDLE: u8 = 3;
/// What stands in the place of that number for a copy that is asked for.
const ASKED: u8 = u8::MAX;

fn steps(mut n: usize) -> usize {
    let mut k = 1;
    while n > 2 && k < MOST_HALVINGS { n = n.div_ceil(2); k += 1; }
    k
}

/// How many levels a picture so wide and tall has, seen like that.
pub fn levels(seen: Seen, wide: usize, tall: usize) -> usize {
    let (across, down) = (steps(wide), steps(tall));
    match seen {
        Seen::FarOff => 1,
        Seen::SquareOn => across.max(down),
        Seen::Upright | Seen::Level => across.min(down),
    }
}

/// How many times a picture can be halved where one dot of the screen takes
/// in `dots` of it: the whole part of the power of two, changing over two
/// thirds of the way up. Drawing picks its copy by this, and so does
/// whoever says which levels are worth unpacking.
#[inline]
pub fn halvings(dots: f32) -> usize { ((dots * 1.27) as u32).max(1).ilog2() as usize }

/// How wide and tall a level of a picture is.
pub fn level_size(wide: usize, tall: usize, level: usize) -> (usize, usize) {
    (0..level).fold((wide, tall), |(w, h), _| (w.div_ceil(2), h.div_ceil(2)))
}

impl Sizes {
    /// A picture with all its copies.
    pub fn new(full: Picture, seen: Seen) -> Self {
        let (holes, wide, tall) = (full.has_holes(), full.wide, full.tall);
        let mut all = vec![full];
        for _ in 1..levels(seen, wide, tall) {
            let next = all[all.len() - 1].halved();
            all.push(next);
        }
        let mut sizes = Sizes::least(all.pop().unwrap(), (wide, tall), holes, seen, None);
        while let Some(level) = all.pop() { sizes = sizes.with(level); }
        sizes
    }

    /// A picture `wide` by `tall` of which only the last level is here. With
    /// a `bell`, it asks for the copies it wants and rings.
    pub fn least(last: Picture, (wide, tall): (usize, usize), holes: bool, seen: Seen, bell: Option<Arc<AtomicBool>>) -> Self {
        let (across, down) = (steps(wide), steps(tall));
        let many = match seen {
            Seen::FarOff => 1,
            Seen::SquareOn => across.max(down),
            Seen::Upright | Seen::Level => (0..down).map(|v| across - first_across(seen, v, across)).sum(),
        };
        let none = Sizes { seen, wide, tall, holes, across, down, copies: vec![Kept::default(); many], from: levels(seen, wide, tall), bell, asked: AtomicBool::new(false) };
        none.with(last)
    }

    /// The same picture with other copies here.
    fn same(&self, copies: Vec<Kept>, from: usize) -> Self {
        let asked = AtomicBool::new(self.asked.load(Ordering::Relaxed));
        Sizes { seen: self.seen, wide: self.wide, tall: self.tall, holes: self.holes, across: self.across, down: self.down, copies, from, bell: self.bell.clone(), asked }
    }

    /// The same with the next larger level as well.
    pub fn with(&self, level: Picture) -> Self {
        let k = self.from - 1;
        let mut copies = self.copies.clone();
        copies[self.level(k)] = Kept { held: OnceLock::from(Arc::new(self.sized(level))), idle: AtomicU8::new(0) };
        self.same(copies, k)
    }

    /// The same without the levels before `from`, and whatever was made
    /// from them.
    pub fn without(&self, from: usize) -> Self {
        let from = from.clamp(self.from, self.levels() - 1);
        let mut copies = self.copies.clone();
        for (at, (u, v)) in self.table().enumerate() {
            if u.min(v) < from { copies[at] = Kept::default(); }
        }
        self.same(copies, from)
    }

    /// Looks its copies over: the same without those that are no level and
    /// have not been drawn from the last few times it was looked over, if
    /// there are any.
    pub fn without_the_idle(&self) -> Option<Self> {
        let mut idle = vec![];
        for (at, (u, v)) in self.table().enumerate() {
            let copy = &self.copies[at];
            if u != v && copy.held.get().is_some() && copy.idle.fetch_add(1, Ordering::Relaxed) >= IDLE { idle.push(at); }
            // What was asked for and never made is no longer asked for.
            if copy.held.get().is_none() { copy.idle.store(0, Ordering::Relaxed); }
        }
        if idle.is_empty() { return None; }
        let mut copies = self.copies.clone();
        for at in idle { copies[at] = Kept::default(); }
        Some(self.same(copies, self.from))
    }

    /// The copies it has asked for since this was last called, where the
    /// table has them.
    pub fn asked(&self) -> Vec<usize> {
        if !self.asked.swap(false, Ordering::Relaxed) { return Vec::new(); }
        (0..self.copies.len()).filter(|i| self.copies[*i].held.get().is_none() && self.copies[*i].idle.load(Ordering::Relaxed) == ASKED).collect()
    }

    /// Makes a copy that was asked for, if it can still be made from what is
    /// here and is not here already, and says how many dots that took.
    pub fn make(&self, i: usize) -> usize {
        let Some((u, v)) = self.table().nth(i) else { return 0 };
        if u.min(v) < self.from || self.copies[i].held.get().is_some() { return 0; }
        self.at(i).0.dots.len()
    }

    /// How many times across and down each copy in the table is halved, in
    /// the order the table has them.
    fn table(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (seen, across) = (self.seen, self.across);
        let rows = if matches!(seen, Seen::FarOff | Seen::SquareOn) { self.copies.len() } else { self.down };
        (0..rows).flat_map(move |v| match seen {
            Seen::FarOff | Seen::SquareOn => v..v + 1,
            _ => first_across(seen, v, across)..across,
        }.map(move |u| (u, v)))
    }

    /// Where the table has a level.
    fn level(&self, k: usize) -> usize {
        match self.seen {
            Seen::FarOff | Seen::SquareOn => k,
            _ => index(self.seen, self.across, k, k),
        }
    }

    fn sized(&self, p: Picture) -> Size {
        let filled = if self.holes { filled_rows(&p) } else { Vec::new() };
        (p, filled)
    }

    /// A copy the table has: made now, from the next wider or taller one, if
    /// it is not here yet.
    fn at(&self, i: usize) -> &Size {
        let copy = &self.copies[i];
        if copy.idle.load(Ordering::Relaxed) != 0 { copy.idle.store(0, Ordering::Relaxed); }
        copy.held.get_or_init(|| {
            let (u, v) = self.table().nth(i).expect("a copy the table has");
            assert!(u != v && u.min(v) >= self.from, "a copy that is here");
            let wider = |u, v| &self.at(index(self.seen, self.across, u, v)).0;
            Arc::new(self.sized(if u > v { wider(u - 1, v).half_across() } else { wider(u, v - 1).half_down() }))
        })
    }

    pub fn wide(&self) -> usize { self.wide }
    pub fn tall(&self) -> usize { self.tall }
    pub fn has_holes(&self) -> bool { self.holes }

    /// How many levels it has, and the first of them that is here.
    pub fn levels(&self) -> usize { levels(self.seen, self.wide, self.tall) }
    pub fn from(&self) -> usize { self.from }

    /// How much room a level takes, in bytes. The copies that are made from
    /// it come on top of that, for as long as they are drawn from.
    pub fn room_for(&self, level: usize) -> usize {
        let (wide, tall) = level_size(self.wide, self.tall, level);
        wide * tall * 4 + if self.holes { wide * 8 } else { 0 }
    }

    /// How much room the copies that are here take, in bytes.
    pub fn bytes(&self) -> usize { self.copies.iter().filter_map(|c| c.held.get()).map(|c| c.0.dots.len() * 4 + c.1.len() * 8).sum() }

    /// The copy to draw from when the screen's next column is `across` dots
    /// of the full picture along, and its next row `down` dots: or the
    /// largest that is here, if that is smaller.
    #[inline]
    pub fn pick(&self, across: f32, down: f32) -> usize {
        let (u, v) = (halvings(across), halvings(down));
        match self.seen {
            Seen::FarOff | Seen::SquareOn => u.max(v).clamp(self.from, self.copies.len() - 1),
            _ => {
                let v = v.clamp(self.from, self.down - 1);
                let u = u.clamp(first_across(self.seen, v, self.across).max(self.from), self.across - 1);
                self.here(u, v)
            }
        }
    }

    /// Where the table has the copy halved `u` times across and `v` down, if
    /// that is here or is made at once; or else the nearest to it that is
    /// here, while that one is asked for.
    #[inline]
    fn here(&self, mut u: usize, mut v: usize) -> usize {
        let wanted = index(self.seen, self.across, u, v);
        let copy = &self.copies[wanted];
        if copy.held.get().is_some() {
            if copy.idle.load(Ordering::Relaxed) != 0 { copy.idle.store(0, Ordering::Relaxed); }
            return wanted;
        }
        let Some(bell) = &self.bell else { return wanted };
        if copy.idle.load(Ordering::Relaxed) != ASKED {
            copy.idle.store(ASKED, Ordering::Relaxed);
            self.asked.store(true, Ordering::Relaxed);
            bell.store(true, Ordering::Relaxed);
        }
        // Towards the level it is made from, which is here.
        loop {
            if u > v { u -= 1 } else { v -= 1 }
            let nearer = index(self.seen, self.across, u, v);
            if u == v || self.copies[nearer].held.get().is_some() { return nearer; }
        }
    }

    /// One of its copies: one that `pick` gave.
    #[inline]
    pub fn copy(&self, i: usize) -> &Picture { &self.at(i).0 }

    /// The rows of columns `a` and `b` of copy `i` that have something on
    /// them, taken together.
    #[inline]
    pub fn filled(&self, i: usize, a: usize, b: usize) -> (u32, u32) {
        let (picture, rows) = self.at(i);
        if rows.is_empty() { return (0, picture.tall as u32); }
        (rows[a].0.min(rows[b].0), rows[a].1.max(rows[b].1))
    }
}

/// The least that a copy halved `v` times down is ever halved across.
#[inline]
fn first_across(seen: Seen, v: usize, across: usize) -> usize {
    if seen == Seen::Upright { v.min(across - 1) } else { 0 }
}

/// Where the copy halved `u` times across and `v` down is kept.
#[inline]
fn index(seen: Seen, across: usize, u: usize, v: usize) -> usize {
    match seen {
        Seen::Upright => {
            // Rows of the table get shorter by one until one is left.
            let whole = v.min(across - 1);
            let before = whole * across - whole * whole.saturating_sub(1) / 2 + (v - whole);
            before + u - first_across(seen, v, across)
        }
        _ => v * across + u,
    }
}

fn filled_rows(p: &Picture) -> Vec<(u32, u32)> {
    (0..p.wide).map(|x| {
        let c = p.column(x);
        match (c.iter().position(|d| d[3] > 0), c.iter().rposition(|d| d[3] > 0)) {
            (Some(a), Some(b)) => (a as u32, b as u32 + 1),
            _ => (u32::MAX, 0),
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(wide: usize, tall: usize) -> Picture {
        let dots = (0..wide * tall).map(|i| [(i % 251) as u8, (i % 7) as u8, 0, 255]).collect();
        Picture { wide, tall, dots }
    }

    #[test]
    fn halving_averages_neighbours_and_rounds_sizes_up() {
        let p = Picture { wide: 3, tall: 1, dots: vec![[10, 0, 0, 255], [20, 0, 0, 255], [40, 0, 0, 255]] };
        let half = p.half_across();
        assert_eq!((half.wide, half.tall), (2, 1));
        assert_eq!(half.dots, vec![[15, 0, 0, 255], [40, 0, 0, 255]]);
    }

    #[test]
    fn every_copy_is_the_size_its_place_in_the_table_says() {
        for (wide, tall) in [(64, 64), (300, 9), (9, 300), (1, 40), (40, 1), (1, 1), (5, 1000)] {
            for seen in [Seen::Upright, Seen::Level] {
                let s = Sizes::new(numbered(wide, tall), seen);
                for v in 0..s.down {
                    for u in first_across(seen, v, s.across)..s.across {
                        let c = s.copy(index(seen, s.across, u, v));
                        let halved = |n: usize, k: usize| (0..k).fold(n, |n, _| n.div_ceil(2));
                        assert_eq!((c.wide, c.tall), (halved(wide, u), halved(tall, v)), "{wide}x{tall} {seen:?} {u} {v}");
                    }
                }
            }
        }
    }

    #[test]
    fn picking_never_leaves_the_table() {
        for seen in [Seen::FarOff, Seen::SquareOn, Seen::Upright, Seen::Level] {
            let s = Sizes::new(numbered(37, 90), seen);
            for across in [0.0, 0.5, 1.0, 3.0, 40.0, 1e9, f32::INFINITY, f32::NAN] {
                for down in [0.0, 0.5, 1.0, 3.0, 40.0, 1e9, f32::INFINITY, f32::NAN] {
                    assert!(s.pick(across, down) < s.copies.len());
                }
            }
        }
    }

    #[test]
    fn whatever_levels_are_here_picking_gives_a_copy_that_is() {
        for (wide, tall) in [(64, 64), (300, 9), (9, 300), (1, 40), (40, 1), (1, 1), (5, 1000), (37, 90)] {
            for seen in [Seen::FarOff, Seen::SquareOn, Seen::Upright, Seen::Level] {
                let whole = Sizes::new(numbered(wide, tall), seen);
                for from in 0..whole.levels() {
                    let part = whole.without(from);
                    assert_eq!(part.from(), from);
                    assert!(from == 0 || part.bytes() < whole.without(from - 1).bytes(), "less room with each level let go");
                    let most = level_size(wide, tall, from);
                    for across in [0.0, 0.5, 1.0, 3.0, 40.0, 1e9, f32::INFINITY, f32::NAN] {
                        for down in [0.0, 0.5, 1.0, 3.0, 40.0, 1e9, f32::INFINITY, f32::NAN] {
                            let (wanted, given) = (whole.pick(across, down), part.pick(across, down));
                            let (wanted_copy, given_copy) = (whole.copy(wanted), part.copy(given));
                            assert!(given_copy.wide <= most.0 && given_copy.tall <= most.1, "{wide}x{tall} {seen:?} from level {from}");
                            // The very one that was wanted, if that is here.
                            if wanted_copy.wide <= most.0 && wanted_copy.tall <= most.1 { assert_eq!(given, wanted); }
                        }
                    }
                }
                assert_eq!(whole.without(usize::MAX).from(), whole.levels() - 1, "the last level stays");
            }
        }
    }

    #[test]
    fn a_side_seen_square_on_from_near_by_is_drawn_from_the_full_picture() {
        for seen in [Seen::SquareOn, Seen::Upright, Seen::Level] {
            assert_eq!(Sizes::new(numbered(64, 64), seen).pick(0.7, 0.7), 0);
        }
    }

    #[test]
    fn a_side_seen_at_a_slant_or_from_far_off_is_drawn_from_a_smaller_copy() {
        let size = |seen, across, down| {
            let s = Sizes::new(numbered(64, 64), seen);
            let c = s.copy(s.pick(across, down));
            (c.wide, c.tall)
        };
        assert_eq!(size(Seen::Upright, 4.0, 1.0), (16, 64), "a wall at a slant");
        assert_eq!(size(Seen::Level, 1.0, 4.0), (64, 16), "a floor at a slant");
        for seen in [Seen::SquareOn, Seen::Upright, Seen::Level] { assert_eq!(size(seen, 4.0, 4.0), (16, 16)); }
    }

    #[test]
    fn upright_sides_do_without_the_copies_they_never_need() {
        let p = numbered(256, 256);
        let (up, level) = (Sizes::new(p.clone(), Seen::Upright), Sizes::new(p, Seen::Level));
        assert!(up.copies.len() * 10 < level.copies.len() * 7, "{} against {}", up.copies.len(), level.copies.len());
    }

    #[test]
    fn a_copy_that_is_no_level_is_made_when_it_is_drawn_from_and_let_go_of_when_it_is_not() {
        let s = Sizes::new(numbered(64, 64), Seen::Level);
        let levels = s.bytes();
        let slanted = s.pick(2.0, 1.0);
        assert_eq!((s.copy(slanted).wide, s.copy(slanted).tall), (32, 64));
        assert!(s.bytes() > levels, "it is here now");
        // Looked over a few times without being drawn from, it goes; drawn
        // from in between, it stays.
        for _ in 0..IDLE { assert!(s.without_the_idle().is_none()); }
        s.copy(slanted);
        for _ in 0..IDLE { assert!(s.without_the_idle().is_none()); }
        let less = s.without_the_idle().expect("something to let go of");
        assert_eq!(less.bytes(), levels, "nothing but its levels is left");
        assert_eq!(less.copy(slanted), s.copy(slanted), "and made again, it is the same");
    }

    #[test]
    fn the_room_a_level_takes_is_known_before_it_is_here() {
        for (wide, tall) in [(64, 64), (300, 9), (9, 300), (1, 40), (40, 1), (1, 1), (5, 1000), (37, 90)] {
            for seen in [Seen::FarOff, Seen::SquareOn, Seen::Upright, Seen::Level] {
                for holes in [false, true] {
                    let mut p = numbered(wide, tall);
                    if holes { p.dots[0][3] = 0; }
                    let whole = Sizes::new(p, seen);
                    for level in 0..whole.levels() - 1 {
                        let (with, without) = (whole.without(level), whole.without(level + 1));
                        assert_eq!(without.bytes() + whole.room_for(level), with.bytes(), "{wide}x{tall} {seen:?} level {level}");
                    }
                }
            }
        }
    }

    #[test]
    fn filled_rows_leave_out_what_is_empty() {
        let mut p = Picture::plain(2, 6, [0; 4]);
        p.dots[6 + 2] = [9, 9, 9, 200];
        p.dots[6 + 4] = [9, 9, 9, 200];
        let s = Sizes::new(p, Seen::SquareOn);
        assert_eq!(s.filled(0, 1, 1), (2, 5));
        assert_eq!(s.filled(0, 0, 1), (2, 5));
        let (first, last) = s.filled(0, 0, 0);
        assert!(first >= last, "a column with nothing on it");
    }
}
