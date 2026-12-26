//! Tests that try to break a place kept in its file: each says what
//! ought to hold, and fails where it does not.

use super::tests::{painted_yard, pictures, yard};
use super::*;
use std::ops::Range;
use std::time::Duration;

const W: usize = 160;
const H: usize = 100;
/// How many dots a metre takes up a metre off, on a screen that wide.
const SHARP: f32 = W as f32 * 0.5 / 0.577;

const EAST: f32 = 0.0;
const SOUTH: f32 = std::f32::consts::FRAC_PI_2;

fn at(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

/// What is seen from a spot, once every copy that drawing it asks for is
/// there: `bob` is how far the head is off its level, as a part of the
/// screen's height.
fn seen_bobbing(place: &Painted, from: Vec2, height: f32, angle: f32, bob: f32) -> Vec<u32> {
    let view = View { at: from, height, angle, fov_tan: 0.577, horizon: H as f32 * (0.5 + bob) };
    loop {
        let mut pixels = vec![0xff00ff; W * H];
        place.draw(&view, W, &mut pixels);
        if !place.make_what_was_asked_for() { return pixels; }
    }
}

fn seen_from(place: &Painted, from: Vec2, height: f32, angle: f32) -> Vec<u32> { seen_bobbing(place, from, height, angle, 0.0) }

fn seen(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> { seen_from(place, from, EYE, angle) }

/// A picture with a fine pattern on it: no two of its levels look alike.
fn fine(wide: usize, tall: usize, seed: usize) -> Picture {
    Picture {
        wide, tall,
        dots: (0..wide * tall).map(|i| [(i * 7 + seed) as u8, (i / tall * 5 + seed) as u8, (i * 13 % 251) as u8, 255]).collect(),
    }
}

/// The yard with a fine pattern on its walls, its floor and its post.
fn fine_yard() -> (Plan, Vec<Picture>) {
    let mut pictures = pictures();
    for (i, p) in pictures.iter_mut().enumerate().take(9) { *p = fine(512, 512, 40 * i); }
    (yard(), pictures)
}

/// A file's plan as text, up to its last line, and the bytes after it.
fn parts(file: &[u8]) -> (String, Vec<u8>) {
    let end = file.windows(5).position(|w| w == b"\nend\n").unwrap();
    (String::from_utf8(file[..end + 1].to_vec()).unwrap(), file[end + 5..].to_vec())
}

fn joined(plan: &str, bytes: &[u8]) -> Vec<u8> { [plan.as_bytes(), b"end\n", bytes].concat() }

/// Where each level of each picture lies in the bytes after the plan.
fn ranges(plan: &str) -> Vec<Vec<Range<usize>>> {
    let mut next = 0;
    plan.lines().filter(|l| l.starts_with("picture ")).map(|l| {
        l.split(' ').skip(4).map(|n| { let n: usize = n.parse().unwrap(); next += n; next - n..next }).collect()
    }).collect()
}

/// Does something on a thread of its own, and says whether it was done in
/// time.
fn done_in_time(seconds: u64, what: impl FnOnce() + Send + 'static) -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || { what(); let _ = done.send(()); });
    wait.recv_timeout(Duration::from_secs(seconds)).is_ok()
}

#[test]
fn settling_a_place_that_did_not_come_in_a_file_comes_back() {
    let yard = painted_yard();
    assert!(done_in_time(5, move || yard.settle(at(3.0, 3.0), SHARP)), "it is still settling");
}

#[test]
fn a_picture_with_a_damaged_level_keeps_the_levels_that_are_whole() {
    // The wall at x = 6 has the first picture, whose bytes come first.
    let (plan, mut pictures) = fine_yard();
    pictures[0] = fine(1024, 1024, 3);
    let (text, mut bytes) = parts(&write(&plan, &pictures).unwrap());
    let full = ranges(&text)[0][0].clone();
    for b in &mut bytes[(full.start + full.end) / 2..][..64] { *b ^= 0x5a; }
    let kept = read(joined(&text, &bytes)).unwrap();
    let first_level = || kept.pictures()[0].from();
    kept.settle(at(5.4, 3.0), SHARP);
    assert_eq!(first_level(), 1, "all of it but the damaged level, from near by");
    kept.settle(at(0.6, 3.0), SHARP);
    assert_eq!(first_level(), 2, "less of it from across the yard");
    kept.settle(at(5.4, 3.0), SHARP);
    assert_eq!(first_level(), 1, "and as much as before when the eye comes back");
}

#[test]
fn what_is_far_off_is_as_sharp_from_a_file_though_its_picture_hangs_on_a_wall_too() {
    // The sky is the picture of the wall at y = 6.
    let (mut plan, pictures) = fine_yard();
    plan.far = [1; 4];
    let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
    let kept = read(write(&plan, &pictures).unwrap()).unwrap();
    // From the far end of the yard, looking at the sky over that wall.
    let (from, angle) = (at(3.0, 0.6), SOUTH);
    kept.settle(from, SHARP);
    let (sky, same) = (seen(&whole, from, angle), seen(&kept, from, angle));
    let differ = (0..W * 10).filter(|&i| sky[i] != same[i]).count();
    assert_eq!(differ, 0, "dots of the sky that differ, of {}; the picture is held from level {}", W * 10, kept.pictures()[1].from());
}

/// Numbers that come out the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn between(&mut self, lo: f32, hi: f32) -> f32 { lo + (hi - lo) * self.next() }
    fn one_of<T: Copy>(&mut self, all: &[T]) -> T { all[(self.next() * all.len() as f32) as usize % all.len()] }
}

/// A field forty metres square with nothing in it but its floor, which is
/// plain, and a door.
fn field() -> (Plan, Vec<Picture>) {
    let plan = Plan {
        air: Air { color: [0.0; 3], thick: 1.0e6 },
        uprights: vec![],
        levels: vec![Level { from: at(0.0, 0.0), to: at(40.0, 40.0), z: 0.0, underside: false, picture: 0 }],
        cutouts: vec![],
        far: [1; 4],
        boxes: vec![(at(-1.0, -1.0), at(41.0, 0.0))],
        grounds: vec![],
        door: Door { a: at(20.5, 0.0), b: at(19.5, 0.0), stand: at(20.0, 1.0), facing: SOUTH },
    };
    (plan, vec![Picture::plain(4, 4, [90, 90, 90, 255]), Picture::plain(8, 8, [10, 20, 60, 255])])
}

/// How many dots differ between a place from a file, settled, and the
/// same place whole, from some spots.
fn differing(plan: &Plan, pictures: &[Picture], spots: &[(Vec2, f32, f32)]) -> Vec<usize> {
    let whole = Painted::new(plan.clone(), pictures.to_vec()).unwrap();
    let kept = read(write(plan, pictures).unwrap()).unwrap();
    spots.iter().map(|&(from, height, angle)| {
        // As the game does it: from the ground the eye stands on.
        let mut short = kept.held.short.lock().unwrap();
        short.from = None;
        drop(short);
        loop {
            kept.held.short.lock().unwrap().from = None;
            kept.look_out(from, height, SHARP, H);
            if kept.held.short.lock().unwrap().settled { break; }
            while kept.unpack(usize::MAX) {}
        }
        let (a, b) = (seen_from(&whole, from, height, angle), seen_from(&kept, from, height, angle));
        (0..W * H).filter(|&i| a[i] != b[i]).count()
    }).collect()
}

#[test]
fn a_small_file_does_not_take_a_great_deal_of_room_to_read() {
    // Five more pictures that hang nowhere, each 4096 dots square and all
    // of one color: more dots between them than a place may ask for at
    // once.
    let (mut text, mut bytes) = parts(&write(&yard(), &pictures()).unwrap());
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(&vec![0u8; 4096 * 4096 * 3], 9);
    for _ in 0..5 {
        text += &format!("picture 4096 4096 solid {}\n", packed.len());
        bytes.extend(&packed);
    }
    let file = joined(&text, &bytes);
    let size = file.len();
    if let Ok(place) = read(file) {
        assert!(place.bytes() < 100 * size, "a file of {size} bytes took {} bytes of room to read", place.bytes());
    }
}

#[test]
fn a_step_that_takes_no_time_or_less_leaves_the_eye_where_it_is() {
    use crate::world::World;
    for dt in [0.0, -1.0 / 60.0, f32::NAN] {
        let mut plan = yard();
        plan.grounds.push((at(0.0, 0.0), at(6.0, 6.0), -0.25));
        let mut w = World::new_apartment();
        w.outside = Some(Painted::new(plan, pictures()).unwrap());
        w.use_door();
        let before = w.ground();
        let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.walk(0.0, 0.0, dt)));
        assert!(walked.is_ok(), "walking for {dt} seconds brought the game down");
        assert_eq!(w.ground(), before, "after {dt} seconds");
    }
}

