//! Paints a stretch of the film's avenue once, with the alley off it, a flat side at a time, for `substrate` to walk
//! round in.
mod alley_list;
mod bake;
mod city;
mod paint;
mod sheet;
mod unfold;
mod walls;

use alley::{X0, X1, Y, Z0, Z1};
use bake::*;
use paint::*;
use sheet::*;
use std::sync::Arc;
use street::base::*;
use substrate::painted::{self, Air, Door, Plan, View};

/// What a body cannot walk through in the alley, which is listed by hand: the wall at its end, and the five things in
/// it that are too big to step over. In the film's metres, from x to x and from z to z. The street's are worked out.
const ALLEY: [[f64; 4]; 6] = [
    [X1, X1 + 1.0, Z0 - 1.0, Z1 + 1.0],
    [13.20, 16.20, Z0, 36.16], [16.20, 17.40, Z0, 35.58], [18.78, 21.67, 38.53, Z1], [23.60, 26.04, Z0, 35.65], [27.65, 28.20, 38.45, Z1],
];

fn ground(stretch: &city::Stretch, town: &Town, stuff: &Stuff) -> Ground {
    let ground = city::ground(stretch, town, stuff, &ALLEY);
    eprintln!("{} places to stand", ground.stands.len());
    ground
}

/// The alley, the stretch of the street it opens on to, and the town behind.
fn everything(stretch: &city::Stretch, ground: &Ground, town: &Town, stuff: &Stuff) -> (Vec<Job>, Vec<Round>) {
    let kinds = city::kinds(stuff);
    let somebody: Vec<bool> = stuff.iter().zip(&kinds).map(|(t, k)| k.walks && stretch.off(t.stands()) < 14.0).collect();
    eprintln!("{} things, {} of them part of a house, {} somebody, {} of those left out", stuff.len(), kinds.iter().filter(|k| k.of_a_house).count(), kinds.iter().filter(|k| k.walks).count(), somebody.iter().filter(|s| **s).count());
    let ((mut jobs, mut rounds), (more, things)) = std::thread::scope(|s| {
        let alley = s.spawn(|| alley_list::alley(town, city::the_road(Arc::new(somebody.clone()))));
        (alley.join().unwrap(), city::street(ground, stretch, town, stuff, &kinds, alley_list::WALLS_TO))
    });
    jobs.extend(more);
    rounds.extend(things);
    (jobs, rounds)
}

/// A camera of the film's that sees what the game's screen shows from here, and a little more.
fn film_eye(x: f64, z: f64, way: f64) -> Eye {
    let a = way.to_radians();
    // on the road, the eye is a kerb lower
    let y = if city::is_paved(x, z) { EYE_Y } else { EYE_Y - Y };
    Eye::new([x, y, z], [x + a.cos(), y, z + a.sin()], 66.0)
}

fn png(path: &str, w: usize, h: usize, dots: Vec<u8>) {
    street::finish::write_png(path, &street::finish::Still { w, h, px: dots }).unwrap();
}

/// What the film paints from here, as big as the game's screen. It is slow, so it is kept.
fn film(x: f64, z: f64, way: f64) -> Vec<u8> {
    let kept = format!("kept/film from the ground {x} {z} {way}");
    if let Ok(px) = std::fs::read(&kept) {
        return px;
    }
    let eye = film_eye(x, z, way);
    let everything: Draw = Arc::new(|pic, town, stuff| {
        alley::paint(pic, town, stuff);
    });
    let px = shoot(eye, &everything, None, None, None).screen(W, H);
    std::fs::create_dir_all("kept").unwrap();
    std::fs::write(&kept, &px).unwrap();
    px
}

const W: usize = 800;
const H: usize = 500;

