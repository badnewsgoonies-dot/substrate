//! Where a body can stand in a painted place, and the way back in.

use super::{dot, Painted, Plan};
use crate::space::{Ground, Vec2};

impl Ground for Painted {
    fn step(&self, from: Vec2, by: Vec2, pad: f32) -> Vec2 { self.plan.step(from, by, pad) }
}

/// How much of a step a body that is pushed aside has to gain by it to go on
/// without a look at where the next one would take it.
const GAINS: f32 = 0.3;
/// How far a body goes at once. A longer step is taken a little at a time,
/// so that it ends where short ones would, however long a frame takes: and
/// in no more parts than this, so that the longest step there is is this
/// many little ones.
const A_LITTLE: f32 = 0.03;
const PARTS: f32 = 64.0;
/// How far the pushes may leave a body inside a thing: no further back
/// than this is not back at all.
const SLACK: f32 = 1.0e-4;

impl Plan {
    /// Where a body ends up that is `pad` across from its middle to its
    /// edge. It is pushed out of whatever it walks into, so that it slides
    /// along a wall and round a corner, and stays where it is if there is
    /// no room for it.
    fn step(&self, from: Vec2, by: Vec2, pad: f32) -> Vec2 {
        // A step that is no number is no step, and a body does not leap:
        // of a step longer than the longest, only the first of it is taken.
        let long = by.length();
        if !long.is_finite() { return from; }
        let by = if long > A_LITTLE * PARTS { by * (A_LITTLE * PARTS / long) } else { by };
        let n = (by.length() / A_LITTLE).ceil().clamp(1.0, PARTS);
        let (mut at, mut free) = (from, true);
        for i in 1..=n as usize {
            // Where nothing has been in its way it goes just as far as
            // was asked, and not by many small sums.
            let want = if free { from + by * (i as f32 / n) } else { at + by * (1.0 / n) };
            let to = self.a_little(at, want - at, pad);
            free = free && to == at + (want - at);
            at = if free { want } else { to };
        }
        at
    }

    /// Where a short step ends once the body has been pushed out of whatever
    /// is in its way, if there is room for it anywhere near, and whether
    /// anything was.
    fn pushed(&self, from: Vec2, by: Vec2, pad: f32) -> Option<(Vec2, bool)> {
        let mut to = from + by;
        for pushes in 0..12 {
            match self.push(to, pad) {
                Some(push) => to = to + push,
                None => return Some((to, pushes > 0)),
            }
        }
        None
    }

    /// One step, short enough to be taken at once.
    fn a_little(&self, from: Vec2, by: Vec2, pad: f32) -> Vec2 {
        let Some((to, aside)) = self.pushed(from, by, pad) else { return from };
        let (gone, long) = (to - from, by.length());
        let along = dot(gone, by);
        if !aside || along >= GAINS * long * long { return to; }
        // Pushed back the way it came, it stays where it is.
        if along < -SLACK * long { return from; }
        // It has gained next to nothing. Along a wall or round a corner the
        // next step goes on the same way, and against a wall it goes
        // nowhere. In a nook between two things it comes back again, and
        // would go to and fro for as long as the body is pressed in: there
        // it stays.
        match self.pushed(to, by, pad) {
            Some((next, _)) if dot(next - to, gone) >= -1.0e-3 * dot(gone, gone) => to,
            _ => from,
        }
    }

    /// The way out of whatever a body at `p` is deepest into.
    pub(super) fn push(&self, p: Vec2, pad: f32) -> Option<Vec2> {
        self.boxes.iter().map(|(lo, hi)| {
            let nearest = Vec2::new(p.x.clamp(lo.x, hi.x), p.y.clamp(lo.y, hi.y));
            let out = p - nearest;
            let off = out.length();
            if off > 0.0 { return out * ((pad - off).max(0.0) / off); }
            // Its middle is inside: out by the nearest side.
            let sides = [
                Vec2::new(lo.x - pad - p.x, 0.0), Vec2::new(hi.x + pad - p.x, 0.0),
                Vec2::new(0.0, lo.y - pad - p.y), Vec2::new(0.0, hi.y + pad - p.y),
            ];
            sides.into_iter().min_by(|a, b| a.length().total_cmp(&b.length())).unwrap()
        }).filter(|push| push.length() > 1e-4).max_by(|a, b| a.length().total_cmp(&b.length()))
    }

