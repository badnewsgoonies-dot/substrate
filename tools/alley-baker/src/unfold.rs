//! Taking a thing with flat sides apart into those sides: its shapes, as the film draws them from several places round
//! it, gathered by the plane they lie on.
use crate::paint::*;
use crate::sheet::*;
use street::base::*;

/// One shape of a picture, and where it lies in the world.
#[derive(Clone, Debug)]
pub struct Lying {
    pub n: V3,
    pub corners: Vec<V3>,
    /// The middle of it, or of the thing it belongs to if that is drawn flat, facing whoever looks.
    pub mid: V3,
    /// The middle of its own outline.
    pub centre: V3,
    pub area: f64,
    /// Half as thick as the line is, if it is one.
    pub half: f64,
    /// A line or a round, which faces whoever looks: only where the middle of it is can be told.
    pub round: bool,
    /// The two ends of it in the world, if it is a line or a post that faces whoever looks.
    pub ends: Option<(V3, V3)>,
}

/// The two ends of a line or a post that faces whoever looks, where they are in the world: the film says where the
/// middle of one is, and each end is somewhere along the way the camera sees it.
fn ends(corners: &[V3], mid: V3, eye: V3) -> Option<(V3, V3)> {
    let (a, b) = match corners[..] {
        [a, b] => (a, b),
        [a, b, c, d] => (middle(&[a, b]), middle(&[c, d])),
        _ => return None,
    };
    // so far along each way that half way between the two is the middle: the nearest to that there is
    let (u, v, w) = (sub(a, eye), sub(b, eye), sub(mid, eye));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), 2.0 * dot(u, w), 2.0 * dot(v, w));
    let det = uu * vv - uv * uv;
    if det.abs() < 1e-9 {
        return None;
    }
    let (p, q) = ((uw * vv - vw * uv) / det, (vw * uu - uw * uv) / det);
    (p > 0.0 && q > 0.0).then(|| (add(eye, u, p), add(eye, v, q)))
}

fn points(form: &Form) -> Vec<P2> {
    street::raster::runs(form).concat()
}

/// Where a way from the camera meets the plane where `n` is `d`.
fn onto(eye: &Eye, p: P2, n: V3, d: f64) -> Option<V3> {
    let way = eye.way(p.0, p.1);
    let t = (d - dot(n, eye.at)) / dot(n, way);
    (t.is_finite() && t > 0.0).then(|| add(eye.at, way, t))
}

/// Where each shape of a picture lies, for those that lie anywhere.
pub fn lying(pic: &Pic) -> Vec<Option<Lying>> {
    pic.ops.iter().enumerate().map(|(i, op)| {
        let plane = &pic.planes[pic.lies.get(i).copied().unwrap_or(0) as usize];
        if plane.n == [0.0; 3] {
            return None;
        }
        let (form, thick) = match op {
            Op::Fill(_, form) => (form, 0.0),
            Op::Stroke { form, width, .. } => (form, *width),
            _ => return None,
        };
        let corners: Vec<V3> = points(form).iter().filter_map(|p| onto(&pic.eye, *p, plane.n, plane.d)).collect();
        if corners.is_empty() {
            return None;
        }
        let facing = matches!(plane.kind, Lies::Round);
        // what faces the camera has its middle where the plane it lies on is nearest to the camera
        let mid = if facing { add(pic.eye.at, plane.n, plane.d - dot(plane.n, pic.eye.at)) } else { middle(&corners) };
        let half = 0.5 * thick * pic.eye.depth(mid) / pic.eye.f;
        let mut sum = [0.0; 3];
        for i in 1..corners.len().max(2) - 1 {
            sum = add(sum, cross(sub(corners[i], corners[0]), sub(corners[i + 1], corners[0])), 0.5);
        }
        let long: f64 = corners.windows(2).map(|w| street::python::dist(w[0], w[1])).sum();
        let area = if thick > 0.0 { long * 2.0 * half } else { dot(sum, sum).sqrt() };
        let ends = if facing { ends(&corners, mid, pic.eye.at) } else { None };
        Some(Lying { n: plane.n, centre: middle(&corners), corners, mid, area, half, round: facing, ends })
    }).collect()
}

