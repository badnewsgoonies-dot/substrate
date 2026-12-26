//! A wall and all that is on it: what lies flat on it, with an opening cut wherever something is let into it; the back
//! and the sides of each opening; and what stands out from it, the iron of a fire escape by itself.
use crate::bake::*;
use crate::paint::*;
use crate::sheet::*;
use crate::unfold::*;
use std::sync::Arc;
use street::base::*;
use street::buildings::{Building, Made};

pub type Of = Arc<dyn Fn(&Lying) -> bool + Send + Sync>;

/// Further out than this, a thing on a wall is no part of the wall's own picture.
pub const PROUD: f64 = 0.045;

pub fn keep(of: Of) -> Keep {
    Arc::new(move |pic| lying(pic).iter().map(|s| s.as_ref().is_some_and(|s| of(s))).collect())
}

/// How far out from a wall a shape reaches.
pub fn out_from(s: &Lying, wall: WallAt) -> f64 {
    if s.round { dot(wall.n, s.mid) - wall.d } else { s.corners.iter().map(|p| dot(wall.n, *p) - wall.d).fold(f64::MIN, f64::max) }
}

/// Each flat side of something, to be painted from straight in front of it.
#[allow(clippy::too_many_arguments)]
pub fn sides(name: &str, draw: &Draw, looks: &[V3], mid: V3, of: Of, off: f64, cap: f64, least: f64) -> Vec<Job> {
    let of2 = of.clone();
    let all = Arc::new(unfold(draw, looks, mid, &move |s| of2(s), least, off, false));
    (0..all.len()).map(|i| {
        let (sides, of) = (all.clone(), of.clone());
        Job {
            name: name.to_string(), from: From::InFront(off), sheet: all[i].sheet(0.012), draw: draw.clone(),
            keep: Some(keep(Arc::new(move |s| of(s) && owner(&sides, s) == Some(i)))),
            both: false, solid: false, cap, cells: (1.2, 1.0), lines: None, wall: None, hole: None, tight: true,
        }
    }).collect()
}

/// A stretch of wall: what draws it, the middle of its foot, the way it faces, how far it goes to either side and how
/// high.
pub struct Wall {
    pub name: String,
    pub draw: Draw,
    pub mid: [f64; 2],
    pub n: [f64; 2],
    pub half: f64,
    pub y: (f64, f64),
    pub cap: f64,
    /// What is on it that is dealt with somewhere else.
    pub but: Of,
    /// The colour of the sides of an opening that the film draws none for, by how far along the wall it is.
    pub sides: Option<Arc<dyn Fn(f64) -> C>>,
}

impl Wall {
    pub fn plane(&self) -> WallAt {
        WallAt { n: [self.n[0], 0.0, self.n[1]], d: self.n[0] * self.mid[0] + self.n[1] * self.mid[1] }
    }

    fn sheet(&self) -> Sheet {
        Sheet::upright(self.mid, self.n, self.half, self.y)
    }