/// The yard with a mat on its floor and a post whose picture goes on a
/// little below its foot, all of it lifted so far.
fn lifted_yard(by: f32) -> Painted {
    let (mut plan, mut pictures) = (yard(), pictures());
    plan.levels.push(Level { from: at(1.0, 1.0), to: at(3.0, 3.0), z: 0.0, underside: false, picture: pictures.len() });
    pictures.push(Picture::plain(4, 4, [180, 150, 0, 255]));
    plan.cutouts[0].bottom = -0.2;
    for u in &mut plan.uprights { (u.bottom, u.top) = (u.bottom + by, u.top + by); }
    for l in &mut plan.levels { l.z += by; }
    for c in &mut plan.cutouts { (c.bottom, c.top) = (c.bottom + by, c.top + by); }
    plan.grounds.push((at(-1.0, -1.0), at(7.0, 7.0), by));
    Painted::new(plan, pictures).unwrap()
}

#[test]
fn a_yard_looks_the_same_when_all_of_it_lies_lower() {
    let flat = lifted_yard(0.0);
    for by in [-0.25, -1.5] {
        let lifted = lifted_yard(by);
        // Looking at the mat, and at the post from across the yard.
        for (from, angle, what) in [(at(5.0, 5.0), -2.36, "the mat"), (at(2.0 - 5.1, 4.5), EAST, "the post's foot")] {
            // From outside the yard too, the eye is as much lower as the yard.
            let height = EYE + by;
            let (a, b) = (seen_from(&flat, from, EYE, angle), seen_from(&lifted, from, height, angle));
            let differ = (0..W * H).filter(|&i| a[i] != b[i]).count();
            assert_eq!(differ, 0, "dots that differ looking at {what}, with the ground at {by}");
        }
    }
}

/// A picture with something else on every dot, and holes in it if asked.
fn numbered(wide: usize, tall: usize, holes: bool) -> Picture {
    let dots = (0..wide * tall).map(|i| {
        let solid = if holes && (i / 3 + i / tall) % 4 == 0 { 0 } else { 255 };
        [(i % 251) as u8 & solid, (i % 7) as u8 & solid, (i % 13) as u8 & solid, solid]
    }).collect();
    Picture { wide, tall, dots }
}

