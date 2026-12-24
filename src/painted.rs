//! Painted places: somewhere to walk about whose every side was painted
//! beforehand, light and all.
//!
//! The apartment is a grid of tiles clad in a few bytes of recipe. A
//! painted place is the other way about: each wall, floor and thing in it
//! is a picture hung where it belongs, at any place and of any size. All
//! that is left to do for a frame is to find which sides each column of
//! the screen looks at, and where on them.
//!
//! Lengths are in metres. In the plan, x and y run as the grid's do, so a
//! body faces and turns alike in both; z is up from the floor.
//!
//! - `picture.rs`: pictures, and the smaller sizes of them to draw from
//! - `file.rs`: reading a place from a file, and writing one
//! - `ground.rs`: where a body can stand, and its way back in
//! - `cast.rs`: drawing

use crate::space::Vec2;

mod cast;
mod file;
mod ground;
mod picture;

pub use cast::View;
pub use file::{read, write};
pub use picture::Picture;
use picture::{Seen, Sizes};

/// How high above the floor a body looks from.
pub const EYE: f32 = 1.6;
/// How far a body reaches from its middle: the nearest it comes to a wall.
pub const GIRTH: f32 = 0.35;
/// Nothing in a place is further than this from where its plan starts,
const FAR: f32 = 10_000.0;
/// and nothing is smaller than this.
const LEAST: f32 = 0.001;

/// Something flat that stands. Seen from in front, `a` is the left end of
/// its foot.
#[derive(Debug, Clone, PartialEq)]
pub struct Upright {
    pub a: Vec2,
    pub b: Vec2,
    pub bottom: f32,
    pub top: f32,
    /// How much further back its top is than its foot: nothing for a wall,
    /// and something for a ladder or a slope.
    pub lean: f32,
    /// Whether it is there from behind as well.
    pub both_ways: bool,
    pub picture: usize,
}

/// Something level: a floor, the top of a thing, or the underside of one.
/// Its picture has y across and x down.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub from: Vec2,
    pub to: Vec2,
    pub z: f32,
    /// Seen from below, and not from above.
    pub underside: bool,
    pub picture: usize,
}

/// Something with no flat sides: a cut-out, painted from several ways
/// round. The picture shown is the one painted from nearest to where the
/// eye is, and stands facing the way it was painted from. About half way
/// between two, the one goes over into the other. A cut-out with one
/// picture turns to face the eye.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutout {
    pub at: Vec2,
    pub wide: f32,
    pub bottom: f32,
    pub top: f32,
    /// How far in front of the thing's middle its pictures stand. Where
    /// they stand at its middle, the outline of something round stays put
    /// from one to the next.
    pub reach: f32,
    /// The first of its pictures, which lie one after another.
    pub picture: usize,
    pub ways: usize,
    /// The way round the first was painted from, and how much further
    /// round each of the rest was, as angles in the plan.
    pub first_way: f32,
    pub step: f32,
}

/// The color that distance turns things, and how far off a thing is when
/// about two thirds of what is seen is that.
#[derive(Debug, Clone, PartialEq)]
pub struct Air {
    pub color: [f32; 3],
    pub thick: f32,
}

/// The way back in: a door in a wall from `a` to `b`, and where a body
/// that has just come out of it stands and faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub a: Vec2,
    pub b: Vec2,
    pub stand: Vec2,
    pub facing: f32,
}

/// Everything about a place but its pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub air: Air,
    pub uprights: Vec<Upright>,
    pub levels: Vec<Level>,
    pub cutouts: Vec<Cutout>,
    /// The pictures of the sky and all that is far off, looking along
    /// +x, +y, -x and -y. Each is flat and a quarter of the way round, with
    /// the horizon across its middle.
    pub far: [usize; 4],
    /// What a body cannot walk through, from corner to corner. The edges
    /// of the place are boxes too.
    pub boxes: Vec<(Vec2, Vec2)>,
    pub door: Door,
}

/// A place, ready to be drawn and walked about in.
pub struct Painted {
    plan: Plan,
    pictures: Vec<Sizes>,
    /// How many threads draw it.
    hands: usize,
}

impl Painted {
    /// A place from its plan and its pictures. Refuses one that does not
    /// hang together: a picture that is not there, a wall of no height, a
    /// door that opens into a wall.
    pub fn new(plan: Plan, pictures: Vec<Picture>) -> Result<Painted, String> {
        let sizes = pictures.iter().map(Picture::size).collect::<Result<Vec<_>, _>>()?;
        plan.check(&sizes)?;
        let mut seen = vec![Seen::FarOff; pictures.len()];
        for c in &plan.cutouts { seen[c.picture..c.picture + c.ways].fill(Seen::SquareOn); }
        for u in &plan.uprights {
            let how = if u.lean == 0.0 { Seen::Upright } else { Seen::Level };
            seen[u.picture] = seen[u.picture].max(how);
        }
        for l in &plan.levels { seen[l.picture] = seen[l.picture].max(Seen::Level); }
        let hands = hands();
        let pictures = in_parallel(hands, pictures.into_iter().zip(seen).collect(), |(p, seen)| Sizes::new(p, seen));
        Ok(Painted { plan, pictures, hands })
    }

