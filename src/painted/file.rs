//! A painted place as a file.
//!
//! First its plan, as text with a thing to a line, in metres and radians;
//! `Plan` says what each of them is. Then its pictures, one straight after
//! another, in the order the plan lists them.
//!
//! Format (v1):
//!   painted place v1
//!   air <red> <green> <blue> <thick>
//!   door <a> <b> <stand> <facing>
//!   far <picture> <picture> <picture> <picture>
//!   up <a> <b> <bottom> <top> <lean> <front|both> <picture>
//!   level <from> <to> <z> <above|below> <picture>
//!   cutout <at> <wide> <bottom> <top> <reach> <first way> <step> <ways> <picture>
//!   box <corner> <corner>
//!   picture <wide> <tall> <solid|holes> <bytes>
//!   end
//! There is one `air`, one `door` and one `far`, and as many of the others
//! as it takes, in any order. A line ends in a newline and nothing else.
//!
//! A corner, or any other spot on the plan, is x and then y. Of the two
//! corners of a level side or a box, the one where both are smaller comes
//! first. Where two level sides at the ground or below it lie over one
//! another, the one that comes later is on top. The air's color runs from
//! 0 to 255. A cut-out with more than one picture has a step that is not 0.
//! Pictures are counted from 0.
//!
//! A picture is kept a column at a time, from the left, and each column
//! from the top: a byte each for red, green and blue, already multiplied by
//! how solid the dot is, and one for how solid it is. One without holes
//! goes without the fourth. Every byte is kept as how much it is more than
//! the same one a column before, going round at 256, and the whole of it
//! deflated (zlib).

use super::{hands, in_parallel, Air, Cutout, Door, Level, Painted, Picture, Plan, Upright};
use crate::space::Vec2;
use std::fmt::Write;
use std::str::{FromStr, SplitAsciiWhitespace};

const FIRST_LINE: &str = "painted place v1";
/// The most room a plan takes, in bytes, the longest side of a picture, and
/// the most dots in all the pictures of a place.
const MOST_PLAN: usize = 1 << 20;
const MOST_SIDE: usize = 8192;
const MOST_DOTS: u64 = 64_000_000;
/// Deflate never packs tighter than this many bytes to one.
const TIGHTEST: usize = 1032;

/// A picture as the plan speaks of it, and as it lies in the file.
struct Packed<'a> {
    wide: usize,
    tall: usize,
    /// Bytes to a dot.
    each: usize,
    bytes: &'a [u8],
}

/// Reads a place. Whatever is in the file, this comes back with a place that
/// can be walked about in or with what is wrong; it does not panic, and does
/// not make room for more than the file can hold.
pub fn read(file: &[u8]) -> Result<Painted, String> {
    let (plan, packed) = parse(file)?;
    let pictures = in_parallel(hands(), packed, |p| unpack(&p)).into_iter().collect::<Result<_, _>>()?;
    Painted::new(plan, pictures)
}

/// The file that reads back as this place.
pub fn write(plan: &Plan, pictures: &[Picture]) -> Result<Vec<u8>, String> {
    for p in pictures { p.size()?; }
    let packed = in_parallel(hands(), pictures.iter().collect(), pack);

    let spot = |p: &Vec2| format!("{} {}", p.x, p.y);
    let Plan { air, uprights, levels, cutouts, far, boxes, door } = plan;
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
    for (p, (each, bytes)) in pictures.iter().zip(&packed) {
        let kind = if *each == 4 { "holes" } else { "solid" };
        line(format!("picture {} {} {kind} {}", p.wide, p.tall, bytes.len()));
    }
    line("end".into());

    let mut file = text.into_bytes();
    if file.len() > MOST_PLAN { return Err("the plan is too long".into()); }
    for (_, bytes) in packed { file.extend(bytes); }
    parse(&file)?;
    Ok(file)
}

/// The plan, looked over, and where in the file each picture lies.
fn parse(file: &[u8]) -> Result<(Plan, Vec<Packed<'_>>), String> {
    let last = b"\nend\n";
    let start = &file[..file.len().min(MOST_PLAN)];
    if !start.starts_with(FIRST_LINE.as_bytes()) {
        return Err(format!("it does not start with {FIRST_LINE:?}"));
    }
    let length = start.windows(last.len()).position(|w| w == last).ok_or("its plan has no end")?;
    let text = std::str::from_utf8(&start[..length]).map_err(|_| "its plan is not text")?;
    let mut rest = &file[length + last.len()..];

    let (mut air, mut door, mut far) = (None, None, None);
    let (mut uprights, mut levels, mut cutouts) = (vec![], vec![], vec![]);
    let (mut boxes, mut packed) = (vec![], vec![]);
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
                "picture" => {
                    let (wide, tall) = (w.next()?, w.next()?);
                    let each = if w.either("solid", "holes")? { 4 } else { 3 };
                    let length = w.next::<usize>()?;
                    if length > rest.len() { return Err("the file is cut short".into()); }
                    let (bytes, others) = rest.split_at(length);
                    rest = others;
                    packed.push(Packed { wide, tall, each, bytes });
                }
                other => return Err(format!("{other:?} is nothing a place has")),
            }
            if w.is_done() { Ok(()) } else { Err("there is more on it than belongs there".to_string()) }
        };
        add().map_err(|wrong| format!("line {}: {wrong}", number + 1))?;
    }
    if !rest.is_empty() { return Err("there is more in the file than its plan says".into()); }

    let side = |n: usize| (1..=MOST_SIDE).contains(&n);
    if !packed.iter().all(|p| side(p.wide) && side(p.tall)) { return Err("a picture has no size, or too much".into()); }
    if packed.iter().map(|p| (p.wide * p.tall) as u64).sum::<u64>() > MOST_DOTS {
        return Err("there is too much in its pictures".into());
    }
    let plan = Plan {
        air: air.ok_or("it has no air")?, door: door.ok_or("it has no door")?, far: far.ok_or("it has nothing far off")?,
        uprights, levels, cutouts, boxes,
    };
    plan.check(&packed.iter().map(|p| (p.wide, p.tall)).collect::<Vec<_>>())?;
    Ok((plan, packed))
}