/// What the game draws from here.
fn game_sees(place: &painted::Painted, x: f64, z: f64, way: f64) -> Vec<u8> {
    let (at, _) = game([x, Y, z]);
    // `BAKER_DOWN`: so many dots further down than the game ever looks, to see the ground near by
    let down: f32 = std::env::var("BAKER_DOWN").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let view = View { at, height: painted::EYE + place.plan().ground(at), angle: -way.to_radians() as f32, fov_tan: 0.57735, horizon: H as f32 * 0.5 - down };
    place.settle(at, W as f32 * 0.5 / 0.57735);
    let mut px = vec![0u32; W * H];
    // until the picture is as it stays: the first may be drawn from other copies than it asks for
    loop {
        place.draw(&view, W, &mut px);
        if !place.make_what_was_asked_for() { break; }
    }
    px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args[i].parse::<f64>().unwrap_or_else(|_| panic!("{} is no number", args[i]));
    let set_up = || alley::set_up_for(film_eye(20.0, 37.0, 0.0), "night", true, true).unwrap();
    let stretch = city::Stretch::asked_for();
    match args.first().map(String::as_str) {
        // sides: what each thing comes apart into
        Some("sides") => {
            let (_, town, stuff) = set_up();
            let (jobs, rounds) = everything(&stretch, &ground(&stretch, &town, &stuff), &town, &stuff);
            for r in &rounds {
                println!("{:32} round at {:6.2} {:6.2}  wide {:5.2}  y {:5.2} {:5.2}  {} ways from {:.0} by {:.1}, painted from {:.1} off, cap {}", r.name, r.at[0], r.at[1], r.wide, r.y.0, r.y.1, r.ways.2, r.ways.0, r.ways.1, r.off, r.cap);
            }
            for j in jobs {
                let s = j.sheet;
                println!("{:32} n {:5.2} {:5.2} {:5.2}  at {:6.2} {:6.2} {:6.2}  {:5.2} x {:5.2}", j.name, s.n[0], s.n[1], s.n[2], s.o[0], s.o[1], s.o[2], s.wide, s.tall);
            }
        }
        // town: its houses
        Some("town") => {
            let (_, town, _) = set_up();
            for m in &town {
                if let street::buildings::Made::Building(b) = m {
                    println!("{:4} z {:7.2} {:7.2} {:?} top {:.1} first {} each {} seed {} open {} {} door {:?} escape {:?} stoop {:?} lobby {:?} bays {} bay {:.3} shops {:?}", if b.side < 0.0 { "far" } else { "near" }, b.z0, b.z1, b.kind, b.top, b.first,
                             b.each, b.seed, b.open_near, b.open_far, b.lay.door, b.lay.escape, b.lay.stoop, b.lay.lobby, b.lay.bays, b.lay.bay, b.lay.shops.iter().map(|s| (s.u0, s.u1, s.scheme, s.name, s.door, s.awning)).collect::<Vec<_>>());
                }
            }
            let mut low: Vec<[f64; 5]> = town.iter().filter(|m| matches!(m, street::buildings::Made::Tower(_))).flat_map(|m| m.boxes()).filter(|b| b[0].abs().min(b[1].abs()) < 37.0).collect();
            low.sort_by(|a, b| a[2].total_cmp(&b[2]));
            println!("towers in the street's own line: {low:.0?}");
            for m in &town {
                if let street::buildings::Made::Tower(t) = m {
                    if t.z1 > stretch.z.0 - 150.0 && t.z0 < stretch.z.1 + 150.0 {
                        println!("tower z {:7.1} {:7.1} top {:5.1} parts {:.1?}", t.z0, t.z1, t.top, t.parts);
                    }
                }
            }
        }
        // openings: what is let into each wall
        Some("openings") => {
            let (_, town, _) = set_up();
            for wall in alley_list::walls(&town).0 {
                for w in wall.openings() {
                    println!("{:20} u {:6.2} {:6.2}  y {:5.2} {:5.2}  deep {:.2} {}", wall.name, w.u.0, w.u.1, w.y.0, w.y.1, w.deep, if w.sides { "" } else { "no sides" });
                }
            }
            for m in &town {
                if let street::buildings::Made::Building(b) = m {
                    if b.side > 0.0 && b.z1 > 5.0 && b.z0 < 60.0 {
                        for w in city::face(b, city::Face::Street).0.openings() {
                            println!("front {:14} u {:6.2} {:6.2}  y {:5.2} {:5.2}  deep {:.2} {}", b.seed, w.u.0, w.u.1, w.y.0, w.y.1, w.deep, if w.sides { "" } else { "no sides" });
                        }
                    }
                }
            }
        }
        // bake OUT: paints the lot, and writes it down
        Some("bake") => {
            let (pic, town, stuff) = set_up();
            let ground = ground(&stretch, &town, &stuff);
            let (jobs, rounds) = everything(&stretch, &ground, &town, &stuff);
            let mut made = bake::bake(&ground, &jobs, &rounds);
            let far = made.pictures.len();
            made.pictures.extend(city::far(&stretch).map(|from| city::far_picture(stretch, from)));
            let corner = |x: f64, z: f64| game([x, 0.0, z]).0;
            // what a body cannot walk into: the town's walls, the alley's own, and whatever of the street's things is
            // painted solid at a body's height
            let mut solid = city::walls(&stretch, &town);
            solid.extend(ALLEY);
            let within = |a: &[f64; 4], b: &[f64; 4]| a[0] >= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] <= b[3];
            // whatever is more than a step from ground that can be walked on is in nobody's way
            for foot in made.feet.iter().filter(|foot| stretch.off(**foot) < 1.0 || city::in_the_alley(**foot)) {
                if !solid.iter().any(|b| within(foot, b)) {
                    solid.retain(|b| !within(b, foot) || city::walls(&stretch, &town).contains(b) || ALLEY.contains(b));
                    solid.push(*foot);
                }
            }
            // A slot between two things that is too narrow to press a shoulder into is closed: left open, a body pushed
            // at it would be sent from the one to the other and back.
            let mut closed = vec![];
            for (i, a) in solid.iter().enumerate() {
                for b in &solid[i + 1..] {
                    for k in [0, 2] {
                        let o = 2 - k;
                        let slot = if a[k + 1] <= b[k] { (a[k + 1], b[k]) } else if b[k + 1] <= a[k] { (b[k + 1], a[k]) } else { continue };
                        let beside = (a[o].max(b[o]), a[o + 1].min(b[o + 1]));
                        if slot.1 - slot.0 > 1e-6 && slot.1 - slot.0 < 0.3 && beside.1 - beside.0 > 0.1 {
                            let mut shut = [0.0; 4];
                            (shut[k], shut[k + 1], shut[o], shut[o + 1]) = (slot.0, slot.1, beside.0, beside.1);
                            closed.push(shut);
                        }
                    }
                }
            }
            eprintln!("{} boxes in a body's way, {} of them from what is painted, and {} slots between them closed", solid.len(), made.feet.len(), closed.len());
            solid.extend(closed);
            let plan = Plan {
                air: Air { color: pic.light.air.map(|v| (v * 255.0) as f32), thick: pic.light.thick as f32 },
                uprights: made.uprights, levels: made.levels, cutouts: made.cutouts, far: [far, far + 1, far + 2, far + 3],
                boxes: solid.iter().map(|b| (corner(b[0], b[3]), corner(b[1], b[2]))).collect(),
                grounds: city::roadway(&stretch).iter().map(|b| (corner(b[0], b[3]), corner(b[1], b[2]), -(Y as f32))).collect(),
                door: Door { a: corner(X0 + 6.2, Z1), b: corner(X0 + 7.3, Z1), stand: corner(17.75, 38.3), facing: -(190.0f64.to_radians()) as f32 },
            };
            let dots: usize = made.pictures.iter().map(|p| p.dots.len()).sum();
            let file = painted::write(&plan, &made.pictures).unwrap();
            println!("{} sides, {} levels, {} cut-outs, {} pictures, {:.1} M dots, {:.1} MB on disk", plan.uprights.len(), plan.levels.len(), plan.cutouts.len(), made.pictures.len(), dots as f64 / 1e6,
                     file.len() as f64 / 1e6);
            std::fs::write(&args[1], file).unwrap();
        }
        // pictures OUT.png NAME …: some of what is painted, one above another, on magenta
        Some("pictures") => {
            let (_, town, stuff) = set_up();
            let ground = ground(&stretch, &town, &stuff);
            let (jobs, rounds) = everything(&stretch, &ground, &town, &stuff);
            let wanted = |name: &str| args[2..].iter().any(|a| a == name);
            let (jobs, rounds): (Vec<_>, Vec<_>) = (jobs.into_iter().filter(|j| wanted(&j.name)).collect(), rounds.into_iter().filter(|r| wanted(&r.name)).collect());
            let made = bake::bake(&ground, &jobs, &rounds);
            let wide = made.pictures.iter().map(|p| p.wide).max().unwrap_or(1);
            let mut px = vec![];
            for p in &made.pictures {
                for y in 0..p.tall + 4 {
                    for x in 0..wide {
                        let d = if x < p.wide && y < p.tall { p.dots[x * p.tall + y] } else { [0; 4] };
                        let bare = 255 - d[3];
                        px.extend([d[0].saturating_add(bare), d[1], d[2].saturating_add(bare)]);
                    }
                }
            }
            png(&args[1], wide, px.len() / 3 / wide, px);
        }
        // far OUT.png: the four pictures of what is too far off for a side of its own, one above another
        Some("far") => {
            let all: Vec<painted::Picture> = city::far(&stretch).iter().map(|from| city::far_picture(stretch, *from)).collect();
            let (w, h) = (all[0].wide, all[0].tall);
            let px: Vec<u8> = all.iter().flat_map(|p| (0..h).flat_map(move |y| (0..w).flat_map(move |x| { let d = p.dots[x * h + y]; [d[0], d[1], d[2]] }))).collect();
            png(&args[1], w, h * all.len(), px);
        }
        // look PLACE OUT.png X Z WAY …: what the game draws from some places, one above another, in the film's metres and degrees
        Some("look") => {
            let place = painted::read(std::fs::read(&args[1]).unwrap()).unwrap();
            let views: Vec<Vec<u8>> = (0..(args.len() - 3) / 3).map(|i| game_sees(&place, number(3 + 3 * i), number(4 + 3 * i), number(5 + 3 * i))).collect();
            png(&args[2], W, H * views.len(), views.concat());
        }
        // compare PLACE OUT.png X Z WAY …: the two side by side, and how far apart they are
        Some("compare") => {
            let place = painted::read(std::fs::read(&args[1]).unwrap()).unwrap();
            let views: Vec<[f64; 3]> = (0..(args.len() - 3) / 3).map(|i| [number(3 + 3 * i), number(4 + 3 * i), number(5 + 3 * i)]).collect();
            let next = std::sync::atomic::AtomicUsize::new(0);
            let films: Vec<std::sync::Mutex<Vec<u8>>> = views.iter().map(|_| Default::default()).collect();
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        while let Some((v, f)) = { let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed); views.get(i).zip(films.get(i)) } {
                            *f.lock().unwrap() = film(v[0], v[1], v[2]);
                        }
                    });
                }
            });
            let mut out = vec![];
            for (v, f) in views.iter().zip(films) {
                let (a, b) = (game_sees(&place, v[0], v[1], v[2]), f.into_inner().unwrap());
                let apart: f64 = a.iter().zip(&b).map(|(p, q)| p.abs_diff(*q) as f64).sum::<f64>() / a.len() as f64;
                println!("{v:?}: {apart:.1} apart of 255");
                for y in 0..H {
                    out.extend_from_slice(&a[y * W * 3..(y + 1) * W * 3]);
                    out.extend([90; 30]);
                    out.extend_from_slice(&b[y * W * 3..(y + 1) * W * 3]);
                }
            }
            png(&args[2], 2 * W + 10, H * views.len(), out);
        }
        // film OUT.png X Z WAY …: the same from the film's own painter
        Some("film") => {
            let views: Vec<Vec<u8>> = (0..(args.len() - 2) / 3).map(|i| film(number(2 + 3 * i), number(3 + 3 * i), number(4 + 3 * i))).collect();
            png(&args[1], W, H * views.len(), views.concat());
        }
        _ => eprintln!("alley-baker sides | bake OUT.place | look PLACE OUT.png X Z WAY … | film OUT.png X Z WAY …"),
    }
}
