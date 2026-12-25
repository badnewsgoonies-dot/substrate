//! World: single coordinator owning every simulation system.

use crate::ai::ai_tick_npc;
use crate::body::{PlayerBody, Posture};
use crate::interact::{apply, resolve_target, Target, Verb, INTERACT_RADIUS};
use crate::kinds::{
    BathSink, Bathtub, Bed, Book, CoffeeMaker, Diary, Dresser, Fridge, Lamp, Mug, Nightstand,
    Object, Painting, Plant, Shower, Sink, Stove, Toilet, WindowObj,
};
use crate::mind::Mind;
use crate::objects::Objects;
use crate::painted::{Painted, GIRTH};
use crate::people::Npc;
use crate::routine::Schedule;
use crate::space::{TileGrid, Vec2};
use crate::time::InGameClock;
use crate::traits::Openable;

/// How near to a wall the player comes at home.
const PAD: f32 = 0.22;

/// How fast the eye follows a step up or down, in metres a second.
const KNEE: f32 = 1.2;

/// Just inside the front door, facing in.
const DOORMAT: (Vec2, f32) = (Vec2::new(10.5, 14.2), -std::f32::consts::FRAC_PI_2);

pub struct World {
    pub grid: TileGrid,
    pub body: PlayerBody,
    pub objects: Objects,
    pub npcs: Vec<Npc>,
    pub mind: Mind,
    pub clock: InGameClock,
    /// What is on the other side of the front door. The door stays shut
    /// while that is nothing.
    pub outside: Option<Painted>,
    /// Whether the player is out there. Everyone else stays home, where
    /// life goes on.
    is_out: bool,
    /// How high the ground is that the player stands on out there.
    ground: f32,
    last_total_minutes: u64,
}

impl World {
    /// Canonical v0.8 apartment with 18 interactable objects + one
    /// roommate NPC. All four generated kinds are live in the world:
    /// Mug on the nightstand, Plant in the kitchen nook by the window,
    /// Painting on the bedroom wall by the dresser, Diary on the
    /// nightstand beside the Mug.
    pub fn new_apartment() -> Self {
        let map: Vec<&str> = vec![
            "11111111111111111111",
            "1..............21111",
            "1..............21111",
            "1......3.......21111",
            "1......3.......21111",
            "1......3.......21111",
            "1......3.......21111",
            "1113331333.333324444",
            "2..............2...4",
            "2..............2...4",
            "2.......R..........4",
            "2..............2...4",
            "2.....3333.....24444",
            "2..............22222",
            "2..............22222",
            "22222222225222222222",
        ];
        let grid = TileGrid::from_ascii(&map);
        let body = PlayerBody::new(Vec2::new(3.5, 2.5), std::f32::consts::FRAC_PI_2);

        let mut objects = Objects::new();
        objects.add(Object::Bed(Bed::new(Vec2::new(12.5, 3.5))));
        objects.add(Object::Nightstand(Nightstand::new(Vec2::new(11.3, 3.5))));
        objects.add(Object::Lamp(Lamp::new(Vec2::new(11.3, 2.8))));
        objects.add(Object::Dresser(Dresser::new(Vec2::new(2.5, 2.5))));
        objects.add(Object::CoffeeMaker(CoffeeMaker::new(Vec2::new(7.0, 12.5))));
        objects.add(Object::Book(Book::new(Vec2::new(8.0, 12.5))));
        objects.add(Object::Window(WindowObj::new(Vec2::new(8.0, 14.5))));
        objects.add(Object::Fridge(Fridge::new(Vec2::new(2.5, 12.5))));
        objects.add(Object::Stove(Stove::new(Vec2::new(13.0, 12.5))));
        objects.add(Object::Sink(Sink::new(Vec2::new(6.0, 12.5))));
        objects.add(Object::Toilet(Toilet::new(Vec2::new(17.5, 8.4))));
        objects.add(Object::BathSink(BathSink::new(Vec2::new(16.4, 8.5))));
        objects.add(Object::Shower(Shower::new(Vec2::new(18.5, 8.5))));
        let mut bathtub = Bathtub::new(Vec2::new(17.5, 11.3));
        bathtub.toggle_open();
        objects.add(Object::Bathtub(bathtub));
        objects.add(Object::Mug(Mug::new(Vec2::new(11.3, 3.3))));
        objects.add(Object::Plant(Plant::new(Vec2::new(9.0, 14.0))));
        objects.add(Object::Painting(Painting::new(Vec2::new(4.5, 3.5))));
        objects.add(Object::Diary(Diary::new(Vec2::new(11.3, 3.7))));

        let roommate = Npc::with_schedule(
            "roommate",
            Vec2::new(8.5, 10.5),
            std::f32::consts::PI,
            Schedule::roommate_default(),
        );
        let npcs = vec![roommate];
        let mind = Mind::new();

        let mut clock = InGameClock::at_hour(7);
        clock.advance_in_game_seconds(14 * 60);
        objects.tick_time(&clock);
        let last_total_minutes = clock_total_minutes(&clock);

        Self { grid, body, objects, npcs, mind, clock, outside: None, is_out: false, ground: 0.0, last_total_minutes }
    }