    /// How far off the door is, straight along `ahead`, if that is where it
    /// is.
    pub fn door_ahead(&self, at: Vec2, ahead: Vec2) -> Option<f32> {
        let (e, to) = (self.door.b - self.door.a, self.door.a - at);
        let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let den = cross(ahead, e);
        let (off, along) = (cross(to, e) / den, cross(to, ahead) / den);
        (den != 0.0 && off > 0.0 && (0.0..=1.0).contains(&along)).then_some(off)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::yard;
    use super::*;

    const PAD: f32 = 0.3;

    #[test]
    fn open_ground_lets_a_body_go_where_it_likes() {
        let to = yard().step(Vec2::new(3.0, 3.0), Vec2::new(0.1, -0.05), PAD);
        assert_eq!(to, Vec2::new(3.0, 3.0) + Vec2::new(0.1, -0.05));
    }

    #[test]
    fn a_body_slides_along_a_wall_and_never_into_it() {
        let yard = yard();
        let mut at = Vec2::new(3.0, 0.5);
        for _ in 0..40 { at = yard.step(at, Vec2::new(0.05, -0.05), PAD); }
        assert!((at.y - PAD).abs() < 1e-3, "it is against the wall at y = 0, at {}", at.y);
        assert!((at.x - 5.0).abs() < 1e-2, "and has gone all the way along, to {}", at.x);
    }

    #[test]
    fn a_body_that_catches_a_corner_goes_round_it() {
        let yard = yard();
        let (lo, hi) = yard.boxes[5];
        let mut at = Vec2::new(lo.x - 1.0, lo.y - 0.1);
        for _ in 0..80 { at = yard.step(at, Vec2::new(0.03, 0.0), PAD); }
        assert!(at.x > hi.x, "it is past the box, at {at:?}");
        assert!((lo.y - at.y - PAD).abs() < 1e-3, "and only as far from it as it had to go");
    }

    #[test]
    fn a_gap_too_narrow_for_a_body_stops_it() {
        let mut yard = yard();
        yard.boxes.truncate(4);
        yard.boxes.push((Vec2::new(4.0, 0.0), Vec2::new(5.0, 2.75)));
        yard.boxes.push((Vec2::new(4.0, 3.25), Vec2::new(5.0, 6.0)));
        let mut at = Vec2::new(3.0, 3.0);
        for _ in 0..80 { at = yard.step(at, Vec2::new(0.05, 0.0), PAD); }
        assert!(at.x < 4.0, "it does not fit, but is at {}", at.x);
        assert!(yard.push(at, PAD).is_none(), "and it is not left inside anything");
    }

    #[test]
    fn a_body_pressed_into_a_nook_between_two_things_comes_to_rest() {
        // The end of a thin wall, and a post that stands a little way off
        // it and a little proud of it.
        let mut yard = yard();
        yard.boxes.truncate(4);
        let nook = Vec2::new(3.0, 3.0);
        yard.boxes.push((nook + Vec2::new(-0.3, -2.0), nook + Vec2::new(-0.28, -0.25)));
        yard.boxes.push((nook + Vec2::new(-0.45, -0.2), nook + Vec2::new(-0.35, 1.4)));
        let mut restless = vec![];
        for k in 0..64 {
            // Walked into from all ways, and run into: with frames as
            // short as they should be, and several times as long.
            for by in [0.03, 0.053, 0.107, 0.16] {
                let way = Vec2::from_angle(k as f32 * 0.0982) * by;
                let mut at = nook + Vec2::new(0.4, 0.1);
                for _ in 0..90 { at = yard.step(at, way, PAD); }
                // To and fro is a step back the way it has just come.
                let (mut last, mut back) = (Vec2::new(0.0, 0.0), 0);
                for _ in 0..30 {
                    let next = yard.step(at, way, PAD);
                    let gone = next - at;
                    if gone.x * last.x + gone.y * last.y < -1e-8 { back += 1; }
                    (at, last) = (next, gone);
                }
                if back > 2 { restless.push((k, by, back)); }
            }
        }
        assert!(restless.is_empty(), "it goes to and fro: {restless:?}");
    }

    #[test]
    fn a_body_pressed_at_a_slot_too_narrow_for_it_comes_to_rest() {
        // A thin plate and a block beside it, a little further out.
        for (x, y, way, by) in [(0.405, -0.009, 1.354f32, 0.053), (0.518, -0.287, 0.801, 0.03), (0.39, -0.054, 1.258, 0.03), (0.62, -0.251, 0.797, 0.03)] {
            let mut yard = yard();
            yard.boxes.truncate(4);
            let (plate, block) = (Vec2::new(3.0, 3.0), Vec2::new(3.0 + x, 3.0 + y));
            yard.boxes.push((plate, plate + Vec2::new(0.36, 0.02)));
            yard.boxes.push((block, block + Vec2::new(0.4, 0.5)));
            for aside in 0..20 {
                let mut at = Vec2::new(2.9 + 0.04 * aside as f32, 2.4);
                let step = Vec2::from_angle(way) * by;
                for _ in 0..100 { at = yard.step(at, step, PAD); }
                let (mut last, mut back) = (Vec2::new(0.0, 0.0), 0);
                for _ in 0..100 {
                    let to = yard.step(at, step, PAD);
                    if dot(to - at, last) < 0.0 { back += 1; }
                    (last, at) = (to - at, to);
                }
                assert!(back < 3, "it goes to and fro {back} times at {at:?}, beside a block {x} along and {y} out");
            }
        }
    }

    #[test]
    fn a_step_of_any_length_is_soon_taken_and_goes_through_nothing() {
        let yard = yard();
        let from = Vec2::new(3.0, 3.0);
        for by in [0.0, 1e-9, 0.5, 40.0, 1e9, f32::MAX, f32::INFINITY, f32::NAN] {
            for way in [Vec2::new(1.0, 0.0), Vec2::new(-0.6, 0.8)] {
                let to = yard.step(from, way * by, PAD);
                assert!(to.x.is_finite() && to.y.is_finite(), "a step of {by} leaves it at {to:?}");
                assert!((to - from).length() <= A_LITTLE * PARTS + 1e-3, "a step of {by} takes it {} m", (to - from).length());
                assert!(yard.push(to, PAD).is_none(), "a step of {by} leaves it inside something, at {to:?}");
            }
        }
        // Nowhere to go is where it is, and so is a step that is no number.
        assert_eq!(yard.step(from, Vec2::new(0.0, 0.0), PAD), from);
        assert_eq!(yard.step(from, Vec2::new(f32::NAN, 0.1), PAD), from);
    }

    #[test]
    fn a_body_that_meets_a_corner_almost_square_on_slides_round_it() {
        // A hair inside its reach of the corner, as the pushes may leave
        // it, and walking at the corner a few degrees off straight.
        let mut yard = yard();
        yard.boxes.truncate(4);
        let corner = Vec2::new(3.0, 3.0);
        yard.boxes.push((corner, corner + Vec2::new(1.5, 1.5)));
        let mut stood = vec![];
        for degrees in [2.0f32, 3.0, 3.2, 4.0, 5.0, -3.0] {
            for by in [0.03, 0.053] {
                let out = Vec2::from_angle(std::f32::consts::PI * 1.25);
                let start = corner + out * (PAD - 0.9 * SLACK);
                let way = Vec2::from_angle(std::f32::consts::PI * 0.25 + degrees.to_radians()) * by;
                let mut at = start;
                for _ in 0..40 { at = yard.step(at, way, PAD); }
                if (at - start).length() < 0.05 { stood.push((degrees, by, (at - start).length())); }
            }
        }
        assert!(stood.is_empty(), "it stands at the corner: {stood:?}");
    }

    #[test]
    fn nowhere_in_the_yard_can_a_body_get_stuck() {
        // From all over, walking every way, it can always come back.
        let yard = yard();
        for i in 0..200 {
            let mut at = Vec2::new(1.0 + 0.02 * i as f32, 1.0 + 0.021 * i as f32);
            if yard.push(at, PAD).is_some() { continue; }
            let way = Vec2::from_angle(i as f32 * 2.4) * 0.16;
            for _ in 0..60 {
                at = yard.step(at, way, PAD);
                assert!(yard.push(at, PAD).is_none(), "inside something at {at:?}");
            }
            let there = at;
            for _ in 0..4 { at = yard.step(at, way * -1.0, PAD); }
            assert!((at - there).length() > 0.3, "stuck at {there:?}");
        }
    }

    #[test]
    fn the_door_is_ahead_only_when_it_is_looked_at() {
        let yard = yard();
        let at = Vec2::new(3.0, 4.0);
        let off = yard.door_ahead(at, Vec2::new(0.0, 1.0)).unwrap();
        assert!((off - 2.0).abs() < 1e-5);
        assert_eq!(yard.door_ahead(at, Vec2::new(0.0, -1.0)), None, "it is behind");
        assert_eq!(yard.door_ahead(at, Vec2::new(1.0, 0.0)), None, "looking along the wall");
        assert_eq!(yard.door_ahead(Vec2::new(1.0, 4.0), Vec2::new(0.0, 1.0)), None, "the wall beside it");
    }
}
