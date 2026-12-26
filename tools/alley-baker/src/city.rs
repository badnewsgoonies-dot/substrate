//! A stretch of the film's town to walk about in, listed from the town itself: its ground, its houses a side at a time,
//! what stands in its streets, and the town behind. Nothing here says where any one thing is: the film's own plan, its
//! own houses and its own list of things do. Only the alley is listed by hand, in `alley_list`.
use crate::alley_list::round_about;
use crate::bake::*;
use crate::paint::*;
use crate::sheet::*;
use crate::unfold::{self, *};
use crate::walls::*;
use alley::{X0, X1, Y, Z0, Z1};
use std::sync::Arc;
use street::anywhere::{in_turn, owners, stands, It};
use street::base::*;
use street::buildings::{Building, Made};

/// How far beyond the ends of the stretch the street is listed at all.
const FAR: f64 = 330.0;
/// How far from ground that can be walked on a house or a thing is still looked at a side at a time.
const NEAR_BY: f64 = 24.0;
/// How high a house is painted a side at a time, and how high anything is painted at all.
const LOW: f64 = 16.0;
const HIGH: f64 = 60.0;
/// How high a tower is painted. From far enough off its top is in the picture, over the roofs of the houses: from deep
/// in the alley, the towers three streets away. What is never in sight is not painted, however high the sheet goes.
const TALL: f64 = 240.0;

/// How high a tower stands.
fn top_of(m: &Made) -> f64 {
    match m {
        Made::Tower(t) => t.parts.iter().map(|p| p[5]).fold(0.0, f64::max),
        _ => 0.0,
    }
}
/// How near to somebody a body may come before they are left out: nobody stands as still as that.
const TOO_STILL: f64 = 14.0;
/// How far down a street across the avenue its ground and its kerbs are laid, and how far to either side of the avenue
/// the town goes.
const ASIDE: f64 = 150.0;
const EDGE: f64 = 300.0;

/// The stretch of the avenue that is open to walk about in: some of the film's blocks, with the streets across at
/// either end of each, from wall to wall.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub z: (f64, f64),
    first: i32,
    last: i32,
}

impl Stretch {
    pub fn new(first: i32, last: i32) -> Stretch {
        Stretch { z: (block(first).0 - 2.0 * CROSS, block(last).1 + 2.0 * CROSS), first, last }
    }

    /// `BAKER_BLOCKS="first last"`, as the film counts its blocks: the alley's own, if nothing is said.
    pub fn asked_for() -> Stretch {
        let said = std::env::var("BAKER_BLOCKS").unwrap_or_default();
        let n: Vec<i32> = said.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        match n[..] {
            [first, last] if first <= last && first >= -SOUTH && last < BLOCKS => Stretch::new(first, last),
            _ => Stretch::new(0, 0),
        }
    }

    /// The middle of each street that crosses it.
    pub fn crossings(&self) -> Vec<f64> {
        (self.first..=self.last + 1).map(|k| FIRST + PERIOD * k as f64).collect()
    }

    pub fn middle(&self) -> [f64; 2] {
        [0.0, 0.5 * (self.z.0 + self.z.1)]
    }

    /// How far along the avenue a place is beyond either end of it.
    fn past(&self, z: f64) -> f64 {
        (self.z.0 - z).max(z - self.z.1).max(0.0)
    }

    /// How far something that stands from x to x and from z to z is from the ground that can be walked on. The alley
    /// counts for nothing here: what is in it is its own.
    pub fn off(&self, b: [f64; 4]) -> f64 {
        (b[0] - WALL).max(-WALL - b[1]).max(0.0).hypot((self.z.0 - b[3]).max(b[2] - self.z.1).max(0.0))
    }

    /// The blocks whose kerbs and pavements can be told apart from it.
    fn blocks(&self) -> impl Iterator<Item = i32> {
        (self.first - 1).max(-SOUTH)..(self.last + 2).min(BLOCKS)
    }
}

fn spans(b: [f64; 5]) -> [f64; 4] {
    [b[0].min(b[1]), b[0].max(b[1]), b[2].min(b[3]), b[2].max(b[3])]
}

/// Whether something stands in the alley, which lists its own.
pub fn in_the_alley(at: [f64; 4]) -> bool {
    let (x, z) = (0.5 * (at[0] + at[1]), 0.5 * (at[2] + at[3]));
    x > X0 && x < X1 + 1.0 && z > Z0 - 0.5 && z < Z1 + 0.5
}

// ------------------------------------------------------------------------------------------- where a body can go
/// The line of the kerb round one block on one side of the avenue, as the film lays it, a straight run at a time: from
/// where to where in the plan, and the way its face looks.
fn kerb_runs(k: i32, s: f64) -> Vec<(P2, P2, [f64; 2])> {
    let gap = CROSS - CROSS_ROAD;
    let (za, zb) = (block(k).0 - gap, block(k).1 + gap);
    let x = s * ROAD;
    let mut run = vec![(s * (WALL + 30.0), za)];
    let mut first = street::ground::corner(x, za, s, 1.0);
    first.reverse();
    run.extend(first);
    run.extend(street::ground::corner(x, zb, s, -1.0));
    run.push((s * (WALL + 30.0), zb));
    run.windows(2).map(|w| {
        let ((ax, az), (bx, bz)) = (w[0], w[1]);
        let mid = [0.5 * (ax + bx), 0.5 * (az + bz)];
        // away from the pavement, which lies beyond the round of the corner
        let inside = [s * mid[0].abs().max(ROAD + TURN), mid[1].clamp(za + TURN, zb - TURN)];
        let long = (bx - ax).hypot(bz - az);
        let mut n = [(bz - az) / long, -(bx - ax) / long];
        if n[0] * (inside[0] - mid[0]) + n[1] * (inside[1] - mid[1]) > 0.0 {
            n = [-n[0], -n[1]];
        }
        (w[0], w[1], n)
    }).collect()
}

/// Whether a place in the plan is on a pavement, and not on the road a kerb's height below it.
pub fn is_paved(x: f64, z: f64) -> bool {
    let gap = CROSS - CROSS_ROAD;
    (-SOUTH..BLOCKS).any(|k| {
        let (za, zb) = (block(k).0 - gap, block(k).1 + gap);
        if x.abs() <= ROAD || z <= za || z >= zb {
            return false;
        }
        // the round of the corner: outside it, the square corner of the pavement is road. The film lays the round as
        // six straight faces, and the pavement ends at those: so far from the middle of the round along each way
        let (dx, dz) = (ROAD + TURN - x.abs(), (za + TURN - z).max(z - (zb - TURN)));
        if !(dx > 0.0 && dz > 0.0) {
            return true;
        }
        let each = std::f64::consts::FRAC_PI_2 / 6.0;
        let i = (dz.atan2(dx) / each).floor().clamp(0.0, 5.0);
        let (a, b) = (i * each, (i + 1.0) * each);
        let (a, b) = ([TURN * a.cos(), TURN * a.sin()], [TURN * b.cos(), TURN * b.sin()]);
        (b[0] - a[0]) * (dz - a[1]) - (b[1] - a[1]) * (dx - a[0]) >= 0.0
    })
}

/// Where the ground that can be walked on is road, in slices thin enough to follow the round of a corner: from x to x
/// and from z to z. A slice ends wherever a kerb runs across, so that none lies half on a pavement.
pub fn roadway(stretch: &Stretch) -> Vec<[f64; 4]> {
    let mut out = vec![[-ROAD, ROAD, stretch.z.0, stretch.z.1]];
    let each = 0.05;
    let gap = CROSS - CROSS_ROAD;
    let mut cuts: Vec<f64> = (0..=((stretch.z.1 - stretch.z.0) / each).round() as usize).map(|i| stretch.z.0 + i as f64 * each).collect();
    cuts.extend((-SOUTH..BLOCKS).flat_map(|k| [block(k).0 - gap, block(k).1 + gap]).filter(|z| *z > stretch.z.0 && *z < stretch.z.1));
    cuts.push(stretch.z.1);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for s in [-1.0, 1.0] {
        // by slices across the avenue: how far out from the kerb's line the road goes in each, and for how long that
        // stays the same
        let reach = |i: usize| {
            let z = 0.5 * (cuts[i] + cuts[i + 1]);
            let m = (0..=90).take_while(|j| !is_paved(s * (ROAD + 0.05 * *j as f64 + 0.025), z)).count();
            (m as f64 * 0.05).min(WALL - ROAD)
        };
        let n = cuts.len() - 1;
        let mut from = 0;
        for i in 1..=n {
            if i == n || reach(i) != reach(from) {
                let out_to = reach(from);
                if out_to > 0.0 {
                    let x = (s * ROAD, s * (ROAD + out_to));
                    out.push([x.0.min(x.1), x.0.max(x.1), cuts[from], cuts[i]]);
                }
                from = i;
            }
        }
    }
    out
}

