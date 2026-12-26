//! The game in a browser: the page hands over which way the player goes, and gets a picture back.
use substrate::interact::{Target, Verb};
use substrate::mind::{Fact, FactKey, MindObjectKind};
use substrate::painted::{self, View, EYE};
use substrate::render::{self, Frame, HEIGHT, WIDTH};
use substrate::world::World;

struct Game {
    world: World,
    frame: Frame,
    shown: Vec<u8>,
    pulse: f32,
    fov_tan: f32,
    /// How many dots wide the picture outside is, and how wide the last picture was.
    outside_wide: usize,
    wide: usize,
    /// How many dots of the place's pictures are unpacked between one picture and the next, at the most.
    unpacks: usize,
    /// Whether the last picture left more of the place to unpack.
    more: bool,
}

static mut GAME: Option<Game> = None;

#[allow(static_mut_refs)]
fn game() -> &'static mut Game {
    // a browser page runs one thing at a time
    unsafe { GAME.get_or_insert_with(|| Game {
        world: World::new_apartment(), frame: Frame::new(), shown: vec![255; WIDTH * HEIGHT * 4], pulse: 0.0, fov_tan: 30f32.to_radians().tan(),
        outside_wide: WIDTH, wide: WIDTH, unpacks: 240_000, more: true,
    }) }
}

/// Room for a file of this many bytes.
#[no_mangle]
pub extern "C" fn room(n: usize) -> *mut u8 {
    let mut v = std::mem::ManuallyDrop::new(vec![0u8; n]);
    v.as_mut_ptr()
}

/// Takes the file that was put there, and says how much room its pictures take to begin with, or 0 if there is
/// something wrong with it. The file is kept: the pictures are unpacked out of it as the player comes near them, a
/// little between one picture and the next, and no finer than a screen `sharp` dots wide needs: fewer than are drawn,
/// where there is little room.
///
/// # Safety
/// `p` and `n` are what `room` gave and was given.
#[no_mangle]
pub unsafe extern "C" fn outside(p: *mut u8, n: usize, sharp: usize) -> usize {
    let file = Vec::from_raw_parts(p, n, n);
    // whatever was there before goes first, so that its room can be used again
    game().world.outside = None;
    match painted::read(file) {
        Ok(place) => {
            place.no_sharper_than(sharp.clamp(160, WIDTH) as f32 * 0.5 / game().fov_tan);
            let bytes = place.bytes().max(1);
            game().world.outside = Some(place);
            bytes
        }
        Err(_) => 0,
    }
}

/// Takes this much room from the browser now, and gives it back to the game to use: so that the browser says at once
/// if it has none, and not in the middle of a walk. Says how much it got.
#[no_mangle]
pub extern "C" fn make_room(bytes: usize) -> usize {
    let mut got = bytes;
    while got > (1 << 20) {
        let mut all: Vec<u8> = Vec::new();
        if all.try_reserve_exact(got).is_ok() {
            return got;
        }
        got /= 2;
    }
    0
}

/// Unpacks all that is seen from just outside the door, before it opens for the first time.
#[no_mangle]
pub extern "C" fn ready() {
    let g = game();
    if let Some(place) = &g.world.outside {
        place.settle(place.plan().door.stand, g.outside_wide as f32 * 0.5 / g.fov_tan);
    }
}

/// How many dots of the place's pictures to unpack between one picture and the next, at the most.
#[no_mangle]
pub extern "C" fn unpack_each(dots: usize) { game().unpacks = dots; }

/// Whether there is more of the place's pictures to unpack for where the player is: if not, and nobody moves, the
/// next picture will be the same as the last.
#[no_mangle]
pub extern "C" fn more() -> u32 { game().more as u32 }

/// How much room the place's pictures take just now.
#[no_mangle]
pub extern "C" fn held() -> usize { game().world.outside.as_ref().map_or(0, |place| place.bytes()) }

/// How wide and tall the last picture was.
#[no_mangle]
pub extern "C" fn wide() -> usize { game().wide }
#[no_mangle]
pub extern "C" fn tall() -> usize { game().wide * HEIGHT / WIDTH }

/// Draws outside this many dots wide from now on, 800 at most: fewer for a phone that can't keep up.
#[no_mangle]
pub extern "C" fn draw_outside(wide: usize) { game().outside_wide = wide.clamp(160, WIDTH) / 8 * 8; }

