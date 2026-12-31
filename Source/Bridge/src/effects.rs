//! The effects of battles and the world: projectiles, attack effects, particles, smoke, sparks.

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};
use crate::value::fixed;
use crate::world::{Point, WorldObject};

/// A projectile (the base class: vtable +0x20 is projectile_setup; the exhaust and glow drawn behind a rocket are worked out from these).
#[game_struct]
pub struct Projectile {
    /// Where it is.
    #[at(0x2e0, inline)]
    position: Point,
    /// The angle (radians, only grows) the draw turns its model by.
    #[at(0x320)]
    spin: f32,
}

/// A rocket (class 0x509320, made by `rocket_create`, a projectile of its own kind): Jet Elmer's, the SmokeRider's and the
/// rocket launcher's. The Fang's poison (class 0x509eac) and the guided missile (class 0x50b1f8) have trails of the same class, but are none.
#[game_struct]
pub struct Rocket {
    /// Where it is: its tail.
    #[at(0x2e0, inline)]
    position: Point,
    /// Where it flies (a length of 1).
    #[at(0x2ec, inline)]
    direction: Point,
    /// Where it started.
    #[at(0x330, inline)]
    start: Point,
    /// How far from there it hits.
    #[at(0x340)]
    reach: f32,
    /// Its smoke trail (class 0x5094b0), an object of its own that outlives it.
    #[at(0x394)]
    trail: Option<WorldObject>,
}

/// The guided missile (class 0x50b1f8, a projectile of its own kind), which falls on its target.
#[game_struct]
pub struct GuidedMissile {
    /// Where it is.
    #[at(0x2e0, inline)]
    position: Point,
    /// Where it flies (a length of 1).
    #[at(0x2ec, inline)]
    direction: Point,
    /// Where it started.
    #[at(0x330, inline)]
    start: Point,
    /// How far from there it hits.
    #[at(0x340)]
    reach: f32,
    /// Its smoke trail (class 0x5094b0), an object of its own that outlives it.
    #[at(0x38c)]
    trail: Option<WorldObject>,
}

/// How large a rocket's flat exhaust is (a tuning variable, times the world scale and the rocket's own size): `rocket_draw` reads it at each drawing.
pub const ROCKET_EXHAUST_SIZE: Var<f32> = Var::at(0x006c_592c);

/// A particle system (vtable +0x24 is particles_update).
#[game_struct]
pub struct Particles {
    /// How many particles it has.
    #[at(0x2d0)]
    count: u32,
    /// Its particles (a block of `count`).
    #[at(0x2e0)]
    block: Option<ParticleBlock>,
}

/// A particle system's particles.
#[game_struct]
pub struct ParticleBlock {
    #[at(0x0, stride = 0x2c)]
    particle: [Particle],
}

/// One particle.
#[game_struct]
pub struct Particle {
    #[at(0x0, inline)]
    position: Point,
    #[at(0xc)]
    size: f32,
    /// Added to the position every tick (gravity is added to it).
    #[at(0x10, inline)]
    velocity: Point,
    /// Counts up while it shrinks; it goes when the count reaches PARTICLE_COUNTER_END.
    #[at(0x24)]
    shrink: i32,
    #[at(0x28)]
    dead: bool,
}

impl Particles {
    /// True for a ParticleHit (the blood of a hit, made by particle_hit_init; its vtable is 0x509b98).
    pub fn is_hit(self) -> bool {
        crate::machine::rd32(self.0.get()) == 0x0050_9b98
    }
}

/// Gravity: added to every particle's velocity each tick.
pub const GRAVITY: Point = Point(fixed(0x006d_2a98));
/// The particle counters' end: a landed particle goes when its timer reaches it, a shrinking one when its shrink counter does (40 ticks, shared by every particle system).
pub const PARTICLE_COUNTER_END: Var<i32> = Var::at(0x006d_2aec);
/// Where a landed particle starts to fade: its alpha falls from 1 at this count to 0 at PARTICLE_COUNTER_END (10).
pub const PARTICLE_FADE_FROM: Var<i32> = Var::at(0x006d_2ad4);

/// The sparks circling a character (vtable +0x24 is sparks_update).
#[game_struct]
pub struct Sparks {
    /// SPARK_COUNT of them.
    #[at(0x348, stride = 0x20)]
    spark: [Spark],
}

pub const SPARK_COUNT: u32 = 10;

/// One spark of `Sparks`.
#[game_struct]
pub struct Spark {
    /// Where round the character it is (radians, kept within one turn).
    #[at(0x0)]
    angle: f32,
    #[at(0x8)]
    height: f32,
}

/// A battle message such as a damage number (vtable +0x24 is message_update).
#[game_struct]
pub struct BattleMessage {
    /// Its stage (rising, flashing, fading): what `alpha` means.
    #[at(0x2f4)]
    stage: i32,
    /// Its height on screen, in whole pixels.
    #[at(0x300)]
    y: i32,
    /// Its alpha, but its colour while it flashes (by the stage).
    #[at(0x308)]
    alpha: f32,
}

