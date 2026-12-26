//! A painted place as a file.
//!
//! First its plan, as text with a thing to a line, in metres and radians;
//! `Plan` says what each of them is. Then its pictures, one straight after
//! another, in the order the plan lists them.
//!
//! Format (v2):
//!   painted place v2
//!   air <red> <green> <blue> <thick>
//!   door <a> <b> <stand> <facing>
//!   far <picture> <picture> <picture> <picture>
//!   up <a> <b> <bottom> <top> <lean> <front|both> <picture>
//!   level <from> <to> <z> <above|below> <picture>
//!   cutout <at> <wide> <bottom> <top> <reach> <first way> <step> <ways> <picture>
//!   box <corner> <corner>
//!   ground <corner> <corner> <z>
//!   picture <wide> <tall> <solid|holes> <bytes> <bytes> ...
//!   end
//! There is one `air`, one `door` and one `far`, and as many of the others
//! as it takes, in any order. A line ends in a newline and nothing else.
//!
//! A corner, or any other spot on the plan, is x and then y. Of the two
//! corners of a level side, a box or a piece of ground, the one where
//! both are smaller comes first. Where two level sides at the ground or
//! below it lie over one another, the one that comes later is on top, and
//! of two pieces of ground the later counts. The ground is at 0 wherever
//! no piece says it lies lower; none lies higher. A level side is at the
//! ground, and an upright one stands on it, if it is no higher than the
//! ground is under the highest of its corners and its middle. The air's
//! color runs from 0 to 255. A cut-out with more than one picture has a
//! step that is not 0. Pictures are counted from 0.
//!
//! A picture is kept a column at a time, from the left, and each column
//! from the top: a byte each for red, green and blue, already multiplied by
//! how solid the dot is, and one for how solid it is. One without holes
//! goes without the fourth. Every byte is kept as how much it is more than
//! the same one a column before, going round at 256, and the whole of it
//! deflated (zlib).
//!
//! It is kept like that several times over, each time half as wide and
//! half as tall as the time before (rounding up): these are its levels, the
//! full picture first, and the line gives the bytes of each. The game
//! unpacks only the levels it has use for where the eye is. How many there
//! are goes by how the picture is hung: count a side of up to 2 dots as 1
//! and one more for each halving it takes to get there, but 8 at the most.
//! A picture on an upright or a level side has as many levels as its
//! shorter side counts, whatever else it is hung with. Of the others, a
//! cut-out's has as many as its longer side counts, and the rest have 1:
//! the far pictures, and any that nothing is hung with. A file whose
//! pictures have other numbers of levels than these is refused.

use super::picture::{self, Seen};
use super::{hands, in_parallel, Air, Cutout, Door, Level, Painted, Picture, Plan, Upright};
use crate::space::Vec2;
use std::fmt::Write;
use std::ops::Range;
use std::str::{FromStr, SplitAsciiWhitespace};

const FIRST_LINE: &str = "painted place v2";
/// The most room a plan takes, in bytes, the longest side of a picture, and
/// the most dots that are unpacked when a place is read: the last level of
/// each of its pictures.
const MOST_PLAN: usize = 16 << 20;
const MOST_SIDE: usize = 8192;
const MOST_DOTS: u64 = 64_000_000;
/// Deflate never packs tighter than this many bytes to one.
const TIGHTEST: usize = 1032;
/// The most of a word that is said back when it is wrong, in letters.
const MOST_SAID: usize = 24;

/// A picture as the plan speaks of it, and where in the file each of its
/// levels lies.
pub(super) struct Packed {
    pub wide: usize,
    pub tall: usize,
    /// Bytes to a dot.
    pub each: usize,
    levels: Vec<Range<usize>>,
}

/// Reads a place: its plan, and of each picture the smallest level. Whatever
/// is in the file, this comes back with a place that can be walked about in
/// or with what is wrong; it does not panic, and no picture is ever given
/// more room than its bytes in the file can fill.
pub fn read(file: Vec<u8>) -> Result<Painted, String> {
    let (plan, packed) = parse(&file)?;
    Painted::kept(plan, file, packed)
}