/// Every copy that drawing could ask a picture for, held from wherever it
/// is: it is there, it is no larger than what is held, and the rows that
/// are filled lie inside it.
fn every_pick_is_there(s: &picture::Sizes, whole: &picture::Sizes, what: &str) {
    let (wide, tall) = (s.wide(), s.tall());
    let (most_wide, most_tall) = picture::level_size(wide, tall, s.from());
    let apart = [0.0, 0.3, 0.79, 0.8, 1.0, 1.57, 1.58, 2.0, 3.2, 6.3, 13.0, 26.0, 51.0, 101.0, 300.0, 1e9, f32::INFINITY, f32::NAN, -1.0];
    for across in apart {
        for down in apart {
            let i = s.pick(across, down);
            let copy = s.copy(i);
            assert_eq!(copy.dots.len(), copy.wide * copy.tall, "{what}");
            let wanted = whole.copy(whole.pick(across, down));
            if wanted.wide <= most_wide && wanted.tall <= most_tall {
                assert!(copy == wanted, "{what}: {across} by {down} is drawn from {}x{} and not from {}x{}", copy.wide, copy.tall, wanted.wide, wanted.tall);
            } else {
                assert!(copy.wide <= most_wide && copy.tall <= most_tall, "{what}: a copy {}x{} that should not be here", copy.wide, copy.tall);
                assert!(copy.wide >= wanted.wide.min(most_wide) && copy.tall >= wanted.tall.min(most_tall), "{what}: {}x{} is smaller than need be", copy.wide, copy.tall);
            }
            for (a, b) in [(0, 0), (0, copy.wide - 1), (copy.wide - 1, copy.wide - 1), (copy.wide / 2, (copy.wide / 2 + 1).min(copy.wide - 1))] {
                let (first, last) = s.filled(i, a, b);
                assert!(first >= last || last as usize <= copy.tall, "{what}: rows {first} to {last} of {}", copy.tall);
            }
        }
    }
}

#[test]
fn whatever_of_a_picture_is_held_every_copy_that_is_asked_for_is_there() {
    use picture::{Seen, Sizes};
    let mut sizes: Vec<(usize, usize)> = (1..=12).flat_map(|w| (1..=12).map(move |h| (w, h))).collect();
    sizes.extend([(1, 700), (700, 1), (2, 513), (513, 2), (3, 300), (300, 9), (255, 257), (129, 1025), (1025, 129), (640, 480), (17, 31)]);
    let mut tried = 0;
    for (wide, tall) in sizes {
        for seen in [Seen::FarOff, Seen::SquareOn, Seen::Upright, Seen::Level] {
            for holes in [false, true] {
                let full = numbered(wide, tall, holes);
                let whole = Sizes::new(full.clone(), seen);
                let many = picture::levels(seen, wide, tall);
                assert!((1..=8).contains(&many));
                // Its levels, as a file keeps them.
                let mut levels = vec![full];
                for _ in 1..many { levels.push(levels[levels.len() - 1].halved()); }
                for (k, level) in levels.iter().enumerate() {
                    assert_eq!((level.wide, level.tall), picture::level_size(wide, tall, k));
                }
                let what = format!("{wide}x{tall} {seen:?}, holes: {holes}");
                // Only its smallest, and then one more level at a time.
                let mut held = Sizes::least(levels[many - 1].clone(), (wide, tall), full_has_holes(&levels[0]), seen, None);
                assert_eq!((held.from(), held.levels()), (many - 1, many), "{what}");
                let mut bytes = held.bytes();
                for k in (0..many).rev() {
                    if k < many - 1 {
                        held = held.with(levels[k].clone());
                        assert!(held.bytes() > bytes, "{what}: level {k} takes no room");
                        bytes = held.bytes();
                    }
                    assert_eq!(held.from(), k, "{what}");
                    every_pick_is_there(&held, &whole, &format!("{what}, held from {k}"));
                    // Let go of some of it again, and of more than there is.
                    for from in [0, k + 1, many - 1, many, many + 5, usize::MAX] {
                        let less = held.without(from);
                        assert_eq!(less.from(), from.clamp(k, many - 1), "{what}");
                        assert!(less.bytes() <= held.bytes());
                        every_pick_is_there(&less, &whole, &format!("{what}, held from {k} and let go to {from}"));
                        // And what is let go of can be had back: once the same
                        // copies have been asked for, as much is held as before.
                        let mut back = less;
                        while back.from() > k { back = back.with(levels[back.from() - 1].clone()); }
                        every_pick_is_there(&back, &whole, &format!("{what}, back from {from} to {k}"));
                        assert_eq!(back.bytes(), held.bytes(), "{what}");
                        tried += 1;
                    }
                }
                assert_eq!(held.bytes(), whole.bytes(), "{what}");
            }
        }
    }
    assert!(tried > 10_000);
}

fn full_has_holes(p: &Picture) -> bool { p.has_holes() }

/// The field with one cut-out in it, each of whose pictures is another
/// plain color.
fn post_in_a_field(ways: usize, first_way: f32, step: f32) -> (Painted, Vec2, Vec<u32>) {
    let (mut plan, mut pictures) = field();
    let post = at(20.0, 20.0);
    plan.cutouts.push(Cutout { at: post, wide: 0.5, bottom: 0.0, top: 3.0, reach: 0.0, picture: pictures.len(), ways, first_way, step });
    let colors: Vec<[u8; 4]> = (0..ways).map(|k| [(40 + 97 * k % 200) as u8, (30 + 61 * k % 220) as u8, (250 - 10 * k) as u8, 255]).collect();
    pictures.extend(colors.iter().map(|c| Picture::plain(2, 2, *c)));
    let colors = colors.iter().map(|c| u32::from_be_bytes([0, c[0], c[1], c[2]])).collect();
    (Painted::new(plan, pictures).unwrap(), post, colors)
}

/// The color of the middle of a cut-out, from a metre off its middle the
/// way `way`.
fn middle_from(place: &Painted, post: Vec2, way: f32) -> u32 {
    seen(place, post + Vec2::from_angle(way), way + std::f32::consts::PI)[(H / 2 + 10) * W + W / 2]
}

