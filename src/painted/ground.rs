//! Where a body can stand in a painted place, and the way back in.

use super::{Painted, Plan};
use crate::space::{Ground, Vec2};

impl Ground for Painted {
    fn step(&self, from: Vec2, by: Vec2, pad: f32) -> Vec2 { self.plan.step(from, by, pad) }
}

impl Plan {
    /// Where a body ends up that is `pad` across from its middle to its
    /// edge. It is pushed out of whatever it walks into, so that it slides
    /// along a wall and round a corner, and stays where it is if there is
    /// no room for it.
    fn step(&self, from: Vec2, by: Vec2, pad: f32) -> Vec2 {
        let mut to = from + by;
        for _ in 0..12 {
            match self.push(to, pad) {
                Some(push) => to = to + push,
                None => return to,
            }
        }
        from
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
