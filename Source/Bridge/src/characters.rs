//! Characters (heroes, enemies, obstacles): making and drawing them.

use bridge_macros::{game_function, game_struct};
use crate::canvas::MenuFont;
use crate::value::fixed;
use crate::{GameStr, Var};
use crate::world::WorldObject;

/// A character (hero, enemy, obstacle, animated scenery): a world object drawn by `character_draw`.
#[game_struct]
pub struct Character {
    /// Its screen rectangle's left edge (`character_screen_rect` works it out on each tick).
    #[at(0x64)]
    screen_left: i32,
    /// Its screen rectangle's top edge.
    #[at(0x68)]
    screen_top: i32,
    /// Its screen rectangle's right edge.
    #[at(0x6c)]
    screen_right: i32,
    /// Its screen rectangle's bottom edge.
    #[at(0x70)]
    screen_bottom: i32,
    /// Its four attached models (`character_play_animation` gives them the body's animation by
    /// name, `character_update` ticks them with the body).
    #[at(0x2e64, stride = 0x44)]
    attachment: [Attachment],
    /// The index in its action queue where the next queued step goes.
    #[at(0x30c8)]
    queue_write: u32,
    /// The index in its action queue of the step after the current one (`character_update`
    /// runs the steps in order, see `action`).
    #[at(0x30cc)]
    queue_read: u32,
    /// How many models hang on its attachments (`hung`).
    #[at(0x30d0)]
    hung_count: u32,
    /// The kind of its usual walk (`usual_walk`), below 0 for one played backwards.
    #[at(0x30d8)]
    walk_kind: i32,
    /// Non-zero while it plays its walking animation (`character_play_walk` sets it, any other
    /// animation started clears it).
    #[at(0x30dc)]
    walk_playing: u8,
    /// Non-zero while an `ACTION_PLAY` animation plays, or the idle one the queued step 0xf picks
    /// after a walk or an attack: `character_pick_animation` leaves it alone. Cleared as an
    /// animation ends, not as another one starts.
    #[at(0x30de)]
    action_playing: u8,
    /// Its walk's speed (world units a tick, but for a scale that is 1), set as its walking
    /// animation starts.
    #[at(0x30e0)]
    walk_speed: f32,
    /// Non-zero: `character_pick_animation` chooses nothing.
    #[at(0x30ec)]
    no_picking: u8,
    /// The idle animation a scriptlet gave it (IDLE_ANIMATION; its name's first letter, 0 for
    /// none), which `character_pick_animation` plays instead of its set's.
    #[at(0x30ed)]
    script_idle: u8,
    /// Non-zero while a cutscene hides it ("away"), and for good once it has died
    /// (`character_die`).
    #[at(0x3114)]
    away: u32,
    /// Non-zero once its death's fade-out has started (`ACTION_START_FADE`): `character_update`
    /// then takes the tuning variable fighter_fade_speed from `opacity` each tick, and at 0 sets
    /// the object's +0x60, which takes it out of the location.
    #[at(0x3118)]
    fading: u32,
    /// How opaque its body is drawn, 0-255 (`character_draw` draws it only at 255, the late
    /// pass translucent between): 255 normally, counted down by the death's fade-out, and 0
    /// while the Invisible (kind 0x78) is unseen: placing it sets 0, and `character_play_animation`
    /// fades it in (255, draw state 6) for its hit, death and walk animations and out (0 at the
    /// fade's end) for any other but its idle and attack.
    #[at(0x311c)]
    opacity: i32,
    /// Its drawing state (`character_draw`): 0 plain, `DRAW_ELECTRIFIED`, `DRAW_HOLDING`,
    /// `DRAW_RELEASING`, 6 fading by +0x3260; set by its queued actions.
    #[at(0x3120)]
    draw_state: u32,
    /// In `DRAW_HOLDING` and `DRAW_RELEASING`: the attachment of its model that holds `held`
    /// (-1 when none; the Cutter Pill's lift).
    #[at(0x3128)]
    hold_attachment: i32,
    /// How far `held` is drawn moved to the attachment, 0 to 1: the draw state's tick
    /// (`f_00497150`) adds 0.1 a tick while holding and takes 0.1 while releasing.
    #[at(0x312c)]
    hold_weight: f32,
    /// The walking area it is in: its index in `WALK_GRIDS`.
    #[at(0x3190)]
    walk_area: u32,
    /// Which of its sets of animation names it uses (by the weapon held).
    #[at(0x31cc)]
    animation_names: u32,
    /// The angle (radians) its turn goes to: set when a turn (action 0x12) or a walk step (0x11)
    /// starts, from the step or the direction of the next square.
    #[at(0x31d4)]
    turn_target: f32,
    /// What its turn adds to its angle each tick (radians, signed for the shorter way round):
    /// its script's rotSpeed, set with turn_target; `character_turn_step` reads it.
    #[at(0x31d8)]
    turn_speed: f32,
    /// Non-zero: the next animation `character_play_animation` plays starts at once, not blended in.
    #[at(0x31e8)]
    at_once: u8,
    /// What its drawing adds to x, y, z and the angle (`character_draw_model`): 0 but while
    /// another character holds it, whose drawing sets x, y and z to
    /// (the holder's attachment − its place) × the holder's `hold_weight`, z lifted by the
    /// holder's `hold_lift`.
    #[at(0x31f4)]
    draw_offset_x: f32,
    #[at(0x31f8)]
    draw_offset_y: f32,
    #[at(0x31fc)]
    draw_offset_z: f32,
    /// In `DRAW_HOLDING` and `DRAW_RELEASING`: the height added to the attachment's point.
    #[at(0x3210)]
    hold_lift: f32,
    /// How far its walk moves it each tick in the world (x, y, z), toward the current walk point.
    #[at(0x3230, inline)]
    walk_velocity: crate::world::Point,
    /// In `DRAW_HOLDING` and `DRAW_RELEASING`: the character it holds (`f_00496d10` finds it by
    /// name when the draw state starts).
    #[at(0x3248)]
    held: Option<Character>,
    /// The nearest depth of its model on screen (`character_screen_rect` sets it with the
    /// rectangle; the status draw puts the "Flame" sprite at it).
    #[at(0x325c)]
    screen_depth: f32,
    /// Above 0 while it is covered in ice (frozen): `character_draw` then draws only the ice's
    /// pass over the model.
    #[at(0x3268)]
    ice: i32,
    /// What hangs on its attachments (`hung_count` of them, at most HUNG_MOST): its weapon, an attack's
    /// flash (`character_hang`), drawn after its body by `character_draw_weapon`.
    #[at(0x32c8, stride = 0x4c)]
    hung: [Hung],
    /// The queued step it is doing, if any: `character_update` (f_004262d0) asks each tick
    /// whether it is done (f_00424df0), then starts the next.
    #[at(0x2_4568)]
    action: Option<QueuedAction>,
    /// Points at its x, y and z in the world (character_draw_model sets the model's transform from them).
    #[at(0x2_456c)]
    x: Option<Var<f32>>,
    #[at(0x2_4570)]
    y: Option<Var<f32>>,
    #[at(0x2_4574)]
    z: Option<Var<f32>>,
    /// Points at its angle (radians).
    #[at(0x2_457c)]
    angle: Option<Var<f32>>,
    /// Its body's animation player.
    #[at(0x2_4588, inline)]
    animation: crate::models::AnimationPlayer,
    /// Its body's model.
    #[at(0x2_45c4)]
    model: Option<crate::models::Model>,
    /// Points at its health, an int (the health label over a fighter reads it; console_heal
    /// copies the maximum to it).
    #[at(0x2_48a8)]
    health: Option<Var<i32>>,
    /// Points at its maximum health.
    #[at(0x2_48ac)]
    max_health: Option<Var<i32>>,
    /// Turns left frozen (fighter_start_state; 0 when not): it can neither move nor attack, and
    /// the game's status label has no text for it (status_label.rs adds one). The turns of a
    /// state count down at the end of its own side's turn (enemy_turn_start for the heroes',
    /// enemy_turn_end for the enemies'); it misses its side's turns while above 0.
    /// Who started its last state (fighter_start_state's attacker; not set before one starts,
    /// nor when the fighter is built: until then it is whatever the memory held, so never
    /// follow it without checking it against the level's objects):
    /// when a state's damage at the start of its turn kills it (f_004903d0), a hero there gets
    /// the kill (f_0048fd40).
    #[at(0x2_48d8)]
    state_attacker: Option<Character>,
    /// Turns left burning (fighter_start_state's fire: 3, one more in the enemies' turn; 0 when
    /// not; freezing puts it out): the start of its side's turn (f_004903d0) takes 15, 10 and 5
    /// health as it counts down from 3 (none at 4), shown as an effect on it; the status draws
    /// the "Flame" sprite while it is set.
    #[at(0x2_48dc)]
    burning: i32,
    #[at(0x2_48e0)]
    frozen: i32,
    /// Poisoned, by level (fighter_start_state sets 3; 0 when not): the start of its side's turn
    /// (f_004903d0) takes 5, 10 or 15 health for level 1, 2 or 3 through its vtable 0xcc
    /// (fighter_hit), shown as an effect on it.
    #[at(0x2_48e4)]
    poisoned: i32,
    /// A second poison (fighter_start_state's state 8 sets 1; never counted down): the start of
    /// its side's turn (f_004903d0) takes 20 health, shown as an effect on it; the status label
    /// reads it as poisoned.
    #[at(0x2_48e8)]
    poisoned_too: i32,
    /// Turns left flammable (as `Unit::flammable`); the status label reads it.
    #[at(0x2_48ec)]
    flammable: i32,
    /// Turns left tranquilized (fighter_start_state; 0 when not): it can neither move nor attack.
    #[at(0x2_48f4)]
    tranquilized: i32,
    /// Above 0 when enraged (as `Unit::enraged`); the status label reads it.
    #[at(0x2_48fc)]
    enraged: i32,
}