/// What a body cannot walk into, as far as the town says: its houses, the ends of the stretch, and the mouths of the
/// streets across it. From x to x and from z to z.
pub fn walls(stretch: &Stretch, town: &Town) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = town.iter().filter(|m| matches!(m, Made::Building(_))).flat_map(|m| m.boxes()).map(spans).filter(|b| stretch.off(*b) < 1.0).collect();
    out.push([-WALL - 1.0, WALL + 1.0, stretch.z.0 - 1.0, stretch.z.0]);
    out.push([-WALL - 1.0, WALL + 1.0, stretch.z.1, stretch.z.1 + 1.0]);
    for z in stretch.crossings() {
        out.push([WALL, WALL + 1.0, z - CROSS, z + CROSS]);
        out.push([-WALL - 1.0, -WALL, z - CROSS, z + CROSS]);
    }
    out
}

/// Where a body can stand, and what there is to stand in the way of its looking. `more` is what else it cannot walk
/// into, and `alley` whether the alley is open.
pub fn ground(stretch: &Stretch, town: &Town, stuff: &Stuff, more: &[[f64; 4]]) -> Ground {
    let girth = substrate::painted::GIRTH as f64 + 0.01;
    let mut solid = walls(stretch, town);
    solid.extend(more);
    // what the film calls a solid block, where it comes up to a body's knee
    solid.extend(stuff.iter().filter(|t| !in_the_alley(t.stands())).flat_map(|t| t.blocks()).filter(|b| b[3] > 0.5).map(|b| [b[0], b[1], b[4], b[5]]));
    let free = |x: f64, z: f64| solid.iter().all(|b| x < b[0] - girth || x > b[1] + girth || z < b[2] - girth || z > b[3] + girth);
    let mut stands = vec![];
    let mut over = |x: (f64, f64), z: (f64, f64)| {
        let n = [((x.1 - x.0 - 2.0 * girth) / 0.4).floor() as usize, ((z.1 - z.0 - 2.0 * girth) / 0.4).floor() as usize];
        for i in 0..=n[0] {
            for k in 0..=n[1] {
                let at = [x.0 + girth + (x.1 - x.0 - 2.0 * girth) * i as f64 / n[0].max(1) as f64, z.0 + girth + (z.1 - z.0 - 2.0 * girth) * k as f64 / n[1].max(1) as f64];
                if free(at[0], at[1]) {
                    stands.push(at);
                }
            }
        }
    };
    over((-WALL, WALL), stretch.z);
    over((X0, X1), (Z0, Z1));
    let mid = stretch.middle();
    let mut blocks: Vec<[f64; 5]> = town.iter().flat_map(|m| m.boxes()).map(|b| { let s = spans(b); [s[0], s[1], s[2], s[3], b[4]] })
        .filter(|b| b[0] < 95.0 && b[1] > -95.0 && b[2] < stretch.z.1 + FAR + 50.0 && b[3] > stretch.z.0 - FAR - 50.0).collect();
    // the nearest first: they are the likeliest to be in the way
    blocks.sort_by_key(|b| ((0.5 * (b[0] + b[1]) - mid[0]).hypot(0.5 * (b[2] + b[3]) - mid[1]) * 100.0) as i64);
    blocks.push([X1, X1 + 0.3, Z0, Z1, 4.5]);
    Ground::new(stands, blocks)
}

// -------------------------------------------------------------------------------------------- what a thing is
/// What a thing of the film's is, as far as that can be told from what it answers and what it draws.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kind {
    /// It stands out from a house: an awning, a stoop.
    pub of_a_house: bool,
    /// It would be walking, if the street were not stilled.
    pub walks: bool,
    /// How high the film says it is solid to, if it says.
    pub top: f64,
}

/// The mark each shape of a picture leaves: the same for the same shapes in the same places.
fn marks_of(pic: &Pic) -> Vec<f64> {
    pic.ops.iter().map(|op| match op {
        Op::Fill(_, form) | Op::Stroke { form, .. } => street::raster::runs(form).concat().iter().map(|p| p.0 + 2.0 * p.1).sum(),
        Op::Soft { marks, .. } => marks.iter().map(|m| m.0 + 2.0 * m.1 + 3.0 * m.2).sum(),
        _ => 0.0,
    }).collect()
}

pub fn kinds(stuff: &Stuff) -> Vec<Kind> {
    // the same street on the same night with everybody caught in the middle of a step: whoever is drawn another way then
    // is somebody
    let eye = |at: [f64; 4]| Eye::new([0.5 * (at[0] + at[1]) + 9.0, EYE_Y, 0.5 * (at[2] + at[3]) + 5.0], [0.5 * (at[0] + at[1]), 1.0, 0.5 * (at[2] + at[3])], 40.0);
    let (_, _, stirring) = alley::set_up_for(eye([0.0; 4]), "night", true, false).expect("a night");
    stuff.iter().map(|t| {
        let at = t.stands();
        let drawn = |t: &dyn Thing| {
            let (mut pic, _, _) = alley::set_up_for(eye(at), "night", true, true).expect("a night");
            t.draw(&mut pic);
            marks_of(&pic)
        };
        let walks = stirring.iter().find(|s| s.stands() == at && s.key() == t.key()).is_some_and(|s| drawn(s.as_ref()) != drawn(t.as_ref()));
        Kind { of_a_house: t.wall().is_some(), walks, top: t.blocks().iter().map(|b| b[3]).fold(0.0, f64::max) }
    }).collect()
}

// ------------------------------------------------------------------------------------------------ the ground
/// Lines across the avenue for something that runs along it from `z0` to `z1`: so far apart where it can be walked
/// beside, and further apart the further off they are beyond either end of that. `down` if it runs the other way.
fn spread(stretch: &Stretch, z0: f64, z1: f64, each: f64, down: bool) -> Vec<f64> {
    let mut at = vec![z0, z1];
    let n = ((stretch.z.1 - stretch.z.0) / each).round().max(1.0) as usize;
    at.extend((0..=n).map(|i| stretch.z.0 + (stretch.z.1 - stretch.z.0) * i as f64 / n as f64));
    for d in [2.5, 5.0, 8.0, 12.0, 17.0, 24.0, 33.0, 45.0, 60.0, 80.0, 105.0, 140.0, 185.0, 240.0] {
        at.extend([stretch.z.0 - d, stretch.z.1 + d]);
    }
    at.retain(|z| *z >= z0 && *z <= z1);
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.3);
    let mut us: Vec<f64> = at.iter().map(|z| if down { z1 - z } else { z - z0 }).collect();
    us.sort_by(f64::total_cmp);
    us
}

/// The shadows and the marks on the ground of everything but those who are left out.
fn under_things(pic: &mut Pic, stuff: &Stuff, left_out: &[bool]) {
    let light = pic.light;
    for (thing, _) in stuff.iter().zip(left_out).filter(|(_, out)| !**out) {
        thing.mark(pic);
    }
    pic.loose = stuff.iter().zip(left_out).filter(|(_, out)| !**out).flat_map(|(t, _)| t.shadows(&light)).collect();
    street::ground::shadows(pic);
}

/// The ground of the street as it is from above: the road with all that is painted on it and lies on it.
pub fn the_road(left_out: Arc<Vec<bool>>) -> Draw {
    Arc::new(move |pic, _, stuff| {
        pic.push(Op::Sky);
        street::ground::road(pic);
        street::ground::markings(pic);
        street::ground::pavements(pic);
        under_things(pic, stuff, &left_out);
        street::ground::kerbs(pic);
    })
}

/// The pavements and what lies on them, and nothing where the road is: that is a kerb's height lower.
fn the_pavements(left_out: Arc<Vec<bool>>) -> Draw {
    Arc::new(move |pic, _, stuff| {
        let eye = pic.eye;
        let plans: Vec<(Vec<P2>, bool)> = street::ground::edges(pic).iter().filter_map(|(s, za, zb, edge)| {
            let mut plan = vec![(s * 300.0, *za)];
            plan.extend(edge.iter().copied());
            plan.push((s * 300.0, *zb));
            let seen = eye.shape(&plan.iter().map(|(x, z)| [*x, KERB, *z]).collect::<Vec<V3>>());
            (seen.len() >= 3).then_some((seen, true))
        }).collect();
        pic.save();
        pic.push(Op::Clip(Form::Lines(plans)));
        street::ground::pavements(pic);
        under_things(pic, stuff, &left_out);
        pic.restore();
    })
}

fn level(name: &str, x: (f64, f64), z: (f64, f64), y: f64, draw: &Draw, solid: bool, cap: f64, cells: (f64, f64), lines: Option<Vec<f64>>) -> Job {
    let no_sky: Keep = Arc::new(|pic| pic.ops.iter().map(|op| !matches!(op, Op::Sky)).collect());
    Job { name: name.into(), from: From::InFront(30.0), sheet: Sheet::level(x, z, y, false), draw: draw.clone(), keep: Some(no_sky), both: false, solid, cap, cells, lines, wall: None, hole: None, tight: false }
}