/// The file that reads back as this place.
pub fn write(plan: &Plan, pictures: &[Picture]) -> Result<Vec<u8>, String> {
    plan.check(&pictures.iter().map(Picture::size).collect::<Result<Vec<_>, _>>()?)?;
    let seen = plan.seen(pictures.len());
    let packed = in_parallel(hands(), pictures.iter().zip(seen).collect(), |(p, seen)| pack(p, seen));

    let spot = |p: &Vec2| format!("{} {}", p.x, p.y);
    let Plan { air, uprights, levels, cutouts, far, boxes, grounds, door } = plan;
    let mut text = format!("{FIRST_LINE}\n");
    let mut line = |words: String| { let _ = writeln!(text, "{words}"); };
    line(format!("air {} {} {} {}", air.color[0], air.color[1], air.color[2], air.thick));
    line(format!("door {} {} {} {}", spot(&door.a), spot(&door.b), spot(&door.stand), door.facing));
    line(format!("far {} {} {} {}", far[0], far[1], far[2], far[3]));
    for u in uprights {
        let from = if u.both_ways { "both" } else { "front" };
        line(format!("up {} {} {} {} {} {from} {}", spot(&u.a), spot(&u.b), u.bottom, u.top, u.lean, u.picture));
    }
    for l in levels {
        let from = if l.underside { "below" } else { "above" };
        line(format!("level {} {} {} {from} {}", spot(&l.from), spot(&l.to), l.z, l.picture));
    }
    for c in cutouts {
        line(format!("cutout {} {} {} {} {} {} {} {} {}",
            spot(&c.at), c.wide, c.bottom, c.top, c.reach, c.first_way, c.step, c.ways, c.picture));
    }
    for (lo, hi) in boxes { line(format!("box {} {}", spot(lo), spot(hi))); }
    for (lo, hi, z) in grounds { line(format!("ground {} {} {z}", spot(lo), spot(hi))); }
    for (p, (each, levels)) in pictures.iter().zip(&packed) {
        let kind = if *each == 4 { "holes" } else { "solid" };
        let bytes: Vec<String> = levels.iter().map(|l| l.len().to_string()).collect();
        line(format!("picture {} {} {kind} {}", p.wide, p.tall, bytes.join(" ")));
    }
    line("end".into());

    let mut file = text.into_bytes();
    if file.len() > MOST_PLAN { return Err("the plan is too long".into()); }
    for level in packed.iter().flat_map(|(_, levels)| levels) { file.extend(level); }
    parse(&file)?;
    Ok(file)
}

/// The plan, looked over, and where in the file each picture lies.
fn parse(file: &[u8]) -> Result<(Plan, Vec<Packed>), String> {
    let last = b"\nend\n";
    let start = &file[..file.len().min(MOST_PLAN)];
    // The whole of its first line, so that a later kind of file is not
    // taken for this one.
    let first = start.split(|byte| *byte == b'\n').next().unwrap_or(start);
    if first != FIRST_LINE.as_bytes() {
        let other = first.starts_with(b"painted place v");
        return Err(format!("it {} {FIRST_LINE:?}", if other { "was painted for another version of the game, and has to be painted again: this one reads" } else { "does not start with" }));
    }
    let length = start.windows(last.len()).position(|w| w == last).ok_or("its plan has no end")?;
    let text = std::str::from_utf8(&start[..length]).map_err(|_| "its plan is not text")?;
    // Where the next picture's bytes begin.
    let mut next = length + last.len();

    let (mut air, mut door, mut far) = (None, None, None);
    let (mut uprights, mut levels, mut cutouts) = (vec![], vec![], vec![]);
    let (mut boxes, mut grounds, mut packed) = (vec![], vec![], vec![]);
    for (number, line) in text.lines().enumerate().skip(1) {
        let mut words = Words(line.split_ascii_whitespace());
        let w = &mut words;
        let mut add = || {
            match w.next::<String>()?.as_str() {
                "air" => once(&mut air, Air { color: [w.next()?, w.next()?, w.next()?], thick: w.next()? })?,
                "door" => once(&mut door, Door { a: w.spot()?, b: w.spot()?, stand: w.spot()?, facing: w.next()? })?,
                "far" => once(&mut far, [w.next()?, w.next()?, w.next()?, w.next()?])?,
                "up" => uprights.push(Upright {
                    a: w.spot()?, b: w.spot()?, bottom: w.next()?, top: w.next()?, lean: w.next()?,
                    both_ways: w.either("front", "both")?, picture: w.next()?,
                }),
                "level" => levels.push(Level {
                    from: w.spot()?, to: w.spot()?, z: w.next()?,
                    underside: w.either("above", "below")?, picture: w.next()?,
                }),
                "cutout" => cutouts.push(Cutout {
                    at: w.spot()?, wide: w.next()?, bottom: w.next()?, top: w.next()?, reach: w.next()?,
                    first_way: w.next()?, step: w.next()?, ways: w.next()?, picture: w.next()?,
                }),
                "box" => boxes.push((w.spot()?, w.spot()?)),
                "ground" => grounds.push((w.spot()?, w.spot()?, w.next()?)),
                "picture" => {
                    let (wide, tall) = (w.next()?, w.next()?);
                    let each = if w.either("solid", "holes")? { 4 } else { 3 };
                    let mut levels = vec![];
                    while !w.is_done() {
                        let end = next.checked_add(w.next()?).filter(|end| *end <= file.len()).ok_or("the file is cut short")?;
                        levels.push(next..end);
                        next = end;
                    }
                    packed.push(Packed { wide, tall, each, levels });
                }
                other => return Err(format!("{} is nothing a place has", said(other))),
            }
            if w.is_done() { Ok(()) } else { Err("there is more on it than belongs there".to_string()) }
        };
        add().map_err(|wrong| format!("line {}: {wrong}", number + 1))?;
    }
    if next != file.len() { return Err("there is more in the file than its plan says".into()); }

    let side = |n: usize| (1..=MOST_SIDE).contains(&n);
    if !packed.iter().all(|p| side(p.wide) && side(p.tall)) { return Err("a picture has no size, or too much".into()); }
    let plan = Plan {
        air: air.ok_or("it has no air")?, door: door.ok_or("it has no door")?, far: far.ok_or("it has nothing far off")?,
        uprights, levels, cutouts, boxes, grounds,
    };
    plan.check(&packed.iter().map(|p| (p.wide, p.tall)).collect::<Vec<_>>())?;
    let kept_right = |(p, seen): (&Packed, Seen)| p.levels.len() == picture::levels(seen, p.wide, p.tall);
    if !packed.iter().zip(plan.seen(packed.len())).all(kept_right) { return Err("a picture is not kept at the levels it should be".into()); }
    let last = |p: &Packed| picture::level_size(p.wide, p.tall, p.levels.len() - 1);
    if packed.iter().map(|p| (last(p).0 * last(p).1) as u64).sum::<u64>() > MOST_DOTS {
        return Err("there is too much in its pictures to begin with".into());
    }
    Ok((plan, packed))
}