/// A fading text (vtable +0x24 is fading_text_update).
#[game_struct]
pub struct FadingText {
    /// Its two alphas.
    #[at(0x30c)]
    alpha: f32,
    #[at(0x310)]
    second_alpha: f32,
}

/// The battle's burning ground (class 0x50aedc): one object for all of it, made by the first tile lit.
#[game_struct]
pub struct BurningGround {
    /// Its cells, BURNING_GROUND_SIDE a row as the battle's grid: 0 where nothing burns.
    #[at(0x2cc)]
    cell: [u8],
}

pub const BURNING_GROUND_SIDE: u32 = 32;
/// Not 0 while there is a burning ground: only one is made.
pub const BURNING_GROUND_MADE: Var<i32> = Var::at(0x006c_5a68);

impl BurningGround {
    /// Makes the burning ground and puts it in the location, unless there is one: as the hit that
    /// lights the first tile does (`grid_tile_ignite`).
    pub fn make() {
        if BURNING_GROUND_MADE.get() == 0
            && let Some(memory) = crate::crt::allocate(0x714)
        {
            crate::world::world_object_add(WorldObject(burning_ground_init(BurningGround(memory)).0));
        }
    }
}

/// A sprite that stands or drifts in the location (vtable +0x24 is sprite_particle_update).
#[game_struct]
pub struct SpriteEffect {
    #[at(0x2d0, inline)]
    position: Point,
}

/// The energy beam (vtable +0x24 is energy_beam_update).
#[game_struct]
pub struct EnergyBeam {
    /// Radians, kept within one turn.
    #[at(0x2e8)]
    angle: f32,
    #[at(0x2ec)]
    alpha: f32,
}

/// The particle stream from a character's hands (vtable +0x24 is hand_stream_update): the
/// heroes' flamethrower (`hand_stream_create`).
#[game_struct]
pub struct HandStream {
    /// Its particles (`count` of them, at most HAND_STREAM_MOST), the oldest first.
    #[at(0x2d0, stride = 0x1c)]
    particle: [StreamParticle],
    /// Who fires it.
    #[at(0x1680)]
    attacker: Option<WorldObject>,
    /// Where it comes from: `hand_stream_create`'s origin (the attacker's x and y and a height),
    /// or, with `from_attachments`, the attachment "t1" each tick.
    #[at(0x1698, inline)]
    origin: Point,
    #[at(0x16a4)]
    count: u32,
    /// Not 0: the stream runs from the attacker's attachment "t1" toward "t2"; 0: from `origin`
    /// toward "two_hands" (the flamethrower).
    #[at(0x16ac)]
    from_attachments: u32,
    /// An object the tick puts at the stream's mouth (its +0x20, `StreamMouth`), where the next
    /// particle starts.
    #[at(0x16b4)]
    mouth: Option<StreamMouth>,
}

/// One particle of a hand stream or spray.
#[game_struct]
pub struct StreamParticle {
    #[at(0x0, inline)]
    position: Point,
    /// Added to the position every tick.
    #[at(0xc, inline)]
    velocity: Point,
    /// The ticks it has left (HAND_STREAM_LIFE at first): at 0 it stands still and is not drawn.
    #[at(0x18)]
    left: i32,
}

/// How many ticks a hand stream's particle flies (the tuning variable attack_flame_life, 16).
pub const HAND_STREAM_LIFE: Var<i32> = Var::at(0x006c_553c);

/// The object a hand stream keeps at its mouth.
#[game_struct]
pub struct StreamMouth {
    #[at(0x20, inline)]
    point: Point,
}

pub const HAND_STREAM_MOST: u32 = 180;

/// The flame the Reverend Insect breathes (attack kind 0x1e; vtable +0x24 is hand_spray_update): a hand stream but shorter.
#[game_struct]
pub struct HandSpray {
    /// Its particles (`count` of them, at most HAND_SPRAY_MOST).
    #[at(0x2cc, stride = 0x1c)]
    particle: [StreamParticle],
    #[at(0xaa4)]
    count: u32,
    /// As a hand stream's.
    #[at(0xab0)]
    mouth: Option<StreamMouth>,
}

pub const HAND_SPRAY_MOST: u32 = 70;
/// How many ticks its particles fly.
pub const HAND_SPRAY_LIFE: Var<i32> = Var::at(0x006c_541c);

/// The shape spinning on a tile (an enemy's attack; vtable +0x24 is spinning_tile_update).
#[game_struct]
pub struct SpinningTile {
    /// Radians, kept within one turn.
    #[at(0x2fc)]
    angle: f32,
}

/// The Decoy's rings (class 0x50b464, sprite "disturb"; disturb_create makes it on the Decoy's
/// tile): each tick whose count is a multiple of 32 starts a ring in a free slot, which grows and
/// fades until it ends; the effect itself never ends (nothing but leaving the location removes
/// it, and the game's Decoy stands to the battle's end).
#[game_struct]
pub struct Disturb {
    /// The deleted mark of every object (`WorldObject::deleted`): the location tick removes it.
    #[at(0x60)]
    deleted: u32,
    /// The tile's centre.
    #[at(0x2d0, inline)]
    point: Point,
    #[at(0x2dc, stride = 0xc)]
    ring: [DisturbRing],
    /// Ticks since it started.
    #[at(0x318)]
    ticks: u32,
}