#[test]
fn a_cut_out_that_goes_right_round_shows_each_picture_where_it_was_painted_from_whichever_way_the_steps_go() {
    use std::f32::consts::TAU;
    let mut wrong = vec![];
    for ways in [3usize, 4, 8, 17] {
        for turn in [1.0, -1.0] {
            // Steps that add up to a full turn, or all but.
            for short in [0.0, 0.019, -0.019] {
                // From within a turn of 0, and from many turns off.
                for first_way in [0.0, -2.5, 100.0, -9_999.0] {
                    let step = turn * (TAU + short) / ways as f32;
                    let (place, post, colors) = post_in_a_field(ways, first_way, step);
                    let mut off = 0;
                    for k in 0..ways {
                        let next = (k + 1) % ways;
                        let from = |part: f32| middle_from(&place, post, first_way + step * (k as f32 + part));
                        let between = from(0.5).to_be_bytes();
                        let (a, b) = (colors[k].to_be_bytes(), colors[next].to_be_bytes());
                        let mixed = (1..4).all(|c| between[c] >= a[c].min(b[c]) && between[c] <= a[c].max(b[c]));
                        if !(from(0.0) == colors[k] && from(0.25) == colors[k] && from(0.75) == colors[next] && mixed) { off += 1; }
                    }
                    if off > 0 { wrong.push(format!("{ways} pictures, the first from {first_way}, each {step} on: {off} of them")); }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "the wrong picture shows for {} cut-outs of 96:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_cut_out_is_drawn_from_a_hair_to_either_side_of_where_its_first_picture_was_painted_from() {
    // The eye a hair's breadth to one side: the way round then comes out as
    // a whole turn and not as none.
    for ways in [3usize, 4, 16] {
        for turn in [1.0, -1.0] {
            let step = turn * std::f32::consts::TAU / ways as f32;
            let (mut plan, mut pictures) = field();
            let post = at(20.0, 0.0);
            plan.cutouts.push(Cutout { at: post, wide: 0.5, bottom: 0.0, top: 3.0, reach: 0.0, picture: pictures.len(), ways, first_way: 0.0, step });
            for k in 0..ways { pictures.push(fine(64, 64, k)); }
            let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
            let kept = read(write(&plan, &pictures).unwrap()).unwrap();
            for hair in [1e-9f32, -1e-9, 1e-20, -1e-20, 0.0, -0.0] {
                let from = at(post.x + 1.0, hair);
                kept.settle(from, SHARP);
                let (a, b) = (seen(&whole, from, std::f32::consts::PI), seen(&kept, from, std::f32::consts::PI));
                assert!(a == b, "{ways} pictures each {step} on, from {hair} to the side");
                assert!(!a.contains(&0xff00ff));
            }
        }
    }
}

#[test]
fn a_cut_out_with_any_steps_at_all_is_drawn_from_anywhere() {
    use std::f32::consts::TAU;
    let mut dice = Dice(0xdeadbeefcafef00d);
    for round in 0..60 {
        let ways = dice.one_of(&[1usize, 2, 3, 3, 4, 7, 16, 20]);
        let even = TAU / ways as f32;
        let step = dice.one_of(&[even, -even, even + 0.0199, even - 0.0199, -even - 0.02, 1e-6, -1e-6, 1e-30, 6.0, -6.0, TAU, -TAU, 9_000.0, even * 2.0, even * 0.5, std::f32::consts::PI, -std::f32::consts::PI]);
        let first_way = dice.one_of(&[0.0, -0.0, std::f32::consts::PI, -std::f32::consts::PI, 1.0, 9_999.0, -9_999.0, 1e-30]);
        let (mut plan, mut pictures) = field();
        let post = at(20.0, dice.one_of(&[0.0, 20.0]));
        plan.cutouts.push(Cutout {
            at: post, wide: dice.one_of(&[0.002, 0.5, 30.0]), bottom: 0.0, top: 2.0, reach: dice.one_of(&[0.0, 0.4, -0.4, 50.0]),
            picture: pictures.len(), ways, first_way, step: if ways == 1 { 1.0 } else { step },
        });
        for k in 0..ways { pictures.push(fine(33, 70, k + round)); }
        let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
        let kept = read(write(&plan, &pictures).unwrap()).unwrap();
        for _ in 0..12 {
            let any = dice.between(-4.0, 4.0);
            let way = dice.one_of(&[0.0, first_way, first_way + step, any, std::f32::consts::PI, -std::f32::consts::PI]);
            let off = dice.one_of(&[0.0, 1e-9, 0.1, 1.0, 3.0, 40.0]);
            let from = post + Vec2::from_angle(way) * off + at(0.0, dice.one_of(&[0.0, 1e-9, -1e-9]));
            kept.settle(from, SHARP);
            let any = dice.between(-4.0, 4.0);
            let angle = dice.one_of(&[way + std::f32::consts::PI, any]);
            let (a, b) = (seen(&whole, from, angle), seen(&kept, from, angle));
            assert!(!a.contains(&0xff00ff));
            assert!(a == b, "{ways} pictures, the first from {first_way}, each {step} on, from {from:?} looking {angle}");
        }
    }
}

/// What is seen from a spot once the player has stood there for a while:
/// frame after frame is drawn, as the game does, until nothing more is
/// unpacked.
fn seen_standing(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> {
    for _ in 0..400 {
        seen(place, from, angle);
        std::thread::sleep(Duration::from_millis(5));
        let short = place.held.short.lock().unwrap();
        if short.settled && short.of.is_empty() { break; }
    }
    seen(place, from, angle)
}

/// The field with a cut-out five metres from its middle, with a fine
/// pattern on every one of its pictures: whole, and as read from a file.
fn fine_post(ways: usize, first_way: f32, step: f32) -> (Painted, Painted, Cutout) {
    let (mut plan, mut pictures) = field();
    plan.cutouts.push(Cutout { at: at(20.0, 20.0), wide: 1.5, bottom: 0.0, top: 3.0, reach: 0.0, picture: pictures.len(), ways, first_way, step });
    for k in 0..ways { pictures.push(fine(468, 481, 31 * k)); }
    let cutout = plan.cutouts[0].clone();
    (Painted::new(plan.clone(), pictures.clone()).unwrap(), read(write(&plan, &pictures).unwrap()).unwrap(), cutout)
}

/// How many dots differ between a place from a file and the whole one
/// after the player has stood at one spot, taken a step to another, and
/// stood there: both so many pictures round a cut-out from its first, and
/// so far off it.
fn differ_after_a_step(ways: usize, step: f32, off: f32, round: [f32; 2]) -> (usize, f32) {
    let (whole, kept, post) = fine_post(ways, 0.3, step);
    let spot = |round: f32| post.at + Vec2::from_angle(post.first_way + post.step * round) * off;
    let back = |round: f32| post.first_way + post.step * round + std::f32::consts::PI;
    let (first, then) = (spot(round[0]), spot(round[1]));
    assert!(seen_standing(&kept, first, back(round[0])) == seen(&whole, first, back(round[0])), "it is all there to begin with");
    let (a, b) = (seen_standing(&kept, then, back(round[1])), seen(&whole, then, back(round[1])));
    ((0..W * H).filter(|&i| a[i] != b[i]).count(), (then - first).length())
}

#[test]
fn a_cut_out_whose_last_picture_is_from_the_same_way_as_its_first_stays_sharp_where_the_one_takes_over_from_the_other() {
    // Seventeen pictures a sixteenth of a turn apart. Five metres off, a
    // step takes the eye from a little past the first to a little before
    // the last.
    let (differ, stepped) = differ_after_a_step(17, std::f32::consts::TAU / 16.0, 5.0, [0.1, -0.1]);
    assert!(stepped < A_FEW_STEPS);
    assert_eq!(differ, 0, "dots that differ after a step of {stepped} metres");
}

#[test]
fn a_cut_out_stays_sharp_as_the_eye_goes_round_it_from_near_by() {
    // Thirty-two pictures a thirty-second of a turn apart, or sixteen
    // that do not go all the way round; from a metre and a half off, a
    // step takes the eye a picture and a half round.
    for (ways, step) in [(32, std::f32::consts::TAU / 32.0), (16, 0.2)] {
        let (differ, stepped) = differ_after_a_step(ways, step, 1.5, [3.05, 1.5]);
        assert!(stepped < A_FEW_STEPS, "{stepped}");
        assert_eq!(differ, 0, "dots that differ after a step of {stepped} metres round {ways} pictures {step} apart");
    }
}

/// Takes away whoever unpacks a place's pictures, as where there is only
/// the one thread.
fn alone(mut place: Painted) -> Painted {
    place.held.short.lock().unwrap().over = true;
    place.held.more.notify_all();
    place.helper.take().expect("someone to send away").join().unwrap();
    place.held.short.lock().unwrap().over = false;
    place
}

#[test]
fn a_place_can_be_done_with_at_any_time() {
    let (plan, pictures) = fine_yard();
    let file = write(&plan, &pictures).unwrap();
    assert!(done_in_time(60, move || {
        for round in 0..60 {
            let place = read(file.clone()).unwrap();
            // At once, or just as its pictures are asked for, or while they
            // are being unpacked.
            if round % 3 > 0 { place.look_from(at(3.0, 3.0), SHARP); }
            if round % 3 > 1 { std::thread::sleep(Duration::from_micros(50 * (round as u64 % 40))); }
            drop(place);
        }
    }), "a place that was let go of is still about");
}

#[test]
fn a_place_can_be_done_with_while_a_large_picture_is_being_unpacked() {
    let (plan, mut pictures) = fine_yard();
    for p in pictures.iter_mut().take(4) { *p = fine(2048, 2048, 5); }
    let file = write(&plan, &pictures).unwrap();
    let place = read(file).unwrap();
    // Everything from right up against a wall, and gone before it is here.
    place.no_sharper_than(1e9);
    place.look_from(at(5.6, 3.0), 1e9);
    std::thread::sleep(Duration::from_millis(3));
    let start = std::time::Instant::now();
    assert!(done_in_time(20, move || drop(place)), "it is still about");
    assert!(start.elapsed() < Duration::from_secs(2), "letting go of it took {:?}", start.elapsed());
}

#[test]
fn a_place_can_be_done_with_though_something_went_wrong_while_it_was_looked_over() {
    let (plan, pictures) = fine_yard();
    let place = read(write(&plan, &pictures).unwrap()).unwrap();
    // Whoever held the list of what is short came to grief.
    let held = place.held.clone();
    let _ = std::thread::spawn(move || { let _short = held.short.lock().unwrap(); panic!("on purpose"); }).join();
    assert!(place.held.short.is_poisoned());
    assert!(done_in_time(10, move || drop(place)), "it is still about");
}

#[test]
fn many_hands_at_once_neither_stop_one_another_nor_spoil_the_pictures() {
    let (plan, pictures) = fine_yard();
    let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
    let kept = std::sync::Arc::new(read(write(&plan, &pictures).unwrap()).unwrap());
    let until = std::time::Instant::now() + Duration::from_secs(1);
    let spots = [at(0.6, 3.0), at(5.4, 3.0), at(3.0, 0.5), at(3.0, 5.5), at(2.1, 3.3), at(1.0, 1.0), at(5.0, 1.2)];
    let all = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let busy: Vec<_> = (0..5).map(|hand| {
        let (kept, all) = (kept.clone(), all.clone());
        std::thread::spawn(move || {
            let mut round = hand;
            while std::time::Instant::now() < until {
                let spot = spots[round % spots.len()];
                match hand {
                    0 | 1 => { seen(&kept, spot, round as f32 * 0.7); }
                    2 => kept.settle(spot, SHARP),
                    3 => { kept.look_from(spot, SHARP); kept.unpack(50_000); }
                    _ => kept.no_sharper_than(if round % 2 == 0 { SHARP * 0.25 } else { 1e9 }),
                }
                round += 1;
                *all.lock().unwrap() += 1;
            }
        })
    }).collect();
    let waiting = std::thread::spawn(move || busy.into_iter().for_each(|b| b.join().unwrap()));
    let start = std::time::Instant::now();
    while !waiting.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(30), "they have stopped one another after {} rounds", all.lock().unwrap());
        std::thread::sleep(Duration::from_millis(20));
    }
    waiting.join().unwrap();
    // And when they are done, it is all as it should be.
    kept.no_sharper_than(1e9);
    for (i, spot) in spots.into_iter().enumerate() {
        kept.settle(spot, SHARP);
        assert!(seen(&kept, spot, i as f32) == seen(&whole, spot, i as f32), "from {spot:?}");
    }
}

#[test]
fn with_nobody_to_help_a_little_at_a_time_gets_it_all_unpacked() {
    let (plan, pictures) = fine_yard();
    let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
    let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
    let (from, angle) = (at(1.0, 3.0), EAST);
    // Nothing is unpacked by itself.
    let before = kept.bytes();
    for _ in 0..5 { seen(&kept, from, angle); std::thread::sleep(Duration::from_millis(2)); }
    assert_eq!(kept.bytes(), before);
    assert!(seen(&kept, from, angle) != seen(&whole, from, angle));
    // A frame, and then a little unpacked, as a browser does it.
    let mut frames = 0;
    loop {
        let same = seen(&kept, from, angle) == seen(&whole, from, angle);
        if same && kept.held.short.lock().unwrap().settled { break; }
        kept.unpack(20_000);
        frames += 1;
        assert!(frames < 2_000, "still not all there");
    }
    assert!(!kept.unpack(20_000), "and then there is nothing more to do, after {frames} frames");
}

#[test]
fn unpacking_says_there_is_no_more_to_do_when_there_is_none() {
    let (plan, pictures) = fine_yard();
    let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
    assert!(!kept.unpack(1), "nothing has been asked for yet");
    assert!(!kept.unpack(0), "nor when no dots at all are to be done");
    kept.settle(at(3.0, 3.0), SHARP);
    assert!(!kept.unpack(0), "nor when it is all there");
}

/// A place with one of everything in it, and pictures of all shapes.
fn everything() -> (Plan, Vec<Picture>) {
    let (mut plan, mut pictures) = (yard(), pictures());
    let mut hang = |p: Picture| { pictures.push(p); pictures.len() - 1 };
    plan.uprights.push(Upright { a: at(5.0, 1.0), b: at(5.0, 5.0), bottom: 0.0, top: 1.0, lean: 0.6, both_ways: false, picture: hang(numbered(33, 70, false)) });
    plan.uprights.push(Upright { a: at(1.0, 1.0), b: at(2.0, 1.5), bottom: -0.2, top: 2.0, lean: 0.0, both_ways: true, picture: hang(numbered(70, 33, true)) });
    plan.uprights.push(Upright { a: at(1.0, 2.0), b: at(1.0, 3.0), bottom: 0.5, top: 0.9, lean: -0.3, both_ways: true, picture: hang(numbered(1, 9, true)) });
    plan.levels.push(Level { from: at(0.0, 0.0), to: at(6.0, 6.0), z: 3.0, underside: true, picture: hang(numbered(40, 40, false)) });
    plan.levels.push(Level { from: at(3.0, 0.5), to: at(4.0, 2.5), z: 0.0, underside: false, picture: hang(numbered(9, 300, true)) });
    plan.levels.push(Level { from: at(4.0, 3.0), to: at(5.5, 4.0), z: 0.8, underside: false, picture: hang(numbered(5, 5, false)) });
    let first = hang(numbered(17, 31, true));
    for _ in 0..2 { hang(numbered(17, 31, true)); }
    plan.cutouts.push(Cutout { at: at(4.5, 1.5), wide: 0.8, bottom: 0.0, top: 1.4, reach: 0.1, picture: first, ways: 3, first_way: 1.0, step: std::f32::consts::TAU / 3.0 });
    plan.cutouts.push(Cutout { at: at(1.5, 5.0), wide: 0.4, bottom: 0.5, top: 1.0, reach: 0.0, picture: hang(numbered(2, 1, true)), ways: 1, first_way: 0.0, step: 1.0 });
    let pair = hang(numbered(300, 2, false));
    hang(numbered(300, 2, false));
    plan.cutouts.push(Cutout { at: at(5.0, 5.4), wide: 0.6, bottom: 0.0, top: 2.0, reach: -0.2, picture: pair, ways: 2, first_way: -2.0, step: -0.7 });
    plan.grounds.push((at(0.0, 0.0), at(6.0, 2.0), -0.25));
    plan.grounds.push((at(4.0, 1.0), at(7.0, 3.0), -0.4));
    plan.far = [9, hang(numbered(64, 16, false)), 9, hang(numbered(1, 1, false))];
    (plan, pictures)
}

/// Reads a file that may be anything, and if it is a place, walks about
/// in it and draws it.
fn read_and_walked(file: Vec<u8>, dice: &mut Dice) {
    let Ok(place) = read(file) else { return };
    let stand = place.plan().door.stand;
    place.settle(stand, SHARP);
    let mut spots = vec![stand, at(3.0, 3.0), at(0.0, 0.0), at(-9_999.0, 9_999.0), at(f32::NAN, 1.0), at(4.5, 1.5)];
    for _ in 0..4 { spots.push(at(dice.between(-2.0, 8.0), dice.between(-2.0, 8.0))); }
    for (i, spot) in spots.into_iter().enumerate() {
        let height = EYE + place.plan().ground(spot);
        if i % 2 == 0 { place.settle(spot, SHARP); }
        let all = seen_from(&place, spot, height, dice.between(-4.0, 4.0));
        if spot.x.is_finite() { assert!(!all.contains(&0xff00ff), "a dot left out"); }
        place.look_from(spot, dice.one_of(&[SHARP, 0.0, 1e9, 1.0]));
        place.unpack(dice.one_of(&[0, 1, 1000, usize::MAX]));
    }
    place.unpack_all();
    seen(&place, stand, place.plan().door.facing);
}

#[test]
fn a_file_with_anything_at_all_in_its_plan_is_refused_or_walked_about_in() {
    let (plan, pictures) = everything();
    let file = write(&plan, &pictures).unwrap();
    read(file.clone()).unwrap();
    let (text, bytes) = parts(&file);
    let lines: Vec<&str> = text.lines().collect();
    let hostile = [
        "0", "-0", "1", "-1", "2", "3", "7", "0.5", "-0.5", "1e-45", "-1e-45", "1e38", "-1e38", "9999.99", "-9999.99", "10000", "10001",
        "nan", "inf", "-inf", "0.001", "0.0011", "0.00099", "8192", "8193", "65535", "4294967295", "4294967296", "18446744073709551615",
        "18446744073709551616", "1e400", "3.4028235e38", "6.2831855", "-6.2831855", "3.1415927", "2.0943952", "-2.0943952", "front", "both",
        "above", "below", "solid", "holes", "", "ground", "+5", "0x10", "1e-3",
    ];
    let done = std::sync::Arc::new(std::sync::Mutex::new((0usize, 0usize, String::new())));
    let tally = done.clone();
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let finished = done_in_time(240, move || {
        let mut dice = Dice(0x1234567887654321);
        for round in 0..1_500 {
            let mut lines = lines.clone();
            // One to three things put another way.
            for _ in 0..1 + round % 3 {
                let which = 1 + (dice.next() * (lines.len() - 1) as f32) as usize % (lines.len() - 1);
                let mut words: Vec<String> = lines[which].split(' ').map(str::to_string).collect();
                let word = (dice.next() * words.len() as f32) as usize % words.len();
                match (dice.next() * 10.0) as usize {
                    0..=4 => words[word] = dice.one_of(&hostile).to_string(),
                    5 => { words.remove(word); }
                    6 => words.insert(word, dice.one_of(&hostile).to_string()),
                    7 => { let other = lines[(dice.next() * lines.len() as f32) as usize % lines.len()].clone(); lines.insert(which, other); continue; }
                    8 => { lines.remove(which); continue; }
                    _ => {
                        let z = dice.one_of(&hostile);
                        lines.insert(which, format!("ground {} {} {} {} {z}", dice.between(-1.0, 3.0), dice.between(-1.0, 3.0), dice.between(3.0, 7.0), dice.between(3.0, 7.0)));
                        continue;
                    }
                }
                lines[which] = words.join(" ");
            }
            let file = joined(&(lines.join("\n") + "\n"), &bytes);
            let was = lines.join("\n");
            let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let read = read(file.clone()).is_ok();
                read_and_walked(file, &mut Dice(round as u64 + 1));
                read
            }));
            let mut tally = tally.lock().unwrap();
            match walked {
                Ok(read) => { tally.0 += 1; tally.1 += read as usize; }
                Err(_) => { tally.2 = was; return; }
            }
        }
    });
    let (tried, read, wrong) = done.lock().unwrap().clone();
    assert!(wrong.is_empty(), "this plan brought it down:\n{wrong}");
    assert!(finished, "it is still at it after {tried} files");
    assert!(read > 50 && read < tried, "{read} of {tried} were let through");
}