/// Whether a place on the plane of a flat shape is inside the shape: its corners in turn, the way the plane faces.
fn within(corners: &[V3], n: V3, q: V3) -> bool {
    // flat on the plane: along its first edge, and across that
    let first = sub(corners[1], corners[0]);
    let long = dot(first, first).sqrt();
    if long < 1e-9 {
        return false;
    }
    let u = [first[0] / long, first[1] / long, first[2] / long];
    let v = cross(n, u);
    let flat = |p: V3| (dot(sub(p, corners[0]), u), dot(sub(p, corners[0]), v));
    let (x, y) = flat(q);
    // how many edges a line from it to one side crosses
    let mut inside = false;
    for i in 0..corners.len() {
        let (a, b) = (flat(corners[i]), flat(corners[(i + 1) % corners.len()]));
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            inside = !inside;
        }
    }
    inside
}

/// The way from the camera through the middle of each glow on a picture: for whatever is one.
pub fn glow_ways(pic: &Pic) -> Vec<Option<V3>> {
    pic.ops.iter().map(|op| {
        let Op::Soft { marks, .. } = op else { return None };
        // a mark is in quarter-size dots of the canvas
        let n = marks.len() as f64;
        Some(pic.eye.way(4.0 * marks.iter().map(|m| m.0).sum::<f64>() / n, 4.0 * marks.iter().map(|m| m.1).sum::<f64>() / n))
    }).collect()
}

/// Where two ways through the world come nearest to one another, each from its own camera, and how near that is.
pub fn where_they_meet(a: (V3, V3), b: (V3, V3)) -> (V3, f64) {
    let (w, uu, uv, vv) = (sub(a.0, b.0), dot(a.1, a.1), dot(a.1, b.1), dot(b.1, b.1));
    let (uw, vw, den) = (dot(a.1, w), dot(b.1, w), uu * vv - uv * uv);
    let (s, t) = if den.abs() < 1e-12 { (0.0, vw / vv) } else { ((uv * vw - vv * uw) / den, (uu * vw - uv * uw) / den) };
    let (p, q) = (add(a.0, a.1, s), add(b.0, b.1, t));
    (middle(&[p, q]), street::python::dist(p, q))
}

