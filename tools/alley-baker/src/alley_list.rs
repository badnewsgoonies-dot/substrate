//! What there is in the alley.
use crate::bake::*;
use crate::paint::*;
use crate::sheet::*;
use crate::unfold::*;
use crate::walls::*;
use alley::{X0, X1, Y, Z0, Z1};
use std::sync::Arc;
use street::base::*;
use street::buildings::{Building, Made};

pub fn building(at: fn(&Building) -> bool) -> Draw {
    Arc::new(move |pic, town, _| {
        for m in town {
            if matches!(m, Made::Building(b) if at(b)) {
                m.draw(pic);
            }
        }
    })
}

pub fn is_loft(b: &Building) -> bool {
    b.seed == 24 && b.z0 == Z1
}

pub fn is_brown(b: &Building) -> bool {
    b.seed == 23 && b.z1 == Z0
}

pub fn thing(of: fn() -> Box<dyn Thing>) -> Draw {
    Arc::new(move |pic, _, _| of().draw(pic))
}

/// Places to look at a thing from, all round it: its middle, and how far off.
pub fn round_about(mid: V3, off: f64) -> Vec<V3> {
    let mut looks = vec![];
    for i in 0..8 {
        let a = (22.5 + 45.0 * i as f64).to_radians();
        for up in [0.35, 1.2] {
            looks.push([mid[0] + off * a.cos(), mid[1] + off * up, mid[2] + off * a.sin()]);
        }
        looks.push([mid[0] + off * a.cos(), mid[1] - 0.8 * off, mid[2] + off * a.sin()]);
    }
    looks
}

/// The alley's two walls: the loft's, and the brownstone's.
const LOFT: WallAt = WallAt { n: [0.0, 0.0, -1.0], d: -Z1 };
const BROWN: WallAt = WallAt { n: [0.0, 0.0, 1.0], d: Z0 };

/// Pipes that go up a wall: whether the loft's, how far in from the mouth, how high, and how far out from the wall the
/// middle of it is. The film draws a pipe as thick from the side as from in front, so each turns to face whoever looks.
type Pipe = (bool, f64, (f64, f64), f64);
const PIPES: [Pipe; 5] = [(true, X0 + 1.25, (0.0, 9.6), 0.078), (true, X0 + 9.42, (1.75, 4.3), 0.03), (true, X0 + 10.45, (0.0, 0.75), 0.03), (false, X1 - 18.7, (0.0, 9.6), 0.078),
                          (false, X1 - 6.3, (0.0, 4.0), 0.036)];

fn is_pipe(s: &Lying, p: &Pipe) -> bool {
    let out = out_from(s, if p.0 { LOFT } else { BROWN });
    s.half > 0.0 && out > 0.02 && out < 0.2 && s.corners.iter().all(|c| (c[0] - p.1).abs() < 0.17)
}

/// Whether it is one of the clips that hold a pipe to its wall, which lie across it.
fn is_clip(s: &Lying) -> bool {
    let (low, high) = s.corners.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c[1]), b.max(c[1])));
    high - low < 0.15
}

/// Whether a shape is within a patch of the ground.
fn on(x: (f64, f64), z: (f64, f64)) -> Of {
    Arc::new(move |s| s.centre[0] > x.0 && s.centre[0] < x.1 && s.centre[2] > z.0 && s.centre[2] < z.1)
}

/// How high the alley's two walls are painted a side at a time.
pub const WALLS_TO: f64 = Y + 11.4;

/// The alley's two walls, and the fire escape on one of them.
pub fn walls(town: &Town) -> ([Wall; 2], Escape) {
    let floors: Vec<f64> = town.iter().find_map(|m| match m {
        Made::Building(b) if is_brown(b) => Some(b.rows().iter().skip(1).map(|r| r.0 + 0.2).collect()),
        _ => None,
    }).unwrap();
    let iron = Escape { name: "fire escape".into(), draw: building(is_brown), wall: BROWN, u: (-(X1 - 10.9), -(X1 - 14.3)), floors, high: Y + 12.5 };
    let (mid, half, y) = (0.5 * (X0 + X1), 0.5 * (X1 - X0), (Y, WALLS_TO));
    let on_brown = iron.clone();
    ([Wall { name: "loft's wall".into(), draw: building(is_loft), mid: [mid, Z1], n: [0.0, -1.0], half, y, cap: 176.0, but: Arc::new(|s| PIPES.iter().any(|p| p.0 && is_pipe(s, p))), sides: None },
      Wall { name: "brownstone's wall".into(), draw: building(is_brown), mid: [mid, Z0], n: [0.0, 1.0], half, y, cap: 176.0,
             but: Arc::new(move |s| on_brown.is(s) || PIPES.iter().any(|p| !p.0 && is_pipe(s, p))), sides: None }], iron)
}