/// One of a character's attached models (0x44 bytes).
#[game_struct]
pub struct Attachment {
    /// Non-zero: not animated (`character_update` and `character_play_animation` skip it).
    #[at(0x0)]
    still: u32,
    /// Its model; 0 when the place is empty.
    #[at(0x4)]
    model: u32,
    /// Its animation player.
    #[at(0x8, inline)]
    animation: crate::models::AnimationPlayer,
}

/// A model that hangs on an attachment of a character.
#[game_struct]
pub struct Hung {
    /// The model; `character_draw_weapon` passes over the place while there is none.
    #[at(0x4)]
    model: Option<crate::models::Model>,
    /// The pictures laid on the model, one a tick, where it glows (a gun's flash).
    #[at(0x10)]
    pictures: u32,
}

/// The most that hang on a character at once.
pub const HUNG_MOST: u32 = 8;
/// The pictures "gas" once the first attack has loaded them (0 before): only the Medusa's stun attack
/// (`wp_medusashort.ss`) has them, on the flash "chaingun" that hangs on her attachment "paszcza"
/// (her jaws) meanwhile.
pub const GAS_PICTURES: Var<u32> = Var::at(0x006b_66b0);

impl Character {
    /// The flash that hangs on the Medusa's mouth during her stun attack.
    pub fn hung_gas(self) -> Option<Hung> {
        let gas = GAS_PICTURES.get();
        (gas != 0).then(|| (0..self.hung_count().get().min(HUNG_MOST)).map(|i| self.hung(i)).find(|h| h.pictures().get() == gas && h.model().get().is_some())).flatten()
    }
}

impl Attachment {
    /// It is animated with the body.
    pub fn animated(self) -> bool {
        self.model().get() != 0 && self.still().get() == 0
    }
}

/// One of the idle animations a character's script registers for an animation set
/// (`Character::idles`): its name, then its weight.
#[game_struct]
pub struct IdleAnimation {}

impl IdleAnimation {
    /// Its name: one the model may not have.
    pub fn name(self) -> GameStr {
        GameStr(self.0)
    }
}