/// Where in the world each glow on a picture is, and the way the face it glows on looks: on the flat shape that the
/// middle of it is drawn over, the nearest there is. Nowhere that can be told for one that is drawn over none, as
/// steam is, and for whatever is no glow.
pub fn glows(pic: &Pic) -> Vec<Option<(V3, V3)>> {
    let all = lying(pic);
    pic.ops.iter().map(|op| {
        let Op::Soft { marks, .. } = op else { return None };
        // a mark is in quarter-size dots of the canvas
        let n = marks.len() as f64;
        let way = pic.eye.way(4.0 * marks.iter().map(|m| m.0).sum::<f64>() / n, 4.0 * marks.iter().map(|m| m.1).sum::<f64>() / n);
        all.iter().flatten().filter(|s| !s.round && s.corners.len() > 2).filter_map(|s| {
            let t = dot(s.n, sub(s.mid, pic.eye.at)) / dot(s.n, way);
            let q = add(pic.eye.at, way, t);
            (t.is_finite() && t > 0.0 && within(&s.corners, s.n, q)).then_some((t, q, s.n))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|hit| (hit.1, hit.2))
    }).collect()
}

/// Something let into a wall, as a window is: which of a picture's shapes it is made of, where on the wall its opening
/// is, and how deep it goes.
#[derive(Clone, Debug)]
pub struct Sunk {
    pub shapes: std::ops::Range<usize>,
    pub u: (f64, f64),
    pub y: (f64, f64),
    pub deep: f64,
    /// Whether the film draws the sides of the opening: not those of a shop's window.
    pub sides: bool,
}

/// An upright wall: the way it faces, and how far that way it is.
#[derive(Clone, Copy, Debug)]
pub struct WallAt {
    pub n: V3,
    pub d: f64,
}

impl WallAt {
    /// The way along it: to the right, for whoever looks at it.
    pub fn along(&self) -> V3 {
        [-self.n[2], 0.0, self.n[0]]
    }

    /// A place on it, or so far out from it.
    pub fn at(&self, u: f64, y: f64, out: f64) -> V3 {
        let (a, by) = (self.along(), self.d + out);
        [a[0] * u + self.n[0] * by, y, a[2] * u + self.n[2] * by]
    }

    /// How far a shape that faces as the wall does lies behind it.
    fn behind(&self, s: &Lying) -> f64 {
        if dot(self.n, s.n).abs() > TURNED { self.d - dot(self.n, s.mid) } else { 0.0 }
    }

    /// From where to where on it some places are.
    fn reach(&self, all: &[V3]) -> ((f64, f64), (f64, f64)) {
        let a = self.along();
        all.iter().fold(((f64::MAX, f64::MIN), (f64::MAX, f64::MIN)), |(u, y), p| {
            let at = dot(*p, a);
            ((u.0.min(at), u.1.max(at)), (y.0.min(p[1]), y.1.max(p[1])))
        })
    }

    /// Everything a picture has let into it.
    pub fn sunk(&self, pic: &Pic, all: &[Option<Lying>]) -> Vec<Sunk> {
        let mut out: Vec<Sunk> = vec![];
        let mut i = 0;
        while i < pic.ops.len() {
            // a window's shapes are all kept within the outline of its opening
            if let (Op::Save, Some(Op::Clip(form))) = (&pic.ops[i], pic.ops.get(i + 1)) {
                let (mut end, mut open) = (i + 1, 1);
                while open > 0 && end < pic.ops.len() {
                    match pic.ops[end] { Op::Save => open += 1, Op::Restore => open -= 1, _ => {} }
                    end += 1;
                }
                let deep = all[i..end].iter().flatten().map(|s| self.behind(s)).fold(0.0, f64::max);
                if deep > 0.08 {
                    let corners: Vec<V3> = points(form).iter().filter_map(|p| onto(&pic.eye, *p, self.n, self.d)).collect();
                    let (u, y) = self.reach(&corners);
                    out.push(Sunk { shapes: i..end, u, y, deep, sides: true });
                }
                i = end;
                continue;
            }
            // a shop's is set back without one: the glass comes first, and is as big as the opening
            if let Some(s) = all[i].as_ref().filter(|s| self.behind(s) > 0.08) {
                match out.last_mut() {
                    Some(w) if !w.sides && w.shapes.end == i => w.shapes.end = i + 1,
                    _ => {
                        let (u, y) = self.reach(&s.corners);
                        out.push(Sunk { shapes: i..i + 1, u, y, deep: self.behind(s), sides: false });
                    }
                }
            }
            i += 1;
        }
        out
    }
}

/// Shapes that lie on one plane, and how far they reach on it.
#[derive(Clone, Debug)]
pub struct Side {
    pub n: V3,
    pub d: f64,
    pub along: V3,
    pub down: V3,
    pub u: (f64, f64),
    pub v: (f64, f64),
    pub area: f64,
}

/// How far from a plane a shape may lie and still be painted on it, and how far it may be turned from it.
const NEAR: f64 = 0.022;
const TURNED: f64 = 0.9986; // three degrees

impl Side {
    fn new(n: V3, p: V3) -> Side {
        let level = n[1].abs() > 1.0 - 1.5e-6; // a tenth of a degree
        let n = if level { [0.0, n[1].signum(), 0.0] } else { n };
        let (along, down) = if level {
            ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0])
        } else {
            let flat = n[0].hypot(n[2]);
            let along = [-n[2] / flat, 0.0, n[0] / flat];
            (along, cross(n, along))
        };
        Side { n, d: dot(n, p), along, down, u: (f64::MAX, f64::MIN), v: (f64::MAX, f64::MIN), area: 0.0 }
    }

    /// Whether it is the other side of the same sheet: in the same plane, and facing the other way.
    pub fn backs(&self, other: &Side) -> bool {
        dot(self.n, other.n) < -TURNED && (self.d + other.d).abs() < NEAR
    }

    /// How far out of the plane a shape lies, if it lies near enough and the same way. `whole`: a line or a post lies
    /// on it only if all of it does, from end to end: a post that goes up past a sign on it is not part of the sign.
    pub fn off(&self, s: &Lying, whole: bool) -> Option<f64> {
        if s.round {
            let within = |p: V3| {
                let q = (dot(p, self.along), dot(p, self.down));
                q.0 > self.u.0 - 0.12 && q.0 < self.u.1 + 0.12 && q.1 > self.v.0 - 0.12 && q.1 < self.v.1 + 0.12 && (dot(self.n, p) - self.d).abs() < 0.09
            };
            let off = (dot(self.n, s.mid) - self.d).abs();
            return (within(s.mid) && (!whole || s.ends.is_none_or(|(a, b)| within(a) && within(b)))).then_some(off);
        }
        if dot(self.n, s.n) < TURNED {
            return None;
        }
        let off = s.corners.iter().map(|p| (dot(self.n, *p) - self.d).abs()).fold(0.0, f64::max);
        (off < NEAR).then_some(off)
    }

    /// Counts a shape in, as far as it reaches on this plane when it is looked at from `eye`.
    fn hold(&mut self, s: &Lying, eye: V3) {
        for p in &s.corners {
            let way = sub(*p, eye);
            let t = (self.d - dot(self.n, eye)) / dot(self.n, way);
            if t.is_finite() && t > 0.0 {
                let q = add(eye, way, t);
                let (u, v) = (dot(q, self.along), dot(q, self.down));
                self.u = (self.u.0.min(u - s.half), self.u.1.max(u + s.half));
                self.v = (self.v.0.min(v - s.half), self.v.1.max(v + s.half));
            }
        }
    }

    fn take(&mut self, s: &Lying) {
        for p in &s.corners {
            let (u, v) = (dot(*p, self.along), dot(*p, self.down));
            self.u = (self.u.0.min(u - s.half), self.u.1.max(u + s.half));
            self.v = (self.v.0.min(v - s.half), self.v.1.max(v + s.half));
        }
        self.area += s.area;
    }

    /// The sheet that holds it, with a little room round it.
    pub fn sheet(&self, room: f64) -> Sheet {
        let o = add(add([self.n[0] * self.d, self.n[1] * self.d, self.n[2] * self.d], self.along, self.u.0 - room), self.down, self.v.0 - room);
        Sheet { o, along: self.along, down: self.down, wide: self.u.1 - self.u.0 + 2.0 * room, tall: self.v.1 - self.v.0 + 2.0 * room, n: self.n }
    }
}