/// `ground` draws the ground of the street and the alley from above.
pub fn alley(town: &Town, ground: Draw) -> (Vec<Job>, Vec<Round>) {
    let (walls, iron) = walls(town);
    let mut jobs: Vec<Job> = walls.iter().flat_map(Wall::jobs).collect();
    let (more, ladder) = iron.jobs();
    jobs.extend(more);

    // The film lets the loft's door down to the step in front of it, whose top lies a little below the floor: so the
    // foot of the door goes on down to there, a hair in front of the wall. `bake` sees to it that the game draws what
    // goes below the floor after the floor.
    let (step, foot) = ((X0 + 6.0, X0 + 7.5), (0.1, Y + 0.03));
    let flat_on_the_loft: Keep = Arc::new(|pic| lying(pic).iter().map(|s| s.as_ref().is_some_and(|s| out_from(s, LOFT) <= PROUD)).collect());
    jobs.push(Job {
        name: "loft's wall, the foot of its door".into(), from: From::InFront(20.0), sheet: Sheet::upright([0.5 * (step.0 + step.1), Z1 - 0.002], [0.0, -1.0], 0.5 * (step.1 - step.0), foot),
        draw: building(is_loft), keep: Some(flat_on_the_loft), both: false, solid: false, cap: 176.0, cells: (9.0, 9.0), lines: None, wall: None, hole: None, tight: false,
    });

    // the wall across the far end, with the wire along the top of it
    let mz = 0.5 * (Z0 + Z1);
    let end = thing(|| Box::new(alley::BackWall));
    jobs.push(Job { name: "end wall".into(), from: From::InFront(15.0), sheet: Sheet::upright([X1, mz], [-1.0, 0.0], mz - Z0, (Y, 4.5)), draw: end.clone(), keep: None, both: false, solid: true, cap: 192.0, cells: (1.15, 0.6), lines: None, wall: None, hole: None, tight: false });
    jobs.push(Job { name: "wire".into(), from: From::InFront(15.0), sheet: Sheet::upright([X1, mz], [-1.0, 0.0], mz - Z0, (4.5, 5.0)), draw: end, keep: None, both: true, solid: false, cap: 192.0, cells: (1.15, 0.5), lines: None, wall: None, hole: None, tight: false });

    // the floor, without the light the film finds in the pools for whoever looks from straight above
    jobs.push(Job {
        name: "floor".into(), from: From::InFront(30.0), sheet: Sheet::level((X0, X1), (Z0, Z1), Y, false), draw: ground,
        keep: Some(Arc::new(|pic| pic.ops.iter().map(|op| !matches!(op, Op::Sky | Op::Fill(_, Form::Oval { .. }))).collect())), both: false, solid: true, cap: 152.0, cells: (0.92, 1.0), lines: None, wall: None, hole: None, tight: false,
    });

    // what has flat sides
    let any: Of = Arc::new(|_| true);
    let mut flat = |name: &str, draw: Draw, mid: V3, of: Of, least: f64| {
        // the bars of something with nothing between them have no edges that meet
        let tight = name != "ladder";
        jobs.extend(sides(name, &draw, &round_about(mid, 7.0), mid, of, 8.0, 208.0, least).into_iter().map(|j| Job { tight, ..j }));
    };
    flat("dumpster", thing(|| Box::new(alley::Dumpster { x: X0 + 2.3, long: 2.1 })), [14.35, 0.9, 35.5], Arc::new(|s| !(s.round && s.mid[0] > 15.44)), 0.004);
    flat("crates", thing(|| Box::new(alley::Crates { x: X0 + 12.6 })), [24.8, 0.6, 35.2], any.clone(), 0.002);
    flat("cartons", thing(|| Box::new(alley::Cartons { x: X0 + 4.9 })), [16.6, 0.5, 35.2], any.clone(), 0.002);
    flat("duct", thing(|| Box::new(alley::Duct { u: 14.9, top: 29.7 })), [26.4, 4.0, 39.0], Arc::new(|s| s.mid[1] < 13.0), 0.02);
    flat("ladder", thing(|| Box::new(alley::Ladder { x: X1 - 3.3 })), [27.9, 2.0, 38.9], any.clone(), 0.002);

    // the two rails of the ladder from the side: it has no thickness of its own, and the film draws them as thick from there
    let (foot, head) = (Z1 - 0.9, Z1 - 0.07);
    for (x, n) in [X1 - 3.3, X1 - 2.86].into_iter().flat_map(|x| [(x - 0.0275, [-1.0, 0.0, 0.0]), (x + 0.0275, [1.0, 0.0, 0.0])]) {
        let draw: Draw = Arc::new(move |pic, _, _| {
            pic.faces(Some(n));
            let ash = pic.lit(rgb("#B39A6A"), n, [x, Y + 1.8, 0.5 * (foot + head)], 1.0);
            pic.line(&[[x, Y, foot], [x, Y + 3.7, head]], ash, 0.055, 1.0, 0.0, false);
            pic.faces(None);
        });
        // a bit at a time: it goes from corner to corner, and what it does not cover is room wasted
        for i in 0..8 {
            let y = Y - 0.02 + 0.48 * i as f64;
            jobs.push(Job {
                name: "ladder, from the side".into(), from: From::InFront(8.0), sheet: Sheet::upright([x, 0.5 * (foot + head)], [n[0], n[2]], 0.5, (y, y + 0.48)), draw: draw.clone(), keep: None, both: false,
                solid: false, cap: 160.0, cells: (1.0, 0.48), lines: None, wall: None, hole: None, tight: false,
            });
        }
    }

    // what hangs across it
    for n in [[-1.0, 0.0], [1.0, 0.0]] {
        jobs.push(Job {
            name: "washing".into(), from: From::InFront(12.0), sheet: Sheet::upright([X0 + 8.9, mz], n, 2.3, (4.6, 6.2)), draw: thing(|| Box::new(alley::Washing { x: X0 + 8.9, y: (6.02, 5.86), sag: 0.24 })),
            keep: None, both: false, solid: false, cap: 176.0, cells: (1.15, 0.8), lines: None, wall: None, hole: None, tight: false,
        });
    }

    let mut rounds = ladder;
    let mut round = |name: &str, at: [f64; 2], wide: f64, y: (f64, f64), reach: f64, ways: (f64, f64, usize), off: f64, cap: f64, draw: Draw, of: Option<Of>| {
        // the lamps: as bright as the film has them from the other side of the alley, or some way along it
        let glows = name.ends_with(" lamp");
        let (off, across) = if glows { (10.0, 3.6) } else { (off, f64::INFINITY) };
        rounds.push(Round { name: name.into(), at, wide, y, reach, ways, off, across, draw, keep: of.map(keep), cap, behind: glows });
    };
    // ways round by the film's plan: 0 looks from further in, 90 from the loft's side, 180 from the street, -90 from the brownstone's
    let (from_loft, from_brown, all_round) = ((0.0, 22.5, 9), (-180.0, 22.5, 9), (0.0, 22.5, 16));
    // what is behind a glow changes fast as one goes past it
    let (glow_loft, glow_brown) = ((0.0, 11.25, 17), (-180.0, 11.25, 17));
    let cone = thing(|| Box::new(alley::Cone { x: X0 + 4.75, z: Z0 + 1.62 }));
    round("cone", [X0 + 4.75, Z0 + 1.62], 0.7, (-0.1, 0.9), 0.0, all_round, 4.0, 208.0, cone, None);
    let cans = || thing(|| Box::new(alley::Cans { x: X0 + 8.4 }));
    round("bin", [19.40, 38.98], 1.0, (-0.1, 1.3), 0.0, glow_brown, 3.5, 208.0, cans(), Some(on((19.0, 19.73), (38.5, 39.4))));
    round("full bin", [20.06, 39.02], 1.1, (-0.1, 1.7), 0.0, glow_brown, 3.5, 208.0, cans(), Some(on((19.73, 20.4), (38.5, 39.4))));
    round("bag by the bins", [20.7, 38.99], 1.3, (-0.1, 1.1), 0.0, glow_brown, 4.0, 160.0, cans(), Some(on((20.4, 21.0), (38.4, 39.5))));
    round("smaller bag", [21.3, 38.9], 1.2, (-0.1, 1.0), 0.0, glow_brown, 4.0, 160.0, cans(), Some(on((21.0, 21.9), (38.4, 39.5))));
    let bin = thing(|| Box::new(alley::Dumpster { x: X0 + 2.3, long: 2.1 }));
    round("dumpster's bag", [15.8, 35.75], 1.2, (-0.1, 1.0), 0.0, glow_loft, 4.0, 160.0, bin, Some(Arc::new(|s| s.round && s.mid[0] > 15.44)));
    let mop = || thing(|| Box::new(alley::Mop { x: X0 + 7.95 }));
    round("bucket", [18.95, 39.05], 0.7, (-0.1, 0.7), 0.0, glow_brown, 4.0, 208.0, mop(), Some(on((18.7, 19.14), (38.7, 39.4))));
    round("tyre", [X0 + 16.3, Z0 + 0.62], 1.0, (-0.15, 0.6), 0.0, glow_loft, 4.5, 176.0, thing(|| Box::new(alley::Tyre { x: X0 + 16.3, z: Z0 + 0.62 })), None);
    round("bottles", [X0 + 5.85, Z1 - 0.2], 1.4, (-0.1, 0.8), 0.0, glow_brown, 4.5, 208.0, thing(|| Box::new(alley::Bottles { x: X0 + 5.55, z: Z1 - 0.2, seed: 71 })), None);
    round("bottles further in", [X0 + 15.6, Z0 + 0.3], 1.4, (-0.1, 0.8), 0.0, glow_loft, 4.5, 208.0, thing(|| Box::new(alley::Bottles { x: X0 + 15.3, z: Z0 + 0.3, seed: 72 })), None);
    round("door lamp", [X0 + 6.75, Z1 - 0.42], 1.6, (2.1, 3.7), 0.0, glow_brown, 6.0, 176.0, thing(|| Box::new(alley::WallLamp { bulb: alley::bulbs()[0], out: [0.0, 0.0, -1.0] })), None);
    round("shutter lamp", [X1 - 4.2, Z0 + 0.44], 1.6, (2.6, 4.2), 0.0, glow_loft, 6.0, 176.0, thing(|| Box::new(alley::WallLamp { bulb: alley::bulbs()[1], out: [0.0, 0.0, 1.0] })), None);
    round("mop", [19.32, 39.12], 0.9, (-0.1, 1.9), 0.0, glow_brown, 4.0, 208.0, mop(), Some(on((19.14, 19.6), (38.7, 39.5))));
    round("vent", [X1 - 1.9, Z1 - 0.2], 0.9, (0.4, 1.2), 0.0, from_brown, 5.0, 176.0, thing(|| Box::new(alley::Vent { x: X1 - 1.9 })), Some(Arc::new(|_| true)));
    for p in PIPES {
        // the one with a tap to it is painted from all round it, and the rest are the same whichever way they are seen
        let tap = p.2.1 < 1.0;
        let front = if p.0 { -90.0 } else { 90.0 };
        let (at, ways) = (if p.0 { Z1 - p.3 } else { Z0 + p.3 }, if tap { from_brown } else { (front, 1.0, 1) });
        round("pipe", [p.1, at], if tap { 0.6 } else { 0.4 }, (Y + p.2.0, Y + p.2.1), 0.0, ways, if tap { 4.0 } else { 12.0 }, 192.0, building(if p.0 { is_loft } else { is_brown }), Some(Arc::new(move |s| is_pipe(s, &p) && !(is_clip(s) && !tap))));
        // the clips that hold it are flat, and don't turn with it: they lie a little further out than the middle of it
        if !tap {
            let out = p.3 * 0.7 / 0.6;
            jobs.push(Job {
                name: "pipe's clips".into(), from: From::InFront(12.0), sheet: Sheet::upright([p.1, if p.0 { Z1 - out } else { Z0 + out }], [0.0, if p.0 { -1.0 } else { 1.0 }], 0.17, (Y + p.2.0, Y + p.2.1)),
                draw: building(if p.0 { is_loft } else { is_brown }), keep: Some(keep(Arc::new(move |s| is_pipe(s, &p) && is_clip(s)))), both: false,
                solid: false, cap: 192.0, cells: (1.0, 0.4), lines: None, wall: None, hole: None, tight: false,
            });
        }
    }
    // a wire across it, high up
    jobs.push(Job {
        name: "wires".into(), from: From::InFront(14.0), sheet: Sheet::upright([X0 + 14.5, mz], [-1.0, 0.0], 2.3, (6.8, 7.7)), draw: thing(|| Box::new(alley::Wires { x: X0 + 14.5, y: 7.4, sag: 0.4 })),
        keep: None, both: true, solid: false, cap: 176.0, cells: (1.15, 0.9), lines: None, wall: None, hole: None, tight: false,
    });
    // steam lies nowhere: it is told by the kind of shape it is
    rounds.push(Round {
        name: "steam".into(), at: [X1 - 1.95, Z1 - 0.42], wide: 3.6, y: (0.2, 6.6), reach: 0.0, ways: from_brown, off: 9.0, across: 3.2, behind: true, draw: thing(|| Box::new(alley::Vent { x: X1 - 1.9 })),
        keep: Some(Arc::new(|pic| pic.ops.iter().map(|op| matches!(op, Op::Soft { .. })).collect())), cap: 48.0,
    });
    (jobs, rounds)
}