    pub fn plan(&self) -> &Plan { &self.plan }

    /// How much room its pictures take, in bytes.
    pub fn bytes(&self) -> usize { self.pictures.iter().map(Sizes::bytes).sum() }
}

impl Upright {
    /// The way from in front of it to behind it.
    fn back(&self) -> Vec2 {
        let along = self.b - self.a;
        Vec2::new(along.y, -along.x) * (1.0 / along.length())
    }
}

impl Plan {
    /// Whether it all hangs together, given how wide and tall its pictures
    /// are: so that a place that can be read can be drawn and walked in.
    fn check(&self, pictures: &[(usize, usize)]) -> Result<(), String> {
        let sure = |fine: bool, what: &str| if fine { Ok(()) } else { Err(what.to_string()) };
        let hung = |first: usize, many: usize| {
            let all = first.checked_add(many).and_then(|end| pictures.get(first..end)).unwrap_or(&[]);
            sure(all.len() == many && many > 0, "a picture is missing")?;
            sure(all.iter().all(|size| *size == all[0]), "a thing's pictures differ in size")
        };
        let near = |numbers: &[f32]| sure(numbers.iter().all(|n| n.abs() <= FAR), "a number is out of reach");
        near(&self.air.color)?;
        sure(self.air.thick > 0.0 && self.air.thick.is_finite(), "the air is none that could be")?;
        for u in &self.uprights {
            hung(u.picture, 1)?;
            near(&[u.a.x, u.a.y, u.b.x, u.b.y, u.bottom, u.top, u.lean])?;
            sure(u.top - u.bottom > LEAST && (u.b - u.a).length() > LEAST, "an upright side has no size")?;
            sure(u.lean == 0.0 || u.lean.abs() > LEAST, "a side leans by next to nothing")?;
        }
        for l in &self.levels {
            hung(l.picture, 1)?;
            near(&[l.from.x, l.from.y, l.to.x, l.to.y, l.z])?;
            sure(l.to.x - l.from.x > LEAST && l.to.y - l.from.y > LEAST, "a level side has no size")?;
        }
        for c in &self.cutouts {
            hung(c.picture, c.ways)?;
            near(&[c.at.x, c.at.y, c.wide, c.bottom, c.top, c.reach, c.first_way, c.step])?;
            sure(c.top - c.bottom > LEAST && c.wide > LEAST, "a cut-out has no size")?;
            sure(c.ways == 1 || c.step != 0.0, "a cut-out's pictures are all from the same way")?;
        }
        for first in self.far { hung(first, 1)?; }
        for (lo, hi) in &self.boxes {
            near(&[lo.x, lo.y, hi.x, hi.y])?;
            sure(lo.x < hi.x && lo.y < hi.y, "a box has no size")?;
        }
        let Door { a, b, stand, facing } = &self.door;
        near(&[a.x, a.y, b.x, b.y, stand.x, stand.y, *facing])?;
        sure((*b - *a).length() > LEAST, "the door has no width")?;
        sure(self.push(*stand, GIRTH).is_none(), "whoever comes out of the door is stuck")
    }
}

/// Does the same to every one of some things, on `hands` threads.
fn in_parallel<T: Send, U: Send>(hands: usize, all: Vec<T>, each: impl Fn(T) -> U + Sync) -> Vec<U> {
    let mut done: Vec<Option<U>> = all.iter().map(|_| None).collect();
    let todo = std::sync::Mutex::new(all.into_iter().zip(&mut done));
    let work = || loop {
        let next = todo.lock().unwrap().next();
        let Some((thing, place)) = next else { break };
        *place = Some(each(thing));
    };
    std::thread::scope(|s| {
        for _ in 1..hands { s.spawn(work); }
        work();
    });
    done.into_iter().map(|d| d.unwrap()).collect()
}