/// What is left of a line, a word at a time.
struct Words<'a>(SplitAsciiWhitespace<'a>);

impl Words<'_> {
    fn is_done(&self) -> bool { self.0.clone().next().is_none() }

    fn next<T: FromStr>(&mut self) -> Result<T, String> {
        let word = self.0.next().ok_or("something is missing at its end")?;
        word.parse().map_err(|_| format!("{word:?} is not what belongs there"))
    }

    fn spot(&mut self) -> Result<Vec2, String> { Ok(Vec2::new(self.next()?, self.next()?)) }

    /// Whether it is `yes`, and not `no`.
    fn either(&mut self, no: &str, yes: &str) -> Result<bool, String> {
        let word = self.next::<String>()?;
        if word == yes || word == no { Ok(word == yes) } else { Err(format!("{word:?} is neither {no:?} nor {yes:?}")) }
    }
}

fn once<T>(place: &mut Option<T>, it: T) -> Result<(), String> {
    if place.replace(it).is_none() { Ok(()) } else { Err("a place has only one of these".into()) }
}

/// A picture's bytes, and how many it takes to a dot.
fn pack(p: &Picture) -> (usize, Vec<u8>) {
    let each = if p.has_holes() { 4 } else { 3 };
    let bytes: Vec<u8> = p.dots.iter().flat_map(|dot| &dot[..each]).copied().collect();
    let column = p.tall * each;
    let steps: Vec<u8> = (0..bytes.len())
        .map(|i| if i < column { bytes[i] } else { bytes[i].wrapping_sub(bytes[i - column]) })
        .collect();
    (each, miniz_oxide::deflate::compress_to_vec_zlib(&steps, 9))
}

fn unpack(p: &Packed) -> Result<Picture, String> {
    let wrong = || "a picture is damaged".to_string();
    let (column, whole) = (p.tall * p.each, p.wide * p.tall * p.each);
    if whole / TIGHTEST > p.bytes.len() { return Err(wrong()); }
    let mut bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(p.bytes, whole).map_err(|_| wrong())?;
    if bytes.len() != whole { return Err(wrong()); }
    for i in column..whole { bytes[i] = bytes[i].wrapping_add(bytes[i - column]); }
    let dots = bytes.chunks_exact(p.each).map(|b| [b[0], b[1], b[2], b.get(3).copied().unwrap_or(255)]).collect();
    Ok(Picture { wide: p.wide, tall: p.tall, dots })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::painted::tests::{pictures, yard};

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
        let read = read(&write(&plan, &packed).unwrap()).unwrap();
        assert_eq!(read.plan, plan);
        for (sizes, picture) in read.pictures.iter().zip(&packed) { assert_eq!(sizes.full(), picture); }
        assert_eq!(read.pictures.len(), packed.len());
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
                if let Ok((plan, packed)) = parse(&file) {
                    let all: Result<Vec<_>, _> = packed.iter().map(unpack).collect();
                    // What is let through must hang together.
                    if let Ok(all) = all {
                        let sizes: Vec<_> = all.iter().map(|p| p.size().unwrap()).collect();
                        plan.check(&sizes).unwrap();
                    }
                }
                file[i] ^= flip;
            }
        }
    }

    #[test]
    fn a_file_that_promises_more_than_it_holds_is_refused() {
        let kept = file();
        let (_, packed) = parse(&kept).unwrap();
        let small = Packed { wide: MOST_SIDE, tall: MOST_SIDE, each: 4, bytes: packed[0].bytes };
        assert!(unpack(&small).is_err(), "a big picture from a few bytes");
        let first = format!("picture {} {}", packed[0].wide, packed[0].tall);
        for size in ["0 4", "4 0", "8193 1", "4294967296 4294967296", "99999999999999999999 1", "-1 4", "1.5 4"] {
            assert!(parse(&with(&first, &format!("picture {size}"))).is_err(), "{size}");
        }
        let many = "picture 8192 8192 solid 0\nend\n";
        assert!(parse(&with("end\n", many)).is_err(), "too much in all");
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
        assert!(wrong("painted place v1", "painted place v2").contains("v1"));
    }

    #[test]
    fn a_picture_without_holes_goes_without_the_fourth_byte() {
        let mut p = Picture::plain(40, 30, [9, 8, 7, 255]);
        assert_eq!(pack(&p).0, 3);
        p.dots[5] = [0; 4];
        let (each, bytes) = pack(&p);
        assert_eq!(each, 4);
        assert_eq!(unpack(&Packed { wide: 40, tall: 30, each, bytes: &bytes }).unwrap(), p);
    }
}