    pub fn jobs(&self) -> Vec<Job> {
        let wall = self.plane();
        let job = |name: &str, from: From, sheet: Sheet, draw: Draw, keep: Option<Keep>| Job {
            name: format!("{}{name}", self.name), from, sheet, draw, keep, both: false, solid: true, cap: self.cap, cells: (99.0, 99.0), lines: None, wall: None, hole: None, tight: false,
        };
        // the wall itself
        let top = self.y.1;
        let proud: Of = Arc::new(move |s| s.mid[1] < top + 1.0 && out_from(s, wall) > PROUD);
        let (p, b) = (proud.clone(), self.but.clone());
        let flat: Keep = Arc::new(move |pic| {
            let all = lying(pic);
            let mut keep: Vec<bool> = all.iter().map(|s| s.as_ref().is_some_and(|s| !p(s) && !b(s))).collect();
            for w in wall.sunk(pic, &all) {
                keep[w.shapes].fill(false);
            }
            keep
        });
        let mut jobs = vec![Job { cells: (1.25, 0.6), wall: Some(wall), ..job("", From::InFront(20.0), self.sheet(), self.draw.clone(), Some(flat)) }];

        // what is let into it, each thing painted from right in front of it
        for w in self.openings() {
            let (u, y) = (0.5 * (w.u.0 + w.u.1), 0.5 * (w.y.0 + w.y.1));
            let (half, tall) = (0.5 * (w.u.1 - w.u.0), w.y.1 - w.y.0);
            let on = |u: f64, out: f64| { let p = wall.at(u, 0.0, out); [p[0], p[2]] };
            let part = |of: Arc<dyn Fn(&Lying) -> bool + Send + Sync>| -> Keep {
                Arc::new(move |pic| {
                    let all = lying(pic);
                    let mut keep = vec![false; pic.ops.len()];
                    for s in wall.sunk(pic, &all) {
                        if (0.5 * (s.u.0 + s.u.1) - u).abs() < 0.1 && (0.5 * (s.y.0 + s.y.1) - y).abs() < 0.1 {
                            for i in s.shapes {
                                keep[i] = all[i].as_ref().is_some_and(|s| of(s));
                            }
                        }
                    }
                    keep
                })
            };
            let deep = w.deep;
            let hole = Some(Hole { wall, u: w.u, y: w.y });
            let back = Sheet::upright(on(u, -deep), self.n, half + 0.02, (w.y.0 - 0.02, w.y.1 + 0.02));
            jobs.push(Job { hole, cells: (0.8, 0.8), ..job(", let in", From::InFront(8.0), back, self.draw.clone(), Some(part(Arc::new(move |s| (out_from(s, wall) + deep).abs() < 0.03)))) });

            // its sides, and the top and the bottom of it
            let (along, n) = (wall.along(), wall.n);
            let (la, lb) = (on(w.u.0, 0.0), on(w.u.1, -deep));
            let (x, z) = ((la[0].min(lb[0]), la[0].max(lb[0])), (la[1].min(lb[1]), la[1].max(lb[1])));
            for (sheet, k) in [
                (Sheet::upright(on(w.u.0, -0.5 * deep), [along[0], along[2]], 0.5 * deep, w.y), 0.8), (Sheet::upright(on(w.u.1, -0.5 * deep), [-along[0], -along[2]], 0.5 * deep, w.y), 0.8),
                (Sheet::level(x, z, w.y.0, false), 1.05), (Sheet::level(x, z, w.y.1, true), 0.62),
            ] {
                let mid = sheet.at(0.5 * sheet.wide, 0.5 * sheet.tall);
                if let (false, Some(colour)) = (w.sides, &self.sides) {
                    let (corners, colour) = (sheet.corners(), colour(u));
                    let draw: Draw = Arc::new(move |pic, _, _| { pic.side(&corners, colour, sheet.n, k, 1.0, false); });
                    jobs.push(Job { hole, cells: (0.8, 0.8), ..job(", side of what is let in", From::InFront(6.0), sheet, draw, None) });
                } else {
                    let off = add(add(mid, n, 4.0), sheet.n, 4.0);
                    let lies = move |s: &Lying| dot(s.n, sheet.n).abs() > 0.99 && dot(sub(s.mid, mid), sheet.n).abs() < 0.03;
                    jobs.push(Job { hole, cells: (0.8, 0.8), ..job(", side of what is let in", From::Spot(off), sheet, self.draw.clone(), Some(part(Arc::new(lies)))) });
                }
            }
            debug_assert!(tall > 0.0);
        }

        // what stands out from it
        let reach = self.half + 8.0;
        let mid = wall.at(dot([self.mid[0], 0.0, self.mid[1]], wall.along()), 5.0, 0.0);
        let looks: Vec<V3> = [-reach, 0.0, reach].iter().flat_map(|u| [1.75, 16.0, -9.0].map(|y| { let p = add(add(mid, wall.along(), *u), wall.n, 18.0); [p[0], y, p[2]] })).collect();
        let (p, b) = (proud, self.but.clone());
        jobs.extend(sides(&format!("{}, what stands out", self.name), &self.draw, &looks, mid, Arc::new(move |s| p(s) && !b(s)), 12.0, self.cap, 0.0008));
        jobs
    }