/// One of the Incubus's mines (class 0x50adf8, "KulaExpl"; its attack, kind 0x2a, throws one at
/// its target square): a glowing ball that floats over the square and explodes there at the
/// start of a later enemies' turn, hitting the square's hit area with the Incubus's weapon.
#[game_struct]
pub struct IncubusMine {
    /// The deleted mark of every object (`WorldObject::deleted`): set when it has exploded.
    #[at(0x60)]
    deleted: u32,
    /// The square it was thrown at (x).
    #[at(0x38c)]
    square_x: i32,
    /// The square it was thrown at (y).
    #[at(0x390)]
    square_y: i32,
    /// The enemies' turn starts left before it explodes: 0 while it flies, 3 when it lands
    /// (attack_ball_exp + 3), counted down at each enemies' turn's start (vtable +0xc0) and
    /// explodes at the one where it reads 1, so two turns after the one it was thrown in.
    #[at(0x3b8)]
    turns_left: i32,
    /// Set by `enemy_turn_update` when it has called the mine's explode method this turn
    /// (cleared at the turn's start).
    #[at(0x3f8)]
    done: u32,
}

impl IncubusMine {
    /// Whether it explodes when `enemy_turn_update` comes to it this turn.
    pub fn due(self) -> bool {
        self.deleted().get() == 0 && self.done().get() == 0 && self.turns_left().get() == 1
    }
}

impl WorldObject {
    /// The object as an Incubus mine, by its vtable's tick update (+0x24).
    pub fn as_incubus_mine(self) -> Option<IncubusMine> {
        self.has_entry(0x24, incubus_mine_update::FUNCTION).then(|| IncubusMine(self.0))
    }
}

/// A Time Bomb a hero has placed (class 0x50e3c8, "TimeBomb%d" from `ft_time_bomb.ss`, kind 0x1c): built
/// on the fighters' base and standing on the grid as a unit. The large bomb a battle's script puts
/// down (0x50e4b4, `PutLargeTimeBomb`, a count of 6, kills everyone) is not one
/// (`WorldObject::is_large_time_bomb`).
#[game_struct]
pub struct TimeBomb {
    /// The deleted mark of every object (`WorldObject::deleted`): set when it has exploded.
    #[at(0x60)]
    deleted: u32,
    /// The enemies' turn starts left before it explodes (drawn over it): 2 when placed.
    /// `time_bomb_explode` takes one off and explodes at 0.
    #[at(0x24af4)]
    turns_left: i32,
}

impl WorldObject {
    /// The object as a hero's Time Bomb, by its vtable's explode method (+0xe8).
    pub fn as_time_bomb(self) -> Option<TimeBomb> {
        self.has_entry(0xe8, time_bomb_explode::FUNCTION).then(|| TimeBomb(self.0))
    }
    /// The large time bomb of a battle's script (`03__museum_redcard`).
    pub fn is_large_time_bomb(self) -> bool {
        self.has_entry(0xe8, large_time_bomb_explode::FUNCTION)
    }
}

/// The rings a Disturb has room for.
pub const DISTURB_RINGS: u32 = 5;

/// One of a Disturb's rings.
#[game_struct]
pub struct DisturbRing {
    /// It is growing (cleared when its size passes the end).
    #[at(0x0)]
    active: bool,
    #[at(0x4)]
    size: f32,
    #[at(0x8)]
    alpha: f32,
}

impl WorldObject {
    /// The object as the Decoy's rings, by its vtable's tick update (+0x24).
    pub fn as_disturb(self) -> Option<Disturb> {
        self.has_entry(0x24, disturb_update::FUNCTION).then(|| Disturb(self.0))
    }
    /// The object as a ParticleHit (the blood of a hit), by its class.
    pub fn as_particle_hit(self) -> Option<Particles> {
        let particles = Particles(self.0);
        particles.is_hit().then_some(particles)
    }
    /// The object as a rocket, by its vtable's tick update.
    pub fn as_rocket(self) -> Option<Rocket> {
        self.has_entry(0x24, rocket_update::FUNCTION).then(|| Rocket(self.0))
    }
    /// The object as the guided missile, by its vtable's tick update.
    pub fn as_guided_missile(self) -> Option<GuidedMissile> {
        self.has_entry(0x24, guided_missile_update::FUNCTION).then(|| GuidedMissile(self.0))
    }
    /// Whether it is the smoke trail of a rocket, a missile or the Fang's poison, by its vtable's tick update.
    pub fn is_smoke_trail(self) -> bool {
        self.has_entry(0x24, smoke_trail_update::FUNCTION)
    }
}