fn the_ground(stretch: &Stretch, left_out: &Arc<Vec<bool>>) -> Vec<Job> {
    let (za, zb) = (stretch.z.0 - FAR, stretch.z.1 + FAR);
    let (road, paved) = (the_road(left_out.clone()), the_pavements(left_out.clone()));
    let mut jobs = vec![level("road", (-ROAD, ROAD), (za, zb), 0.0, &road, true, 64.0, (1.0, 2.2), Some(spread(stretch, za, zb, 2.5, true)))];
    for s in [-1.0, 1.0] {
        let x = if s > 0.0 { (ROAD, WALL) } else { (-WALL, -ROAD) };
        jobs.push(level("pavement", x, (za, zb), Y, &paved, false, 112.0, (1.0, 1.5), Some(spread(stretch, za, zb, 2.5, true))));
    }
    // the streets across: their roadways from the avenue's kerb outwards, under the round of each corner as well, and
    // their pavements beyond the building line, which are square
    for z in cross_streets() {
        let near = stretch.past(z) < CROSS + 1.0;
        if stretch.past(z) > FAR {
            continue;
        }
        for s in [-1.0, 1.0] {
            let out = |a: f64, b: f64| if s > 0.0 { (a, b) } else { (-b, -a) };
            if !near {
                // far down the avenue, all of it as one flat stretch
                jobs.push(level("street across, far off", out(WALL, 60.0), (z - CROSS, z + CROSS), 0.0, &road, true, 60.0, (8.0, 8.0), None));
                continue;
            }
            let wide = (z - CROSS_ROAD - TURN, z + CROSS_ROAD + TURN);
            jobs.push(level("road across", out(ROAD, WALL + 6.0), wide, 0.0, &road, true, 64.0, (2.4, 2.0), None));
            jobs.push(level("road across", out(WALL + 6.0, WALL + 30.0), (z - CROSS_ROAD, z + CROSS_ROAD), 0.0, &road, true, 64.0, (3.0, 4.0), None));
            jobs.push(level("road across", out(WALL + 30.0, ASIDE), (z - CROSS_ROAD, z + CROSS_ROAD), 0.0, &road, true, 64.0, (9.0, 15.0), None));
            for along in [(z - CROSS, z - CROSS_ROAD), (z + CROSS_ROAD, z + CROSS)] {
                jobs.push(level("pavement across", out(WALL, WALL + 30.0), along, Y, &paved, true, 112.0, (3.5, 3.0), None));
                jobs.push(level("pavement across", out(WALL + 30.0, ASIDE), along, Y, &paved, true, 112.0, (3.5, 15.0), None));
            }
        }
    }
    // the kerbs' faces: every straight run of each block's, where it can be told from the road at all
    let kerbs: Draw = Arc::new(|pic, _, _| street::ground::kerbs(pic));
    for k in -SOUTH..BLOCKS {
        let near = stretch.blocks().any(|b| b == k);
        if stretch.past(block(k).0).min(stretch.past(block(k).1)) > 200.0 {
            continue;
        }
        for s in [-1.0, 1.0] {
            for (a, b, n) in kerb_runs(k, s) {
                let (long, along_the_avenue) = ((b.0 - a.0).hypot(b.1 - a.1), n[1] == 0.0);
                if !(near || along_the_avenue) {
                    continue;
                }
                let (mid, n3) = ([0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1)], [n[0], 0.0, n[1]]);
                let on = keep(Arc::new(move |l| dot(l.n, n3) > 0.995 && (dot(l.mid, n3) - (n[0] * mid[0] + n[1] * mid[1])).abs() < 0.04 && l.mid[1] < KERB + 0.02));
                let sheet = Sheet::upright(mid, n, 0.5 * long, (0.0, Y));
                let lines = along_the_avenue.then(|| spread(stretch, mid[1] - 0.5 * long, mid[1] + 0.5 * long, 2.5, sheet.along[2] < 0.0));
                jobs.push(Job { name: "kerb".into(), from: From::InFront(12.0), sheet, draw: kerbs.clone(), keep: Some(on), both: false, solid: false, cap: 160.0, cells: (2.5, 0.15), lines, wall: None, hole: None, tight: false });
            }
        }
    }
    jobs
}

// ------------------------------------------------------------------------------------------------- the houses
/// The three faces of a house that the film draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    Street,
    Near,
    Far,
}

/// Where a face of a house is: a corner of it on the ground, the way along it, the way it looks, and how long it is.
fn frame(b: &Building, face: Face) -> (V3, V3, V3, f64) {
    let (street, near, far) = b.frames();
    let deep = (b.x_back - b.x_face).abs();
    match face {
        Face::Street => (street.0, street.1, street.2, b.z1 - b.z0),
        Face::Near => (near.0, near.1, near.2, deep),
        Face::Far => (far.0, far.1, far.2, deep),
    }
}

/// A face of a house near by, a side at a time as far up as that is any use, and the fire escape that hangs on it.
pub fn face(b: &Building, which: Face) -> (Wall, Option<Escape>) {
    let (o, along, n, long) = frame(b, which);
    let wall = WallAt { n, d: dot(n, o) };
    debug_assert!(dot(wall.along(), along) > 0.999, "the film measures a face from the end that is on the left of whoever looks at it, as a sheet is");
    let (lay, word) = match which {
        Face::Street => (&b.lay, ""),
        Face::Near => (&b.lay_near, ", near side"),
        Face::Far => (&b.lay_far, ", far side"),
    };
    let start = dot(o, along);
    let name = format!("front {}{word}", b.seed);
    let iron = lay.escape.map(|(i, j)| {
        let more = if b.kind == street::buildings::Kind::Loft { 1.0 } else { 0.95 };
        Escape { name: format!("{name}, fire escape"), draw: house(b), wall, u: (start + lay.mid(i) - more, start + lay.mid(j) + more), floors: b.rows().iter().map(|r| r.0 + 0.2).collect(), high: LOW }
    });
    let on = iron.clone();
    let shops: Vec<(f64, f64, C)> = lay.shops.iter().map(|s| (start + s.u0, start + s.u1, rgb(street::face::SCHEMES[s.scheme].0))).collect();
    let frame = b.frame;
    let mid = add(o, along, 0.5 * long);
    let front = Wall {
        name, draw: house(b), mid: [mid[0], mid[2]], n: [n[0], n[2]], half: 0.5 * long, y: (Y, LOW.min(b.top)), cap: 160.0,
        but: Arc::new(move |s| on.as_ref().is_some_and(|e| e.is(s))),
        sides: Some(Arc::new(move |u| shops.iter().find(|s| u > s.0 && u < s.1).map_or(frame, |s| s.2))),
    };
    (front, iron)
}

/// A face of a house as it is from in front, flat: for one that is far off, or for as much of one as is high up.
fn flat(b: &Building, which: Face, y: (f64, f64)) -> Job {
    let (o, along, n, long) = frame(b, which);
    let mid = add(o, along, 0.5 * long);
    Job {
        name: "houses, flat".into(), from: From::InFront(30.0), sheet: Sheet::upright([mid[0], mid[2]], [n[0], n[2]], 0.5 * long, y), draw: house(b),
        keep: Some(keep(Arc::new(move |s| dot(s.n, n).abs() > 0.9))), both: false, solid: true, cap: 100.0, cells: (5.0, 4.0), lines: None, wall: None, hole: None, tight: false,
    }
}

fn the_houses(stretch: &Stretch, town: &Town, alley_walls: f64) -> (Vec<Job>, Vec<Round>) {
    let (mut jobs, mut rounds) = (vec![], vec![]);
    let all: Vec<&Building> = town.iter().filter_map(|m| if let Made::Building(b) = m { Some(b) } else { None }).collect();
    for b in &all {
        if stretch.past(b.z0).min(stretch.past(b.z1)) > FAR {
            continue;
        }
        let near = stretch.off(spans(b.boxes()[0])) < NEAR_BY;
        // how high the house next to it stands against a side of it: none at a corner, where the side is a front
        let next = |z: f64| all.iter().filter(|o| o.side == b.side && ((o.z0 - z).abs() < 0.05 || (o.z1 - z).abs() < 0.05) && o.z0 != b.z0).map(|o| o.top).fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.max(t))));
        for which in [Face::Street, Face::Near, Face::Far] {
            let (open, beside) = match which {
                Face::Street => (true, None),
                Face::Near => (b.open_near, next(b.z0)),
                Face::Far => (b.open_far, next(b.z1)),
            };
            // the alley's own walls are its own list's, as high as that paints them
            let of_the_alley = b.side > 0.0 && ((which == Face::Near && b.z0 == Z1) || (which == Face::Far && b.z1 == Z0));
            let from = if of_the_alley { Some(alley_walls) } else if open { None } else { Some(beside.unwrap_or(Y).max(Y)) };
            match from {
                None if near => {
                    let (wall, iron) = face(b, which);
                    jobs.extend(wall.jobs());
                    if let Some((more, ladder)) = iron.map(|iron| iron.jobs()) {
                        jobs.extend(more);
                        rounds.extend(ladder);
                    }
                    if b.top > LOW {
                        jobs.push(flat(b, which, (LOW, b.top.min(HIGH))));
                    }
                }
                None => jobs.push(flat(b, which, (Y, b.top.min(HIGH)))),
                Some(low) if low < b.top - 0.5 => jobs.push(flat(b, which, (low, b.top.min(HIGH)))),
                Some(_) => {}
            }
        }
    }
    (jobs, rounds)
}