/// Whether a shape belongs on one of some sides: on the nearest that all of it lies near enough to, and what faces
/// whoever looks on the back of that as well, where it has one. A railing is drawn the same from either side of it.
pub fn is_on(sides: &[Side], s: &Lying, i: usize) -> bool {
    whose(sides, s).is_some_and(|o| o == i || (s.round && sides[i].backs(&sides[o])))
}

/// Which of some sides a shape belongs on: the nearest it lies near enough to.
pub fn owner(sides: &[Side], s: &Lying) -> Option<usize> {
    nearest(sides, s, false)
}

/// The same, but a line or a post belongs only on a side that all of it lies on.
pub fn whose(sides: &[Side], s: &Lying) -> Option<usize> {
    nearest(sides, s, true)
}

fn nearest(sides: &[Side], s: &Lying, whole: bool) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, side) in sides.iter().enumerate() {
        // a bar on the edge of something would be squeezed thin on a side that is seen at a slant from above
        let slanted = s.round && side.n[1].abs() > 0.5;
        if let Some(off) = side.off(s, whole).map(|off| if slanted { off + 1.0 } else { off }) {
            if best.is_none_or(|b| off < b.0 - 1e-6) {
                best = Some((off, i));
            }
        }
    }
    best.map(|b| b.1)
}

/// The sides of what `draw` draws, as they are found by looking at it from some places towards its middle. `of` says
/// which shapes to go by, and `off` how far off each side will be painted from. `whole`: lines and posts go as `is_on`
/// has them, and not as `owner` does.
pub fn unfold(draw: &Draw, looks: &[V3], mid: V3, of: &dyn Fn(&Lying) -> bool, least: f64, off: f64, whole: bool) -> Vec<Side> {
    let mut sides: Vec<Side> = vec![];
    let mut all: Vec<Lying> = vec![];
    for at in looks {
        let (mut pic, town, stuff) = alley::set_up_for(Eye::new(*at, mid, 40.0), "night", true, true).expect("a night");
        draw(&mut pic, &town, &stuff);
        all.extend(lying(&pic).into_iter().flatten().filter(|s| !s.round && of(s)));
    }
    all.sort_by(|a, b| b.area.total_cmp(&a.area)); // the biggest shape on a plane says where the plane is
    for s in &all {
        match owner(&sides, s) {
            Some(i) => sides[i].take(s),
            None => {
                let mut side = Side::new(s.n, s.mid);
                side.take(s);
                sides.push(side);
            }
        }
    }
    sides.retain(|s| s.area > least);
    // lines and rounds go on the side they are nearest to, which may have to be a little bigger for them
    let known = sides.clone();
    for (i, side) in sides.iter_mut().enumerate() {
        let eye = camera(From::InFront(off), &side.sheet(0.05), [1.0; 2], 200.0);
        let (mut pic, town, stuff) = alley::set_up_for(eye, "night", true, true).expect("a night");
        draw(&mut pic, &town, &stuff);
        for s in lying(&pic).iter().flatten().filter(|s| s.round && of(s) && if whole { is_on(&known, s, i) } else { owner(&known, s) == Some(i) }) {
            side.hold(s, eye.at);
        }
    }
    sides
}