#[test]
fn a_file_whose_levels_are_not_where_its_plan_says_is_refused_or_walked_about_in() {
    let (plan, pictures) = everything();
    let file = write(&plan, &pictures).unwrap();
    let (text, bytes) = parts(&file);
    let done = std::sync::Arc::new(std::sync::Mutex::new((0usize, 0usize, String::new())));
    let tally = done.clone();
    let finished = done_in_time(240, move || {
        let mut dice = Dice(0x0f0f0f0f12345678);
        for round in 0..800 {
            let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
            let mut bytes = bytes.clone();
            let pictures: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].starts_with("picture ")).collect();
            for _ in 0..1 + round % 2 {
                let which = dice.one_of(&pictures);
                let mut words: Vec<String> = lines[which].split(' ').map(str::to_string).collect();
                let level = 4 + (dice.next() * (words.len() - 4) as f32) as usize % (words.len() - 4);
                let many: usize = words[level].parse().unwrap_or(0);
                match (dice.next() * 8.0) as usize {
                    // A level in two, two in one, bytes from one to the next, or none at all.
                    0 => { let cut = (dice.next() * many as f32) as usize; words[level] = cut.to_string(); words.insert(level + 1, (many - cut).to_string()); }
                    1 if level + 1 < words.len() => { let next: usize = words.remove(level + 1).parse().unwrap_or(0); words[level] = (many + next).to_string(); }
                    2 if level + 1 < words.len() => {
                        let next: usize = words[level + 1].parse().unwrap_or(0);
                        let by = (dice.next() * many as f32) as usize;
                        (words[level], words[level + 1]) = ((many - by).to_string(), (next + by).to_string());
                    }
                    3 => { words[level] = "0".to_string(); words.push(many.to_string()); }
                    // Another size, or another kind.
                    4 => words[1] = dice.one_of(&["1", "2", "3", "16", "17", "8192"]).to_string(),
                    5 => words[2] = dice.one_of(&["1", "2", "3", "16", "17", "8192"]).to_string(),
                    6 => words[3] = if words[3] == "solid" { "holes".to_string() } else { "solid".to_string() },
                    // Or the bytes themselves are not what they were.
                    _ => if !bytes.is_empty() {
                        let from = (dice.next() * bytes.len() as f32) as usize % bytes.len();
                        let to = (from + 1 + (dice.next() * 40.0) as usize).min(bytes.len());
                        match round % 3 {
                            0 => bytes[from..to].fill(0),
                            1 => bytes[from..to].iter_mut().for_each(|b| *b ^= 0xff),
                            _ => bytes.copy_within(from..to, 0),
                        }
                    },
                }
                lines[which] = words.join(" ");
            }
            let was = lines.join("\n");
            let file = joined(&(lines.join("\n") + "\n"), &bytes);
            let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let read = read(file.clone()).is_ok();
                read_and_walked(file, &mut Dice(round as u64 + 1));
                read
            }));
            let mut tally = tally.lock().unwrap();
            match walked {
                Ok(read) => { tally.0 += 1; tally.1 += read as usize; }
                Err(_) => { tally.2 = was; return; }
            }
        }
    });
    let (tried, read, wrong) = done.lock().unwrap().clone();
    assert!(wrong.is_empty(), "this plan brought it down:\n{wrong}");
    assert!(finished, "it is still at it after {tried} files");
    assert!(read > 50 && read < tried, "{read} of {tried} were let through");
}

