//! A flat rectangle somewhere in the film's world, and how finely it is ever seen.
use crate::unfold::WallAt;
use street::base::*;

/// How high a body's eye is, in the film's world.
pub const EYE_Y: f64 = alley::Y + 1.6;
/// How many dots of the game's screen a metre takes up, a metre off: 800 dots across sixty degrees.
const SCREEN: f64 = 400.0 / 0.57735;
/// The screen's top and bottom edge, as so much up or down to each metre ahead, with a little over for the walk's bob.
pub const UP_DOWN: f64 = 0.374;

/// A flat rectangle: its top left corner, one metre along it, one metre down it, its size, and the way it faces.
#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    pub o: V3,
    pub along: V3,
    pub down: V3,
    pub wide: f64,
    pub tall: f64,
    pub n: V3,
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Sheet {
    /// Something upright that faces `n` in the plan: the middle of its foot, how far it goes to either side, and from
    /// how high to how high.
    pub fn upright(mid: [f64; 2], n: [f64; 2], half: f64, y: (f64, f64)) -> Sheet {
        let along = [-n[1], 0.0, n[0]]; // to the right of whoever looks at it, as the film's cameras have it
        Sheet { o: [mid[0] - along[0] * half, y.1, mid[1] - along[2] * half], along, down: [0.0, -1.0, 0.0], wide: 2.0 * half, tall: y.1 - y.0, n: [n[0], 0.0, n[1]] }
    }

    /// Something level, laid out as the game's level sides are: across it runs -z, and down it x.
    pub fn level(x: (f64, f64), z: (f64, f64), y: f64, underside: bool) -> Sheet {
        Sheet { o: [x.0, y, z.1], along: [0.0, 0.0, -1.0], down: [1.0, 0.0, 0.0], wide: z.1 - z.0, tall: x.1 - x.0, n: [0.0, if underside { -1.0 } else { 1.0 }, 0.0] }
    }

    pub fn is_level(&self) -> bool {
        self.down[1].abs() < 1e-9
    }

    pub fn at(&self, u: f64, v: f64) -> V3 {
        add(add(self.o, self.along, u), self.down, v)
    }

    pub fn part(&self, u: (f64, f64), v: (f64, f64)) -> Sheet {
        Sheet { o: self.at(u.0, v.0), wide: u.1 - u.0, tall: v.1 - v.0, ..*self }
    }

    pub fn corners(&self) -> [V3; 4] {
        [self.at(0.0, 0.0), self.at(self.wide, 0.0), self.at(self.wide, self.tall), self.at(0.0, self.tall)]
    }
}

/// An opening in a wall: whatever is behind the wall is seen through it, and only so.
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    pub wall: WallAt,
    pub u: (f64, f64),
    pub y: (f64, f64),
}

impl Hole {
    /// Where a line from an eye to somewhere behind the wall goes through the opening, a little way out from it.
    fn through(&self, at: [f64; 2], p: V3) -> Option<V3> {
        let eye = [at[0], EYE_Y, at[1]];
        let (from, to) = (dot(self.wall.n, eye) - self.wall.d, dot(self.wall.n, p) - self.wall.d);
        if from <= 0.02 {
            return None;
        }
        let q = if to < 0.01 { add(eye, sub(p, eye), (from - 0.01) / (from - to)) } else { p };
        let u = dot(q, self.wall.along());
        (u > self.u.0 - 0.02 && u < self.u.1 + 0.02 && q[1] > self.y.0 - 0.02 && q[1] < self.y.1 + 0.02).then_some(q)
    }
}

/// Where a body can stand, and what there is to stand in the way of its looking.
pub struct Ground {
    pub stands: Vec<[f64; 2]>,
    /// Blocks: from x to x, from z to z, and how tall.
    pub blocks: Vec<[f64; 5]>,
    /// The places to stand, by which square of the plan they are in: where the squares begin, how many there are each
    /// way, and those in each.
    squares: ([f64; 2], [usize; 2], Vec<Vec<u32>>),
}

/// How big a square of the plan is, that places to stand are sorted into.
const SQUARE: f64 = 2.0;