/// The animation set (`Character::animation_names`) of a hero on guard.
pub const GUARD_ANIMATIONS: u32 = 4;

impl Character {
    /// `character_pick_animation` would leave its animation alone or play a scriptlet's.
    pub fn keeps_animation(self) -> bool {
        self.action_playing().get() != 0 || self.no_picking().get() != 0 || self.script_idle().get() != 0
    }
    /// The idle animations its script registers for the animation set it uses, which
    /// `character_pick_animation` picks from by weight.
    pub fn idles(self) -> impl Iterator<Item = IdleAnimation> {
        let set = self.0.get() + self.animation_names().get() * 0x4d8;
        let count = crate::machine::rd32(set + 0x7a0) as i32;
        (0..count.max(0) as u32).map(move |i| IdleAnimation(fixed(set + 0x6fc + i * 0x14)))
    }
    /// Plays its model's animation `name` once, blended in (`character_play_animation`); false when
    /// the model has none of that name.
    pub fn play_once(self, name: &[u8]) -> bool {
        crate::value::with_game_str(name, |name| {
            let known = self.animation().set().get_checked().is_some_and(|set| set.named(name).is_some());
            if known {
                self.at_once().set(0);
                character_play_animation(self, name, 0, 1, 0);
            }
            known
        })
    }
    /// Queues a call of the game function `call` with the character (`ACTION_CALLBACK`).
    pub fn queue_callback(self, call: crate::Function) {
        character_queue_callback(self, call.address());
    }
    /// Its usual walk is the balancing one (`walk_footbridge`), which a path's script (.pth) sets for
    /// its way over a plank.
    pub fn balances(self) -> bool {
        self.walk_kind().get() == 15
    }
    /// The animation of its usual walk, as `character_play_walk` picks it with none queued.
    pub fn usual_walk(self) -> Option<crate::models::Animation> {
        let kind = self.walk_kind().get().unsigned_abs();
        let name = GameStr(fixed(self.0.get() + 0x2cc + self.animation_names().get() * 0x4d8 + kind * 0x10));
        self.animation().set().get_checked()?.named(name)
    }
    /// One tick more of its body's and animated attachments' animations, with their sounds
    /// where it stands.
    pub fn tick_animations(self) {
        let Some([x, y, z, _]) = self.placement() else { return };
        crate::value::with_stack_bytes(&[0; 12], |at| {
            let point = crate::world::Point(at);
            for (to, from) in point.coordinates().into_iter().zip([x, y, z]) {
                to.set(from.get());
            }
            crate::models::animation_player_tick(self.animation(), point);
            for attachment in (0..4).map(|i| self.attachment(i)).filter(|a| a.animated()) {
                crate::models::animation_player_tick(attachment.animation(), point);
            }
        });
    }
    /// Swaps the steps at `a` and `b` in its action queue (all of each step's 0x108 bytes).
    pub fn swap_queued(self, a: u32, b: u32) {
        use crate::machine::{rd32, wr32};
        let (a, b) = (self.queued(a).0.get(), self.queued(b).0.get());
        for offset in (0..0x108).step_by(4) {
            let (x, y) = (rd32(a + offset), rd32(b + offset));
            wr32(a + offset, y);
            wr32(b + offset, x);
        }
    }
    /// The step at `index` in its action queue (a ring of `ACTION_QUEUE_LENGTH` at +0x3568).
    pub fn queued(self, index: u32) -> QueuedAction {
        QueuedAction(fixed(self.0.get() + 0x3568 + index % ACTION_QUEUE_LENGTH * 0x108))
    }
    /// The character as a world object.
    pub fn object(self) -> WorldObject {
        WorldObject(self.0)
    }
    /// True when its screen rectangle comes from `character_screen_rect` (its vtable +0x5c),
    /// which may then be called on it.
    pub fn has_character_screen_rect(self) -> bool {
        use crate::machine::rd32;
        let plausible = |p: u32| (0x40_0000..0x7ff0_0000).contains(&p);
        let vtable = rd32(self.0.get());
        plausible(self.0.get()) && plausible(vtable) && rd32(vtable + 0x5c) == character_screen_rect::FUNCTION.address()
    }
    /// The places of x, y, z and the angle, when all four pointers are set.
    pub fn placement(self) -> Option<[Var<f32>; 4]> {
        Some([self.x().get_checked()?, self.y().get_checked()?, self.z().get_checked()?, self.angle().get_checked()?])
    }
    /// The world point of its model's attachment `name` (such as `two_hands`) in its current
    /// pose, by `character_attachment_point`; None when the model has no such attachment.
    pub fn attachment_point(self, name: &[u8]) -> Option<[f32; 3]> {
        crate::value::with_stack_bytes(&[0; 12], |at| {
            let point = crate::world::Point(at);
            crate::value::with_game_str(name, |name| character_attachment_point(self, name, point));
            let p = [point.x().get(), point.y().get(), point.z().get()];
            (p != [0.0; 3] && p.iter().all(|v| v.is_finite())).then_some(p)
        })
    }
}

