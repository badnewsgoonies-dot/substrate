//! More that ought to hold of a place kept in its file, and of ground
//! that lies lower: each test says what in its name.

use super::tests::{alone, pictures, yard};
use super::*;
use std::time::Duration;

const W: usize = 160;
const H: usize = 100;
/// How many dots a metre takes up a metre off, on a screen that wide.
const SHARP: f32 = W as f32 * 0.5 / 0.577;

const EAST: f32 = 0.0;
const SOUTH: f32 = std::f32::consts::FRAC_PI_2;
const WEST: f32 = std::f32::consts::PI;

const GOLD: [u8; 4] = [180, 150, 0, 255];
const PINK: [u8; 4] = [200, 0, 200, 255];

fn at(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

fn seen_from(place: &Painted, from: Vec2, height: f32, angle: f32) -> Vec<u32> { seen_looking_down(place, from, height, angle, H as f32 * 0.5) }

fn seen(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> { seen_from(place, from, EYE, angle) }

fn differing(a: &[u32], b: &[u32]) -> usize { a.iter().zip(b).filter(|(a, b)| a != b).count() }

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

/// What is seen from a spot once the player has stood there for a while:
/// frame after frame is drawn, as the game does, until nothing more is
/// unpacked.
fn seen_standing(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> {
    for frame in 0..400 {
        seen(place, from, angle);
        std::thread::sleep(Duration::from_millis(5));
        let short = place.held.short.lock().unwrap();
        // Whoever stands is there for more than a frame or two.
        if frame >= 3 && short.settled && short.of.is_empty() { break; }
    }
    seen(place, from, angle)
}

/// Does something on a thread of its own, and says whether it was done in
/// time.
fn done_in_time(seconds: u64, what: impl FnOnce() + Send + 'static) -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || { what(); let _ = done.send(()); });
    wait.recv_timeout(Duration::from_secs(seconds)).is_ok()
}

/// The yard with a crate in it half a metre high, and the post behind the
/// crate: all of it lifted so far, and the ground with it.
fn yard_with_a_crate(by: f32) -> Painted {
    let (mut plan, mut pictures) = (yard(), pictures());
    plan.cutouts[0].at = at(5.5, 3.0);
    // The crate's front, towards x = 0, and its top.
    plan.uprights.push(Upright { a: at(4.0, 2.0), b: at(4.0, 4.0), bottom: 0.0, top: 0.5, lean: 0.0, both_ways: false, picture: pictures.len() });
    pictures.push(Picture::plain(2, 2, PINK));
    plan.levels.push(Level { from: at(4.0, 2.0), to: at(5.0, 4.0), z: 0.5, underside: false, picture: pictures.len() });
    pictures.push(Picture::plain(2, 2, GOLD));
    for u in &mut plan.uprights { (u.bottom, u.top) = (u.bottom + by, u.top + by); }
    for l in &mut plan.levels { l.z += by; }
    for c in &mut plan.cutouts { (c.bottom, c.top) = (c.bottom + by, c.top + by); }
    plan.grounds.push((at(-1.0, -1.0), at(7.0, 7.0), by));
    Painted::new(plan, pictures).unwrap()
}

#[test]
fn a_crate_hides_what_stands_behind_it_on_lower_ground_too() {
    // From across the yard the top of the crate is in sight, and hides the
    // foot of the post behind it.
    let (from, angle) = (at(0.5, 3.0), EAST);
    let flat = seen_from(&yard_with_a_crate(0.0), from, EYE, angle);
    let gold = flat.iter().filter(|&&p| p == 0xb49600).count();
    assert!(gold > 100, "the top of the crate is in sight: {gold} dots of it");
    let mut wrong = vec![];
    for by in [-0.25, -0.6, -1.0] {
        let lifted = seen_from(&yard_with_a_crate(by), from, EYE + by, angle);
        let differ = differing(&flat, &lifted);
        let top = lifted.iter().filter(|&&p| p == 0xb49600).count();
        if differ > 0 { wrong.push(format!("with the ground at {by}: {differ} dots differ, and {top} dots of the crate's top show where {gold} should")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

#[test]
fn a_wall_is_as_sharp_as_it_should_be_once_the_eye_stands_however_it_came_there() {
    // The wall at x = 6 has the first picture: six metres by three, and
    // here with as many dots to the metre both ways.
    let (plan, mut pictures) = fine_yard();
    pictures[0] = fine(4096, 2048, 3);
    let whole = Painted::new(plan.clone(), pictures.clone()).unwrap();
    let kept = read(write(&plan, &pictures).unwrap()).unwrap();
    // A metre from it, and then a little less than half a metre nearer.
    let (first, then) = (at(5.0, 3.0), at(5.45, 3.0));
    assert!((then - first).length() < A_FEW_STEPS);
    assert!(seen_standing(&kept, first, EAST) == seen(&whole, first, EAST), "it is all there to begin with");
    let level = kept.pictures()[0].from();
    let (a, b) = (seen_standing(&kept, then, EAST), seen(&whole, then, EAST));
    let differ = differing(&a, &b);
    // What it would be if what the eye is short of there were worked out.
    kept.settle(then, SHARP);
    let settled = differing(&seen(&kept, then, EAST), &b);
    assert_eq!(differ, 0, "dots that differ after a step of {} metres towards the wall, of {}: it is held from level {level}, and from level {} once settled there, when {settled} differ", (then - first).length(), W * H, kept.pictures()[0].from());
}

#[test]
fn unpacking_says_there_is_more_for_as_long_as_there_is_and_no_longer() {
    let (plan, pictures) = fine_yard();
    let kept = alone(read(write(&plan, &pictures).unwrap()).unwrap());
    kept.look_from(at(5.4, 3.0), SHARP);
    let listed = kept.held.short.lock().unwrap().of.len();
    assert!(listed > 2, "several levels are wanted: {listed}");
    // One level at a time.
    let mut said_more = 0;
    while kept.unpack(1) {
        said_more += 1;
        assert!(said_more < 10_000, "it never says it is done");
    }
    assert_eq!(said_more + 1, listed, "it said there was more {said_more} times for {listed} levels");
}

#[test]
fn a_far_picture_that_hangs_on_a_wall_and_has_a_damaged_level_does_not_keep_the_place_settling() {
    // The sky is the picture of the wall at x = 6, whose levels come first
    // in the file: its full size is damaged.
    let (mut plan, mut pictures) = fine_yard();
    pictures[0] = fine(1024, 1024, 3);
    plan.far = [0; 4];
    let file = write(&plan, &pictures).unwrap();
    let end = file.windows(5).position(|w| w == b"\nend\n").unwrap() + 5;
    let mut damaged = file.clone();
    // Its bytes are the first number on the first picture's line.
    let text = String::from_utf8(file[..end].to_vec()).unwrap();
    let full: usize = text.lines().find(|l| l.starts_with("picture ")).unwrap().split(' ').nth(4).unwrap().parse().unwrap();
    for b in &mut damaged[end + full / 2..end + full / 2 + 64] { *b ^= 0x5a; }
    let kept = std::sync::Arc::new(read(damaged).unwrap());
    let settling = kept.clone();
    assert!(done_in_time(20, move || {
        for spot in [at(5.4, 3.0), at(0.6, 3.0), at(5.4, 3.0), at(3.0, 3.0)] { settling.settle(spot, SHARP); }
    }), "it is still settling");
    assert!(kept.pictures()[0].from() >= 1, "the damaged level is not here");
    assert!(!seen(&kept, at(3.0, 0.6), SOUTH).contains(&0xff00ff));
}

/// A yard in two halves, the half towards x = 6 half a metre higher than
/// the other, with a riser between them: on each half a mat and a post
/// whose picture goes on a little below its foot, and on the lower half a
/// crate with a post behind it, if asked for. `low` is how high the plan
/// says the lower half lies.
fn yard_in_two_halves(low: f32, with_a_crate: bool) -> Painted {
    let high = low + 0.5;
    let wall = |a, b, picture| Upright { a, b, bottom: low, top: low + 3.5, lean: 0.0, both_ways: false, picture };
    let post = |at, bottom: f32, picture| Cutout { at, wide: 0.5, bottom: bottom - 0.2, top: bottom + 1.5, reach: 0.0, picture, ways: 1, first_way: 0.0, step: 1.0 };
    let mut plan = Plan {
        air: Air { color: [0.0; 3], thick: 1.0e6 },
        uprights: vec![
            wall(at(6.0, 0.0), at(6.0, 6.0), 0), wall(at(6.0, 6.0), at(0.0, 6.0), 1),
            wall(at(0.0, 6.0), at(0.0, 0.0), 2), wall(at(0.0, 0.0), at(6.0, 0.0), 3),
            // The riser, seen from the lower half.
            Upright { a: at(3.0, 0.0), b: at(3.0, 6.0), bottom: low, top: high, lean: 0.0, both_ways: false, picture: 4 },
            // The crate's sides towards x = 0, towards y = 0 and towards
            // x = 6: each is there from outside the crate only.
            Upright { a: at(1.0, 0.8), b: at(1.0, 1.6), bottom: low, top: low + 0.8, lean: 0.0, both_ways: false, picture: 5 },
            Upright { a: at(1.8, 0.8), b: at(1.0, 0.8), bottom: low, top: low + 0.8, lean: 0.0, both_ways: false, picture: 5 },
            Upright { a: at(1.8, 1.6), b: at(1.8, 0.8), bottom: low, top: low + 0.8, lean: 0.0, both_ways: false, picture: 5 },
        ],
        levels: vec![
            Level { from: at(0.0, 0.0), to: at(3.0, 6.0), z: low, underside: false, picture: 6 },
            Level { from: at(3.0, 0.0), to: at(6.0, 6.0), z: high, underside: false, picture: 7 },
            // The mats, and the top of the crate.
            Level { from: at(1.0, 2.5), to: at(2.0, 4.0), z: low, underside: false, picture: 8 },
            Level { from: at(4.0, 2.5), to: at(5.0, 4.0), z: high, underside: false, picture: 9 },
            Level { from: at(1.0, 0.8), to: at(1.8, 1.6), z: low + 0.8, underside: false, picture: 10 },
        ],
        cutouts: vec![post(at(1.5, 5.0), low, 11), post(at(5.2, 4.8), high, 12), post(at(0.5, 1.2), low, 13)],
        far: [14; 4],
        boxes: vec![(at(-1.0, -1.0), at(7.0, 0.0))],
        grounds: vec![(at(0.0, 0.0), at(3.0, 6.0), low), (at(3.0, 0.0), at(6.0, 6.0), high)],
        door: Door { a: at(3.5, 6.0), b: at(2.5, 6.0), stand: at(1.5, 5.2), facing: -SOUTH },
    };
    if !with_a_crate {
        plan.uprights.truncate(5);
        plan.levels.truncate(4);
        plan.cutouts.truncate(2);
    }
    let color = |i: u8| [40 + 13 * i, 250 - 15 * i, 30 + 9 * i, 255];
    let mut pictures: Vec<Picture> = (0..14).map(|i| Picture::plain(2, 2, color(i))).collect();
    pictures.push(Picture::plain(8, 8, [10, 20, 60, 255]));
    Painted::new(plan, pictures).unwrap()
}

/// What is seen with the head bent down, so that the ground near by is in
/// sight on so short a screen.
fn seen_looking_down(place: &Painted, from: Vec2, height: f32, angle: f32, horizon: f32) -> Vec<u32> {
    let view = View { at: from, height, angle, fov_tan: 0.577, horizon };
    loop {
        let mut pixels = vec![0xff00ff; W * H];
        place.draw(&view, W, &mut pixels);
        if !place.make_what_was_asked_for() { return pixels; }
    }
}

/// From the lower half at the higher, from the higher at the lower, and
/// along each: where the eye is, how much higher than the lower half the
/// ground there is, which way it looks and which row is level with it.
const TWO_HALVES: [(f32, f32, f32, f32, f32, &str); 6] = [
    (0.6, 3.0, 0.0, EAST, 50.0, "from the lower half at the mat and the post on the higher"),
    (5.8, 3.2, 0.5, WEST, 15.0, "from the higher half down at the mat and the post on the lower"),
    (5.6, 0.6, 0.5, 2.0, 30.0, "along the higher half"),
    (0.5, 5.6, 0.0, -1.2, 30.0, "along the lower half"),
    (3.6, 5.6, 0.5, -2.2, 20.0, "from the higher half down across the lower"),
    (5.0, 1.2, 0.5, WEST, 15.0, "from the higher half down at the crate and the post behind it"),
];

/// How many dots of each of those views are not as they are with the higher
/// half at 0, when the plan has the lower half at `low`.
fn two_halves_differ(low: f32, views: std::ops::Range<usize>) -> Vec<(usize, &'static str)> {
    let with_a_crate = views.end > 5;
    let (flat, other) = (yard_in_two_halves(-0.5, with_a_crate), yard_in_two_halves(low, with_a_crate));
    TWO_HALVES[views].iter().map(|&(x, y, over, angle, horizon, what)| {
        let a = seen_looking_down(&flat, at(x, y), -0.5 + over + EYE, angle, horizon);
        let b = seen_looking_down(&other, at(x, y), low + over + EYE, angle, horizon);
        assert!(!a.contains(&0xff00ff));
        (differing(&a, &b), what)
    }).collect()
}

#[test]
fn a_yard_in_two_halves_looks_the_same_whichever_height_its_plan_calls_nothing() {
    // The higher half at 0, which is as high as ground may lie, against
    // all of it lower.
    let mut wrong = vec![];
    for low in [-1.5, -3.0] {
        for (differ, what) in two_halves_differ(low, 0..5) {
            if differ > 0 { wrong.push(format!("{what}, with the lower half at {low}: {differ} dots are not as with the higher half at 0")); }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn the_crate_in_the_lower_half_hides_the_post_behind_it_whichever_height_the_plan_calls_nothing() {
    let mut wrong = vec![];
    // The crate is taller than the higher half is high: with that half at
    // 0 its top is above 0, and with all of it lower it is not.
    for low in [-1.5, -3.0] {
        for (differ, what) in two_halves_differ(low, 5..6) {
            if differ > 0 { wrong.push(format!("{what}, with the lower half at {low}: {differ} dots are not as with the higher half at 0")); }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn what_is_in_sight_in_the_yard_in_two_halves() {
    // So that the test above looks at what it says: the mats, the feet of
    // the posts and the top of the crate are each in sight somewhere.
    let color = |i: u32| (40 + 13 * i) << 16 | (250 - 15 * i) << 8 | (30 + 9 * i);
    let count = |view: usize, picture: u32| {
        let low = -0.5;
        let (x, y, over, angle, horizon, _) = TWO_HALVES[view];
        seen_looking_down(&yard_in_two_halves(low, true), at(x, y), low + over + EYE, angle, horizon).iter().filter(|&&p| p == color(picture)).count()
    };
    assert!(count(0, 9) > 50 && count(0, 12) > 50, "the mat and the post on the higher half: {} and {}", count(0, 9), count(0, 12));
    assert!(count(1, 8) > 50 && count(1, 11) > 50, "the mat and the post on the lower half: {} and {}", count(1, 8), count(1, 11));
    assert!(count(5, 10) > 50 && count(5, 13) > 50, "the top of the crate and the post behind it: {} and {}", count(5, 10), count(5, 13));
}

/// The field with a cut-out in its middle with a fine pattern on every one
/// of its pictures: whole, and as read from a file.
fn fine_post(ways: usize, first_way: f32, step: f32, wide: f32, dots: (usize, usize)) -> (Painted, Painted, Cutout) {
    let mut plan = Plan {
        air: Air { color: [0.0; 3], thick: 1.0e6 },
        uprights: vec![],
        levels: vec![Level { from: at(0.0, 0.0), to: at(40.0, 40.0), z: 0.0, underside: false, picture: 0 }],
        cutouts: vec![],
        far: [1; 4],
        boxes: vec![(at(-1.0, -1.0), at(41.0, 0.0))],
        grounds: vec![],
        door: Door { a: at(20.5, 0.0), b: at(19.5, 0.0), stand: at(20.0, 1.0), facing: SOUTH },
    };
    let mut pictures = vec![Picture::plain(4, 4, [90, 90, 90, 255]), Picture::plain(8, 8, [10, 20, 60, 255])];
    plan.cutouts.push(Cutout { at: at(20.0, 20.0), wide, bottom: 0.0, top: 3.0, reach: 0.0, picture: pictures.len(), ways, first_way, step });
    for k in 0..ways { pictures.push(fine(dots.0, dots.1, 31 * k)); }
    let cutout = plan.cutouts[0].clone();
    (Painted::new(plan.clone(), pictures.clone()).unwrap(), read(write(&plan, &pictures).unwrap()).unwrap(), cutout)
}

/// How many dots differ between a place from a file and the whole one
/// after the player has stood at one spot, gone to another and stood
/// there: each so many pictures round a cut-out from its first, and so
/// far off it. And how far apart the two spots are.
fn differ_after_a_step(ways: usize, step: f32, wide: f32, first: (f32, f32), then: (f32, f32)) -> (usize, f32) {
    // As many dots to the metre across as down.
    let (whole, kept, post) = fine_post(ways, 0.3, step, wide, ((wide * 156.0) as usize, 481));
    let spot = |(round, off): (f32, f32)| post.at + Vec2::from_angle(post.first_way + post.step * round) * off;
    let back = |(round, _): (f32, f32)| post.first_way + post.step * round + std::f32::consts::PI;
    assert!(seen_standing(&kept, spot(first), back(first)) == seen(&whole, spot(first), back(first)), "it is all there to begin with");
    let (a, b) = (seen_standing(&kept, spot(then), back(then)), seen(&whole, spot(then), back(then)));
    (differing(&a, &b), (spot(then) - spot(first)).length())
}

#[test]
fn a_cut_out_painted_from_nearly_all_the_way_round_stays_sharp_where_its_last_picture_takes_over_from_its_first() {
    // Nineteen pictures an eighteenth of a turn apart, whose last is from
    // the same way as its first, and eighteen that stop a little short of
    // a full turn.
    let mut wrong = vec![];
    // The second kind goes from its first to its last a little before
    // its first, half way across what is left of the turn.
    for (ways, step, off, then) in [(19, -std::f32::consts::TAU / 18.0, 5.0, -0.1), (18, -0.364, 3.0, -0.3)] {
        let (differ, stepped) = differ_after_a_step(ways, step, 1.5, (0.1, off), (then, off));
        assert!(stepped < A_FEW_STEPS, "{stepped}");
        if differ > 0 { wrong.push(format!("{ways} pictures {step} apart: {differ} dots differ after a step of {stepped} metres")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

#[test]
fn a_cut_out_painted_from_many_ways_round_stays_sharp_after_a_short_step_round_it() {
    // Sixty-four pictures a sixty-fourth of a turn apart, a metre off: a
    // step of sixteen centimetres takes the eye a picture and a half round.
    let mut wrong = vec![];
    for (ways, off, first, then) in [(64, 1.0, 3.1, 1.4), (64, 1.0, 3.1, 6.4), (32, 0.55, 3.1, 1.4), (32, 1.5, 3.1, 1.4)] {
        let (differ, stepped) = differ_after_a_step(ways, std::f32::consts::TAU / ways as f32, 0.5, (first, off), (then, off));
        assert!(stepped < A_FEW_STEPS, "{stepped}");
        if differ > 0 { wrong.push(format!("{ways} pictures, {off} metres off, from {first} to {then} of them round: {differ} dots differ after a step of {stepped} metres")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

#[test]
fn a_cut_out_is_as_sharp_as_it_should_be_once_the_eye_stands_however_it_came_there() {
    // One picture that turns to face the eye, with many dots to the metre:
    // three metres off, and then a little less than half a metre nearer.
    let (whole, kept, post) = fine_post(1, 0.0, 1.0, 0.3, (47, 481));
    let spot = |off: f32| post.at + Vec2::from_angle(0.3) * off;
    let (first, then) = (spot(1.7), spot(1.25));
    assert!((then - first).length() < A_FEW_STEPS);
    let back = 0.3 + std::f32::consts::PI;
    assert!(seen_standing(&kept, first, back) == seen(&whole, first, back), "it is all there to begin with");
    let level = kept.pictures()[2].from();
    let differ = differing(&seen_standing(&kept, then, back), &seen(&whole, then, back));
    assert_eq!(differ, 0, "dots that differ after a step of {} metres towards it; it is held from level {level}", (then - first).length());
}

/// The yard with a beam across it overhead, or with its wall at x = 6 in
/// two parts, one over the other: all of it lifted so far, and the ground
/// with it.
fn yard_with_something_overhead(by: f32, beam: bool) -> Painted {
    let (mut plan, mut pictures) = (yard(), pictures());
    plan.cutouts.clear();
    if beam {
        plan.uprights.push(Upright { a: at(5.0, 1.0), b: at(5.0, 5.0), bottom: 2.0, top: 3.0, lean: 0.0, both_ways: false, picture: pictures.len() });
    } else {
        // The upper part comes first in the plan.
        plan.uprights[0].top = 1.5;
        plan.uprights.insert(0, Upright { bottom: 1.5, top: 3.0, picture: pictures.len(), ..plan.uprights[0].clone() });
    }
    pictures.push(Picture::plain(4, 4, GOLD));
    for u in &mut plan.uprights { (u.bottom, u.top) = (u.bottom + by, u.top + by); }
    for l in &mut plan.levels { l.z += by; }
    plan.grounds.push((at(-1.0, -1.0), at(7.0, 7.0), by));
    Painted::new(plan, pictures).unwrap()
}

#[test]
fn what_is_under_something_overhead_is_there_on_lower_ground_too() {
    let (from, angle) = (at(3.0, 3.0), EAST);
    let mut wrong = vec![];
    for beam in [true, false] {
        let flat = seen_from(&yard_with_something_overhead(0.0, beam), from, EYE, angle);
        assert!(flat.contains(&0xb49600) && flat.contains(&0xc80000), "both are in sight");
        for by in [-0.25, -1.0, -2.0, -2.5] {
            let lifted = seen_from(&yard_with_something_overhead(by, beam), from, EYE + by, angle);
            let differ = differing(&flat, &lifted);
            let sky = lifted.iter().filter(|&&p| p == 0x0a143c).count() as i64 - flat.iter().filter(|&&p| p == 0x0a143c).count() as i64;
            let what = if beam { "under a beam" } else { "under the upper part of a wall" };
            if differ > 0 { wrong.push(format!("{what}, with the ground at {by}: {differ} dots differ, and {sky} more of them are sky")); }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