/// What is left of a line, a word at a time.
struct Words<'a>(SplitAsciiWhitespace<'a>);

impl Words<'_> {
    fn is_done(&self) -> bool { self.0.clone().next().is_none() }

    fn next<T: FromStr>(&mut self) -> Result<T, String> {
        let word = self.0.next().ok_or("something is missing at its end")?;
        word.parse().map_err(|_| format!("{} is not what belongs there", said(word)))
    }

    fn spot(&mut self) -> Result<Vec2, String> { Ok(Vec2::new(self.next()?, self.next()?)) }

    /// Whether it is `yes`, and not `no`.
    fn either(&mut self, no: &str, yes: &str) -> Result<bool, String> {
        let word = self.next::<String>()?;
        if word == yes || word == no { Ok(word == yes) } else { Err(format!("{} is neither {no:?} nor {yes:?}", said(&word))) }
    }
}

/// A word of a plan as it is said back when it is wrong: no more than its
/// start, if it is long.
fn said(word: &str) -> String {
    match word.char_indices().nth(MOST_SAID) {
        Some((end, _)) => format!("{:?} and so on", &word[..end]),
        None => format!("{word:?}"),
    }
}

fn once<T>(place: &mut Option<T>, it: T) -> Result<(), String> {
    if place.replace(it).is_none() { Ok(()) } else { Err("a place has only one of these".into()) }
}

/// A picture's levels, each packed, and how many bytes it takes to a dot.
fn pack(p: &Picture, seen: Seen) -> (usize, Vec<Vec<u8>>) {
    let each = if p.has_holes() { 4 } else { 3 };
    let mut level = p.clone();
    let levels = (0..picture::levels(seen, p.wide, p.tall)).map(|_| {
        let bytes: Vec<u8> = level.dots.iter().flat_map(|dot| &dot[..each]).copied().collect();
        let column = level.tall * each;
        let steps: Vec<u8> = (0..bytes.len())
            .map(|i| if i < column { bytes[i] } else { bytes[i].wrapping_sub(bytes[i - column]) })
            .collect();
        level = level.halved();
        miniz_oxide::deflate::compress_to_vec_zlib(&steps, 9)
    }).collect();
    (each, levels)
}