impl WorldObject {
    /// The object as a character, when it is one (its 3D drawing, vtable +0x50, is `character_draw`).
    pub fn as_character(self) -> Option<Character> {
        self.has_entry(0x50, character_draw::FUNCTION).then(|| Character(self.0))
    }
    /// A hero or a fighter: one of the classes character_create picks by the script's classType
    /// (.hro and .ftr files), the hero class 0x50a244 and the fighters' base 0x50a128. 23 classes
    /// draw themselves with character_draw, scenery among them: `.act` (animated scenery,
    /// `is_actor`), `.obs` (obstacles: the breakable crates, 0x50e1f8), `.obs_i` (0x50e2e0) and
    /// `.are` (0x50e3c8, 0x50e4b4, 0x50e5a0) are not fighters
    /// (Tools/Analysis/Scripts/CharacterClasses.py).
    pub fn is_fighter(self) -> bool {
        const FIGHTERS: [u32; 17] = [
            0x0050_a128, 0x0050_a244, 0x0050_d290, 0x0050_d378, 0x0050_d460, 0x0050_d548, 0x0050_d630, 0x0050_d718, 0x0050_d800,
            0x0050_d8e8, 0x0050_d9d0, 0x0050_dab8, 0x0050_dba0, 0x0050_dc88, 0x0050_dd70, 0x0050_de58, 0x0050_e028,
        ];
        FIGHTERS.contains(&crate::machine::rd32(self.0.get()))
    }
    /// An obstacle of a battle: `.obs` (barrels, breakable crates; class 0x50e1f8) and `.obs_i`
    /// (0x50e2e0). Built on the fighters' base, with its fields and most of its methods.
    pub fn is_obstacle(self) -> bool {
        matches!(crate::machine::rd32(self.0.get()), 0x0050_e1f8 | 0x0050_e2e0)
    }
    /// The heroes' class (0x50a244): a fighter the player leads.
    pub fn is_hero_class(self) -> bool {
        crate::machine::rd32(self.0.get()) == 0x0050_a244
    }
    /// Animated scenery (`.act` files, actor_create; class 0x50868c).
    pub fn is_actor(self) -> bool {
        crate::machine::rd32(self.0.get()) == 0x0050_868c
    }
    /// The object as the museum terminal's class (0x50df40), when it is one: what
    /// character_create makes for classType 5, which only `03mm_monitor.hro` sets. It is the
    /// heroes' class with a drawing of its own (vtable +0x50 is 0x4bcf90, not character_draw), so
    /// neither `is_fighter` nor `as_character` takes it; its health and maximum are bound as any
    /// fighter's (the fighter constructor `f_0048e0a0`, through the heroes' `f_00492340`).
    pub fn as_terminal(self) -> Option<Character> {
        (crate::machine::rd32(self.0.get()) == 0x0050_df40).then(|| Character(self.0))
    }
}

/// object_draw's call in character_draw_model for the character's own model (the weapon in its hands is drawn by character_draw_weapon, from 0x429768; other objects' models from elsewhere).
pub const BODY_DRAW: crate::Caller = crate::Caller(0x0042_a125);

/// object_draw's call in character_draw_weapon for the weapon in a character's hands.
pub const WEAPON_DRAW: crate::Caller = crate::Caller(0x0042_9768);

/// character_status_draw's call of draw_sprite for the "Flame" sprite over a burning character.
pub const FLAME_SPRITE: crate::Caller = crate::Caller(0x004d_c811);

/// In a hook on object_draw called from BODY_DRAW: the character whose body it is (character_draw_model keeps its this in edi from its start, 0x42a084, across the call).
pub fn body_owner() -> Option<Character> {
    let c = crate::machine::current();
    // SAFETY: the bridge's registers of this game thread, read once.
    let edi = unsafe { (*c).edi };
    std::num::NonZeroU32::new(edi).map(Character)
}

/// The size of the location's character models: what `character_draw_model` scales them by (set
/// as the location is loaded, 0.15 when its file has none).
pub const MODEL_SCALE: Var<f32> = Var::at(0x0051_e24c);
/// What a location multiplies its characters' walking speed by (its file's, else 1).
pub const WALK_SCALE: Var<f32> = Var::at(0x0051_e250);

/// Makes a .act object (object_load): class 0x50868c, drawn by character_draw; reads update, angle, rotSpeed (animated scenery).
#[game_function(0x0042_1cf0, untyped, guess)]
pub fn actor_create();

/// Fastcall on a character: plays its walking animation (the next queued one, else its usual),
/// and sets the walk's speed that goes with it; nothing while `walk_playing`. A walk's steps
/// start with it.
#[game_function(0x0042_2ea0, untyped, sure)]
pub fn character_play_walk();

/// Thiscall on a character: plays an idle animation from its current animation set's weighted list,
/// chosen with rand (`ANIMATION_PICK_RAND`), or the scriptlet's (`script_idle`); nothing while
/// `action_playing` or `no_picking`. One the model doesn't have starts nothing: the animation
/// before goes on to its last frame. Called when an animation or the last queued step has ended and when the
/// guard's set is chosen; hooked (guard_stance.rs, missing_idles.rs).
#[game_function(0x0042_2f90, thiscall, sure, hook = replace)]
pub fn character_pick_animation(this: Character);

/// rand's call in character_pick_animation: cosmetic, made as often as animations end, so how
/// long units stand idle decides how many there are (battle_replay gives it numbers of its own).
pub const ANIMATION_PICK_RAND: crate::Caller = crate::Caller(0x0042_301e);

/// Thiscall on a character (name, backwards, how many times, silent): plays an animation of its
/// model by name on the body and the animated attachments (`animation_player_set`), blended in
/// over 9 ticks unless `at_once`; `ACTION_PLAY` calls it; hooked (guard_stance.rs, missing_idles.rs).
#[game_function(0x0042_30c0, thiscall, sure, hook = replace)]
pub fn character_play_animation(this: Character, name: GameStr, backwards: u32, times: u32, silent: u32);

/// Thiscall on a character (kind, unused, loop, 0): plays its current animation set's animation
/// of a kind (0: `character_pick_animation`); the start of `ACTION_TURN` calls it with
/// (3, 0, 1, 0) for a turn of more than 0.1 radians.
#[game_function(0x0042_3620, untyped, sure)]
pub fn character_play_kind();

/// One tick of a character's walk step toward its point (thiscall; true once there): it moves on
/// by its speed where the walking grid lets it, near a blocked square along its edge, snapped to
/// the floor through the screen as `character_walk_path` does; a square it cannot enter holds it,
/// and after 40 such ticks the walk ends; hooked (widescreen.rs, walk_corners.rs).
#[game_function(0x0042_45e0, thiscall, guess, hook = replace)]
pub fn character_walk_step(this: Character) -> u32;