/// The towers behind the houses, a row at a time: each row's faces towards the avenue stand in one line.
fn the_towers(stretch: &Stretch, town: &Town) -> Vec<Job> {
    let (za, zb) = (stretch.z.0 - FAR, stretch.z.1 + FAR);
    let face_of = |m: &Made| stands(m).map(|v| (v * 10.0).round() / 10.0);
    // each row, and how high the tallest of it stands
    let mut rows: Vec<(f64, f64, f64)> = vec![];
    for m in town.iter().filter(|m| matches!(m, Made::Tower(_))) {
        let s = face_of(m);
        let (side, x) = if s[0] > 0.0 { (1.0, s[0]) } else { (-1.0, s[1]) };
        if x.abs() > WALL + 1.0 && s[3] > za && s[2] < zb {
            match rows.iter_mut().find(|r| (r.0, r.1) == (side, x)) {
                Some(r) => r.2 = r.2.max(top_of(m)),
                None => rows.push((side, x, top_of(m))),
            }
        }
    }
    rows.iter().map(|&(side, x, top)| {
        // a whole number of the cells it is cut into
        let top = ((top / 6.0).ceil() * 6.0).clamp(HIGH, TALL);
        let draw: Draw = Arc::new(move |pic, town, stuff| {
            for it in in_turn(&pic.eye.clone(), town, stuff, &owners(town)).0 {
                if let It::Made(i) = it {
                    let s = stands(&town[i]).map(|v| (v * 10.0).round() / 10.0);
                    if matches!(town[i], Made::Tower(_)) && (if side > 0.0 { s[0] } else { s[1] }) == x {
                        town[i].draw(pic);
                    }
                }
            }
        });
        Job {
            name: "towers".into(), from: From::InFront(40.0), sheet: Sheet::upright([x, 0.5 * (za + zb)], [-side, 0.0], 0.5 * (zb - za), (0.0, top)), draw,
            keep: Some(keep(Arc::new(|s| s.n[0].abs() > 0.9))), both: false, solid: false, cap: 100.0, cells: (11.0, 6.0), lines: None, wall: None, hole: None, tight: false,
        }
    }).collect()
}

/// The walls of the towers that look up the avenue or down it, each where it stands: a tower is seen over the houses
/// from far up the street, and behind the towers that line a street across. Those that stand on the line of a street
/// across the stretch are that street's own.
fn the_ends_of_towers(stretch: &Stretch, town: &Town) -> Vec<Job> {
    let lines: Vec<f64> = stretch.crossings().iter().flat_map(|z| [z - CROSS, z + CROSS]).collect();
    let mut jobs = vec![];
    for (i, m) in town.iter().enumerate() {
        let Made::Tower(t) = m else { continue };
        if stretch.past(t.z0).min(stretch.past(t.z1)) > ASIDE {
            continue;
        }
        for part in &t.parts {
            let [x0, x1, z0, z1, low, high] = *part;
            for (z, n) in [(z0, -1.0), (z1, 1.0)] {
                // seen from somewhere on the stretch at all, and not the side of a street across it
                let seen = if n > 0.0 { z < stretch.z.1 } else { z > stretch.z.0 };
                if !seen || low >= TALL || lines.iter().any(|line| (line - z).abs() < 0.5) {
                    continue;
                }
                let draw: Draw = Arc::new(move |pic, town, _| town[i].draw(pic));
                jobs.push(Job {
                    name: "towers, their ends".into(), from: From::InFront(40.0), sheet: Sheet::upright([0.5 * (x0 + x1), z], [0.0, n], 0.5 * (x1 - x0), (low, high.min(TALL))), draw,
                    keep: Some(keep(Arc::new(move |l| l.n[2] * n > 0.9 && (l.mid[2] - z).abs() < 0.5))), both: false, solid: false, cap: 100.0, cells: (11.0, 6.0), lines: None, wall: None, hole: None,
                    tight: false,
                });
            }
        }
    }
    jobs
}

/// The walls of the streets across, beyond the houses at their corners, as they are from the middle of the avenue:
/// whatever of the town stands behind the line of each.
fn the_sides_of_streets(stretch: &Stretch, town: &Town) -> Vec<Job> {
    let mut jobs = vec![];
    for z in stretch.crossings() {
        for (line, n) in [(z - CROSS, 1.0), (z + CROSS, -1.0)] {
            for s in [-1.0, 1.0] {
                // from the back of the house at the corner
                let back = town.iter().filter_map(|m| if let Made::Building(b) = m { Some(b) } else { None })
                    .filter(|b| b.side == s && ((b.z0 - line).abs() < 0.05 || (b.z1 - line).abs() < 0.05)).map(|b| b.x_back.abs()).fold(WALL, f64::max);
                let draw: Draw = Arc::new(move |pic, town, stuff| {
                    for it in in_turn(&pic.eye.clone(), town, stuff, &owners(town)).0 {
                        if let It::Made(i) = it {
                            let at = stands(&town[i]);
                            let behind = if n > 0.0 { at[2] < line + 0.5 } else { at[3] > line - 0.5 };
                            if matches!(town[i], Made::Tower(_)) && behind && at[0] * s > 0.0 {
                                town[i].draw(pic);
                            }
                        }
                    }
                });
                // as high as the tallest tower that stands on the line
                let top = town.iter().filter(|m| {
                    let at = stands(m);
                    matches!(m, Made::Tower(_)) && at[0] * s > 0.0 && ((at[2] - line).abs() < 0.5 || (at[3] - line).abs() < 0.5)
                }).map(top_of).fold(HIGH, f64::max);
                let top = ((top / 6.0).ceil() * 6.0).min(TALL);
                // the walls that stand on the line itself, and whatever is no wall: every other wall of a tower is a side
                // of its own, where it stands
                let on_the_line = keep(Arc::new(move |l| (l.n[0].abs() < 0.9 && l.n[2].abs() < 0.9) || (l.n[2] * n > 0.9 && (l.mid[2] - line).abs() < 0.5)));
                jobs.push(Job {
                    name: "town down a street across".into(), from: From::Spot([0.0, EYE_Y, z]), sheet: Sheet::upright([s * 0.5 * (back + EDGE), line], [0.0, n], 0.5 * (EDGE - back), (0.0, top)), draw,
                    keep: Some(on_the_line), both: false, solid: false, cap: 100.0, cells: (15.0, 6.0), lines: None, wall: None, hole: None, tight: false,
                });
            }
        }
    }
    jobs
}

/// What stands on the roofs of the houses, which shows against the sky from far down the street: the house over the
/// stairs and the vents a side at a time, each where it is, and a water tank on its legs as one picture that turns.
fn the_roofs(ground: &Ground, stretch: &Stretch, town: &Town) -> (Vec<Job>, Vec<Round>) {
    let one_roof = |i: usize| -> (Vec<Job>, Vec<Round>) {
        let none = (vec![], vec![]);
        let Made::Building(b) = &town[i] else { return none };
        // those further off are in the pictures of what is too far off for sides of its own
        if stretch.past(b.z0).min(stretch.past(b.z1)) > FAR - 30.0 {
            return none;
        }
        let (x0, x1, z0, z1, top) = (b.x_face.min(b.x_back), b.x_face.max(b.x_back), b.z0, b.z1, b.top);
        let spots = [[0.5 * (x0 + x1), 0.5 * (z0 + z1)], [x0 + 2.0, z0 + 2.0], [x1 - 2.0, z0 + 2.0], [x0 + 2.0, z1 - 2.0], [x1 - 2.0, z1 - 2.0]];
        if !spots.iter().any(|p| [1.5, 4.0, 8.0].iter().any(|up| ground.seen([p[0], top + up, p[1]]))) {
            return none;
        }
        // what is above the roof and well inside its edges: the tops of things are seen by nobody
        let on_it = move |l: &Lying| {
            let c = if l.round { l.mid } else { l.centre };
            c[1] > top - 0.2 && c[0] > x0 + 1.0 && c[0] < x1 - 1.0 && c[2] > z0 + 0.05 && c[2] < z1 - 0.05 && (l.round || l.n[1].abs() < 0.9)
        };
        let draw: Draw = Arc::new(move |pic, town, _| town[i].draw(pic));
        let middle = [0.5 * (x0 + x1), top + 1.5, 0.5 * (z0 + z1)];
        let looks: Vec<V3> = (0..8).map(|k| {
            let a = (22.5 + 45.0 * k as f64).to_radians();
            [middle[0] + 30.0 * a.cos(), top + 12.0, middle[2] + 30.0 * a.sin()]
        }).collect();
        // a tank stands on legs, which are lines: where those are is where it is
        let (mut pic, town_, stuff_) = alley::set_up_for(Eye::new(looks[0], middle, 40.0), "night", true, true).expect("a night");
        draw(&mut pic, &town_, &stuff_);
        let legs: Vec<V3> = lying(&pic).iter().flatten().filter(|l| l.round && on_it(l)).map(|l| l.mid).collect();
        let tank = (!legs.is_empty()).then(|| middle_of(&legs));
        let of_the_tank = move |l: &Lying| {
            let c = if l.round { l.mid } else { l.centre };
            tank.is_some_and(|t: V3| (c[0] - t[0]).hypot(c[2] - t[2]) < 2.6)
        };
        let sides = unfold(&draw, &looks, middle, &|l| on_it(l) && !l.round && !of_the_tank(l), 0.01, 12.0, true);
        let jobs = hung(&format!("roof {i}"), &draw, &Arc::new(sides));
        let rounds = tank.and_then(|t| {
            let its = keep(Arc::new(move |l| on_it(l) && of_the_tank(l)));
            stood(ground, &format!("the tank of roof {i}"), [t[0] - 0.3, t[0] + 0.3, t[2] - 0.3, t[2] + 0.3], draw.clone(), Some(its), Standing { high: Some(top + 4.0), ..Default::default() })
        });
        (jobs, rounds.into_iter().collect())
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<std::sync::Mutex<(Vec<Job>, Vec<Round>)>> = town.iter().map(|_| Default::default()).collect();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= town.len() {
                    break;
                }
                *done[i].lock().unwrap() = one_roof(i);
            });
        }
    });
    let (mut jobs, mut rounds) = (vec![], vec![]);
    for d in done {
        let (more, round) = d.into_inner().unwrap();
        jobs.extend(more);
        rounds.extend(round);
    }
    (jobs, rounds)
}