/// The effects whose draw works out where to draw from fields of their own (so the draw
/// functions' hooks cannot see them move), by class.
#[derive(Clone, Copy)]
pub enum Effect {
    Projectile(Projectile),
    Particles(Particles),
    Sparks(Sparks),
    Message(BattleMessage),
    FadingText(FadingText),
    EnergyBeam(EnergyBeam),
    HandStream(HandStream),
    HandSpray(HandSpray),
    SpinningTile(SpinningTile),
}

impl WorldObject {
    /// The object as one of the `Effect` classes, by its vtable's tick update (+0x24) or, for
    /// the projectiles' base class, its setup (+0x20).
    pub fn as_effect(self) -> Option<Effect> {
        let a = self.0;
        let update = |f: crate::Function| self.has_entry(0x24, f);
        Some(if self.has_entry(0x20, projectile_setup::FUNCTION) {
            Effect::Projectile(Projectile(a))
        } else if update(particles_update::FUNCTION) {
            Effect::Particles(Particles(a))
        } else if update(sparks_update::FUNCTION) {
            Effect::Sparks(Sparks(a))
        } else if update(crate::battle::message_update::FUNCTION) {
            Effect::Message(BattleMessage(a))
        } else if update(fading_text_update::FUNCTION) {
            Effect::FadingText(FadingText(a))
        } else if update(energy_beam_update::FUNCTION) {
            Effect::EnergyBeam(EnergyBeam(a))
        } else if update(hand_stream_update::FUNCTION) {
            Effect::HandStream(HandStream(a))
        } else if update(hand_spray_update::FUNCTION) {
            Effect::HandSpray(HandSpray(a))
        } else if update(spinning_tile_update::FUNCTION) {
            Effect::SpinningTile(SpinningTile(a))
        } else {
            return None;
        })
    }
}

/// Tick of the sparks circling a character (class 0x5087a0, +0x24): 10 sparks of 0x20 bytes at +0x348, angle += speed (within one turn), height += rising speed.
#[game_function(0x0042_5f10, untyped, guess)]
pub fn sparks_update();

/// Late draw of class 0x5087a0 (+0x54): a model at +0x330 and the 10 sparks as sprites at points computed from their angle and height.
#[game_function(0x0042_60a0, untyped, guess)]
pub fn sparks_draw();

/// Starts a battle attack's effect by its kind (switch on the first word; the heroes' weapons and the enemies' attacks alike: 0x19 the flamethrower, 0x1a the Ion Rifle, 0x1c the energy thrower, 0x23 the Guard's eye lasers; 0x1e the Reverend Insect's flame; 0x31 an enemy effect named below; nothing in the game starts 0x1d and 0x2b, two more hand streams); passed as a callback by the attack code (0x4876f6-0x48d5f8). Most kinds start their effect at the attacker's x, y and z plus a fixed height, the tuning variable attack_*_start_level times the world scale 0x51e24c. Cdecl, (the attacker's object, the effect's block); an effect of several parts queues itself again with the next part's kind; hooked (render/mist.rs: every attack moves the ground mist when its effect starts).
#[game_function(0x0048_63c0, cdecl, guess, hook = replace)]
pub fn attack_effect_start(attacker: Option<WorldObject>, effect: Option<AttackEffect>);

/// The effects (`AttackEffect::kind`) that are a flame swung across the squares it hits: the heroes' flamethrower (`HandStream`) and the Reverend Insect's breath (`HandSpray`).
pub const FLAME_EFFECTS: [u32; 2] = [0x19, 0x1e];

/// The effects that only leave something to go off turns later, by a `weapon_hit` of its own: the hero lays a time bomb, the Incubus throws a mine (`incubus_mine_create`).
pub const DELAYED_EFFECTS: [u32; 2] = [0x25, 0x2a];

/// What `attack_effect_start` is given (the block `attack_queue_steps` makes for the attacker's `ACTION_CALL`): the effect's kind, the attacker's and the target's tiles, and the weapon.
#[game_struct]
pub struct AttackEffect {
    /// Which effect (`attack_effect_start`'s switch), not the weapon's class.
    #[at(0x0)]
    kind: u32,
    #[at(0x4)]
    from_x: i32,
    #[at(0x8)]
    from_y: i32,
    #[at(0xc)]
    to_x: i32,
    #[at(0x10)]
    to_y: i32,
    #[at(0x14)]
    weapon: Option<crate::items::Item>,
}

/// Sprays a hit character's blood: a ParticleHit (particle_hit_init) at the wound, along the line from the attacker, with blood_particle_count, _size, blood_vspeed, blood_speed (and deltas), the same for every character. Its arguments are fighter_take_hit's; nothing for a character that does not bleed.
#[game_function(0x0049_1510, thiscall, guess, hook = replace)]
pub fn character_hit_blood(this: crate::characters::Character, damage: i32, weapon: Option<crate::items::Item>, attacker: Option<crate::characters::Character>);

/// +0x20 of every projectile class (thrown and fired weapons, 13 classes; a thunk to f_004310e0): effects.rs names projectiles by it.
#[game_function(0x0049_b6e0, untyped, guess)]
pub fn projectile_setup();