/// Thiscall: one tick of a character's turn, for the turn (action 0x12), the walk (0x11) and
/// one more action's update: adds turn_speed to its angle (wrapped to 0-2π), or sets the angle
/// to turn_target and returns 1 once that is at most |turn_speed| away; hooked (turn_speed.rs).
#[game_function(0x0042_4d30, thiscall, sure, hook = replace)]
pub fn character_turn_step(this: Character) -> u32;

/// Thiscall on a character (angle): queues `ACTION_TURN`.
#[game_function(0x0042_5150, untyped, sure)]
pub fn character_queue_turn();

/// Thiscall on a character (state, name, value): queues `ACTION_DRAW_STATE`.
#[game_function(0x0042_5200, untyped, sure)]
pub fn character_queue_draw_state();

/// Thiscall on a character: queues `ACTION_END_STATE`.
#[game_function(0x0042_52b0, untyped, sure)]
pub fn character_queue_end_state();

/// A character's death: sets `away`, then queues the animation "death" (`ACTION_PLAY_THROUGH`), a step
/// that waits for its end (`ACTION_AWAIT_ANIMATION`), an `ACTION_WAIT` of the tuning variable actor_fade_delay's
/// ticks and `ACTION_START_FADE`; the party is rebuilt when it is a hero (f_00481ce0).
#[game_function(0x0042_5340, untyped, sure)]
pub fn character_die();

/// Fastcall on a character: queues `ACTION_ATTACK_BEGIN`.
#[game_function(0x0042_55d0, untyped, sure)]
pub fn character_queue_attack_begin();

/// Fastcall on a character: queues `ACTION_ATTACK_END`.
#[game_function(0x0042_5630, untyped, sure)]
pub fn character_queue_attack_end();

/// A character's tick (thiscall): its action queue (`action`: the current step's
/// `unit_action_done`, then `unit_action_start` for the next, as long as steps are done), the
/// body's and attachments' animation ticks (`animation_player_tick`; once an animation has ended,
/// `character_pick_animation` may choose an idle one), the death's fade-out (`fading`), its busy
/// countdown (`unit_busy`); hooked (aim_ahead.rs).
#[game_function(0x0042_62d0, thiscall, sure, hook = replace)]
pub fn character_update(this: Character);

/// A walking area's grid: squares of `WALK_SQUARE` map pixels, with a border of one blocked
/// square all round.
#[game_struct]
pub struct WalkGrid {
    /// Its rows, the border's two included.
    #[at(0x9c)]
    rows: u32,
    /// Its columns, the border's two included.
    #[at(0xa0)]
    columns: u32,
    /// Its cells (12 bytes each), row by row; `cell` finds one.
    #[at(0xa8)]
    cells: u32,
}

/// A region of the location (a named polygon on the map that its scripts test).
#[game_struct]
pub struct WalkRegion {
    /// Its point on the map, in pixels (an active area's marker stands there).
    #[at(0x33c)]
    point_x: i32,
    #[at(0x340)]
    point_y: i32,
}

impl WalkRegion {
    /// The location's region of that name.
    pub fn find(name: &[u8]) -> Option<WalkRegion> {
        crate::value::with_game_str(name, find_region)
    }
    /// Its name (kept at its start), for a log line.
    pub fn name_text(self) -> String {
        GameStr(self.0).to_string_lossy()
    }
    /// Whether a map point lies in it.
    pub fn contains(self, x: i32, y: i32) -> bool {
        region_contains(self, x, y) != 0
    }
}

/// A link between two squares of the walk grids (a ladder, stairs), which a path may take either
/// way.
#[game_struct]
pub struct WalkLink {
    /// The next link.
    #[at(0x124)]
    next: Option<WalkLink>,
    /// Its first square's column and row (each 16 bits).
    #[at(0x12e)]
    first: u32,
    /// Its last square's column and row (each 16 bits).
    #[at(0x132)]
    last: u32,
    /// Non-zero while a path may take it.
    #[at(0x140)]
    enabled: u32,
}

impl WalkLink {
    /// Its first and last squares.
    pub fn ends(self) -> ((i32, i32), (i32, i32)) {
        let square = |v: u32| (i32::from(v as i16), i32::from((v >> 16) as i16));
        (square(self.first().get()), square(self.last().get()))
    }
}

/// The location's links, in list order.
pub fn walk_links() -> impl Iterator<Item = WalkLink> {
    /// More than any location has (a guard against a broken list).
    const MOST: usize = 1000;
    std::iter::successors(Var::<Option<WalkLink>>::at(0x006c_5a6c).get(), |l| l.next().get()).take(MOST)
}

/// A walk grid cell's flags (its first value) that a step needs, both set, to enter the square.
pub const WALK_CELL_OPEN: u32 = 3;

impl WalkGrid {
    /// The map's columns and rows, without the border.
    pub fn size(self) -> (i32, i32) {
        ((self.columns().get() as i32 - 2).max(0), (self.rows().get() as i32 - 2).max(0))
    }
    /// The flags of the map's square (x, y), those of the border (-1, and one past the last)
    /// included; None beyond it.
    pub fn cell(self, x: i32, y: i32) -> Option<Var<u32>> {
        let (column, row) = (u32::try_from(x + 1).ok()?, u32::try_from(y + 1).ok()?);
        let columns = self.columns().get();
        if column >= columns || row >= self.rows().get() {
            return None;
        }
        Some(Var::at(self.cells().get() + (row * columns + column) * 12))
    }
}

/// The location's walk grids, one for each walking area (`Character::walk_area`).
const WALK_GRIDS: u32 = 0x006b_4c68;
/// How many `WALK_GRIDS` there are (`WALK_SQUARE` follows them).
const WALK_GRID_COUNT: u32 = 2;
/// The side of a walk grid's square in map pixels.
pub const WALK_SQUARE: Var<i32> = Var::at(0x006b_4c70);

/// The location's walk grids (a walking location's: a battle leaves the last one's).
pub fn walk_grids() -> impl Iterator<Item = WalkGrid> {
    (0..WALK_GRID_COUNT).filter_map(|area| Var::<Option<WalkGrid>>::at(WALK_GRIDS + 4 * area).get())
}