/// How many threads to share work out over.
fn hands() -> usize { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::body::PlayerBody;

    const RED: [u8; 4] = [200, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 200, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 200, 255];
    const GREY: [u8; 4] = [90, 90, 90, 255];
    const GOLD: [u8; 4] = [180, 150, 0, 255];
    const SKY: [u8; 4] = [10, 20, 60, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    fn at(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

    /// A yard six metres square, with a wall on each side, a post, a crate,
    /// and a door in the wall at y = 6.
    pub fn yard() -> Plan {
        let wall = |a, b, picture| Upright { a, b, bottom: 0.0, top: 3.0, lean: 0.0, both_ways: false, picture };
        Plan {
            air: Air { color: [0.0; 3], thick: 1.0e6 },
            uprights: vec![
                wall(at(6.0, 0.0), at(6.0, 6.0), 0),
                wall(at(6.0, 6.0), at(0.0, 6.0), 1),
                wall(at(0.0, 6.0), at(0.0, 0.0), 2),
                wall(at(0.0, 0.0), at(6.0, 0.0), 3),
            ],
            levels: vec![Level { from: at(0.0, 0.0), to: at(6.0, 6.0), z: 0.0, underside: false, picture: 4 }],
            cutouts: vec![Cutout {
                at: at(2.0, 4.5), wide: 0.5, bottom: 0.0, top: 1.5, reach: 0.0,
                picture: 5, ways: 4, first_way: 0.0, step: std::f32::consts::FRAC_PI_2,
            }],
            far: [9; 4],
            boxes: vec![
                (at(-1.0, -1.0), at(7.0, 0.0)), (at(-1.0, 6.0), at(7.0, 7.0)),
                (at(-1.0, -1.0), at(0.0, 7.0)), (at(6.0, -1.0), at(7.0, 7.0)),
                (at(4.3, 4.2), at(5.0, 4.8)), (at(1.8, 4.3), at(2.2, 4.7)),
            ],
            door: Door { a: at(3.5, 6.0), b: at(2.5, 6.0), stand: at(3.0, 5.2), facing: -std::f32::consts::FRAC_PI_2 },
        }
    }

    /// The +x wall is red on its left half and blue on its right, the +y
    /// one is green, and the others are grey, as is the floor but for its
    /// corner at x = 6, y = 0. The post is another color each way round.
    pub fn pictures() -> Vec<Picture> {
        let mut floor = Picture::plain(6, 6, GREY);
        floor.dots[5] = GOLD; // y = 0 to 1 is its first column, and x = 5 to 6 the last of its rows
        let halves = Picture { wide: 8, tall: 1, dots: [[RED; 4], [BLUE; 4]].concat() };
        vec![
            halves, Picture::plain(4, 4, GREEN), Picture::plain(4, 4, GREY), Picture::plain(4, 4, GREY),
            floor,
            Picture::plain(2, 2, RED), Picture::plain(2, 2, GREEN), Picture::plain(2, 2, BLUE), Picture::plain(2, 2, GREY),
            Picture::plain(8, 8, SKY),
        ]
    }

    pub fn painted_yard() -> Painted { Painted::new(yard(), pictures()).unwrap() }

    const W: usize = 160;
    const H: usize = 100;

    fn seen(place: &Painted, from: Vec2, angle: f32) -> Vec<u32> {
        let view = View { at: from, height: EYE, angle, fov_tan: 0.577, horizon: H as f32 * 0.5 };
        let mut pixels = vec![0xff00ff; W * H];
        place.draw(&view, W, &mut pixels);
        pixels
    }

    fn color(dot: [u8; 4]) -> u32 { u32::from_be_bytes([0, dot[0], dot[1], dot[2]]) }

    const EAST: f32 = 0.0;
    const SOUTH: f32 = std::f32::consts::FRAC_PI_2;
    const WEST: f32 = std::f32::consts::PI;
    const NORTH: f32 = -std::f32::consts::FRAC_PI_2;

    #[test]
    fn each_wall_is_where_it_should_be_and_the_right_way_round() {
        let yard = painted_yard();
        let level = H / 2 * W;
        let east = seen(&yard, at(3.0, 3.0), EAST);
        assert_eq!((east[level + 40], east[level + 120]), (color(RED), color(BLUE)), "looking east, y runs to the right");
        assert_eq!(seen(&yard, at(3.0, 3.0), SOUTH)[level + 80], color(GREEN));
        assert_eq!(seen(&yard, at(3.0, 3.0), WEST)[level + 80], color(GREY));
        assert_eq!(seen(&yard, at(3.0, 3.0), NORTH)[level + 80], color(GREY));
    }

    #[test]
    fn a_step_or_a_turn_to_the_right_brings_what_is_on_the_right_ahead() {
        let yard = painted_yard();
        let ahead = |body: &PlayerBody| seen(&yard, body.pos, body.angle)[H / 2 * W + 80];
        let mut body = PlayerBody::new(at(3.0, 3.0), EAST);
        body.walk(&yard, 0.0, 0.5, GIRTH, 1.0);
        assert_eq!(ahead(&body), color(BLUE));
        body.walk(&yard, 0.0, -1.0, GIRTH, 1.0);
        assert_eq!(ahead(&body), color(RED));
        body.turn(0.6);
        assert_eq!(ahead(&body), color(BLUE));
    }

    #[test]
    fn a_wall_is_as_tall_as_it_is_far() {
        // Five metres off, a metre is this many dots: the wall's top is
        // 1.4 of them over the horizon, and its foot 1.6 under it.
        let metre = W as f32 * 0.5 / 0.577 / 5.0;
        let from = seen(&painted_yard(), at(3.5, 1.0), SOUTH);
        let green = |y: usize| from[y * W + 80] == color(GREEN);
        let (top, foot) = ((0..H).find(|&y| green(y)).unwrap(), (0..H).rfind(|&y| green(y)).unwrap());
        assert!((top as f32 - (50.0 - 1.4 * metre)).abs() <= 1.0, "top at {top}");
        assert!((foot as f32 + 1.0 - (50.0 + 1.6 * metre)).abs() <= 1.0, "foot at {foot}");
        assert_eq!(from[80], color(SKY), "and over it is the sky");
    }

    #[test]
    fn the_floor_lies_the_right_way_round() {
        // From x = 1, y = 5, the corner at x = 6, y = 0 is straight ahead.
        let gold = |angle: f32| seen(&painted_yard(), at(1.0, 5.0), angle).iter().filter(|&&p| p == color(GOLD)).count();
        assert!(gold(-SOUTH * 0.5) > 20, "only {} dots of it", gold(-SOUTH * 0.5));
        assert_eq!((gold(SOUTH * 0.5), gold(WEST)), (0, 0), "and it is nowhere else");
    }

    #[test]
    fn a_cut_out_shows_whichever_way_round_it_is_looked_at() {
        let yard = painted_yard();
        let post = at(2.0, 4.5);
        for (way, dot) in [(EAST, RED), (SOUTH, GREEN), (WEST, BLUE), (NORTH, GREY)] {
            // From that way, a metre off, looking back at it.
            let from = seen(&yard, post + Vec2::from_angle(way), way + WEST);
            assert_eq!(from[(H / 2 + 20) * W + 80], color(dot), "from {way}");
        }
    }

    #[test]
    fn one_picture_of_a_cut_out_goes_over_into_the_next() {
        // Part of the way round from where it is red to where it is green.
        let yard = painted_yard();
        let post = at(2.0, 4.5);
        let from = |part: f32| {
            let way = part * SOUTH;
            seen(&yard, post + Vec2::from_angle(way), way + WEST)[(H / 2 + 20) * W + 80]
        };
        assert_eq!((from(0.3), from(0.7)), (color(RED), color(GREEN)), "one or the other, most of the way");
        let [_, red, green, blue] = from(0.425).to_be_bytes();
        assert!((95..=105).contains(&red) && (95..=105).contains(&green), "half of each between them: {red} and {green}");
        assert_eq!(blue, 0, "and nothing of the wall behind, where both are solid");
    }

    #[test]
    fn what_lies_on_a_mat_is_not_under_it() {
        // Something low and wide, turned a little away from the eye, so that
        // one end of its picture is nearer than its middle. The mat goes on
        // behind it.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let how_much_shows = |mat: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(2.0, 5.0), wide: 2.0, top: 0.3, first_way: -1.92, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, PINK));
            if mat {
                plan.levels.push(Level { from: at(0.5, 3.0), to: at(3.5, 6.0), z: 0.0, underside: false, picture: pictures.len() });
                let mut woven = Picture::plain(4, 4, GOLD);
                woven.dots[0] = CLEAR;
                pictures.push(woven);
            }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(2.0, 0.3), SOUTH);
            from.iter().filter(|&&p| p == color(PINK)).count()
        };
        assert!(how_much_shows(false) > 300, "it is in sight");
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn a_cut_out_fades_away_as_the_eye_comes_to_its_middle() {
        let mut plan = yard();
        plan.cutouts[0].wide = 3.0;
        let yard = Painted::new(plan, pictures()).unwrap();
        // It is grey from this side, and the wall behind it has no red.
        let red = |near: f32| seen(&yard, at(2.0, 4.5 - near), SOUTH)[(H / 2 + 25) * W + 80] >> 16 & 255;
        assert_eq!((red(1.6), red(0.7)), (90, 0), "all there from outside it, and gone inside");
        assert!((30..60).contains(&red(1.1)), "half there in between: {}", red(1.1));
    }

    #[test]
    fn whatever_is_nearer_hides_what_is_behind_it() {
        let yard = painted_yard();
        // The post's top is a little below the eye.
        let low = (H / 2 + 20) * W + 80;
        assert_eq!(seen(&yard, at(2.0, 3.0), SOUTH)[low], color(GREY), "the post, in front of the wall");
        assert_eq!(seen(&yard, at(2.0, 5.2), SOUTH)[low], color(GREEN), "the wall, with the post behind");
    }

    #[test]
    fn a_wall_does_not_cut_off_a_cut_out_that_stands_beside_it() {
        // Its picture is turned a little away from the eye, so its edge by
        // the wall is nearer than the wall there, though its middle is not.
        let how_much_shows = |wall: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 0.76, first_way: 0.7, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            if !wall { plan.uprights.remove(1); }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 5.3), EAST);
            from.iter().filter(|&&p| p == color(GOLD)).count()
        };
        assert!(how_much_shows(false) > 500);
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn nor_does_a_wall_with_a_hole_in_it() {
        // The same, with a dot of the wall's picture clear, far off.
        let how_much_shows = |wall: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 0.76, first_way: 0.7, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            pictures[1] = Picture::plain(64, 64, GREEN);
            pictures[1].dots[63 * 64] = CLEAR;
            if !wall { plan.uprights.remove(1); }
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 5.3), EAST);
            from.iter().filter(|&&p| p == color(GOLD)).count()
        };
        assert_eq!(how_much_shows(true), how_much_shows(false));
    }

    #[test]
    fn what_stands_against_a_wall_is_whole_whichever_way_the_eye_is_turned() {
        // Something wide and close to the wall, as a glow is: the far end of
        // its picture is behind the wall, though the thing itself is not.
        let towards_it = 0.656;
        for with_a_hole in [false, true] {
            for turned in [-0.3, 0.0, 0.3] {
                let how_much_shows = |wall: bool| {
                    let (mut plan, mut pictures) = (yard(), pictures());
                    plan.cutouts[0] = Cutout { at: at(4.0, 5.7), wide: 1.6, first_way: -2.31, ..plan.cutouts[0].clone() };
                    pictures[5..9].fill(Picture::plain(2, 2, GOLD));
                    pictures[1] = Picture::plain(64, 64, GREEN);
                    if with_a_hole { pictures[1].dots[63 * 64] = CLEAR; }
                    if !wall { plan.uprights.remove(1); }
                    let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 3.0), towards_it + turned);
                    from.iter().filter(|&&p| p == color(GOLD)).count()
                };
                assert!(how_much_shows(false) > 300, "it is in sight, turned {turned}");
                assert_eq!(how_much_shows(true), how_much_shows(false), "turned {turned}, a hole in the wall: {with_a_hole}");
            }
        }
    }

    #[test]
    fn which_of_two_things_is_in_front_does_not_change_as_the_eye_turns() {
        // Two that each face the eye, one a little nearer and to the right
        // of the other, and overlapping straight to the east.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let (mut plan, mut pictures) = (yard(), pictures());
        let facing = |at, picture| Cutout { at, wide: 1.2, ways: 1, picture, ..plan.cutouts[0].clone() };
        plan.cutouts = vec![facing(at(4.584, 2.643), 5), facing(at(4.485, 3.349), pictures.len())];
        pictures.push(Picture::plain(2, 2, PINK));
        let yard = Painted::new(plan, pictures).unwrap();
        for turned in [-0.4f32, 0.0, 0.4] {
            let east = (W as f32 * 0.5 - turned.tan() * W as f32 * 0.5 / 0.577) as usize;
            assert_eq!(seen(&yard, at(0.5, 3.0), EAST + turned)[(H / 2 + 20) * W + east], color(PINK), "turned {turned}");
        }
    }

    #[test]
    fn a_box_hides_what_stands_past_the_end_of_it() {
        // Before the line its front lies on, but beyond where that ends, as
        // a sack beside a box is.
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let how_much_of_the_box_shows = |sack: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0] = Cutout { at: at(4.0, 4.2), wide: 0.8, first_way: -3.08, ..plan.cutouts[0].clone() };
            pictures[5..9].fill(Picture::plain(2, 2, GOLD));
            if !sack { plan.cutouts.clear(); }
            plan.uprights.push(Upright { a: at(3.9, 4.5), b: at(3.3, 4.5), top: 1.5, picture: pictures.len(), ..plan.uprights[1].clone() });
            pictures.push(Picture::plain(2, 2, PINK));
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(0.5, 4.0), EAST);
            from.iter().filter(|&&p| p == color(PINK)).count()
        };
        assert!(how_much_of_the_box_shows(false) > 100, "it is in sight");
        assert_eq!(how_much_of_the_box_shows(true), how_much_of_the_box_shows(false));
    }

    #[test]
    fn what_is_behind_a_wall_does_not_show_below_its_foot() {
        // Behind the wall lies a slab, sunk into the ground as doorsteps are.
        let slab = |hole: bool| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts.clear();
            pictures[1] = Picture::plain(64, 64, GREEN);
            if hole { pictures[1].dots[63 * 64] = CLEAR; }
            plan.uprights.push(Upright {
                a: at(6.0, 6.1), b: at(0.0, 6.1), bottom: -0.16, top: 0.0, lean: 0.0, both_ways: true, picture: pictures.len(),
            });
            pictures.push(Picture { wide: 1, tall: 4, dots: vec![RED, RED, RED, [200, 0, 0, 254]] });
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 1.0), SOUTH);
            from.iter().filter(|&&p| p >> 16 > 150 && p & 0xffff == 0).count()
        };
        assert_eq!((slab(false), slab(true)), (0, 0));
    }

    /// The yard with one more side in it, two metres east of its middle and
    /// a metre tall.
    fn yard_with(lean: f32, picture: Picture) -> Painted {
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.uprights.push(Upright {
            a: at(5.0, 1.0), b: at(5.0, 5.0), bottom: 0.0, top: 1.0, lean, both_ways: false, picture: pictures.len(),
        });
        pictures.push(picture);
        Painted::new(plan, pictures).unwrap()
    }

    #[test]
    fn what_is_behind_shows_through_the_holes_in_a_fence() {
        let halves = Picture { wide: 8, tall: 1, dots: [[GOLD; 4], [CLEAR; 4]].concat() };
        let from = seen(&yard_with(0.0, halves), at(3.0, 3.0), EAST);
        let low = (H / 2 + 45) * W;
        assert_eq!((from[low + 40], from[low + 120]), (color(GOLD), color(BLUE)));
    }

    #[test]
    fn a_fence_is_as_tall_as_a_wall_in_its_place() {
        // The one hole is at its far end, out of sight; where it is looked
        // at, it is as solid as the wall.
        let mut holed = Picture::plain(8, 8, GOLD);
        holed.dots[0] = CLEAR;
        let wall = seen(&yard_with(0.0, Picture::plain(8, 8, GOLD)), at(3.0, 3.0), EAST);
        let fence = seen(&yard_with(0.0, holed), at(3.0, 3.0), EAST);
        let rows = |from: &[u32]| (0..H).filter(|y| from[y * W + 100] == color(GOLD)).collect::<Vec<_>>();
        assert!(rows(&wall).len() > 5, "its top is in sight");
        assert_eq!(rows(&fence), rows(&wall));
    }

    #[test]
    fn a_light_over_something_bright_is_white_and_no_other_color() {
        // All but clear, and far brighter than that: a glow in the air.
        let glow = |dot| seen(&yard_with(0.0, Picture::plain(4, 4, dot)), at(3.0, 3.0), EAST)[(H / 2 + 45) * W + 40];
        assert_eq!(glow([255, 255, 255, 10]), 0xffffff);
        assert_eq!(glow([255, 0, 0, 10]), 0xff0000, "red over red is red");
        assert_eq!(glow([0, 90, 0, 10]), 0xc05a00, "and there is room for this one");
    }

    #[test]
    fn a_slope_goes_up_as_it_goes_back() {
        // Its foot is two metres off, and its top half a metre further back.
        let metre = W as f32 * 0.5 / 0.577;
        let slope = yard_with(0.5, Picture::plain(4, 4, GOLD));
        let from = seen(&slope, at(3.0, 3.0), EAST);
        let gold = |y: usize| from[y * W + 80] == color(GOLD);
        let (top, foot) = ((0..H).find(|&y| gold(y)).unwrap(), (0..H).rfind(|&y| gold(y)));
        assert!((top as f32 - (50.0 + (EYE - 1.0) * metre / 2.5)).abs() <= 1.0, "top at {top}");
        assert_eq!(foot, Some(H - 1), "its foot is below the screen");
        assert!(from.iter().filter(|&&p| p == color(GOLD)).count() > W * H / 8);
        assert!(!seen(&slope, at(5.9, 3.0), WEST).contains(&color(GOLD)), "nothing of it shows from behind");
    }

    #[test]
    fn a_wall_that_hardly_leans_looks_like_one_that_does_not() {
        let numbered = |i: usize| [(i * 37 % 200) as u8, (i * 59 % 200) as u8, (i * 83 % 200) as u8, 255];
        let picture = Picture { wide: 12, tall: 5, dots: (0..60).map(numbered).collect() };
        for (from, angle) in [(at(3.0, 3.0), 0.0), (at(2.0, 4.4), -0.5), (at(4.0, 1.0), 1.1)] {
            let looks = [0.0, 0.002, -0.002].map(|lean| seen(&yard_with(lean, picture.clone()), from, angle));
            for other in &looks[1..] {
                let far_apart = |(a, b): &(&u32, &u32)| (0..3).any(|k| (*a >> (8 * k) & 255).abs_diff(*b >> (8 * k) & 255) > 24);
                let off = looks[0].iter().zip(other).filter(far_apart).count();
                assert!(off < W * H / 50, "{off} dots differ from {from:?}");
            }
        }
    }

    #[test]
    fn a_wall_in_two_parts_has_no_gap_between_them() {
        let mut plan = yard();
        let join = at(6.0, 2.3);
        let whole = plan.uprights[0].clone();
        plan.uprights[0].b = join;
        plan.uprights.push(Upright { a: join, ..whole });
        let mut pictures = pictures();
        pictures[0] = Picture::plain(4, 4, RED);
        let yard = Painted::new(plan, pictures).unwrap();
        // The middle of the screen is between two columns: turned by half of one, the 81st looks straight at the join.
        let half_a_column = (0.577 / W as f32).atan();
        for i in 0..400 {
            let from = at(0.4 + 0.013 * i as f32, 0.5 + 0.011 * i as f32);
            let to = join - from;
            let level = &seen(&yard, from, to.y.atan2(to.x) - half_a_column)[H / 2 * W..][..W];
            assert!(!level.contains(&color(SKY)), "the sky shows through it from {from:?}");
        }
    }

    #[test]
    fn the_floor_does_not_cut_off_the_feet_of_what_stands_on_it() {
        // The post's picture goes on below its middle's foot, as a round
        // thing's does where it bulges towards the eye.
        let mut plan = yard();
        plan.cutouts[0].bottom = -0.2;
        let yard = Painted::new(plan, pictures()).unwrap();
        let away = 5.1;
        let from = seen(&yard, at(2.0 - away, 4.5), EAST);
        let below = (50.0 + (EYE + 0.15) * W as f32 * 0.5 / 0.577 / away) as usize * W;
        assert_eq!((from[below + 80], from[below + 60]), (color(BLUE), color(GREY)));
    }

    #[test]
    fn a_wall_hides_a_cut_out_behind_it() {
        let mut plan = yard();
        plan.cutouts[0].at = at(3.0, 6.5);
        let yard = Painted::new(plan, pictures()).unwrap();
        // From near by the wall fills the screen up to its top, and from further off it does not.
        for y in [4.0, 1.0] {
            assert_eq!(seen(&yard, at(3.0, y), SOUTH)[(H / 2 + 10) * W + 80], color(GREEN), "from y = {y}");
        }
    }

    #[test]
    fn a_low_wall_hides_the_floor_behind_it() {
        let from = seen(&yard_with(0.0, Picture::plain(4, 4, GOLD)), at(1.0, 3.0), EAST);
        assert_eq!(from[97 * W + 80], color(GOLD));
    }

    #[test]
    fn of_two_panes_the_nearer_lies_over_the_further() {
        let (mut plan, mut pictures) = (yard(), pictures());
        for (x, picture) in [(5.0, 10), (5.5, 11)] {
            plan.uprights.push(Upright { a: at(x, 1.0), b: at(x, 5.0), top: 1.0, picture, ..plan.uprights[0].clone() });
        }
        pictures.extend([[100, 0, 0, 128], [0, 0, 100, 128]].map(|glass| Picture::plain(4, 4, glass)));
        let both = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST)[95 * W + 40];
        assert_eq!(both, 0x960032, "half of it the red pane, and a quarter each the blue one and the red wall");
    }

    #[test]
    fn a_side_that_can_be_seen_from_both_ways_is_there_from_behind() {
        for both_ways in [false, true] {
            let mut plan = yard();
            plan.uprights[0].both_ways = both_ways;
            let from = seen(&Painted::new(plan, pictures()).unwrap(), at(8.0, 3.0), WEST);
            assert_eq!(from.contains(&color(BLUE)), both_ways);
        }
    }

    #[test]
    fn a_shelf_has_a_top_and_an_underside_and_hides_what_is_behind_it() {
        let shelf_at = |z: f32| {
            let (mut plan, mut pictures) = (yard(), pictures());
            plan.cutouts[0].at = at(5.5, 3.0); // the post, behind it
            let side = |underside, picture| Level { from: at(4.0, 2.0), to: at(5.0, 4.0), z, underside, picture };
            plan.levels.extend([side(false, 10), side(true, 11)]);
            pictures.extend([Picture::plain(2, 2, GOLD), Picture::plain(2, 2, GREEN)]);
            let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST);
            move |y: usize| from[y * W + 80]
        };
        let (low, high) = (shelf_at(1.2), shelf_at(2.0));
        assert_eq!((low(65), low(90)), (color(BLUE), color(GOLD)), "the post, and the top of the shelf before it");
        assert_eq!((high(10), high(90)), (color(GREEN), color(BLUE)), "the shelf's underside, and the post below it");
    }

    #[test]
    fn a_beam_overhead_does_not_cut_off_what_is_under_it() {
        let mut yard = yard_with(0.0, Picture::plain(4, 4, GOLD));
        (yard.plan.uprights[4].bottom, yard.plan.uprights[4].top) = (2.0, 3.0);
        let from = seen(&yard, at(3.0, 3.0), EAST);
        assert_eq!((from[10 * W + 40], from[40 * W + 40]), (color(GOLD), color(RED)));
    }

    #[test]
    fn a_cut_out_with_one_picture_turns_to_face_the_eye() {
        const PINK: [u8; 4] = [200, 0, 200, 255];
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.cutouts[0].ways = 1;
        pictures[5] = Picture::plain(2, 2, PINK);
        let yard = Painted::new(plan, pictures).unwrap();
        for way in [EAST, SOUTH, WEST, NORTH, 0.7] {
            let from = seen(&yard, at(2.0, 4.5) + Vec2::from_angle(way), way + WEST);
            let wide = from[(H / 2 + 20) * W..][..W].iter().filter(|&&p| p == color(PINK)).count();
            assert!((68..=70).contains(&wide), "half a metre of it, a metre off, is {wide} dots wide from {way}");
        }
    }

    #[test]
    fn the_pictures_of_a_cut_out_stand_its_reach_in_front_of_its_middle() {
        let wide = |reach: f32| {
            let mut plan = yard();
            plan.cutouts[0].reach = reach;
            let from = seen(&Painted::new(plan, pictures()).unwrap(), at(2.0, 3.0), SOUTH);
            from[(H / 2 + 20) * W..][..W].iter().filter(|&&p| p == color(GREY)).count()
        };
        assert_eq!((wide(0.0), wide(0.5)), (46, 70), "half a metre wide, a metre and a half off and a metre off");
    }

    #[test]
    fn a_post_on_a_slope_hides_what_is_behind_it_and_no_more() {
        // The slope goes up from x = 3 to x = 5, a metre to the metre.
        let post_at = |x: f32| {
            let mut yard = yard_with(2.0, Picture::plain(4, 4, GOLD));
            let slope = &mut yard.plan.uprights[4];
            (slope.a.x, slope.b.x, slope.bottom, slope.top) = (3.0, 3.0, 0.4, 2.4);
            (yard.plan.cutouts[0].at, yard.plan.cutouts[0].top) = (at(x, 3.0), 2.6);
            let from = seen(&yard, at(0.5, 3.0), EAST);
            move |y: usize| from[y * W + 80]
        };
        let (near, far) = (post_at(3.5), post_at(4.5));
        assert_eq!((near(63), near(92)), (color(BLUE), color(GOLD)), "the post, and the slope before its foot");
        assert_eq!((far(29), far(53)), (color(BLUE), color(GOLD)), "and the same further up");
    }

    #[test]
    fn a_fine_pattern_far_off_is_neither_one_color_nor_the_other() {
        let fine = Picture { wide: 512, tall: 512, dots: (0..512 * 512).map(|i| [((i / 512 + i) % 2 * 200) as u8; 3]).map(|[r, g, b]| [r, g, b, 255]).collect() };
        let mut pictures = pictures();
        (pictures[1], pictures[4]) = (fine.clone(), fine);
        let from = seen(&Painted::new(yard(), pictures).unwrap(), at(3.0, 1.0), SOUTH);
        for (row, what) in [(40, "the wall"), (95, "the floor")] {
            assert!(from[row * W + 60..][..40].iter().all(|p| *p == 0x646464), "{what}");
        }
    }

    #[test]
    fn what_is_far_off_lies_each_its_own_way() {
        let mut plan = yard();
        plan.uprights.clear();
        plan.far = [0, 1, 9, 2];
        let yard = Painted::new(plan, pictures()).unwrap();
        let sky = |angle: f32| { let from = seen(&yard, at(3.0, 3.0), angle); (from[20 * W + 40], from[20 * W + 120]) };
        assert_eq!(sky(EAST), (color(RED), color(BLUE)), "y runs to the right");
        assert_eq!(sky(SOUTH), (color(GREEN), color(GREEN)));
        assert_eq!(sky(WEST), (color(SKY), color(SKY)));
        assert_eq!(sky(NORTH), (color(GREY), color(GREY)));
    }

    #[test]
    fn the_air_takes_over_with_distance() {
        let mut plan = yard();
        plan.air = Air { color: [250.0, 0.0, 0.0], thick: 5.0 };
        let from = seen(&Painted::new(plan, pictures()).unwrap(), at(3.0, 1.0), SOUTH);
        let red = |y: usize| from[y * W + 80] >> 16;
        // The wall is as far off as the air is thick, and has no red of its own. The floor is grey.
        assert!((157..=159).contains(&red(50)), "about two thirds of 250, not {}", red(50));
        assert!((180..=192).contains(&red(97)), "and more on the floor, not {}", red(97));
    }

    #[test]
    fn every_dot_is_drawn_from_anywhere_looking_any_way() {
        let yard = painted_yard();
        let mut from = vec![at(3.0, 3.0), at(0.3, 0.3), at(5.7, 5.7), at(2.0, 4.5), at(6.0, 6.0), at(-4.0, 9.0)];
        from.extend((0..12).map(|i| at(0.5 * i as f32, 3.0)));
        for from in from {
            for i in 0..16 {
                let all = seen(&yard, from, i as f32 * SOUTH * 0.25);
                assert!(!all.contains(&0xff00ff), "a dot left out from {from:?}, way {i}");
            }
        }
    }

    #[test]
    fn a_side_too_small_to_make_out_is_left_out() {
        // A fraction of a row tall and with only its foot filled: rounding
        // would have its first row come after its last.
        let (mut plan, mut pictures) = (yard(), pictures());
        plan.uprights = vec![Upright {
            a: at(3344.0, -8192.0), b: at(3344.0, 8192.0), bottom: -396.0, top: -395.998, lean: 0.0, both_ways: true, picture: pictures.len(),
        }];
        pictures.push(Picture { wide: 1, tall: 8192, dots: [vec![CLEAR; 8064], vec![GOLD; 128]].concat() });
        let from = seen(&Painted::new(plan, pictures).unwrap(), at(3.0, 3.0), EAST);
        assert!(!from.contains(&color(GOLD)));
    }

    #[test]
    fn it_looks_the_same_however_many_draw_it() {
        let mut yard = painted_yard();
        let looks: Vec<Vec<u32>> = [1, 2, 7].map(|hands| {
            yard.hands = hands;
            seen(&yard, at(1.2, 1.7), 0.9)
        }).into();
        assert!(looks[0] == looks[1] && looks[0] == looks[2]);
    }

    #[test]
    fn a_place_that_does_not_hang_together_is_refused() {
        let refused = |change: &dyn Fn(&mut Plan)| {
            let mut plan = yard();
            change(&mut plan);
            Painted::new(plan, pictures()).is_err()
        };
        assert!(!refused(&|_| {}));
        assert!(refused(&|p| p.uprights[0].picture = 10), "a picture that is not there");
        assert!(refused(&|p| p.cutouts[0].ways = usize::MAX), "more of them than there are");
        assert!(refused(&|p| p.cutouts[0].ways = 0), "none at all");
        assert!(refused(&|p| p.cutouts[0].picture = 2), "pictures of different sizes for one thing");
        assert!(refused(&|p| p.uprights[1].top = 0.0), "a wall of no height");
        assert!(refused(&|p| p.uprights[1].b = p.uprights[1].a), "a wall of no width");
        assert!(refused(&|p| p.uprights[1].lean = 1e-6), "a wall that all but leans");
        assert!(refused(&|p| p.levels[0].to.x = 0.0), "a floor of no width");
        assert!(refused(&|p| p.boxes[0].1.x = -2.0), "a box that is inside out");
        assert!(refused(&|p| p.air.thick = 0.0), "no air");
        assert!(refused(&|p| p.uprights[2].top = f32::INFINITY));
        assert!(refused(&|p| p.cutouts[0].at.y = f32::NAN));
        assert!(refused(&|p| p.door.stand = at(4.7, 4.5)), "coming out inside the crate");
        assert!(refused(&|p| p.door.b = p.door.a), "a door that nobody could come back in by");
        let short = Picture { wide: 2, tall: 2, dots: vec![RED; 3] };
        let mut all = pictures();
        all[5] = short;
        assert!(Painted::new(yard(), all).is_err(), "a picture with a dot missing");
        let mut all = pictures();
        all[0] = Picture { wide: 8, tall: 0, dots: vec![] };
        assert!(Painted::new(yard(), all).is_err(), "a picture of no height");
    }
}