/// Tick of a straight projectile (+0x24): x, y, z at +0x2e0 += direction x speed, spin +0x320 += +0x344, hit when past the target distance.
#[game_function(0x0049_b6f0, untyped, guess)]
pub fn projectile_update();

/// 3D draw of a projectile (+0x50): its model at +0x2e0, turned by the spin +0x320 (model_transform_matrix).
#[game_function(0x0049_b980, untyped, guess)]
pub fn projectile_draw_model();

/// Late draw of a projectile (+0x54): its sprite at +0x2e0 (sprite_draw_world).
#[game_function(0x0049_bab0, untyped, guess)]
pub fn projectile_draw_sprite();

/// Late draw of a rocket (+0x54 of class 0x509320): the projectile's sprite (it has none), the model at +0x2e0 with angles +0x2f8, its exhaust behind it (a flat animated flame, placed a little back from +0x2e0 along the direction +0x2ec, ROCKET_EXHAUST_SIZE large); hooked (render/rocket_trail.rs).
#[game_function(0x0049_c3f0, fastcall, sure, hook = replace)]
pub fn rocket_draw(this: Rocket);

/// Tick of a rocket (+0x24 of class 0x509320): projectile_update, then smoke_trail_add a little behind it; tells its trail when it is gone.
#[game_function(0x0049_c620, untyped, sure)]
pub fn rocket_update();

/// Tick of a thrown projectile (+0x24: grenades, Molotov, napalm): x, y, z at +0x2e0 on an arc from the start +0x330 by the time +0x390, spin +0x320.
#[game_function(0x0049_ca40, untyped, guess)]
pub fn projectile_update_arc();

/// Cdecl: makes a rocket (class 0x509320, constructor f_0049bfb0) with its smoke trail and light; called by `attack_effect_start` for Jet Elmer's (kind 0x10), the SmokeRider's (0x13, 0x14) and the rocket launcher's (0x17), and once by a script.
#[game_function(0x0049_d8d0, untyped, guess)]
pub fn rocket_create();

/// Tick of a hand stream (`HandStream`, class 0x50a870; attack kind 0x19 the flamethrower; 0x1d and 0x2b are never started): up to 180 particles of 0x1c bytes move by their velocity; every few ticks a new one starts ahead of the origin, at its height, along the line from the origin toward the attacker's "two_hands" (height left out) turned by the stream's angle, its reach scaled by the world scale; the mouth object follows that point. Hooked (gun_height.rs: a hero's new particles moved to the muzzle).
#[game_function(0x0049_fdc0, thiscall, guess, hook = replace)]
pub fn hand_stream_update(this: HandStream);

/// Late draw of the hand stream: each particle projected and drawn as a screen sprite (draw_sprite), a random picture of "flame2" up to 5 units beside its place (three rand calls each); hooked (render/flame_jet.rs).
#[game_function(0x004a_0270, fastcall, sure, hook = replace)]
pub fn hand_stream_draw(this: HandStream);

/// Cdecl (origin, two words, a tile, attacker, target, angle, speed, two words): makes a hand stream (`HandStream`, class 0x50a870) and runs its first tick. `origin` is the attacker's x and y and a height (the flamethrower, kind 0x19: z plus attack_flameth_start_level 360 times 0.15; kind 0x1d another tuning variable's; kind 0x2b z itself); the stream keeps it, and each tick points from it toward the attacker's "two_hands" with the height left out, its particles starting along that line at the origin's height.
#[game_function(0x004a_06f0, cdecl, guess)]
pub fn hand_stream_create(origin: Point, a: u32, b: u32, attacker: Option<WorldObject>, target: u32, angle: f32, speed: f32, c: u32, d: u32);

/// hand_stream_update for class 0x50a938 (attack kind 0x1e): up to 70 particles at +0x2cc, count +0xaa4.
#[game_function(0x004a_0bf0, untyped, guess)]
pub fn hand_spray_update();

/// Late draw of the hand spray, as hand_stream_draw; hooked (render/flame_jet.rs).
#[game_function(0x004a_0fb0, fastcall, sure, hook = replace)]
pub fn hand_spray_draw(this: HandSpray);

/// Constructor of the Ion Rifle's beam (class 0x50a9fc): the origin at +0x2e4, the attacker +0x2cc, its life +0x2f0 (attack_ion_life ticks), the "ion" texture +0x2f4.
#[game_function(0x004a_1600, untyped, guess)]
pub fn ion_beam_init();

/// Tick of the Ion Rifle's beam: counts its life down (gone below 0); the hit (the target's +0xf0) comes when 5 ticks are left.
#[game_function(0x004a_1840, untyped, guess)]
pub fn ion_beam_update();

/// Late draw of the Ion Rifle's beam: 2 × 25 textured quads along a line through the attacker's "two_hands" (character_attachment_frame), its direction from the attachment turned by a fixed angle with the height left out, at the height of the origin's z (+0x2ec), not the hands': the beam runs level at that height, from behind the shooter (attack_ion_vs) far past the target (attack_ion_vk).
#[game_function(0x004a_18d0, untyped, guess)]
pub fn ion_beam_draw();