impl Character {
    /// The walk grid of the area it is in.
    pub fn walk_grid(self) -> Option<WalkGrid> {
        let area = self.walk_area().get();
        if area >= WALK_GRID_COUNT { None } else { Var::<Option<WalkGrid>>::at(WALK_GRIDS + 4 * area).get() }
    }
    /// The map point it stands on, in whole pixels.
    pub fn map_point(self) -> Option<(i32, i32)> {
        let place = [self.x().get_checked()?, self.y().get_checked()?, self.z().get_checked()?];
        crate::value::with_stack_bytes(&[0; 20], |at| {
            let (x, y) = (Var::<f32>::at(at.get()), Var::<f32>::at(at.get() + 4));
            let point = crate::world::Point(at.checked_add(8)?);
            for (to, from) in point.coordinates().into_iter().zip(place) {
                to.set(from.get());
            }
            world_to_map(x, y, point);
            Some((x.get() as i32, y.get() as i32))
        })
    }
    /// The map point (whole pixels) the walk it is on leads to; none while it does anything else.
    pub fn walk_goal(self) -> Option<(i32, i32)> {
        let step = self.action().get_checked().filter(|step| step.kind().get() == crate::battle::ACTION_WALK)?;
        crate::value::with_stack_bytes(&[0; 20], |at| {
            let (x, y) = (Var::<f32>::at(at.get()), Var::<f32>::at(at.get() + 4));
            let point = crate::world::Point(at.checked_add(8)?);
            for (to, from) in point.coordinates().into_iter().zip(step.walk_point()) {
                to.set(from);
            }
            world_to_map(x, y, point);
            Some((x.get() as i32, y.get() as i32))
        })
    }
    /// Whether it has nothing to do: no current step and none queued.
    pub fn stands(self) -> bool {
        self.action().get().is_none() && self.queue_read().get() == self.queue_write().get()
    }
    /// The map point (whole pixels, as the walk step truncates them) its next walk step leads to.
    pub fn next_walk_point(self) -> Option<(i32, i32)> {
        let place = [self.x().get_checked()?, self.y().get_checked()?, self.z().get_checked()?];
        crate::value::with_stack_bytes(&[0; 20], |at| {
            let (x, y) = (Var::<f32>::at(at.get()), Var::<f32>::at(at.get() + 4));
            let point = crate::world::Point(at.checked_add(8)?);
            for ((to, from), step) in point.coordinates().into_iter().zip(place).zip(self.walk_velocity().coordinates()) {
                to.set(from.get() + step.get());
            }
            world_to_map(x, y, point);
            Some((x.get() as i32, y.get() as i32))
        })
    }
}

/// Queues a character's walk steps along its grid path (thiscall): each square through
/// `floor_pick` (see `character_walk_path`), with the steps that change the walking area or use
/// an object on the way.
#[game_function(0x0042_6a80, untyped, guess)]
pub fn character_queue_path_steps();

/// Thiscall (map x, y, the final angle as a float's bits (-1.0: none), force): walks a character from where it stands (`character_walk_path`); 0 when there is no way or, without force, when it is busy.
#[game_function(0x0042_72c0, thiscall, sure)]
pub fn character_walk_to(this: Character, x: i32, y: i32, angle: u32, force: u32) -> u32;

/// Queues a character's walk along the grid path to a map point (thiscall, 6 arguments, not
/// studied; `walk_to_point`, a script's walk, the walk to a used object): its path squares go
/// to the screen (map − camera − half the frame, times the zoom, plus half the frame, truncated)
/// and back to the world through `floor_pick` as walk steps (`character_queue_path_steps`);
/// hooked (widescreen.rs).
#[game_function(0x0042_7340, thiscall, guess, hook = replace)]
pub fn character_walk_path(this: Character, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32) -> u32;

/// The party's walk to a map point (x, y and a float: -1.0 for a ground click): the leader's path
/// on the walking grid (the nearest free square within 4 of a blocked one), the others' after it
/// (`character_walk_path`); true when there is one (`ground_point_act` plays its yes or no sound);
/// hooked (party_level.rs).
#[game_function(0x0042_7780, cdecl, sure, hook = replace)]
pub fn walk_to_point(x: i32, y: i32, angle: u32) -> u32;

/// Thiscall on a character (attachment name, ...): queues `ACTION_EFFECT`.
#[game_function(0x0042_7ce0, untyped, sure)]
pub fn character_queue_effect();

/// Thiscall on a character (name): the index of an animation name its script registered
/// (`RegisterAnimation(set, name, animation)`, such as "attack_gun"), 0 when none.
#[game_function(0x0042_80e0, untyped, guess)]
pub fn character_registered_animation();

/// Thiscall on a character (name, registered, two values): queues `ACTION_PLAY`.
#[game_function(0x0042_8980, untyped, sure)]
pub fn character_queue_play();

/// Thiscall on a character (function): queues `ACTION_CALLBACK`.
#[game_function(0x0042_8b40, thiscall, sure)]
pub fn character_queue_callback(this: Character, function: u32);

/// Thiscall on a character (function, value): queues `ACTION_CALL`.
#[game_function(0x0042_8b90, untyped, sure)]
pub fn character_queue_call();

/// Thiscall on a character (ticks): queues `ACTION_WAIT`.
#[game_function(0x0042_8c00, untyped, sure)]
pub fn character_queue_wait();

/// Thiscall on a character: queues `ACTION_AWAIT_ANIMATION`.
#[game_function(0x0042_8d80, thiscall, sure)]
pub fn character_queue_await_animation(this: Character);

/// How large the location draws its characters' models: `character_draw_model` gives it to
/// `set_model_transform` for every character alike, so a model's size over it compares characters.
pub const CHARACTER_SCALE: Var<f32> = Var::at(0x0051_e24c);

/// Draws what hangs on a character's attachments (`Character::hung`: the weapon in its hands, an attack's flash) as models of their own (object_draw from 0x429768); called by character_draw_model (0x42a1ba) after the body.
#[game_function(0x0042_94f0, untyped, guess)]
pub fn character_draw_weapon();