fn middle_of(spots: &[V3]) -> V3 {
    let n = spots.len() as f64;
    [0, 1, 2].map(|k| spots.iter().map(|p| p[k]).sum::<f64>() / n)
}

// ---------------------------------------------------------------------------------- what stands in the street
fn the(i: usize) -> Draw {
    Arc::new(move |pic, _, stuff| stuff[i].draw(pic))
}

/// The corners of what is drawn on a picture, in dots of the canvas.
fn reach(pic: &Pic) -> Option<[f64; 4]> {
    let mut r = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    let mut hold = |x: f64, y: f64, by: f64| {
        r = [r[0].min(x - by), r[1].max(x + by), r[2].min(y - by), r[3].max(y + by)];
    };
    for op in &pic.ops {
        match op {
            Op::Fill(_, form) => street::raster::runs(form).concat().iter().for_each(|p| hold(p.0, p.1, 0.0)),
            Op::Stroke { form, width, .. } => street::raster::runs(form).concat().iter().for_each(|p| hold(p.0, p.1, 0.5 * width)),
            Op::Soft { marks, blur, .. } => marks.iter().for_each(|m| hold(4.0 * m.0, 4.0 * m.1, 4.0 * (m.2 + 3.0 * blur))),
            _ => {}
        }
    }
    (r[0] < r[1]).then_some(r)
}

/// How far one of the street's things reaches to either side of the middle of its foot, how low and how high, as it is
/// seen from somewhere.
/// `aim`: how high up the camera looks at it.
fn seen_as(mid: [f64; 2], aim: f64, from: V3, draw: &Draw, keep: Option<&Keep>) -> Option<(f64, f64, f64, f64)> {
    let (dx, dz) = (from[0] - mid[0], from[2] - mid[1]);
    let off = dx.hypot(dz);
    let (mut pic, town, stuff) = alley::set_up_for(Eye::new(from, [mid[0], aim, mid[1]], 60.0), "night", true, true).expect("a night");
    draw(&mut pic, &town, &stuff);
    if let Some(keep) = keep {
        let wanted = keep(&pic);
        let mut wanted = wanted.iter();
        pic.ops.retain(|_| *wanted.next().unwrap());
    }
    let r = reach(&pic)?;
    // on the plane through the middle of it that faces whoever looks
    let plane = WallAt { n: [dx / off, 0.0, dz / off], d: (dx * mid[0] + dz * mid[1]) / off };
    let on = |x: f64, y: f64| {
        let way = pic.eye.way(x, y);
        add(from, way, (plane.d - dot(plane.n, from)) / dot(plane.n, way))
    };
    let (a, b) = (on(r[0], r[2]), on(r[1], r[3]));
    let u = |p: V3| dot(sub(p, [mid[0], 0.0, mid[1]]), plane.along());
    let room = 0.1 + 0.01 * off;
    Some((u(a) - room, u(b) + room, (b[1] - room).max(-0.2), a[1] + room))
}

/// The way the sun is in the plan, or the moon, in degrees: a post is lighter on the side that is turned to it.
fn sun_way() -> f64 {
    static WAY: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *WAY.get_or_init(|| {
        let (pic, _, _) = alley::set_up_for(Eye::new([0.0, EYE_Y, 0.0], [0.0, EYE_Y, 10.0], 60.0), "night", true, true).expect("a night");
        pic.light.sun[2].atan2(pic.light.sun[0]).to_degrees()
    })
}

/// What kind of cut-out something is to be.
#[derive(Clone, Copy, Default)]
struct Standing {
    /// Nothing about it is flat.
    shapeless: bool,
    /// It is a glow; and if it is on a face, the way that face looks in the plan, in degrees. A glow has no edge,
    /// however small it is, and it is lit as whatever is behind it is. One on a face the film draws only from in front
    /// of that face; and how wide it spreads goes by how far off it is seen from, so it is painted from as near as it
    /// is mostly seen.
    glow: Option<Option<f64>>,
    /// It is a post of something that is hung a side at a time: a side that passes through it, as a sign on a post
    /// does, is in front of it from either side, as the film paints it.
    of_sides: bool,
    /// It stands on a roof, and this is how high the middle of it is: it is seen from wherever that is in the picture,
    /// which is from far off.
    high: Option<f64>,
}

/// One of the street's things as a cut-out, painted from as many ways round as it is seen from by much of a turn.
/// `shapeless`: nothing about it is flat.
fn standing(ground: &Ground, name: &str, at: [f64; 4], draw: Draw, keep: Option<Keep>, shapeless: bool) -> Option<Round> {
    stood(ground, name, at, draw, keep, Standing { shapeless, ..Default::default() })
}