impl Ground {
    pub fn new(stands: Vec<[f64; 2]>, blocks: Vec<[f64; 5]>) -> Ground {
        let low = [0, 1].map(|k| stands.iter().map(|s| s[k]).fold(f64::MAX, f64::min));
        let high = [0, 1].map(|k| stands.iter().map(|s| s[k]).fold(f64::MIN, f64::max));
        let n = [0, 1].map(|k| (((high[k] - low[k]) / SQUARE).floor() as usize + 1).max(1));
        let mut squares = vec![vec![]; n[0] * n[1]];
        for (i, s) in stands.iter().enumerate() {
            let c = [0, 1].map(|k| (((s[k] - low[k]) / SQUARE) as usize).min(n[k] - 1));
            squares[c[0] * n[1] + c[1]].push(i as u32);
        }
        Ground { stands, blocks, squares: (low, n, squares) }
    }

    /// The places to stand, the nearest to `p` first: a ring of squares at a time, with how far off the nearest of a
    /// ring can be. `each` says whether to go on.
    fn nearest_first(&self, p: [f64; 2], mut each: impl FnMut(f64, &[u32]) -> bool) {
        let (low, n, squares) = &self.squares;
        let c = [0, 1].map(|k| ((p[k] - low[k]) / SQUARE).floor() as i64);
        let furthest = [0, 1].map(|k| c[k].abs().max((n[k] as i64 - 1 - c[k]).abs())).into_iter().max().unwrap();
        for ring in 0..=furthest {
            let mut these: Vec<u32> = vec![];
            let mut take = |i: i64, j: i64| {
                if i >= 0 && j >= 0 && (i as usize) < n[0] && (j as usize) < n[1] {
                    these.extend(&squares[i as usize * n[1] + j as usize]);
                }
            };
            if ring == 0 {
                take(c[0], c[1]);
            } else {
                for d in -ring..=ring {
                    take(c[0] + d, c[1] - ring);
                    take(c[0] + d, c[1] + ring);
                }
                for d in -ring + 1..ring {
                    take(c[0] - ring, c[1] + d);
                    take(c[0] + ring, c[1] + d);
                }
            }
            if !each((ring - 1).max(0) as f64 * SQUARE, &these) {
                return;
            }
        }
    }

    fn hidden(&self, at: [f64; 2], p: V3) -> bool {
        let (dx, dz) = (p[0] - at[0], p[2] - at[1]);
        self.blocks.iter().any(|b| {
            let (mut from, mut to) = (0.0f64, 1.0f64);
            for (o, d, lo, hi) in [(at[0], dx, b[0], b[1]), (at[1], dz, b[2], b[3])] {
                if d.abs() < 1e-9 {
                    if o <= lo || o >= hi {
                        return false;
                    }
                    continue;
                }
                let (s, t) = ((lo - o) / d, (hi - o) / d);
                from = from.max(s.min(t));
                to = to.min(s.max(t));
            }
            let high = |t: f64| EYE_Y + (p[1] - EYE_Y) * t;
            to - from > 1e-6 && high(from).min(high(to)) < b[4]
        })
    }

    /// Whether nothing is in the way between somewhere a body stands and a spot.
    pub fn sees(&self, at: [f64; 2], p: V3) -> bool {
        !self.hidden(at, p)
    }

    /// Whether a spot is ever in sight.
    pub fn seen(&self, p: V3) -> bool {
        self.stands.iter().any(|at| (p[1] - EYE_Y).abs() < UP_DOWN * (p[0] - at[0]).hypot(p[2] - at[1]) && !self.hidden(*at, p))
    }

    /// How many dots of the screen a metre at `p` ever takes up, along a sheet and down it: nothing where the place is
    /// never in sight.
    fn sharp(&self, p: V3, s: &Sheet, both: bool, hole: Option<&Hole>) -> [f64; 2] {
        let mut most = [0.0f64; 2];
        // one height of eye will do: the road is a kerb lower than the pavement, which is less than the room UP_DOWN leaves
        let rise = p[1] - EYE_Y;
        self.nearest_first([p[0], p[2]], |off, these| {
            // from further off than this, a metre can take up no more dots than it does from somewhere already: the screen
            // shows no more than UP_DOWN up or down to a metre ahead, which is seven hundredths more at the most
            if off > 0.0 && SCREEN * 1.07 / off < most[0].min(most[1]) {
                return false;
            }
            for at in these.iter().map(|i| &self.stands[*i as usize]) {
                let to = [p[0] - at[0], p[2] - at[1]];
                let r = to[0].hypot(to[1]).max(0.05);
                if rise.abs() > UP_DOWN * r || (!both && s.n[0] * to[0] + s.n[1] * rise + s.n[2] * to[1] >= -1e-4) {
                    continue;
                }
                let (fx, fz) = (to[0] / r, to[1] / r);
                let moves = |u: V3| {
                    let (ahead, aside) = (u[0] * fx + u[2] * fz, u[0] * fz - u[2] * fx);
                    SCREEN * (aside / r).hypot((u[1] - rise / r * ahead) / r)
                };
                let new = [moves(s.along), moves(s.down)];
                if (new[0] > most[0] || new[1] > most[1]) && hole.map_or(Some(p), |h| h.through(*at, p)).is_some_and(|q| !self.hidden(*at, q)) {
                    most = [most[0].max(new[0]), most[1].max(new[1])];
                }
            }
            true
        });
        most
    }