    /// What is let into it, as it is seen from in front.
    pub fn openings(&self) -> Vec<Sunk> {
        let (mut pic, town, stuff) = alley::set_up_for(camera(From::InFront(20.0), &self.sheet(), [1.0; 2], 200.0), "night", true, true).expect("a night");
        (self.draw)(&mut pic, &town, &stuff);
        self.plane().sunk(&pic, &lying(&pic)).into_iter().filter(|w| w.y.0 < self.y.1 && w.y.1 > self.y.0).collect()
    }
}

/// A fire escape: the wall it hangs on, from where to where along it, the floors of its landings, and how high it is of
/// any use to paint it.
#[derive(Clone)]
pub struct Escape {
    pub name: String,
    pub draw: Draw,
    pub wall: WallAt,
    pub u: (f64, f64),
    pub floors: Vec<f64>,
    pub high: f64,
}

/// How far out from the wall its rail is, and its ladders.
const RAIL: f64 = 1.05;
const LADDER: f64 = 0.93;

impl Escape {
    /// Whether a shape is part of it: further out from the wall than anything else on it goes, and no longer than it is.
    pub fn is(&self, s: &Lying) -> bool {
        let along = self.wall.along();
        let reach = s.corners.iter().map(|p| dot(*p, along)).fold((f64::MAX, f64::MIN), |r, u| (r.0.min(u), r.1.max(u)));
        out_from(s, self.wall) > 0.4 && reach.0 > self.u.0 - 0.3 && reach.1 < self.u.1 + 0.3 && s.mid[1] > self.floors[0] - 2.9
    }

    /// The rails of its ladder, which are as thick from the side as from in front.
    fn rails(&self) -> [f64; 2] {
        [0.3, 0.72].map(|by| self.u.0 + by)
    }

    fn is_rail(&self, s: &Lying, u: f64) -> bool {
        self.is(s) && s.half > 0.0 && s.mid[1] < self.floors[0] && (out_from(s, self.wall) - LADDER).abs() < 0.04 && s.corners.iter().all(|p| (dot(*p, self.wall.along()) - u).abs() < 0.05)
    }