fn stood(ground: &Ground, name: &str, at: [f64; 4], draw: Draw, keep: Option<Keep>, kind: Standing) -> Option<Round> {
    use std::f64::consts::TAU;
    let (shapeless, glow, faces) = (kind.shapeless, kind.glow.is_some(), kind.glow.flatten());
    let mid = [0.5 * (at[0] + at[1]), 0.5 * (at[2] + at[3])];
    // from where it is seen: a place in eight will do to tell
    let at_height = kind.high.unwrap_or(EYE_Y);
    let from: Vec<[f64; 2]> = ground.stands.iter().step_by(8).filter(|s| {
        let off = (s[0] - mid[0]).hypot(s[1] - mid[1]);
        off < FAR && at_height - EYE_Y < UP_DOWN * off && ground.sees(**s, [mid[0], at_height, mid[1]])
    }).copied().collect();
    let nearest = from.iter().map(|s| (s[0] - mid[0]).hypot(s[1] - mid[1])).fold(f64::MAX, f64::min);
    if from.is_empty() {
        return None;
    }
    // the widest gap in the ways it is seen from, and the turn that is left
    let mut ways: Vec<f64> = from.iter().map(|s| (s[1] - mid[1]).atan2(s[0] - mid[0])).collect();
    ways.sort_by(f64::total_cmp);
    let (mut gap, mut after) = (ways[0] + TAU - ways[ways.len() - 1], ways[0]);
    for w in ways.windows(2) {
        if w[1] - w[0] > gap {
            (gap, after) = (w[1] - w[0], w[1]);
        }
    }
    let round = (TAU - gap).to_degrees();
    // what it looks like from four ways round, beginning in the middle of where it is seen from, and so what it is
    let to = after + 0.5 * (TAU - gap);
    let towards = |a: f64, off: f64| [mid[0] + off * a.cos(), EYE_Y, mid[1] + off * a.sin()];
    let aim = kind.high.unwrap_or(3.0);
    // what is on a roof is looked at from as far off as it is seen from at the nearest: from nearer it is over the
    // top of any picture
    let round_it = if kind.high.is_some() { nearest.max(24.0) } else { 24.0 };
    let looks: Vec<(f64, f64, f64, f64)> = (0..4).filter_map(|k| seen_as(mid, aim, towards(to + 0.25 * TAU * k as f64, round_it), &draw, keep.as_ref())).collect();
    let widest = looks.iter().map(|l| l.1 - l.0).fold(0.0, f64::max);
    if looks.is_empty() {
        return None;
    }
    // a post is the same from every way: one picture of it, that turns to face whoever looks, is all of them
    let same = |of: fn(&(f64, f64, f64, f64)) -> f64| looks.iter().map(of).fold(f64::MIN, f64::max) - looks.iter().map(of).fold(f64::MAX, f64::min) < 0.04;
    let a_post = looks.len() == 4 && same(|l| l.0) && same(|l| l.1) && same(|l| l.2) && same(|l| l.3);
    // a tree is all leaves: what is wider than a body and has nothing flat about it is as good from fewer ways round, and
    // less sharp; and so is whatever is wide, of which each picture is a great deal
    let soft = glow || (shapeless && widest > 2.0);
    // what is behind a glow changes fast as one goes round it, and what is close behind one on a face faster
    let each: f64 = if faces.is_some() { 12.0 } else if !glow && (soft || widest > 4.0) { 30.0 } else { 20.0 };
    let all_round = round > 300.0;
    // A post near by, seen from all round, is four pictures: the film lights the side of it that is turned to the sun,
    // which is its left from one half of all the ways round and its right from the other.
    let lit_post = a_post && !glow && !shapeless && all_round && nearest <= 28.0;
    // one picture that turns will do for what is far off, or seen from one side only, or the same from every way: but
    // not for a glow, which is lit as whatever is behind it is from each way
    let one = if glow { round < 16.0 } else { nearest > 28.0 || round < 16.0 || a_post };
    let n = if lit_post { 4 } else if one { 1 } else if all_round { (360.0 / each).round() as usize } else { 1 + (round / each).ceil() as usize };
    let (first, step) = if n == 1 {
        (to.to_degrees(), 1.0)
    } else if lit_post {
        // one picture goes over into the next where the light changes sides
        ((sun_way() + 45.0).rem_euclid(90.0), 90.0)
    } else if all_round {
        // a glow on a face: one picture goes over into the next in the plane of the face, so that whoever stands
        // behind the face is shown a picture painted from behind it, which has no glow on it
        let each = 360.0 / n as f64;
        (faces.map_or(0.0, |faces| (faces + 90.0 - 0.5 * each).rem_euclid(each)), each)
    } else {
        (after.to_degrees(), round / (n - 1) as f64)
    };
    // painted from far enough off that it is as it is from most places, and from where it is seen if that is one place
    // a glow on a face from about as far as across the street: what is close behind it is then behind the same part
    // of it from there, and from nearer a part of it that is strong over something dark only falls short of its edge
    let away = if faces.is_some() { 16.0 } else if n == 1 { nearest.max(24.0).min(from.iter().map(|s| (s[0] - mid[0]).hypot(s[1] - mid[1])).fold(0.0, f64::max)).max(6.0) } else { 24.0 };
    let mut all: Option<(f64, f64, f64, f64)> = None;
    for k in 0..n {
        let a = (first + step * k as f64).to_radians();
        if let Some(r) = seen_as(mid, aim, towards(a, away), &draw, keep.as_ref()) {
            all = Some(all.map_or(r, |q| (q.0.min(r.0), q.1.max(r.1), q.2.min(r.2), q.3.max(r.3))));
        }
    }
    let (ua, ub, low, high) = all?;
    let (ua, ub) = if a_post { (-ub.max(-ua), ub.max(-ua)) } else { (ua, ub) };
    let (name, cap) = (name.to_string(), if a_post && !shapeless { POST } else if soft { 64.0 } else { 128.0 });
    // a glow is lit as whatever is behind it is, and is seen in front of what it glows on from whichever way; a post
    // stands a little behind its own middle, so that a side through its middle is in front of it
    // a glow on a face is in front of what the face is part of; one that hangs in the air, of all it hangs from
    let (across, behind, reach) = (f64::INFINITY, glow, if faces.is_some() { 0.25 } else if glow { 0.5 } else if kind.of_sides && a_post { -0.03 } else { 0.0 });
    if n == 1 {
        // the middle of what is seen of it, and not of its foot
        let (n, by) = ([to.cos(), to.sin()], if a_post { 0.0 } else { 0.5 * (ua + ub) });
        return Some(Round { name, at: [mid[0] - n[1] * by, mid[1] + n[0] * by], wide: ub - ua, y: (low, high), reach, ways: (first, step, 1), off: away, across, draw, keep, cap, behind });
    }
    Some(Round { name, at: mid, wide: 2.0 * ub.max(-ua), y: (low, high), reach, ways: (first, step, n), off: away, across, draw, keep, cap, behind })
}

/// Whether anything of a thing is ever in sight.
fn in_sight(ground: &Ground, at: [f64; 4], top: f64) -> bool {
    let (mx, mz) = (0.5 * (at[0] + at[1]), 0.5 * (at[2] + at[3]));
    [[mx, mz], [at[0], at[2]], [at[1], at[2]], [at[0], at[3]], [at[1], at[3]]].iter().any(|p| [0.3, 0.5 * top, top].iter().any(|y| ground.seen([p[0], *y, p[1]])))
}

/// How much of a thing may be lost when it is taken apart, for it still to be taken apart: what neither lies on a flat
/// side of it nor faces whoever looks. And how much of it must lie on flat sides: with less, it has none to speak of.
const FLAT: f64 = 0.1;
const MOSTLY: f64 = 0.5;

/// How far apart in the plan two shapes that lie on no side of a thing are parts of two things, and not of one.
const APART: f64 = 0.3;

/// How far over in the plan a line may lean and still stand, as a post does: one that leans further lies along something.
const LEANS: f64 = 0.12;

/// How many dots a metre a post is worth, which is one narrow picture: whoever walks by stands right next to it.
const POST: f64 = 320.0;

/// An upright plane that bars of a thing lie in: the way it faces in the plan, how far that way it is, from where to
/// where along it they reach, and from how low to how high.
#[derive(Clone, Copy, Debug)]
struct Bars {
    n: [f64; 2],
    d: f64,
    u: (f64, f64),
    y: (f64, f64),
}

impl Bars {
    /// The two ends of a line that does not stand upright, and how thick it is: whatever leans further than a post may.
    fn line(s: &Lying) -> Option<(V3, V3, f64)> {
        let (a, b) = s.ends?;
        ((b[0] - a[0]).hypot(b[2] - a[2]) > LEANS).then_some((a, b, s.half + 0.02))
    }

    /// The upright plane through a line, with as much of the plane as the line takes up.
    fn through((a, b, room): (V3, V3, f64)) -> Bars {
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let long = dx.hypot(dz);
        let n = [-dz / long, dx / long];
        let mut bars = Bars { n, d: n[0] * a[0] + n[1] * a[2], u: (f64::MAX, f64::MIN), y: (f64::MAX, f64::MIN) };
        bars.take((a, b, room));
        bars
    }

    fn along(&self, p: V3) -> f64 {
        -self.n[1] * p[0] + self.n[0] * p[2]
    }

    /// Whether a line lies in it, from end to end.
    fn holds(&self, (a, b, _): (V3, V3, f64)) -> bool {
        [a, b].iter().all(|p| (self.n[0] * p[0] + self.n[1] * p[2] - self.d).abs() < 0.08)
    }

    fn take(&mut self, (a, b, room): (V3, V3, f64)) {
        let (ua, ub) = (self.along(a), self.along(b));
        self.u = (self.u.0.min(ua.min(ub) - room), self.u.1.max(ua.max(ub) + room));
        self.y = (self.y.0.min(a[1].min(b[1]) - room), self.y.1.max(a[1].max(b[1]) + room));
    }

    /// Which of some planes a shape lies in, if it is a line that lies in any: the first of them that holds it.
    fn of(all: &[Bars], s: &Lying) -> Option<usize> {
        let line = Bars::line(s)?;
        all.iter().position(|b| b.holds(line))
    }
}

/// Where in the plan a shape is: what faces whoever looks is where the film says the middle of it is, whichever way it
/// is looked at from.
fn place_of(s: &Lying) -> [f64; 2] {
    if s.round { [s.mid[0], s.mid[2]] } else { [s.centre[0], s.centre[2]] }
}

/// What a thing comes apart into.
struct Apart {
    /// Its flat sides.
    sides: Vec<Side>,
    /// How much of what it is drawn with that has edges lies on those, and how much neither lies on one nor faces
    /// whoever looks: by how much room each shape takes up, from two of the places it is looked at from.
    flat: f64,
    lost: f64,
    /// How much of all it is drawn with lies on no side: what has no edge lies on none, and nowhere.
    loose: f64,
    /// Where in the plan what lies on no side stands, a place for each post of it.
    posts: Vec<[f64; 2]>,
    /// The planes its bars lie in: those of its lines that lie on no side and do not stand upright.
    bars: Vec<Bars>,
    /// Where in the plan each glow of it is, and its steam.
    glows: Vec<Lit>,
}

/// A place where a thing glows or steams.
#[derive(Clone, Copy)]
struct Lit {
    at: [f64; 2],
    /// The way the face it is on looks in the plan, in degrees, if it is on an upright one.
    faces: Option<f64>,
    /// It is steam, which the film lays over what is behind it; a glow lightens what is behind it.
    steam: bool,
}