    /// Where the player is, if that is outside.
    pub fn out_in(&self) -> Option<&Painted> {
        self.outside.as_ref().filter(|_| self.is_out)
    }

    /// How high the ground under the player is, where they are outside.
    pub fn ground(&self) -> f32 { self.ground }

    /// The player walks, on whatever ground they are on. Outside, where the
    /// ground drops or rises, the eye follows as fast as a knee bends.
    pub fn walk(&mut self, forward_amt: f32, right_amt: f32, dt: f32) {
        match &self.outside {
            Some(place) if self.is_out => {
                self.body.walk(place, forward_amt, right_amt, GIRTH, dt);
                let (to, by) = (place.plan().ground(self.body.pos), (KNEE * dt).max(0.0));
                self.ground += (to - self.ground).clamp(-by, by);
            }
            _ => self.body.walk(&self.grid, forward_amt, right_amt, PAD, dt),
        }
    }

    /// The player goes through the front door, out or back in. It does
    /// not open if there is nothing on its other side.
    pub fn use_door(&mut self) {
        let Some(place) = &self.outside else { return };
        let door = &place.plan().door;
        let (at, facing) = if self.is_out { DOORMAT } else { (door.stand, door.facing) };
        self.ground = place.plan().ground(door.stand);
        self.is_out = !self.is_out;
        self.body.pos = at;
        self.body.angle = facing;
        self.body.posture = Posture::Standing;
    }

    pub fn tick(&mut self, dt: f32) {
        self.clock.advance_real_seconds_f32(dt);
        self.objects.tick_time(&self.clock);
        self.objects.tick_real_seconds(dt);

        let now_total = clock_total_minutes(&self.clock);
        let delta_minutes_u64 = now_total.saturating_sub(self.last_total_minutes);
        let delta_minutes = delta_minutes_u64.min(u32::MAX as u64) as u32;
        if delta_minutes > 0 {
            self.body.tick_needs(delta_minutes);
            self.last_total_minutes = now_total;
        }

        for npc in self.npcs.iter_mut() {
            ai_tick_npc(npc, &mut self.objects, &self.grid, &self.clock, dt, delta_minutes);
        }
    }

    pub fn resolve_target(&self, fov_tan: f32) -> Option<Target> {
        if let Some(place) = self.out_in() {
            let off = place.plan().door_ahead(self.body.pos, self.body.forward());
            return off.filter(|off| *off <= INTERACT_RADIUS).map(|_| Target::Door);
        }
        resolve_target(&self.body, &self.grid, &self.objects, &self.npcs, fov_tan)
    }

    pub fn apply_interact(&mut self, verb: Verb, target: Target) {
        if (verb, target) == (Verb::UseDoor, Target::Door) { return self.use_door(); }
        apply(
            verb, target,
            &mut self.objects, &mut self.npcs, &mut self.body, &mut self.mind, &self.clock,
        );
    }
}