impl Packed {
    /// One of its levels, out of the file it lies in.
    pub fn unpack(&self, file: &[u8], level: usize) -> Result<Picture, String> {
        let wrong = || "a picture is damaged".to_string();
        let bytes = self.levels.get(level).and_then(|at| file.get(at.clone())).ok_or_else(wrong)?;
        let (wide, tall) = picture::level_size(self.wide, self.tall, level);
        let (column, whole) = (tall * self.each, wide * tall * self.each);
        if whole / TIGHTEST > bytes.len() { return Err(wrong()); }
        let mut bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, whole).map_err(|_| wrong())?;
        if bytes.len() != whole { return Err(wrong()); }
        for i in column..whole { bytes[i] = bytes[i].wrapping_add(bytes[i - column]); }
        let dots = bytes.chunks_exact(self.each).map(|b| [b[0], b[1], b[2], b.get(3).copied().unwrap_or(255)]).collect();
        Ok(Picture { wide, tall, dots })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::painted::tests::{alone, pictures, yard};
    use crate::painted::{View, EYE};

    fn file() -> Vec<u8> { write(&yard(), &pictures()).unwrap() }

    /// The same file with one bit of its plan put another way.
    fn with(from: &str, to: &str) -> Vec<u8> {
        let file = file();
        let at = file.windows(from.len()).position(|w| w == from.as_bytes()).expect(from);
        [&file[..at], to.as_bytes(), &file[at + from.len()..]].concat()
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let (mut plan, packed) = (yard(), pictures());
        plan.uprights[0].both_ways = true;
        plan.uprights[1].lean = -0.25;
        plan.levels.push(Level { z: 2.5, underside: true, ..plan.levels[0].clone() });
        plan.grounds.push((Vec2::new(1.0, 1.0), Vec2::new(2.0, 3.5), -0.25));
        let read = read(write(&plan, &packed).unwrap()).unwrap();
        assert_eq!(read.plan, plan);
        read.unpack_all();
        let now = read.pictures();
        for (sizes, picture) in now.iter().zip(&packed) { assert_eq!(sizes.copy(sizes.pick(0.0, 0.0)), picture); }
        assert_eq!(now.len(), packed.len());
    }

    #[test]
    fn a_file_cut_short_anywhere_is_refused() {
        let file = file();
        for n in 0..file.len() { assert!(parse(&file[..n]).is_err(), "cut short at {n}"); }
        assert!(parse(&[&file[..], b"!"].concat()).is_err(), "and one with too much");
    }

    #[test]
    fn a_damaged_file_is_refused_or_read_but_never_panics() {
        let mut file = file();
        for i in 0..file.len() {
            for flip in [1, 16, 128] {
                file[i] ^= flip;
                // What is let through can be unpacked as far as it is whole,
                // and drawn.
                if let Ok(place) = read(file.clone()) {
                    place.unpack_all();
                    let view = View { at: place.plan.door.stand, height: EYE, angle: place.plan.door.facing, fov_tan: 0.577, horizon: 12.0 };
                    place.draw(&view, 40, &mut [0; 40 * 24]);
                }
                file[i] ^= flip;
            }
        }
    }

    #[test]
    fn a_damaged_level_is_found_when_it_is_wanted_and_its_picture_stays_blurred() {
        // The wall at x = 6 has the first picture, whose levels come first.
        let (plan, mut pictures) = (yard(), pictures());
        pictures[0] = Picture { wide: 256, tall: 256, dots: (0..256 * 256).map(|i| [i as u8, (i / 256) as u8, 7, 255]).collect() };
        let mut file = write(&plan, &pictures).unwrap();
        let (_, packed) = parse(&file).unwrap();
        let (full, levels) = (packed[0].levels[0].clone(), packed[0].levels.len());
        file[full.start + full.len() / 2] ^= 0xff;
        // Nothing is the matter until the eye comes up to that wall.
        let place = alone(read(file).unwrap());
        assert_eq!(place.pictures()[0].from(), levels - 1);
        for _ in 0..levels + 2 {
            place.look_from(Vec2::new(5.4, 3.0), 160.0 * 0.5 / 0.577);
            place.unpack(usize::MAX);
        }
        assert_eq!(place.pictures()[0].from(), 1, "all of it but the damaged level");
        let short = place.held.short.lock().unwrap();
        assert!(short.settled && short.of.is_empty() && short.spoilt.iter().eq([(&0, &0)]), "which is not asked for again");
    }