/// Cdecl (origin, two words, a tile, attacker, target): makes the Ion Rifle's beam (attack kind 0x1a; class 0x50a9fc, `ion_beam_init`) and runs its first tick. `origin` is the attacker's x, y and z plus attack_ion_start_level 465 times 0.15; the beam keeps only its height. Hooked (gun_height.rs).
#[game_function(0x004a_2680, cdecl, guess, hook = replace)]
pub fn ion_beam_create(origin: Point, a: u32, b: u32, attacker: Option<WorldObject>, target: u32);

/// Tick of an enemy attack's beam (class 0x50aad8, attack kind 0x1c): adds one randomly jittered point a tick (+0x314, 12 bytes each, count +0x7c4, up to 100) from the attacker's hands.
#[game_function(0x004a_2d00, untyped, guess)]
pub fn growing_beam_update();

/// Late draw of the growing beam: its length is the point count times a step.
#[game_function(0x004a_3000, untyped, guess)]
pub fn growing_beam_draw();

/// Late draw of the Medusa's electric current (its vtable's +0x54): textured strips of bolts between her model's attachments "current1" to "current4"; hooked (render/lights.rs).
#[game_function(0x004a_3c30, fastcall, guess, hook = replace)]
pub fn electric_current_draw(this: WorldObject);

/// Cdecl: makes the Medusa's electric current (`electric_current_draw`) for an attack (kind 0x1f of `attack_effect_start`) or for the scriptlet command VOLTAGE.
#[game_function(0x004a_44e0, untyped, guess)]
pub fn electric_current_create();

/// 3D draw of a thrown brain (+0x50).
#[game_function(0x004a_48e0, untyped, sure)]
pub fn brain_draw();

/// Tick of a thrown brain (+0x24): its place += its way, its turn grows; past the target's distance it hits (+0xc4).
#[game_function(0x004a_49d0, untyped, sure)]
pub fn brain_update();

/// A thrown brain hits (+0xc4): `explosion_create` and a grenade's sound where it is, then its weapon's hit.
#[game_function(0x004a_4b20, untyped, sure)]
pub fn brain_hit();

/// Cdecl (from point, tile, target tile, target point): makes a thrown brain (attack kind 0x20; class 0x50ac68, a projectile with the model "brain", constructor f_004a4650) and runs its first tick.
#[game_function(0x004a_4b50, untyped, sure)]
pub fn brain_create();

/// Late draw of an eye laser: a textured strip from the target point (+0x2f0) to the attacker's attachment named at +0x304 (character_attachment_point, every drawing), attack_laser_scale wide.
#[game_function(0x004a_4f80, untyped, guess)]
pub fn eye_laser_draw();

/// Cdecl (attacker's x, y, z, two words, a tile, target point, attacker, target, attachment name): makes one of the Guard's eye lasers (attack kind 0x23 makes two, "oko1" and "oko2"; class 0x50ad30) and runs its first tick.
#[game_function(0x004a_5580, untyped, guess)]
pub fn eye_laser_create();

/// Tick of an Incubus mine (`IncubusMine`, vtable +0x24): it flies from the Incubus's hand to its target square, then floats there; on landing its `turns_left` is set to the tuning variable attack_ball_exp + 3 (at least 2).
#[game_function(0x004a_5c80, fastcall, sure)]
pub fn incubus_mine_update(mine: IncubusMine);

/// Fastcall (mine), vtable +0xc4: when its `turns_left` is 1, the mine explodes: the Incubus's weapon hits its target square (`weapon_hit`, apply 1), the explosion effect and kula_explo.wav at its point, and it is marked deleted; else nothing. Called by `enemy_turn_update` for each mine at the enemies' turn's start.
#[game_function(0x004a_61d0, fastcall, sure)]
pub fn incubus_mine_explode(mine: IncubusMine);

/// Fastcall (mine), vtable +0xc0: counts its `turns_left` down by one while above 1; called for every object at the enemies' turn's start (not the battle's first).
#[game_function(0x004a_6260, fastcall, sure)]
pub fn incubus_mine_count_down(mine: IncubusMine);

/// Cdecl (from point, tile, target point, target tile, attacker, weapon, 0): makes an Incubus mine (attack kind 0x2a, the Incubus's attack) and puts it in the location (`world_object_add`).
#[game_function(0x004a_63d0, untyped, sure)]
pub fn incubus_mine_create();

/// Constructor of the burning ground (its memory, 0x714 bytes): no cell burns yet, its sprite "flame", BURNING_GROUND_MADE set; who lights the first tile makes it.
#[game_function(0x004a_66a0, fastcall, sure)]
pub fn burning_ground_init(ground: BurningGround) -> BurningGround;