/// A fence: pickets so many dots wide and as far apart, on a rail along
/// its foot that is solid all the way, with a fine pattern on the wood.
fn fence(wide: usize, tall: usize, picket: usize, rail: usize) -> Picture {
    let dots = (0..wide * tall).map(|i| {
        let (x, y) = (i / tall, i % tall);
        if x / picket % 2 == 0 || y + rail >= tall { [(i * 7) as u8, (x * 5) as u8, (y * 13 % 251) as u8, 255] } else { [0; 4] }
    }).collect();
    Picture { wide, tall, dots }
}

#[test]
fn a_ramp_is_as_sharp_from_a_file_as_it_is_whole() {
    // Four metres wide, and going up half a metre over the four metres it
    // goes back: its picture has many dots across and few down.
    let (mut plan, mut pictures) = field();
    plan.uprights.push(Upright { a: at(18.0, 20.0), b: at(22.0, 20.0), bottom: 0.0, top: 0.5, lean: 4.0, both_ways: false, picture: pictures.len() });
    pictures.push(fine(1024, 128, 9));
    let north = -SOUTH;
    let spots = [(at(20.0, 20.5), EYE, north), (at(20.0, 22.0), EYE, north), (at(19.0, 24.0), EYE, north), (at(23.0, 21.0), EYE, -2.4)];
    let differ = differing(&plan, &pictures, &spots);
    assert_eq!(differ, [0; 4], "dots that differ from each of four spots, of {}", W * H);
}