/// Thiscall (name, out point): the world point of one of the character's model attachments
/// ("two_hands", the Guard's "oko1") in its current pose, written to the point: the bone's offset
/// through the pose's bone matrix (+0x2458c, from the last drawing) and the model's scale, then
/// the character's place and angle (set_model_transform) and back out of the view; (0, 0, 0)
/// when the model has no such attachment or no pose yet. The effects that start at a hand call it.
#[game_function(0x0042_9840, thiscall, guess)]
pub fn character_attachment_point(this: Character, name: GameStr, out: crate::world::Point);

/// Thiscall (name, out point, out second point): character_attachment_point and a second point
/// one model unit along the bone's x axis from it (the Ion Rifle's beam takes its direction from
/// the two).
#[game_function(0x0042_9ca0, untyped, guess)]
pub fn character_attachment_frame();

/// Draws a character's model (thiscall): world transform from x, y, z through the pointers at +0x2456c/+0x24570/+0x24574 and the angle through +0x2457c (plus offsets +0x31f4..+0x3200), then the model and its attachments; characters.rs blends those values between ticks.
#[game_function(0x0042_a080, untyped, sure)]
pub fn character_draw_model();

/// A character's 3D drawing (vtable +0x50 of the character classes 0x50a244, 0x50868c; location_frame calls it per object): character_draw_model, with an effect pass over the model while frozen (ice level +0x3268: (5 - level).3df) or in DRAW_ELECTRIFIED (current.3df, scrolled by the frame count), else by its draw state; draws nothing while the death fade counter +0x311c is below 255; hooked (shock_fade.rs).
#[game_function(0x0042_a2e0, thiscall, sure, hook = replace)]
pub fn character_draw(this: Character);

/// The draw state of an electrified character (a stun gun's hit): `current.3df` moving over it.
pub const DRAW_ELECTRIFIED: u32 = 2;
/// Draw state: it holds `held` at an attachment, moving it there over 10 ticks
/// (`hold_weight` rising); set when the step that starts it begins (`f_00496d10`).
pub const DRAW_HOLDING: u32 = 3;
/// Draw state: it lets `held` go back to its place over 10 ticks (`hold_weight` falling), then
/// clears the draw state, the hold and `held`'s draw offset; the step that ends `DRAW_HOLDING`
/// sets it (`f_00497100`).
pub const DRAW_RELEASING: u32 = 4;

/// A step in a character's action queue (0x108 bytes): its kind, then what the kind needs.
/// A stun gun's hit (f_00491920, weapons 0x34, 0x37, 0x5c) queues on the target:
/// `ACTION_DRAW_STATE` `DRAW_ELECTRIFIED`, its hit animation (0x13), `ACTION_WAIT` for 0x6b6864
/// ticks, then `ACTION_END_STATE`.
#[game_struct]
pub struct QueuedAction {
    #[at(0x0)]
    kind: u32,
    /// `ACTION_WAIT`: the ticks left; each tick takes one, and the step is done at 0.
    #[at(0x4)]
    count: i32,
    /// `ACTION_PLACE`: the grid square it puts the character on.
    #[at(0x8)]
    square_x: i32,
    #[at(0xc)]
    square_y: i32,
}

impl QueuedAction {
    /// `ACTION_WALK`: the world point (x, y, z) it walks to (floats at +4, +8, +0xc).
    pub fn walk_point(self) -> [f32; 3] {
        let at = self.0.get();
        [4, 8, 0xc].map(|offset| f32::from_bits(crate::machine::rd32(at + offset)))
    }
    /// `ACTION_TURN`: the angle it turns to (radians, the float at +4).
    pub fn turn_angle(self) -> f32 {
        f32::from_bits(crate::machine::rd32(self.0.get() + 4))
    }
    /// True for an `ACTION_CALL` of `fighter_set_opacity` (the Invisible's attack: 255 before its
    /// fade-in, 0 at its end).
    pub fn sets_opacity(self) -> bool {
        self.kind().get() == ACTION_CALL && crate::machine::rd32(self.0.get() + 4) == FIGHTER_SET_OPACITY
    }
    /// Makes it a turn on the spot (`ACTION_TURN`) to `angle` (radians, the float at +4): a walk
    /// step faces atan2(y, x) of the world difference to its point, so a turn to a point is
    /// that angle.
    pub fn set_turn(self, angle: f32) {
        self.kind().set(crate::battle::ACTION_TURN);
        crate::machine::wr32(self.0.get() + 4, angle.to_bits());
    }
}

/// The steps in a character's action queue.
pub const ACTION_QUEUE_LENGTH: u32 = 512;
/// A queued step that starts a run of steps (+0x3194 set; an enemy's plan begins with it).
pub const ACTION_RUN_START: u32 = 1;
/// A queued step that ends a run of steps (+0x3194 cleared, the standing animation); an enemy's
/// plan ends with it.
pub const ACTION_RUN_END: u32 = 2;
/// A queued step that waits its `count` of ticks (in an attack, the wait from its animation's
/// start to the hit, a tuning variable's ticks per weapon class: `attack_queue_steps`).
pub const ACTION_WAIT: u32 = 0x16;
/// A queued step that counts an attack in progress (+0x3198 up; `ACTION_AWAIT_COUNTERS` waits
/// while it is above 0); done at once.
pub const ACTION_ATTACK_BEGIN: u32 = 5;
/// A queued step that counts an attack's end (+0x3198 down); done at once.
pub const ACTION_ATTACK_END: u32 = 6;
/// A queued step that plays an animation by name (at +4; with the byte at +0x24 set, a name its
/// script registered, such as "attack_gun", else the idle): `character_play_animation`; done at
/// once, and the animation plays on.
pub const ACTION_PLAY: u32 = 0x14;
/// A queued step that plays an animation by name and lasts until it has ended (a death's).
pub const ACTION_PLAY_THROUGH: u32 = 0x13;
/// A queued step that lasts until the animation playing has ended.
pub const ACTION_AWAIT_ANIMATION: u32 = 0x1b;
/// A queued step that calls a function (at +4) with the character; done at once.
pub const ACTION_CALLBACK: u32 = 0x1e;
/// A queued step that calls a function (at +4) with the character and a value (+8): an attack's
/// hit is `attack_effect_start`; done at once.
pub const ACTION_CALL: u32 = 0x1f;
/// A queued step that hangs an effect's model on one of the attachments by name (the muzzle
/// flash at "two_hands"), or takes it away (`character_hang`); done at once.
pub const ACTION_EFFECT: u32 = 0x20;
/// A queued step that puts the character on a grid square (`unit_grid_move`; heroes and
/// fighters only): an enemy's plan queues one at its attack square and one at its last square.
pub const ACTION_PLACE: u32 = 10;
/// A queued step that starts the death's fade-out (`fading`); done at once.
pub const ACTION_START_FADE: u32 = 0x2c;
/// Where `fighter_set_opacity` is, as an `ACTION_CALL` step names it.
const FIGHTER_SET_OPACITY: u32 = 0x0048_d810;