    /// The same for each of the cells that some lines cut a sheet into.
    fn grid(&self, s: &Sheet, both: bool, hole: Option<&Hole>, us: &[f64], vs: &[f64]) -> Vec<Vec<[f64; 2]>> {
        us.windows(2).map(|u| {
            vs.windows(2).map(|v| {
                let mut most = [0.0f64; 2];
                for (a, b) in [(0.5, 0.5), (0.03, 0.03), (0.97, 0.03), (0.03, 0.97), (0.97, 0.97)] {
                    let p = add(s.at(u[0] + (u[1] - u[0]) * a, v[0] + (v[1] - v[0]) * b), s.n, 0.01);
                    let new = self.sharp(p, s, both, hole);
                    most = [most[0].max(new[0]), most[1].max(new[1])];
                }
                most
            }).collect()
        }).collect()
    }

    /// The most dots a metre that each row of a sheet ever takes up, along it and down it.
    pub fn rows(&self, s: &Sheet, us: &[f64], vs: &[f64]) -> Vec<[f64; 2]> {
        let grid = self.grid(s, false, None, us, vs);
        (0..vs.len() - 1).map(|j| grid.iter().fold([0.0f64; 2], |m, c| [m[0].max(c[j][0]), m[1].max(c[j][1])])).collect()
    }

    /// Cuts a sheet into pieces, each as sharp as any of it is ever seen and no sharper than `cap` dots a metre, in the
    /// way that takes the least room. What is never seen is left out.
    pub fn cut(&self, s: &Sheet, both: bool, hole: Option<&Hole>, cap: f64, us: &[f64], vs: &[f64]) -> Vec<Piece> {
        let grid = self.grid(s, both, hole, us, vs);
        let mut done = std::collections::HashMap::new();
        let mut out = vec![];
        let all = (0, us.len() - 1, 0, vs.len() - 1);
        let ctx = Cutting { grid: &grid, us, vs, cap, turns: s.is_level() };
        ctx.best(all, &mut done);
        ctx.collect(all, &done, &mut out);
        out
    }
}

/// A piece of a sheet, and how many dots a metre it is to have, along and down. `wanted` is how many it would have but
/// for the cap.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub u: (f64, f64),
    pub v: (f64, f64),
    pub per: [f64; 2],
    pub wanted: f64,
}

type Cells = (usize, usize, usize, usize);

struct Cutting<'a> {
    grid: &'a [Vec<[f64; 2]>],
    us: &'a [f64],
    vs: &'a [f64],
    cap: f64,
    /// Whether a camera can look at it with either side of it across the picture: from straight above, or below.
    turns: bool,
}

