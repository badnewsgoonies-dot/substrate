//! substrate — v0.8.4 (World coordinator wiring).
//!
//! The main loop is thin: handle input into `world.body`, call
//! `world.tick(dt)` to advance the whole simulation (clock, object
//! decay, player needs decay, NPC needs-driven AI), then resolve the
//! crosshair target, react to E-press, and render.

use substrate::interact::{Target, Verb};
use substrate::mind::{Fact, FactKey};
use substrate::painted::{self, Painted};
use substrate::render::{self, Frame, HEIGHT, WIDTH};
use substrate::world::World;

use minifb::{Key, KeyRepeat, Window, WindowOptions};
use std::path::Path;

const FOV_DEG: f32 = 60.0;

/// What the front door opens on to: a painted place, if there is one.
const OUTSIDE: &str = "places/outside.place";

/// What the window's title says: the keys, or what there is to do here.
const KEYS: &str = "substrate \u{b7} WASD walk \u{b7} arrow keys or mouse turn \u{b7} E use \u{b7} Esc quit";
const AT_THE_DOOR: &str = "substrate \u{b7} press E to open the door";
const LOCKED: &str = "substrate \u{b7} the front door is locked: places/outside.place is missing, damaged or painted for another version";

/// Reads what is outside. It is looked for in the folder the program is in
/// and every folder above that, and then beside the code it was built from.
fn read_outside() -> Option<Painted> {
    let program = std::env::current_exe().unwrap_or_default();
    let path = program.ancestors().skip(1).map(|folder| folder.join(OUTSIDE)).find(|p| p.is_file())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(OUTSIDE));
    let read = std::fs::read(&path).map_err(|e| e.to_string()).and_then(painted::read);
    let place = read.map_err(|wrong| eprintln!("The front door stays shut. {}: {wrong}", path.display())).ok()?;
    // Whatever is seen from just outside the door is unpacked before it opens.
    place.settle(place.plan().door.stand, WIDTH as f32 * 0.5 / (FOV_DEG.to_radians() * 0.5).tan());
    Some(place)
}

fn main() {
    let mut world = World::new_apartment();
    // Read while the player is still on the way to the door.
    let mut reading = Some(std::thread::spawn(read_outside));

    let mut window = Window::new(
        KEYS,
        WIDTH, HEIGHT,
        WindowOptions { resize: false, ..WindowOptions::default() },
    ).expect("could not open window");
    window.set_target_fps(60);

    let fov_tan = (FOV_DEG.to_radians() * 0.5).tan();
    let mut frame = Frame::new();
    let mut last_mouse_x: Option<f32> = None;
    let mut last_time = std::time::Instant::now();
    let mut e_latched = false;
    let mut interact_pulse: f32 = 0.0;
    let mut title = KEYS;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = std::time::Instant::now();
        let dt = (now - last_time).as_secs_f32().min(0.05);
        last_time = now;

        if reading.as_ref().is_some_and(|r| r.is_finished()) {
            world.outside = reading.take().and_then(|r| r.join().ok()).flatten();
        }

        // --- Player input ---
        if let Some((mx, _)) = window.get_mouse_pos(minifb::MouseMode::Pass) {
            if let Some(last) = last_mouse_x {
                let delta = (mx - last).clamp(-80.0, 80.0);
                world.body.turn(delta * 0.004);
            }
            last_mouse_x = Some(mx);
        }
        if window.is_key_down(Key::Left) { world.body.turn(-1.8 * dt); }
        if window.is_key_down(Key::Right) { world.body.turn(1.8 * dt); }

        let running = window.is_key_down(Key::LeftShift) || window.is_key_down(Key::RightShift);
        let speed = if running { 3.2 } else { 1.8 };
        let mut fwd = 0.0;
        let mut strafe = 0.0;
        if window.is_key_down(Key::W) { fwd += speed * dt; }
        if window.is_key_down(Key::S) { fwd -= speed * dt; }
        if window.is_key_down(Key::A) { strafe -= speed * dt; }
        if window.is_key_down(Key::D) { strafe += speed * dt; }
        world.walk(fwd, strafe, dt);

        // --- Advance simulation ---
        // Ticks the clock, objects (time + real), player needs decay,
        // and each NPC's needs-driven AI. No other sim tick is needed.
        world.tick(dt);

        // --- Target resolution (passive: update mind when looking) ---
        let target = world.resolve_target(fov_tan);
        if let Some(t) = target {
            match t {
                Target::Object(idx) => {
                    let obj = world.objects.get(idx);
                    world.mind.know(
                        FactKey::SawObject(
                            substrate::mind::MindObjectKind::from_tag(obj.kind_tag()),
                            obj.pos().into(),
                        ),
                        Fact::observed_at(world.clock),
                    );
                }
                Target::Npc(idx) => {
                    let n = &world.npcs[idx];
                    world.mind.know(
                        FactKey::SawPerson(n.name),
                        Fact::observed_at(world.clock),
                    );
                }
                Target::Door => {}
            }
        }
        let says = match target {
            Some(Target::Door) if world.outside.is_some() => AT_THE_DOOR,
            Some(Target::Door) if reading.is_none() => LOCKED,
            _ => KEYS,
        };
        if says != title {
            title = says;
            window.set_title(title);
        }

        // --- E press = interact ---
        let e_down = window.is_key_down(Key::E);
        if e_down && !e_latched {
            if let Some(t) = target {
                let verb = match t {
                    Target::Object(_) => Verb::UseObject,
                    Target::Npc(_) => Verb::ApproachNpc,
                    Target::Door => Verb::UseDoor,
                };
                world.apply_interact(verb, t);
                interact_pulse = 1.0;
            }
        }
        e_latched = e_down;
        interact_pulse = (interact_pulse - dt * 1.5).max(0.0);

        let _ = window.get_keys_pressed(KeyRepeat::No);

        // --- Render ---
        match world.out_in() {
            Some(place) => render::render_painted(&mut frame, place, &world.body, world.ground(), fov_tan, target, interact_pulse),
            None => render::render_frame(
                &mut frame,
                &world.grid,
                &world.body,
                &world.npcs,
                &world.objects,
                &world.clock,
                fov_tan,
                target,
                interact_pulse,
            ),
        }
        window.update_with_buffer(&frame.pixels, WIDTH, HEIGHT)
            .expect("could not update framebuffer");
    }
}