/// Which of the places in the plan where a thing glows a glow belongs to that is found somewhere: the nearest. Where
/// one is found is only roughly where it is: on whatever flat shape is behind the middle of it from the camera.
/// `steam`: among the places of its steam, or of its glows.
fn glow_of(glows: &[Lit], steam: bool, found: Option<(V3, V3)>, mid: V3) -> Option<usize> {
    let at = found.map_or(mid, |f| f.0);
    let off = |g: &usize| (glows[*g].at[0] - at[0]).hypot(glows[*g].at[1] - at[2]);
    (0..glows.len()).filter(|g| glows[*g].steam == steam).min_by(|a, b| off(a).total_cmp(&off(b)))
}

fn comes_apart(draw: &Draw, looks: &[V3], mid: V3) -> Apart {
    let sides = unfold(draw, looks, mid, &|_| true, 0.01, 12.0, true);
    let (mut on, mut facing, mut neither, mut soft) = (0.0, 0.0, 0.0, 0.0);
    let (mut posts, mut lines): (Vec<[f64; 2]>, Vec<(V3, V3, f64)>) = (vec![], vec![]);
    // each glow as each of the two cameras has it: the way to its middle, and the face behind that, if there is one
    let mut lit: Vec<Vec<((V3, V3), Option<(V3, V3)>, bool)>> = vec![];
    for at in [looks[0], looks[looks.len() / 2 + 1]] {
        let (mut pic, town, stuff) = alley::set_up_for(Eye::new(at, mid, 40.0), "night", true, true).expect("a night");
        draw(&mut pic, &town, &stuff);
        let eye = pic.eye.at;
        lit.push(unfold::glow_ways(&pic).into_iter().zip(unfold::glows(&pic)).zip(&pic.ops).filter_map(|((way, face), op)| Some(((eye, way?), face, matches!(op, Op::Soft { glow: false, .. })))).collect());
        for (op, lies) in pic.ops.iter().zip(lying(&pic)) {
            match (op, lies) {
                (_, Some(s)) if whose(&sides, &s).is_some() => on += s.area,
                (_, Some(s)) => {
                    if s.round { facing += s.area } else { neither += s.area }
                    match Bars::line(&s) {
                        Some(line) => lines.push(line),
                        None if !posts.iter().any(|at| (at[0] - place_of(&s)[0]).hypot(at[1] - place_of(&s)[1]) < APART) => posts.push(place_of(&s)),
                        None => {}
                    }
                }
                (Op::Soft { marks, .. }, _) => {
                    // a mark is so many quarter-size dots of the canvas round
                    soft += marks.iter().map(|m| { let r = 4.0 * m.2 * 12.0 / pic.eye.f; std::f64::consts::PI * r * r }).sum::<f64>();
                }
                (Op::Fill(..) | Op::Stroke { .. }, None) => neither += 0.01,
                _ => {}
            }
        }
    }
    // Where each glow is. Seen by both cameras, it is where the two ways to it meet. One that only one of them is
    // shown, as a light is that shines one way, is on the face behind the middle of it; and steam is nowhere that can
    // be told, but about the middle of it all.
    let mut found: Vec<(V3, Option<V3>, bool)> = vec![];
    if lit[0].len() == lit[1].len() {
        for (a, b) in lit[0].iter().zip(&lit[1]) {
            let (at, apart) = unfold::where_they_meet(a.0, b.0);
            let face = [a.1, b.1].into_iter().flatten().find(|f| street::python::dist(f.0, at) < 0.4).map(|f| f.1);
            found.push(if apart < 0.5 { (at, face, a.2) } else { (mid, None, a.2) });
        }
    } else {
        found.extend(lit.iter().flatten().map(|(_, face, steam)| face.map_or((mid, None, *steam), |f| (f.0, Some(f.1), *steam))));
    }
    let mut glows: Vec<Lit> = vec![];
    for (at, face, steam) in found {
        // another place, if it is well away from every place so far of its kind
        if !glows.iter().any(|g| g.steam == steam && (g.at[0] - at[0]).hypot(g.at[1] - at[2]) < 2.0 * APART) {
            // the way an upright face looks; what glows on no face, or on a level one, glows all round
            glows.push(Lit { at: [at[0], at[2]], faces: face.filter(|n| n[1].abs() < 0.5).map(|n| n[2].atan2(n[0]).to_degrees()), steam });
        }
    }
    // the longest line says best which way its plane runs
    let long = |l: &(V3, V3, f64)| (l.1[0] - l.0[0]).hypot(l.1[2] - l.0[2]);
    lines.sort_by(|a, b| long(b).total_cmp(&long(a)));
    let mut bars: Vec<Bars> = vec![];
    for line in lines {
        match bars.iter_mut().find(|b| b.holds(line)) {
            Some(b) => b.take(line),
            None => bars.push(Bars::through(line)),
        }
    }
    let (hard, all) = (on + facing + neither, on + facing + neither + soft);
    Apart {
        sides, posts, bars, glows,
        flat: if hard > 0.0 { on / hard } else { 0.0 },
        lost: if hard > 0.0 { neither / hard } else { 0.0 },
        loose: if all > 0.0 { (all - on) / all } else { 1.0 },
    }
}

/// The flat sides of a thing, each to be painted from straight in front of it.
fn hung(name: &str, draw: &Draw, all: &Arc<Vec<Side>>) -> Vec<Job> {
    (0..all.len()).map(|i| {
        let sides = all.clone();
        Job {
            name: name.to_string(), from: From::InFront(12.0), sheet: all[i].sheet(0.012), draw: draw.clone(), keep: Some(keep(Arc::new(move |s| is_on(&sides, s, i)))),
            both: false, solid: false, cap: 160.0, cells: (1.2, 1.0), lines: None, wall: None, hole: None, tight: true,
        }
    }).collect()
}

/// The bars of a thing that lie in one upright plane, as a sheet in that plane for each side it is seen from: an arm
/// that reaches out over the road is as long as it is from wherever it is looked at.
fn along(name: &str, draw: &Draw, sides: &Arc<Vec<Side>>, all: &Arc<Vec<Bars>>, k: usize) -> [Job; 2] {
    let bars = all[k];
    [1.0, -1.0].map(|way| {
        let (sides, all) = (sides.clone(), all.clone());
        let mid = 0.5 * (bars.u.0 + bars.u.1);
        let on = keep(Arc::new(move |s| whose(&sides, s).is_none() && Bars::of(&all, s) == Some(k)));
        Job {
            name: name.to_string(), from: From::InFront(12.0), draw: draw.clone(), keep: Some(on),
            sheet: Sheet::upright([bars.n[0] * bars.d - bars.n[1] * mid, bars.n[1] * bars.d + bars.n[0] * mid], [bars.n[0] * way, bars.n[1] * way], 0.5 * (bars.u.1 - bars.u.0), bars.y),
            both: false, solid: false, cap: 160.0, cells: (1.2, 1.0), lines: None, wall: None, hole: None, tight: false,
        }
    })
}