/// Tick (vtable +0x30) of the burning ground: a cell for each tile of the battle's grid that burns (its byte +5, the rounds left), a random 1 to 31 as it catches; with none left (and past its third tick) the object goes.
#[game_function(0x004a_6970, untyped, sure)]
pub fn burning_ground_update();

/// Late draw of the burning ground: a "flame" sprite on each of its cells, moved and its frame chosen by the cell's number and the tick count (tick-locked); hooked (render/ground_fire.rs).
#[game_function(0x004a_6a70, fastcall, sure, hook = replace)]
pub fn burning_ground_draw(ground: BurningGround);

/// Tick of the energy beam (class 0x50b06c): angle +0x2e8 += step within one turn, alpha +0x2ec += +0x2f0.
#[game_function(0x004a_7260, untyped, guess)]
pub fn energy_beam_update();

/// Late draw of the energy beam: model at +0x2fc turned by the angle +0x2e8, alpha +0x2ec.
#[game_function(0x004a_7350, untyped, guess)]
pub fn energy_beam_draw();

/// Late draw of the lightning strike (class 0x50b134): bolts from fixed points, texture frame by the tick count.
#[game_function(0x004a_7ac0, untyped, guess)]
pub fn lightning_draw();

/// Tick of the guided missile (+0x24 of class 0x50b1f8): x, y, z at +0x2e0 += direction x speed, hit when past the target distance; smoke_trail_add a little behind it, and tells its trail when it is gone.
#[game_function(0x004a_8990, untyped, sure)]
pub fn guided_missile_update();

/// Tick of an enemy attack's effect on a map tile (class 0x50b388, attack kind 0x31): angle +0x2fc += 0.05 within one turn.
#[game_function(0x004a_9820, untyped, guess)]
pub fn spinning_tile_update();

/// Late draw of it: a shape turned by +0x2fc on the tile at +0x2e0, +0x2e4.
#[game_function(0x004a_9b90, untyped, guess)]
pub fn spinning_tile_draw();

/// Fastcall (rings): tick of the Decoy's rings (`Disturb`): a new ring when the tick count is a multiple of 32 and a slot is free, each ring's size grows and its alpha falls until the size passes the end; hooked (enemy_ai.rs: the rings of a Decoy that has had its turn die out).
#[game_function(0x004a_a730, fastcall, sure, hook = replace)]
pub fn disturb_update(rings: Disturb);

/// (x, y) a tile -> the Decoy's rings (`Disturb`) at its centre, added to the location; the Decoy's throw calls it through f_0048d820 (the tile packed in a word), a callback of the attack code.
#[game_function(0x004a_a970, untyped, guess)]
pub fn disturb_create();

/// Thiscall on a time bomb, the large one too (vtable +0xcc, where a fighter has `fighter_hit`), (damage, weapon, attacker, apply): nothing, returns 0: hits don't hurt it; hooked (time_bombs.rs: damage sets a hero's bomb off).
#[game_function(0x004b_dcf0, thiscall, sure, hook = replace)]
pub fn time_bomb_hit(this: crate::battle::Unit, damage: i32, weapon: Option<crate::items::Item>, attacker: Option<crate::battle::Unit>, apply: u32) -> u32;

/// Fastcall (bomb), vtable +0xe8: takes one off `turns_left`; at 0, while a battle runs, a weapon made from `wp_timebomb_explode.s` hits its square with the bomb as the attacker, then the explosion's effect and sound, and it is off the grid and marked deleted. Called by `enemy_turn_update` for each bomb at the enemies' turn's start.
#[game_function(0x004b_dd30, fastcall, sure)]
pub fn time_bomb_explode(bomb: TimeBomb);

/// Fastcall (bomb), vtable +0xe8 of the large time bomb: takes one off its count; at 0, while a battle runs, every fighter dies.
#[game_function(0x004b_dfd0, untyped, sure)]
pub fn large_time_bomb_explode();

/// Draws a flat textured disc on the ground (cdecl: a point's three floats, three more floats, the size, the texture, 0): its model (loaded at the first call) with that texture, placed and scaled, in the colour set before the call. `walk_target_draw` and `dialogue_box_draw` draw their rings with it. Hooked (speaker_ring.rs).
#[game_function(0x004c_7c30, cdecl, guess, hook = replace)]
pub fn ground_disc_draw(point: u32, turn: u32, size: f32, texture: i32, flag: u32);

/// 3D draw (+0x50) of class 0x509884: the ring (disturb.3df) the walk mode's ground click puts
/// where the party is sent (made by f_004c8560 with the "setway" sound); hooked (bare_screen.rs).
#[game_function(0x004c_8120, thiscall, guess, hook = replace)]
pub fn walk_target_draw(this: u32);

/// Constructor of a sprite effect (class 0x508f4c): `name`'s sprite set at `point`, its size, how many of its frames go by in a tick, its colour; where a Molotov breaks (f_0049d7d0) one of "molotov" is made, 18 frames at 0.5; hooked (render/fire_burst.rs, render/blast_fire.rs, render/embers.rs).
#[game_function(0x004c_b600, thiscall, sure, hook = replace)]
pub fn sprite_effect_init(this: SpriteEffect, point: Point, name: GameStr, size: f32, speed: f32, red: f32, green: f32, blue: f32) -> u32;