#[test]
fn what_goes_on_below_the_ground_behind_a_fence_shows_the_same_from_a_file_as_whole() {
    // A fence of pickets on a rail one dot high, and behind it a post
    // whose picture goes on a little below the ground.
    let (mut plan, mut pictures) = field();
    plan.uprights.push(Upright { a: at(17.0, 20.0), b: at(23.0, 20.0), bottom: 0.0, top: 0.8, lean: 0.0, both_ways: true, picture: pictures.len() });
    pictures.push(fence(320, 512, 2, 1));
    plan.cutouts.push(Cutout { at: at(20.0, 19.4), wide: 3.0, bottom: -0.3, top: 1.5, reach: 0.0, picture: pictures.len(), ways: 1, first_way: 0.0, step: 1.0 });
    pictures.push(Picture::plain(2, 2, [0, 200, 0, 255]));
    let spots: Vec<(Vec2, f32, f32)> = (0..8).map(|i| (at(17.0 + i as f32, 24.0 + 0.9 * i as f32), EYE, -SOUTH)).collect();
    let differ = differing(&plan, &pictures, &spots);
    assert_eq!(differ, [0; 8], "dots that differ from each of eight spots, of {}", W * H);
}

#[test]
fn pictures_that_a_frame_holds_outlast_the_place_and_whatever_it_lets_go_of() {
    let (plan, pictures) = fine_yard();
    let kept = read(write(&plan, &pictures).unwrap()).unwrap();
    kept.settle(at(5.4, 3.0), SHARP);
    // What a frame holds on to as it begins.
    let held = kept.pictures();
    let before: Vec<Picture> = held.iter().map(|p| p.copy(p.pick(0.0, 0.0)).clone()).collect();
    // The eye goes across the yard, and the place lets go of the wall it was at; then the place itself goes.
    kept.settle(at(0.6, 3.0), SHARP);
    assert!(kept.pictures()[0].from() > held[0].from(), "the place has let go of some of it");
    drop(kept);
    for (p, was) in held.iter().zip(&before) { assert!(p.copy(p.pick(0.0, 0.0)) == was); }
}