    pub fn jobs(&self) -> (Vec<Job>, Vec<Round>) {
        let (mut jobs, mut rounds) = (vec![], vec![]);
        let (wall, me) = (self.wall, Arc::new(self.clone()));
        let on = |u: f64, out: f64| { let p = wall.at(u, 0.0, out); [p[0], p[2]] };
        let (low, high) = (self.floors[0] - 2.8, self.high);
        let floors: Vec<f64> = self.floors.iter().copied().filter(|v| *v < high).collect();
        let (mid, half) = (0.5 * (self.u.0 + self.u.1), 0.5 * (self.u.1 - self.u.0));
        let n = [wall.n[0], wall.n[2]];
        for (lo, hi, out, rungs) in [(0.7, 1.4, 1.02, false), (0.25, 0.7, 0.45, false), (0.7, 1.4, LADDER, true)] {
            let me = me.clone();
            let (mid, half, high) = if rungs { (self.u.0 + 0.51, 0.25, self.floors[0]) } else { (mid, half + 0.1, high) };
            jobs.push(Job {
                name: format!("{}, {}", self.name, if rungs { "rungs" } else { "upright, but for the rungs" }), from: From::InFront(20.0), sheet: Sheet::upright(on(mid, out), n, half, (low, high)), draw: self.draw.clone(),
                keep: Some(keep(Arc::new(move |s| {
                    let o = out_from(s, me.wall);
                    me.is(s) && dot(s.n, me.wall.n).abs() > 0.99 && o >= lo && o < hi && rungs == (s.mid[1] < me.floors[0] && (o - LADDER).abs() < 0.04) && !me.rails().iter().any(|u| me.is_rail(s, *u))
                }))), both: true, solid: false, cap: if rungs { 320.0 } else { 160.0 }, cells: (1.2, 0.8), lines: None, wall: None, hole: None, tight: false,
            });
        }
        let (a, b) = (on(self.u.0, 0.0), on(self.u.1, RAIL + 0.02));
        let (x, z) = ((a[0].min(b[0]), a[0].max(b[0])), (a[1].min(b[1]), a[1].max(b[1])));
        for v in floors.clone() {
            for under in [true, false] {
                let me = me.clone();
                jobs.push(Job {
                    name: format!("{}, landing", self.name), from: From::InFront(12.0), sheet: Sheet::level(x, z, v, under), draw: self.draw.clone(),
                    keep: Some(keep(Arc::new(move |s| me.is(s) && s.n[1].abs() > 0.99 && (s.mid[1] - v).abs() < 0.06))), both: false, solid: false, cap: 128.0, cells: (1.2, 1.1), lines: None, wall: None, hole: None, tight: false,
                });
            }
        }
        for (u, s) in [(self.u.0, -1.0), (self.u.1, 1.0)] {
            let floors = floors.clone();
            let along = wall.along();
            let n = [along[0] * s, 0.0, along[2] * s];
            // the film draws these as lines that run straight out from the wall: drawn here as it draws them, for a camera
            // that sees them side on
            let draw: Draw = Arc::new(move |pic, _, _| {
                pic.faces(Some(n));
                for v in &floors {
                    let at = |out: f64, y: f64| wall.at(u, y, out);
                    let iron = pic.lit(*street::face::IRON, n, at(0.5, *v), 1.2);
                    for (h, thick) in [(0.0, 0.08), (0.95, 0.05), (0.475, 0.03)] {
                        pic.line(&[at(0.0, v + h), at(RAIL, v + h)], iron, thick, 1.0, 0.0, false);
                    }
                    for j in 1..6 {
                        let out = RAIL * j as f64 / 6.0;
                        pic.line(&[at(out, *v), at(out, v + 0.95)], iron, 0.024, 1.0, 0.0, false);
                    }
                    pic.line(&[at(0.945, *v), at(0.0, v - 0.75)], iron, 0.05, 1.0, 0.0, false);
                }
                pic.faces(None);
            });
            jobs.push(Job {
                name: format!("{}, end", self.name), from: From::InFront(12.0), sheet: Sheet::upright(on(u, 0.53), [n[0], n[2]], 0.56, (low, high)), draw, keep: None, both: true, solid: false,
                cap: 160.0, cells: (1.1, 0.8), lines: None, wall: None, hole: None, tight: false,
            });
        }
        for u in self.rails() {
            let me = me.clone();
            rounds.push(Round {
                name: format!("{}, ladder", self.name), at: on(u, LADDER), wide: 0.2, y: (self.floors[0] - 2.75, self.floors[0]), reach: 0.0, ways: (wall.n[2].atan2(wall.n[0]).to_degrees(), 1.0, 1), off: 12.0,
                across: f64::INFINITY, draw: self.draw.clone(), keep: Some(keep(Arc::new(move |s| me.is_rail(s, u)))), cap: 320.0, behind: false,
            });
        }
        (jobs, rounds)
    }
}

/// One house, by its number and where it begins.
pub fn house(b: &Building) -> Draw {
    let (seed, z0) = (b.seed, b.z0);
    Arc::new(move |pic, town, _| {
        for m in town {
            if matches!(m, Made::Building(b) if b.seed == seed && b.z0 == z0) {
                m.draw(pic);
            }
        }
    })
}