    #[test]
    fn a_file_that_promises_more_than_it_holds_is_refused() {
        let kept = file();
        let (_, packed) = parse(&kept).unwrap();
        let big = Packed { wide: MOST_SIDE, tall: MOST_SIDE, each: 4, levels: packed[0].levels.clone() };
        assert!(big.unpack(&kept, 0).is_err(), "a big picture from a few bytes");
        let first = format!("picture {} {}", packed[0].wide, packed[0].tall);
        for size in ["0 4", "4 0", "8193 1", "4294967296 4294967296", "99999999999999999999 1", "-1 4", "1.5 4"] {
            assert!(parse(&with(&first, &format!("picture {size}"))).is_err(), "{size}");
        }
        assert!(parse(&with(" solid ", " solid 0 ")).is_err(), "a level more than it should have");
        assert!(parse(&with(" solid ", " solid 99999999999999999999 ")).is_err(), "and one of more bytes than there are");
        // A picture that nothing is hung with has one level, which is
        // unpacked when the place is read.
        let many = "picture 8192 8192 solid 0\nend\n";
        assert!(parse(&with("end\n", many)).is_err(), "too much to unpack at once");
    }

    #[test]
    fn numbers_that_are_none_are_refused() {
        for number in ["nan", "inf", "-inf", "1e999", "ten", "1e6"] {
            let wrong = parse(&with("air ", &format!("air {number} "))).err();
            assert!(wrong.is_some(), "{number}");
            assert!(parse(&with("box ", &format!("box {number} 0 "))).is_err(), "{number}");
        }
    }

    #[test]
    fn a_line_that_makes_no_sense_is_named() {
        let wrong = |from, to| parse(&with(from, to)).map(|_| ()).unwrap_err();
        assert!(wrong("\nair ", "\nhair ").starts_with("line 2:"));
        assert!(wrong("\ndoor ", "\ndoor 1 ").starts_with("line 3:"));
        assert!(wrong("\nend\n", "\nfar 0 1 2 3\nend\n").contains("only one"));
        assert!(wrong(" front ", " back ").contains("neither"));
        assert!(wrong("painted place v2", "painted place v1").contains("painted again"));
        assert!(wrong("painted place v2", "painted place v23").contains("painted again"), "one that only starts like it");
        assert!(wrong("painted place v2", "tainted place v2").contains("does not start with \"painted place v2\""));
    }

    #[test]
    fn no_more_of_a_long_word_is_said_back_than_its_start() {
        let wrong = |from, to: &str| parse(&with(from, to)).map(|_| ()).unwrap_err();
        let long = "x".repeat(5000);
        for said in [wrong("\nair ", &format!("\nair {long} ")), wrong("\nair ", &format!("\n{long} ")), wrong(" front ", &format!(" {long} "))] {
            assert!(said.contains("\"xxxxxxxxxxxxxxxxxxxxxxxx\" and so on") && said.len() < 100, "{}", &said[..100.min(said.len())]);
        }
        assert!(wrong("\nair ", "\nhair ").contains("\"hair\" is nothing"), "and a short one whole");
    }

    #[test]
    fn a_picture_without_holes_goes_without_the_fourth_byte() {
        let mut p = Picture::plain(40, 30, [9, 8, 7, 255]);
        assert_eq!(pack(&p, Seen::Upright).0, 3);
        p.dots[5] = [0; 4];
        let (each, levels) = pack(&p, Seen::Upright);
        assert_eq!(each, 4);
        let packed = Packed { wide: 40, tall: 30, each, levels: vec![Range { start: 0, end: levels[0].len() }] };
        assert_eq!(packed.unpack(&levels[0], 0).unwrap(), p);
    }

    #[test]
    fn each_level_is_half_as_wide_and_tall_as_the_one_before() {
        let p = Picture { wide: 40, tall: 30, dots: (0..40 * 30).map(|i| [(i * 7) as u8, (i / 30 * 5) as u8, (i * 13 % 251) as u8, 255]).collect() };
        let (each, levels) = pack(&p, Seen::Level);
        assert_eq!(levels.len(), 5, "30 dots are halved four times before 2 are left");
        let file = levels.concat();
        let mut at = 0;
        let packed = Packed { wide: 40, tall: 30, each, levels: levels.iter().map(|l| { at += l.len(); at - l.len()..at }).collect() };
        let mut halved = p;
        for (level, size) in [(40, 30), (20, 15), (10, 8), (5, 4), (3, 2)].into_iter().enumerate() {
            assert_eq!((halved.wide, halved.tall), size);
            assert!(packed.unpack(&file, level).unwrap() == halved, "level {level} is the picture halved that often");
            halved = halved.halved();
        }
        assert!(packed.unpack(&file, 5).is_err(), "and there is no sixth");
    }
}