/// Through the front door, wherever the player is.
#[no_mangle]
pub extern "C" fn through_the_door() { game().world.use_door(); }

/// Lets so many seconds go by at home, with nothing drawn and nobody walking: for when the page draws only now and then.
#[no_mangle]
pub extern "C" fn pass(seconds: f32) {
    let w = &mut game().world;
    let mut left = seconds.clamp(0.0, 1.0);
    while left > 0.0 {
        w.tick(left.min(0.05));
        left -= 0.05;
    }
}

/// Goes on by `dt` seconds: `ahead` and `aside` in metres a second, `turn` in radians. Says what is ahead: 0 nothing, 1
/// something to use, 2 the front door from inside, 3 the front door from outside.
#[no_mangle]
pub extern "C" fn step(dt: f32, ahead: f32, aside: f32, turn: f32, using: u32) -> u32 {
    let g = game();
    let w = &mut g.world;
    let dt = dt.clamp(0.0, 0.05);
    w.body.turn(turn);
    w.walk(ahead * dt, aside * dt, dt);
    w.tick(dt);
    g.pulse = (g.pulse - dt * 3.0).max(0.0);
    let target = w.resolve_target(g.fov_tan);
    if let Some(t) = target {
        match t {
            Target::Object(i) => {
                let o = w.objects.get(i);
                w.mind.know(FactKey::SawObject(MindObjectKind::from_tag(o.kind_tag()), o.pos().into()), Fact::observed_at(w.clock));
            }
            Target::Npc(i) => w.mind.know(FactKey::SawPerson(w.npcs[i].name), Fact::observed_at(w.clock)),
            Target::Door => {}
        }
        if using != 0 {
            let verb = match t { Target::Object(_) => Verb::UseObject, Target::Npc(_) => Verb::ApproachNpc, Target::Door => Verb::UseDoor };
            w.apply_interact(verb, t);
            g.pulse = 1.0;
        }
    }
    let target = w.resolve_target(g.fov_tan);
    g.wide = if w.out_in().is_some() { g.outside_wide } else { WIDTH };
    let tall = g.wide * HEIGHT / WIDTH;
    match w.out_in() {
        Some(place) if g.wide < WIDTH => {
            let view = View { at: w.body.pos, height: EYE + w.ground(), angle: w.body.angle, fov_tan: g.fov_tan, horizon: tall as f32 * (0.5 + w.body.bob) };
            place.draw(&view, g.wide, &mut g.frame.pixels[..g.wide * tall]);
        }
        Some(place) => render::render_painted(&mut g.frame, place, &w.body, w.ground(), g.fov_tan, target, g.pulse),
        None => render::render_frame(&mut g.frame, &w.grid, &w.body, &w.npcs, &w.objects, &w.clock, g.fov_tan, target, g.pulse),
    }
    // what the eye is short of out there, a little at a time: while the player is still indoors, what is seen from just
    // outside the door
    if let Some(place) = &w.outside {
        if w.out_in().is_none() {
            place.look_from(place.plan().door.stand, g.outside_wide as f32 * 0.5 / g.fov_tan);
        }
        g.more = place.unpack(g.unpacks);
    }
    for (to, p) in g.shown.chunks_exact_mut(4).zip(&g.frame.pixels[..g.wide * tall]) {
        to[0] = (p >> 16) as u8;
        to[1] = (p >> 8) as u8;
        to[2] = *p as u8;
    }
    match target {
        None => 0,
        Some(Target::Door) if w.out_in().is_none() => 2,
        Some(Target::Door) => 3,
        Some(_) => 1,
    }
}

#[no_mangle]
pub extern "C" fn pixels() -> *const u8 { game().shown.as_ptr() }

/// Puts the player somewhere, for trying it out.
#[no_mangle]
pub extern "C" fn put(x: f32, y: f32, angle: f32) { let b = &mut game().world.body; b.pos.x = x; b.pos.y = y; b.angle = angle; }

/// Where the player is, for trying it out.
#[no_mangle]
pub extern "C" fn at_x() -> f32 { game().world.body.pos.x }
#[no_mangle]
pub extern "C" fn at_y() -> f32 { game().world.body.pos.y }
#[no_mangle]
pub extern "C" fn facing() -> f32 { game().world.body.angle }
#[no_mangle]
pub extern "C" fn is_out() -> u32 { game().world.out_in().is_some() as u32 }