fn clock_total_minutes(clock: &InGameClock) -> u64 {
    (clock.day as u64) * 24 * 60 + (clock.second_of_day as u64) / 60
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::ObjectKindTag;
    use crate::needs::NEED_MAX;

    #[test]
    fn new_apartment_has_18_objects_and_1_npc() {
        let w = World::new_apartment();
        assert_eq!(w.objects.len(), 18);
        assert_eq!(w.npcs.len(), 1);
        assert_eq!(w.npcs[0].name, "roommate");
    }

    #[test]
    fn new_apartment_has_a_mug_on_the_nightstand() {
        let w = World::new_apartment();
        let c = (0..w.objects.len())
            .filter(|&i| w.objects.get(i).kind_tag() == ObjectKindTag::Mug).count();
        assert_eq!(c, 1);
    }

    #[test]
    fn new_apartment_has_a_plant_in_the_kitchen() {
        let w = World::new_apartment();
        let c = (0..w.objects.len())
            .filter(|&i| w.objects.get(i).kind_tag() == ObjectKindTag::Plant).count();
        assert_eq!(c, 1);
    }

    #[test]
    fn new_apartment_has_a_painting_in_the_bedroom() {
        let w = World::new_apartment();
        let c = (0..w.objects.len())
            .filter(|&i| w.objects.get(i).kind_tag() == ObjectKindTag::Painting).count();
        assert_eq!(c, 1);
    }

    #[test]
    fn new_apartment_has_a_diary_on_the_nightstand() {
        let w = World::new_apartment();
        let diary_positions: Vec<Vec2> = (0..w.objects.len())
            .filter(|&i| w.objects.get(i).kind_tag() == ObjectKindTag::Diary)
            .map(|i| w.objects.get(i).pos())
            .collect();
        assert_eq!(diary_positions.len(), 1);
        // Should be on the nightstand (x ~= 11.3), bedroom side (y < 8)
        let p = diary_positions[0];
        assert!((p.x - 11.3).abs() < 0.5, "diary x expected near 11.3, got {}", p.x);
        assert!(p.y < 8.0, "diary should be in bedroom (y < 8), got {}", p.y);
    }

    #[test]
    fn new_apartment_starts_with_full_player_needs() {
        let w = World::new_apartment();
        assert_eq!(w.body.needs.hunger, NEED_MAX);
        assert_eq!(w.body.needs.tiredness, NEED_MAX);
        assert_eq!(w.body.needs.hygiene, NEED_MAX);
        assert_eq!(w.body.needs.mood, NEED_MAX);
    }

    #[test]
    fn new_apartment_starts_at_seven_fourteen_am() {
        let w = World::new_apartment();
        assert_eq!(w.clock.hour(), 7);
    }

    #[test]
    fn zero_dt_tick_is_a_no_op() {
        let mut w = World::new_apartment();
        let before_hunger = w.body.needs.hunger;
        let before_pos = w.npcs[0].pos;
        w.tick(0.0);
        assert_eq!(w.body.needs.hunger, before_hunger);
        assert_eq!(w.npcs[0].pos, before_pos);
    }

    #[test]
    fn one_real_second_advances_clock() {
        let mut w = World::new_apartment();
        let before_hour = w.clock.hour();
        let before_sec = w.clock.second_of_day;
        w.tick(1.0);
        assert!(w.clock.second_of_day > before_sec || w.clock.hour() != before_hour);
    }

    #[test]
    fn ten_real_seconds_decays_player_needs() {
        let mut w = World::new_apartment();
        let before = w.body.needs;
        w.tick(10.0);
        assert!(w.body.needs.hunger < before.hunger);
        assert!(w.body.needs.tiredness < before.tiredness);
    }

    #[test]
    fn long_simulation_eventually_makes_player_hungry() {
        let mut w = World::new_apartment();
        for _ in 0..500 { w.tick(1.0); }
        for _ in 0..100 { w.tick(1.0); }
        assert!(w.body.needs.is_hungry());
    }

    #[test]
    fn npc_ai_is_live_after_world_tick() {
        let mut w = World::new_apartment();
        w.npcs[0].needs.hunger = 1_000;
        w.npcs[0].pos = Vec2::new(2.4, 12.5);
        let before = w.npcs[0].needs.hunger;
        w.tick(0.1);
        assert!(w.npcs[0].needs.hunger > before);
    }

    #[test]
    fn player_interact_fridge_restores_hunger_through_world() {
        let mut w = World::new_apartment();
        w.body.needs.hunger = 2_000;
        w.body.pos = Vec2::new(2.4, 12.5);
        w.apply_interact(Verb::UseObject, Target::Object(7));
        assert_eq!(w.body.needs.hunger, 5_000);
    }

    /// Walks the player straight ahead for as long as they get anywhere.
    fn walk_ahead(w: &mut World) {
        for _ in 0..1_000 {
            let before = w.body.pos;
            w.walk(0.03, 0.0, 1.0 / 60.0);
            if (w.body.pos - before).length() < 1e-4 { return; }
        }
        panic!("still walking at {:?}", w.body.pos);
    }

    #[test]
    fn the_front_door_can_be_walked_up_to_from_the_bedroom() {
        let mut w = World::new_apartment();
        w.body.pos = Vec2::new(10.5, 2.0);
        walk_ahead(&mut w);
        assert_eq!(w.resolve_target(0.58), Some(Target::Door), "at {:?}", w.body.pos);
    }

    #[test]
    fn the_front_door_stays_shut_with_nothing_behind_it() {
        let mut w = World::new_apartment();
        w.body.pos = Vec2::new(10.5, 14.0);
        w.apply_interact(Verb::UseDoor, Target::Door);
        assert!(w.out_in().is_none());
        assert_eq!(w.body.pos, Vec2::new(10.5, 14.0));
    }

    #[test]
    fn the_front_door_leads_out_and_back_in_again() {
        let mut w = World::new_apartment();
        w.outside = Some(crate::painted::tests::painted_yard());
        w.apply_interact(Verb::UseDoor, Target::Door);
        let stand = w.out_in().expect("outside").plan().door.stand;
        assert_eq!(w.body.pos, stand);
        assert_eq!(w.resolve_target(0.58), None, "the door is behind them");
        walk_ahead(&mut w);
        assert!((w.body.pos - stand).length() > 2.0, "there is room to walk");

        // Back the way they came, and in.
        w.body.turn(std::f32::consts::PI);
        walk_ahead(&mut w);
        assert_eq!(w.resolve_target(0.58), Some(Target::Door));
        w.apply_interact(Verb::UseDoor, Target::Door);
        assert!(w.out_in().is_none());
        assert!(!w.grid.is_solid_at(w.body.pos.x, w.body.pos.y));
        assert_eq!(w.resolve_target(0.58), None, "the door is behind them again");
        walk_ahead(&mut w);
        assert!(w.body.pos.y < 9.0, "and the kitchen ahead of them");
    }

    #[test]
    fn the_front_door_is_red_and_the_wall_beside_it_is_not() {
        use crate::render::{render_frame, Frame, HEIGHT, WIDTH};
        let mut w = World::new_apartment();
        (w.body.pos, w.body.angle) = (Vec2::new(10.5, 13.0), std::f32::consts::FRAC_PI_2);
        let mut frame = Frame::new();
        render_frame(&mut frame, &w.grid, &w.body, &w.npcs, &w.objects, &w.clock, 0.577, None, 0.0);
        let red = |x: usize| { let p = frame.pixels[HEIGHT / 2 * WIDTH + x]; (p >> 16 & 255) > 2 * (p >> 8 & 255) };
        assert!(red(WIDTH / 2 + 20) && !red(100) && !red(WIDTH - 100));
    }

    #[test]
    fn the_way_back_in_opens_from_near_by_only() {
        let mut w = World::new_apartment();
        w.outside = Some(crate::painted::tests::painted_yard());
        w.use_door();
        w.body.turn(std::f32::consts::PI);
        assert_eq!(w.resolve_target(0.58), Some(Target::Door));
        w.body.pos.y -= 1.5;
        assert_eq!(w.resolve_target(0.58), None, "it is still ahead, but too far off");
    }

    #[test]
    fn the_eye_goes_down_a_step_in_the_ground_a_little_at_a_time() {
        use crate::painted::tests::{pictures, yard};
        let mut plan = yard();
        // The far half of the yard lies lower.
        plan.grounds.push((Vec2::new(0.0, 0.0), Vec2::new(6.0, 3.0), -0.25));
        let mut w = World::new_apartment();
        w.outside = Some(Painted::new(plan, pictures()).unwrap());
        w.use_door();
        assert_eq!(w.ground(), 0.0);
        let mut heights = vec![];
        while w.body.pos.y > 1.5 {
            w.walk(0.03, 0.0, 1.0 / 60.0);
            heights.push(w.ground());
        }
        let steps = heights.iter().filter(|h| **h < 0.0 && **h > -0.25).count();
        assert!(steps >= 3, "down in {steps} steps");
        assert_eq!(heights.last(), Some(&-0.25));
        assert!(heights.windows(2).all(|h| h[1] <= h[0]), "and never up again on the way");
    }

    #[test]
    fn whoever_comes_out_of_the_door_stands_on_the_ground_that_is_there() {
        use crate::painted::tests::{pictures, yard};
        let mut plan = yard();
        // All of the yard lies a little lower than where its plan starts.
        plan.grounds.push((Vec2::new(0.0, 0.0), Vec2::new(6.0, 6.0), -0.25));
        let mut w = World::new_apartment();
        w.outside = Some(Painted::new(plan, pictures()).unwrap());
        w.use_door();
        assert_eq!(w.ground(), -0.25, "at once, and not a little at a time");
    }

    #[test]
    fn from_lower_ground_a_wall_is_seen_from_lower_down() {
        use crate::render::{render_painted, Frame, HEIGHT, WIDTH};
        let yard = crate::painted::tests::painted_yard();
        // Five metres from the green wall and looking at it: a metre of it
        // is this many dots.
        let body = PlayerBody::new(Vec2::new(3.5, 1.0), std::f32::consts::FRAC_PI_2);
        let metre = WIDTH as f32 * 0.5 / 0.577 / 5.0;
        let mut frame = Frame::new();
        let mut foot = |ground: f32| {
            render_painted(&mut frame, &yard, &body, ground, 0.577, None, 0.0);
            (0..HEIGHT).rfind(|&y| frame.pixels[y * WIDTH + 100] == 0x00c800).unwrap() as f32 + 1.0
        };
        let (level, lower) = (foot(0.0), foot(-0.25));
        assert!((level - (HEIGHT as f32 * 0.5 + crate::painted::EYE * metre)).abs() <= 1.0, "its foot at {level}");
        assert!((lower - (HEIGHT as f32 * 0.5 + (crate::painted::EYE - 0.25) * metre)).abs() <= 1.0, "and at {lower} from a quarter of a metre lower");
    }

    #[test]
    fn life_at_home_goes_on_while_the_player_is_out() {
        let mut w = World::new_apartment();
        w.outside = Some(crate::painted::tests::painted_yard());
        w.use_door();
        let (hour, hunger, theirs) = (w.clock.hour(), w.body.needs.hunger, w.npcs[0].needs.hunger);
        for _ in 0..1_200 { w.tick(0.1); }
        assert_ne!(w.clock.hour(), hour);
        assert!(w.body.needs.hunger < hunger);
        assert!(w.npcs[0].needs.hunger < theirs, "the roommate's life too");
    }

    #[test]
    fn long_run_of_idle_world_does_not_crash() {
        let mut w = World::new_apartment();
        for _ in 0..1_000 { w.tick(0.1); }
        let _ = w.body.needs.wellbeing();
        let _ = w.npcs[0].needs.wellbeing();
    }
}
