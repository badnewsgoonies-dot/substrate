//! Pictures, and the smaller sizes of them to draw from.
//!
//! A wall seen at a slant is squeezed across but not down, so one row of
//! ever smaller copies is not enough: it would come out either blurred or
//! shimmering. Each picture is therefore halved across and down
//! separately, and drawing picks the copy whose dots are about as far
//! apart as the screen's.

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

/// A picture with its smaller copies.
pub struct Sizes {
    seen: Seen,
    /// How many times it is halved across and down, counting none as one.
    across: usize,
    down: usize,
    copies: Vec<Picture>,
    /// From which row to which each column of each copy has anything on
    /// it. Empty for a picture without holes.
    filled: Vec<Vec<(u32, u32)>>,
}

impl Sizes {
    pub fn new(full: Picture, seen: Seen) -> Self {
        let steps = |mut n: usize| {
            let mut k = 1;
            while n > 2 && k < MOST_HALVINGS { n = n.div_ceil(2); k += 1; }
            k
        };
        let (across, down) = (steps(full.wide), steps(full.tall));
        let holes = full.has_holes();
        let mut copies = vec![full];
        match seen {
            Seen::FarOff => {}
            Seen::SquareOn => for _ in 1..across.max(down) {
                let last = copies[copies.len() - 1].half_across().half_down();
                copies.push(last);
            },
            Seen::Upright | Seen::Level => for v in 0..down {
                let first = first_across(seen, v, across);
                for u in first..across {
                    if (u, v) == (0, 0) { continue; }
                    let next = if u > first {
                        copies[copies.len() - 1].half_across()
                    } else {
                        copies[index(seen, across, u, v - 1)].half_down()
                    };
                    copies.push(next);
                }
            },
        }
        let filled = if holes { copies.iter().map(filled_rows).collect() } else { Vec::new() };
        Self { seen, across, down, copies, filled }
    }

    pub fn full(&self) -> &Picture { &self.copies[0] }

    pub fn has_holes(&self) -> bool { !self.filled.is_empty() }

    pub fn bytes(&self) -> usize { self.copies.iter().map(|p| p.dots.len() * 4).sum() }

    /// The copy to draw from when the screen's next column is `across` dots
    /// of the full picture along, and its next row `down` dots.
    #[inline]
    pub fn pick(&self, across: f32, down: f32) -> usize {
        // The whole part of the power of two, changing over two thirds of the way up.
        let halvings = |d: f32| ((d * 1.27) as u32).max(1).ilog2() as usize;
        let (u, v) = (halvings(across), halvings(down));
        match self.seen {
            Seen::FarOff | Seen::SquareOn => u.max(v).min(self.copies.len() - 1),
            _ => {
                let v = v.min(self.down - 1);
                let u = u.clamp(first_across(self.seen, v, self.across), self.across - 1);
                index(self.seen, self.across, u, v)
            }
        }
    }

    #[inline]
    pub fn copy(&self, i: usize) -> &Picture { &self.copies[i] }

    /// The rows of columns `a` and `b` of copy `i` that have something on
    /// them, taken together.
    #[inline]
    pub fn filled(&self, i: usize, a: usize, b: usize) -> (u32, u32) {
        match self.filled.get(i) {
            Some(rows) => (rows[a].0.min(rows[b].0), rows[a].1.max(rows[b].1)),
            None => (0, self.copies[i].tall as u32),
        }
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
        assert!(up.bytes() * 10 < level.bytes() * 7, "{} against {}", up.bytes(), level.bytes());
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