/// How finely to paint, beside what the game's full window is worth: less for a phone.
fn fine() -> f64 {
    static FINE: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *FINE.get_or_init(|| std::env::var("BAKER_FINE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0))
}

/// The longest side of a picture, in dots: the game unpacks a picture whole, so the smaller they are the less of what is
/// far off it has to hold as large as what is near.
fn longest() -> f64 {
    static PIECE: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *PIECE.get_or_init(|| std::env::var("BAKER_PIECE").ok().and_then(|v| v.parse().ok()).unwrap_or(512.0))
}

/// What each picture costs over and above its dots.
const EACH: f64 = 9000.0;

impl Cutting<'_> {
    fn whole(&self, (i0, i1, j0, j1): Cells) -> (f64, Piece) {
        let mut most = [0.0f64; 2];
        for column in &self.grid[i0..i1] {
            for c in &column[j0..j1] {
                most = [most[0].max(c[0]), most[1].max(c[1])];
            }
        }
        let (u, v) = ((self.us[i0], self.us[i1]), (self.vs[j0], self.vs[j1]));
        let (w, h) = (u.1 - u.0, v.1 - v.0);
        let per = most.map(|m| m.min(self.cap) * fine());
        let piece = Piece { u, v, per, wanted: most[0].max(most[1]) };
        if most == [0.0; 2] {
            return (0.0, piece);
        }
        let (a, b) = (w * per[0], h * per[1]);
        // a picture has to fit on the film's canvas at half as many dots again, and is no bigger than the game can make
        // use of a part at a time: but a single cell is as big as it is
        let (a1, b1) = if self.turns { (a.max(b), a.min(b)) } else { (a, b) };
        let fits = a1 * 1.5 < 3700.0 && b1 * 1.5 < 2050.0 && (a.max(b) <= longest() || (i1 - i0 == 1 && j1 - j0 == 1));
        (if fits { a * b + EACH } else { f64::INFINITY }, piece)
    }

    fn best(&self, c: Cells, done: &mut std::collections::HashMap<Cells, (f64, Option<(Cells, Cells)>)>) -> f64 {
        if let Some(d) = done.get(&c) {
            return d.0;
        }
        let (mut cost, mut how) = (self.whole(c).0, None);
        let (i0, i1, j0, j1) = c;
        if cost > 0.0 {
            for i in i0 + 1..i1 {
                let (a, b) = ((i0, i, j0, j1), (i, i1, j0, j1));
                let sum = self.best(a, done) + self.best(b, done);
                if sum < cost {
                    (cost, how) = (sum, Some((a, b)));
                }
            }
            for j in j0 + 1..j1 {
                let (a, b) = ((i0, i1, j0, j), (i0, i1, j, j1));
                let sum = self.best(a, done) + self.best(b, done);
                if sum < cost {
                    (cost, how) = (sum, Some((a, b)));
                }
            }
        }
        done.insert(c, (cost, how));
        cost
    }

    fn collect(&self, c: Cells, done: &std::collections::HashMap<Cells, (f64, Option<(Cells, Cells)>)>, out: &mut Vec<Piece>) {
        match done[&c].1 {
            Some((a, b)) => {
                self.collect(a, done, out);
                self.collect(b, done, out);
            }
            None => {
                let (cost, piece) = self.whole(c);
                assert!(cost.is_finite(), "a single cell of a sheet is too much for one picture");
                if cost > 0.0 {
                    out.push(piece);
                }
            }
        }
    }
}

/// A band across something round, from how far down it to how far, with the dots a metre it is to have and would have but
/// for the cap.
pub type Band = ((f64, f64), [f64; 2], f64);

/// Cuts something round into bands, each as sharp as any of it needs to be, in the way that takes the least room for so
/// many pictures of it. `rows` is how sharp each row between two of the lines `vs` ever has to be.
pub fn bands(rows: &[[f64; 2]], vs: &[f64], wide: f64, cap: f64, ways: usize) -> Vec<Band> {
    let whole = |i: usize, j: usize| {
        let most = rows[i..j].iter().fold([0.0f64; 2], |m, r| [m[0].max(r[0]), m[1].max(r[1])]);
        let per = most.map(|m| m.min(cap) * fine());
        let cost = if most == [0.0; 2] { 0.0 } else { (wide * per[0] * (vs[j] - vs[i]) * per[1] + EACH) * ways as f64 };
        (cost, ((vs[i], vs[j]), per, most[0].max(most[1])))
    };
    // the best way to cut all of it down to each line, by where the last band of that begins
    let mut best = vec![(0.0, 0)];
    for j in 1..vs.len() {
        best.push((0..j).map(|i| (best[i].0 + whole(i, j).0, i)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap());
    }
    let (mut out, mut j) = (vec![], vs.len() - 1);
    while j > 0 {
        let i = best[j].1;
        let (cost, band) = whole(i, j);
        if cost > 0.0 {
            out.push(band);
        }
        j = i;
    }
    out
}

/// Lines that cut a length into cells of about this size.
pub fn lines(long: f64, each: f64) -> Vec<f64> {
    let n = (long / each).round().max(1.0) as usize;
    (0..=n).map(|i| long * i as f64 / n as f64).collect()
}