#[test]
fn out_of_a_door_on_low_ground_the_eye_is_as_low_as_the_ground_at_once() {
    use crate::world::World;
    let mut plan = yard();
    plan.grounds.push((at(0.0, 3.0), at(6.0, 6.0), -0.5));
    plan.grounds.push((at(2.0, 4.0), at(4.0, 6.0), -1.0));
    let mut w = World::new_apartment();
    w.outside = Some(read(write(&plan, &pictures()).unwrap()).unwrap());
    w.use_door();
    assert_eq!(w.ground(), -1.0, "the later of two pieces that lie over one another");
    w.walk(0.0, 0.0, 1.0 / 60.0);
    assert_eq!(w.ground(), -1.0);
    // In again and out again, having been elsewhere meanwhile.
    w.use_door();
    w.use_door();
    assert_eq!(w.ground(), -1.0);
    // And up out of the hollow a little at a time.
    let mut heights = vec![];
    for _ in 0..200 { w.walk(0.03, 0.0, 1.0 / 60.0); heights.push(w.ground()); }
    assert_eq!(heights.last(), Some(&0.0), "at {:?}", w.body.pos);
    assert!(heights.windows(2).all(|h| h[1] >= h[0] && h[1] - h[0] < 0.03), "never down again, and never at a bound");
}

#[test]
fn standing_still_the_picture_stays_as_it_is_and_takes_no_more_room_as_time_goes_by() {
    let (plan, pictures) = fine_yard();
    let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
    let kept = read(write(&plan, &pictures).unwrap()).unwrap();
    // Looking along a wall and across the floor, where copies of all slants are drawn from.
    let (from, angle) = (at(5.5, 0.6), 1.3);
    let first = seen_standing(&kept, from, angle);
    assert!(first == seen(&whole, from, angle));
    let mut held = kept.bytes();
    for frame in 0..400 {
        assert!(seen(&kept, from, angle) == first, "frame {frame} is not like the first");
        let now = kept.bytes();
        assert!(now <= held, "at frame {frame} it takes {now} bytes, and took {held} before");
        held = now;
    }
}