/// One of the things that stand in the street. What is mostly flat sides is hung a side at a time, if it is near by:
/// with a cut-out for each post of it, a sheet for the bars that reach out from it, and a cut-out for its glow or its
/// steam. Anything else is a cut-out, and the post it stands on a cut-out of its own.
fn one(ground: &Ground, stretch: &Stretch, i: usize, at: [f64; 4], kind: Kind) -> (Vec<Job>, Vec<Round>) {
    let mid = [0.5 * (at[0] + at[1]), 0.5 * (at[2] + at[3])];
    let off = stretch.off(at);
    let none = (vec![], vec![]);
    if in_the_alley(at) || stretch.past(mid[1]) > FAR || (kind.walks && off < TOO_STILL) {
        return none; // the alley's own, never seen, or somebody
    }
    if kind.of_a_house && off > 110.0 {
        return none; // too far off to matter
    }
    if !in_sight(ground, at, kind.top.max(3.0)) {
        return none;
    }
    let name = format!("thing {i}");
    let mut shapeless = false;
    if off < NEAR_BY {
        let middle = [mid[0], if kind.of_a_house { 1.8 } else { 0.6 * kind.top.max(1.0) }, mid[1]];
        let looks = round_about(middle, 9.0);
        let apart = comes_apart(&the(i), &looks, middle);
        if std::env::var("BAKER_SAYS").is_ok() {
            eprintln!("thing {i:3} at {:6.2} {:6.2}: {:.2} of it lies on flat sides and {:.2} is lost when it is taken apart, {:.2} of all it is drawn with lies on none; {} posts, {} sheets of bars, {} glows{}{}", mid[0], mid[1], apart.flat,
                      apart.lost, apart.loose, apart.posts.len(), apart.bars.len(), apart.glows.len(), if kind.of_a_house { ", part of a house" } else { "" }, if kind.top > 0.0 { ", solid" } else { "" });
        }
        // mostly flat sides, or a few posts and what they carry, as a lamp is: but not a tree, whose every leaf would be
        // a thing of its own
        if apart.lost < FLAT && (apart.flat >= MOSTLY || apart.posts.len() <= 4) {
            let (flat, bars) = (Arc::new(apart.sides), Arc::new(apart.bars));
            let mut jobs = hung(&name, &the(i), &flat);
            jobs.extend((0..bars.len()).flat_map(|k| along(&name, &the(i), &flat, &bars, k)));
            // what lies on none of its sides and in no such plane stands where it stands, as a cut-out of its own: each
            // post of a canopy
            let mut rounds: Vec<Round> = apart.posts.iter().filter_map(|post| {
                let (sides, post) = (flat.clone(), *post);
                let rest = keep(Arc::new(move |s| whose(&sides, s).is_none() && Bars::line(s).is_none() && (post[0] - place_of(s)[0]).hypot(post[1] - place_of(s)[1]) < APART));
                // it stands in the very plane of whichever upright side of the thing passes through it, so that the
                // game can tell that the side is not behind it
                let mut at = post;
                for _ in 0..3 {
                    for side in flat.iter().filter(|side| side.n[1].abs() < 0.1) {
                        let (out, along) = (side.n[0] * at[0] + side.n[2] * at[1] - side.d, side.along[0] * at[0] + side.along[2] * at[1]);
                        if out.abs() < 0.03 && along > side.u.0 - 0.05 && along < side.u.1 + 0.05 {
                            at = [at[0] - side.n[0] * out, at[1] - side.n[2] * out];
                        }
                    }
                }
                stood(ground, &format!("what is left of thing {i}"), [at[0] - 0.3, at[0] + 0.3, at[1] - 0.3, at[1] + 0.3], the(i), Some(rest), Standing { of_sides: true, ..Default::default() })
            }).collect();
            // and each glow of it where it glows, or its steam: that is round from every way
            for g in 0..apart.glows.len() {
                let (glows, Lit { at, faces, steam }) = (apart.glows.clone(), apart.glows[g]);
                // which marks are this place's: all of its kind where it is the only place of its kind, and else
                // whichever are found nearest to it, by the face behind the middle of each
                let only = glows.iter().filter(|l| l.steam == steam).count() == 1;
                let lit: Keep = Arc::new(move |pic| unfold::glows(pic).iter().zip(&pic.ops).map(|(found, op)| {
                    matches!(op, Op::Soft { glow, .. } if *glow != steam) && (only || glow_of(&glows, steam, *found, middle) == Some(g))
                }).collect());
                // steam stands as a tree's leaves do
                let (name, kind) = if steam { ("the steam", Standing { shapeless: true, ..Default::default() }) } else { ("the glow", Standing { shapeless: true, glow: Some(faces), ..Default::default() }) };
                rounds.extend(stood(ground, &format!("{name} of thing {i}"), [at[0] - 0.3, at[0] + 0.3, at[1] - 0.3, at[1] + 0.3], the(i), Some(lit), kind));
            }
            return (jobs, rounds);
        }
        shapeless = apart.loose > 0.98;
    }
    // a tree's shadow on the wall behind it is not part of the tree
    let of_a_house = kind.of_a_house;
    let its_own = move |s: &Lying| of_a_house || s.round || s.mid[0].abs() < WALL - 0.1;
    // the post it stands on is the same from every way, and whoever walks by stands right next to it: a picture of its
    // own, as sharp as that takes, and the rest of it as it is from further off
    let stands = |s: &Lying| s.ends.is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[2] - b[2]) <= LEANS && a[1].min(b[1]) < Y + 1.0);
    let foot = keep(Arc::new(stands));
    let rest: Keep = Arc::new(move |pic| lying(pic).iter().map(|s| s.as_ref().is_none_or(|s| its_own(s) && !stands(s))).collect());
    let mut rounds: Vec<Round> = if off < NEAR_BY {
        standing(ground, &format!("the foot of thing {i}"), [mid[0] - 0.3, mid[0] + 0.3, mid[1] - 0.3, mid[1] + 0.3], the(i), Some(foot), false).into_iter().filter(|r| r.cap == POST).collect()
    } else {
        vec![]
    };
    let rest = if rounds.is_empty() { Arc::new(move |pic: &Pic| lying(pic).iter().map(|s| s.as_ref().is_none_or(|s| its_own(s))).collect()) as Keep } else { rest };
    rounds.extend(standing(ground, &name, at, the(i), Some(rest), shapeless));
    (vec![], rounds)
}

/// The whole of the stretch but the alley: its ground, its houses, the town behind them, and all that stands in it.
/// `alley_walls` is how high the alley's own list paints the two walls of the alley.
pub fn street(ground: &Ground, stretch: &Stretch, town: &Town, stuff: &Stuff, kinds: &[Kind], alley_walls: f64) -> (Vec<Job>, Vec<Round>) {
    let left_out: Arc<Vec<bool>> = Arc::new(stuff.iter().zip(kinds).map(|(t, k)| k.walks && stretch.off(t.stands()) < TOO_STILL && !in_the_alley(t.stands())).collect());
    let mut jobs = the_ground(stretch, &left_out);
    let (more, mut rounds) = the_houses(stretch, town, alley_walls);
    jobs.extend(more);
    jobs.extend(the_towers(stretch, town));
    jobs.extend(the_ends_of_towers(stretch, town));
    jobs.extend(the_sides_of_streets(stretch, town));
    let (more, more_rounds) = the_roofs(ground, stretch, town);
    jobs.extend(more);
    rounds.extend(more_rounds);

    let next = std::sync::atomic::AtomicUsize::new(0);
    let where_they_are: Vec<[f64; 4]> = stuff.iter().map(|t| t.stands()).collect();
    let done: Vec<std::sync::Mutex<(Vec<Job>, Vec<Round>)>> = stuff.iter().map(|_| Default::default()).collect();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(at) = where_they_are.get(i) else { break };
                *done[i].lock().unwrap() = one(ground, stretch, i, *at, kinds[i]);
            });
        }
    });
    for d in done {
        let (more, round) = d.into_inner().unwrap();
        jobs.extend(more);
        rounds.extend(round);
    }
    (jobs, rounds)
}

/// What is too far off for a side of its own: the sky, and the end of the avenue each way. Each is seen from the middle
/// of the stretch, the way it looks from there: so nothing is in it that a walk from one end to the other would move
/// against what is behind it.
pub fn far(stretch: &Stretch) -> [(V3, V3); 4] {
    let mid = stretch.middle();
    let at = [mid[0], EYE_Y, mid[1]];
    [(at, [1.0, 0.0, 0.0]), (at, [0.0, 0.0, -1.0]), (at, [-1.0, 0.0, 0.0]), (at, [0.0, 0.0, 1.0])]
}

pub fn far_picture(stretch: Stretch, (at, to): (V3, V3)) -> substrate::painted::Picture {
    let draw: Draw = Arc::new(move |pic, town, stuff| {
        street::ground_of(pic, stuff);
        for it in in_turn(&pic.eye.clone(), town, stuff, &owners(town)).0 {
            if let It::Made(i) = it {
                let s = stands(&town[i]);
                let past = stretch.past(s[2]).min(stretch.past(s[3])) > FAR - 30.0;
                if past {
                    town[i].draw(pic);
                }
            }
        }
    });
    let whole = shoot(Eye::new(at, add(at, to, 1.0), 90.0), &draw, None, None, None);
    let mut far = whole.whole(3);
    // How much the film draws of something far off goes by how many dots it has for it: through a lens as wide as this
    // a tower's lit windows are too small for it to draw at all. So all but the sky is painted again through the film's
    // own lens, a part of the picture at a time. The sky stays: the film paints that by the row of the canvas.
    let no_sky: Keep = Arc::new(|pic| pic.ops.iter().map(|op| !matches!(op, Op::Sky)).collect());
    let aims: Vec<V3> = [-30.0f64, 0.0, 30.0].iter().flat_map(|turn| [-16.0f64, 16.0].map(|lift| {
        let (turn, lift) = (turn.to_radians(), lift.to_radians());
        [to[0] * turn.cos() - to[2] * turn.sin(), lift.tan(), to[0] * turn.sin() + to[2] * turn.cos()]
    })).collect();
    let (w, h) = (far.wide, far.tall);
    let eye = whole.eye;
    let way = |x: usize, y: usize| eye.way((x as f64 + 0.5) * WS as f64 / w as f64, (y as f64 + 0.5) * HS as f64 / h as f64);
    // each dot from the part it is nearest the middle of
    let nearest = |x: usize, y: usize| {
        let way = unit(way(x, y));
        (0..aims.len()).max_by(|a, b| dot(way, unit(aims[*a])).total_cmp(&dot(way, unit(aims[*b])))).unwrap()
    };
    drop(whole);
    for (k, aim) in aims.iter().enumerate() {
        let part = shoot(Eye::new(at, add(at, *aim, 1.0), 60.0), &draw, Some(&no_sky), None, None);
        let across = part.eye.f / eye.f * WS as f64 / w as f64;
        for x in 0..w {
            for y in 0..h {
                if nearest(x, y) != k {
                    continue;
                }
                let Some((px, py, _)) = part.eye.see(add(part.eye.at, way(x, y), 1000.0)) else { continue };
                let Some(c) = part.about(px, py, across) else { continue };
                let d = &mut far.dots[x * h + y];
                for i in 0..3 {
                    d[i] = (c[i] * 255.0 + (1.0 - c[3]) * d[i] as f32 + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    far
}