/// Tick of a sprite particle (smoke and other sprites: BitmapEffect 0x508f4c, P2PBitmapEffect 0x5090d4): x, y, z +0x2d0 += velocity +0x2dc, frame from +0x2f8, alpha +0x304 fades, size +0x2f0 grows.
#[game_function(0x004c_b800, untyped, guess)]
pub fn sprite_particle_update();

/// Late draw of a sprite particle: sprite_draw_world at +0x2d0 with frame +0x300, size +0x2f0 x +0x2ec, alpha +0x304; hooked (render/fire_burst.rs, render/blast_fire.rs, render/embers.rs).
#[game_function(0x004c_b8b0, fastcall, sure, hook = replace)]
pub fn sprite_particle_draw(this: SpriteEffect);

/// Tick of class 0x509010: alpha +0x304 fades in then out, size +0x2ec = +0x320 x alpha.
#[game_function(0x004c_b9d0, untyped, guess)]
pub fn sprite_particle_pulse_update();

/// Tick of class 0x509198: a state machine fading two alphas (+0x30c, +0x310) in and out.
#[game_function(0x004c_c040, untyped, guess)]
pub fn fading_text_update();

/// Constructor of a particle system (this, count, sprite name): count zeroed particles of 0x2c bytes at +0x2e0 (count +0x2d0), the sprite +0x2dc, counter steps +0x2d4, +0x2d8 = 1.
#[game_function(0x004c_c4d0, untyped, guess)]
pub fn particles_init();

/// Tick of a particle system (classes 0x509ad4, 0x509b98, 0x50f3e0): +0x2d0 particles of 0x2c bytes at +0x2e0, x, y, z += velocity, size x shrink factor.
#[game_function(0x004c_c8b0, thiscall, guess)]
pub fn particles_update(this: Particles) -> u32;

/// Late draw of classes 0x509ad4, 0x50f3e0: each live particle as a sprite at its own x, y, z.
#[game_function(0x004c_ca30, untyped, guess)]
pub fn particles_draw_flat();

/// Constructor of a ParticleHit (class 0x509b98, the blood of a hit; 12 args: wound, direction point, count, size, spread, vspeed, delta, speed, delta, sprite, 2 counters): each particle at the wound, a random angle in the fan, one random speed.
#[game_function(0x004c_cbe0, thiscall, guess, hook = replace)]
pub fn particle_hit_init(
    this: Particles,
    wound: Point,
    toward: Point,
    count: i32,
    size: f32,
    spread: f32,
    vspeed: f32,
    vspeed_delta: f32,
    speed: f32,
    speed_delta: f32,
    sprite: u32,
    first_counter: u32,
    second_counter: u32,
) -> u32;

/// Late draw of class 0x509b98: each live particle as a sprite at the origin +0x2e4 plus its x, y, z scaled (computed on the stack).
#[game_function(0x004c_ce20, thiscall, guess, hook = replace)]
pub fn particles_draw(this: Particles) -> u32;

/// The rand calls of hand_stream_draw and hand_spray_draw (three a particle, each frame it is
/// drawn): cosmetic.
pub const STREAM_DRAW_RAND: [crate::Caller; 6] = [
    crate::Caller(0x004a_02eb),
    crate::Caller(0x004a_02fd),
    crate::Caller(0x004a_0322),
    crate::Caller(0x004a_102b),
    crate::Caller(0x004a_103d),
    crate::Caller(0x004a_1062),
];

/// Tick of a smoke trail (class 0x5094b0, behind rockets, the guided missile and the Fang's poison): adds a puff, jitters the 32 puffs of a ring at +0x320 (16 bytes each) by random steps (three rand calls a puff, `SMOKE_TRAIL_RAND`).
#[game_function(0x004c_d2b0, untyped, guess)]
pub fn smoke_trail_update();

/// smoke_trail_update's rand calls (x, y, z of a puff's step): cosmetic, and the trail outlives
/// its rocket, into whatever comes next.
pub const SMOKE_TRAIL_RAND: [crate::Caller; 3] = [crate::Caller(0x004c_d333), crate::Caller(0x004c_d352), crate::Caller(0x004c_d371)];

/// Adds a puff at a point to a smoke trail's ring (called by the rocket's tick with its exhaust point).
#[game_function(0x004c_d3d0, untyped, guess)]
pub fn smoke_trail_add();

/// Late draw of a smoke trail: each puff of the ring with sprite_draw_world, size and alpha falling along the trail; hooked (blood.rs: under the volumetric fires).
#[game_function(0x004c_d4a0, fastcall, sure, hook = replace)]
pub fn smoke_trail_draw(trail: WorldObject);

/// Cdecl (point): an explosion's sprite effect ("explosion1") at the point, a little over it with Direct3D.
#[game_function(0x004d_0610, untyped, sure)]
pub fn explosion_create();