/// A queued step that sets the draw state (`DRAW_ELECTRIFIED` for a stun gun's hit; 6, a fade
/// in or out by +0x3260, for the Invisible's attack); done at once.
pub const ACTION_DRAW_STATE: u32 = 0x2d;
/// A queued step that ends the draw state (back to 0).
pub const ACTION_END_STATE: u32 = 0x2e;

/// A character's translucent drawing in the late pass (called first by character_status_draw): state 6 (+0x3120) fades by +0x3260; else a dead fighter's fade-out while +0x311c is 1-254 (blend mode 2, alpha +0x311c / 255), through character_draw_model.
#[game_function(0x0042_a620, untyped, guess)]
pub fn character_draw_fading();

/// A character's screen rectangle (vtable +0x5c, called per object only by the location's tick at 0x4202e2): projects the model (set_model_transform, then 0x44c210) and its four attachments into the screen rectangle and the nearest depth (the screen_ fields); screen_rects.rs calls it again when drawing the selection brackets and the status.
#[game_function(0x0042_a930, thiscall, sure)]
pub fn character_screen_rect(this: Character);

/// Thiscall on a character (attachment name, model, mode, pictures, offset, turn, scale): hangs a model on the attachment (`Character::hung`), or with no model takes away the one hung there last; the step `ACTION_EFFECT` calls it. Mode 1 and 2 add the pictures' colours to the picture (a flash), 0 is a solid thing.
#[game_function(0x0042_ac30, untyped, sure)]
pub fn character_hang();

/// Thiscall on a region (out: x, y, ints): its point on the map.
#[game_function(0x0047_9380, untyped, sure)]
pub fn region_point();

/// Thiscall on a region (map x, y): whether the point lies in its polygon.
#[game_function(0x0047_97f0, thiscall, sure)]
pub fn region_contains(this: WalkRegion, x: i32, y: i32) -> u32;

/// (name) -> the location's region of that name, or none.
#[game_function(0x0047_a0f0, cdecl, sure)]
pub fn find_region(name: GameStr) -> Option<WalkRegion>;

/// The world point under a screen point (out: 3 floats; x, y, ints; a ground height): the
/// camera's ray to the ground through the current 3D projection, its width and its zoom.
#[game_function(0x0049_6640, untyped, guess)]
pub fn floor_pick();

/// The map point (floats, written to the first two) of a world point: `floor_pick`'s inverse.
#[game_function(0x0049_6860, cdecl, guess)]
pub fn world_to_map(x: Var<f32>, y: Var<f32>, point: crate::world::Point);

/// Makes a hero or fighter (.hro, .ftr; object_load) by its script's classType (0-0x12): classes 0x50d290-0x50de58 (14, 0xe8 apart) and 0x50e028.
#[game_function(0x004b_c6c0, untyped, guess)]
pub fn character_create();

/// Makes a .obs object (object_load): class 0x50e1f8, drawn by character_draw: the breakable crates (04em_wcrate1..6, kind 1017).
#[game_function(0x004b_d780, untyped, guess)]
pub fn obstacle_create();

/// Makes a .obs_i object (object_load): class 0x50e2e0, drawn by character_draw.
#[game_function(0x004b_d830, untyped, guess)]
pub fn obstacle_i_create();

/// A character's status over it (vtable +0x54 of the character classes): character_draw_fading first (location_frame's late pass, which leaves 0x592868 unset), then the "Flame" sprite when +0x248dc and +0x3130 are set (a screen quad the size of the screen rectangle raised by an eighth of its height, at its nearest depth, its frame by the tick count and the object's address), then the label: the texts of string.tab 526-530 (+0x248f4 tranquilized, +0x248e4 and +0x248e8 poisoned, +0x248ec flammable, +0x248fc enraged) joined by STATUS_LABEL_SEPARATOR, none for frozen (+0x248e0); drawn unless empty or the character is away, with draw_menu_text in STATUS_FONT at half scale, centred on the screen rectangle, STATUS_LABEL_RAISE below its top, in STATUS_LABEL_COLOUR, additive (blend mode 1) without depth writes; hooked (status_label.rs).
#[game_function(0x004d_c700, thiscall, sure, hook = replace)]
pub fn character_status_draw(this: Character);

/// The font of the texts over characters (the status labels): "3d_msg" (load_interface_sprites).
pub const STATUS_FONT: Var<Option<MenuFont>> = Var::at(0x0065_1cc8);
/// What the status label's y adds to the top of the character's screen rectangle.
pub const STATUS_LABEL_RAISE: Var<i32> = Var::at(0x006d_2f5c);
/// The status label's colour, its bytes red, green, blue (character_status_draw passes it to
/// draw_menu_text as 0x00RRGGBB).
pub const STATUS_LABEL_COLOUR: Var<u32> = Var::at(0x006d_2f74);
/// What joins two states in a status label: " + ".
pub const STATUS_LABEL_SEPARATOR: GameStr = GameStr(fixed(0x0052_ebf8));
