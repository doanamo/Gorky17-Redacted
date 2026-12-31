//! The objects of the current location or battle: characters, items, effects.

use bridge_macros::{game_function, game_struct, vtable};
use crate::{GameStr, Var};
use crate::heroes::Hero;
use crate::items::Item;

/// Any object of the location: a character, an item, an effect. Items are world objects
/// (`as_item`).
#[game_struct]
pub struct WorldObject {
    /// Its script instance, its variables (its class's name method looks the name up through
    /// it).
    #[at(0x8)]
    script: Option<crate::script::ScriptInstance>,
    /// Its number (kind and instance; heroes and items have their own meaning for it).
    #[at(0x58)]
    id: u32,
    /// 1 while the object is in play (the location draws it), 0 while not: the script commands
    /// EnableObject and DisableObject set it (a character the party has not met yet is disabled).
    #[at(0x5c)]
    enabled: u32,
    /// Non-zero once it is marked deleted (the scriptlet command DELETEOBJECT, a used-up item);
    /// the location's tick then removes it (`world_object_remove`).
    #[at(0x60)]
    deleted: u32,
    /// The previous object in `OBJECTS` (none for the first).
    #[at(0x2bc)]
    prev: Option<WorldObject>,
    /// The next object in `OBJECTS`.
    #[at(0x2c0)]
    next: Option<WorldObject>,
}

#[vtable]
impl WorldObject {
    /// The object's name (vtable +0x18); None for null.
    #[slot(0x18)]
    pub fn name(self) -> Option<GameStr>;
    /// True when the object is a hero (vtable +0x64; enemies are characters too, but not heroes).
    #[slot(0x64)]
    pub fn is_hero(self) -> bool;
    /// True when the object is an item (vtable +0x68).
    #[slot(0x68)]
    pub fn is_item(self) -> bool;
    /// True when hovering the object in a target mode shows its info beside the mouse (vtable
    /// +0x74: name, health and the known immunities, `cursor_text_draw`; not the heroes).
    #[slot(0x74)]
    pub fn shows_info(self) -> bool;
    /// True when the character fights on the enemies' side (vtable +0xd8; ask only objects
    /// that show info: an item's slot +0xd8 is its charges). `enemy_turn_update` lists these
    /// for the turn and for the start-of-turn effects.
    #[slot(0xd8)]
    pub fn is_enemy(self) -> bool;
}

impl WorldObject {
    /// True when its vtable pointer points into the exe's read-only data, where every class's
    /// vtable lies: a whole object, whose methods may be called (one being built or torn down
    /// can have none). Says nothing about a pointer that may not be an object at all: memory
    /// that held one keeps the look.
    pub fn has_class(self) -> bool {
        (0x0050_8000..0x0051_b000).contains(&crate::machine::rd32(self.0.get()))
    }
    /// Whether its name is `name` (any case); false for an object without one.
    pub fn is_named(self, name: &[u8]) -> bool {
        self.name().is_some_and(|n| n.eq_ignore_ascii_case(name))
    }
    /// Its name for a log line ("(no name)" for none).
    pub fn name_text(self) -> String {
        self.name().map_or_else(|| "(no name)".into(), GameStr::to_string_lossy)
    }
    /// True when it is a background sprite (.ba, .aba): the only objects that draw into the
    /// location's background on the CPU (their colours and depths), every frame while enabled.
    pub fn is_background_sprite(self) -> bool {
        self.has_class() && self.has_entry(0x40, crate::location::background_sprite_draw::FUNCTION)
    }
    /// The object as a background sprite, when it is one.
    pub fn as_background_sprite(self) -> Option<crate::location::BackgroundSprite> {
        self.is_background_sprite().then(|| crate::location::BackgroundSprite(self.0))
    }
    /// The object as a background sprite that loops (.ba), when it is one.
    pub fn as_looping_sprite(self) -> Option<crate::location::BackgroundSprite> {
        self.as_background_sprite().filter(|_| self.has_entry(0x24, crate::location::background_sprite_update::FUNCTION))
    }
    /// The object as an item, when it is one (asks its `is_item` method: other objects have
    /// something else where an item keeps its fields).
    pub fn as_item(self) -> Option<Item> {
        self.is_item().then(|| Item(self.0))
    }
    /// The object as a hero, when it is one (asks its `is_hero` method).
    pub fn as_hero(self) -> Option<Hero> {
        self.is_hero().then(|| Hero(self.0))
    }
    /// True when its vtable's entry at `slot` is `function`: the way to tell a class by what it
    /// does (its tick's update, its draw).
    pub(crate) fn has_entry(self, slot: u32, function: crate::Function) -> bool {
        use crate::machine::rd32;
        let vtable = rd32(self.0.get());
        (0x40_0000..0x80_0000).contains(&vtable) && rd32(vtable + slot) == function.address()
    }
}

/// A point in the world: x, y, z (floats), inside an object.
#[game_struct]
pub struct Point {
    #[at(0x0)]
    x: f32,
    #[at(0x4)]
    y: f32,
    #[at(0x8)]
    z: f32,
}

impl Point {
    /// Its three coordinates as places in memory, x first.
    pub fn coordinates(self) -> [Var<f32>; 3] {
        [self.x(), self.y(), self.z()]
    }
}

/// The first object of the location's list (each links to the next with `next`).
pub const OBJECTS: Var<Option<WorldObject>> = Var::at(0x0063_bcb8);

/// The objects of the location, in list order, at most `limit` of them (a guard against a
/// broken list). Holds nothing that needs cleanup, so it may be used across game calls.
pub fn objects(limit: usize) -> impl Iterator<Item = WorldObject> {
    std::iter::successors(OBJECTS.get(), |o| o.next().get()).take(limit)
}

/// Moves the objects `pick` chooses to the head of `OBJECTS`, ahead of the others; both keep
/// their order. The location's passes walk the list from its head, and every object is added
/// there, so the newest object draws first. Writes nothing when the chosen ones already lead.
/// Only for callers outside every walk of the list (the main loop's `draw_screen`): a walk in
/// progress would skip or repeat objects.
pub fn objects_to_front(pick: impl Fn(WorldObject) -> bool) {
    /// More than any location holds: a longer list is broken and left alone.
    const MOST: usize = 100_000;
    let mut leading = true;
    let needed = objects(MOST).any(|o| match (pick(o), leading) {
        (true, false) => true,
        (false, _) => {
            leading = false;
            false
        }
        (true, true) => false,
    });
    if !needed || objects(MOST + 1).count() > MOST {
        return;
    }
    let (mut order, others): (Vec<WorldObject>, Vec<WorldObject>) = objects(MOST).partition(|&o| pick(o));
    order.extend(others);
    let mut previous = None;
    for &object in &order {
        object.prev().set(previous);
        if let Some(p) = previous {
            p.next().set(Some(object));
        }
        previous = Some(object);
    }
    if let Some(last) = previous {
        last.next().set(None);
    }
    OBJECTS.set(order.first().copied());
}

/// Makes an object from its file by extension: .act actor_create, .obs obstacle_create (crates), .obs_i obstacle_i_create, .itm, .are, .hro and .ftr character_create, .wpn, .lev, .ba, .aba.
#[game_function(0x0043_10f0, untyped, guess)]
pub fn object_load();

/// (name) -> the level's object of that name; the scriptlet command DELETEOBJECT (0x477cab) sets the deleted mark (+0x60) of what it returns.
#[game_function(0x0043_1b40, untyped, guess)]
pub fn find_object_by_name();

/// Puts an object at the head of the list OBJECTS (prev +0x2bc, next +0x2c0), then calls its vtable +0x20 and +0x34; sounds and effects (ground_point_act).
#[game_function(0x0043_1c10, cdecl, sure)]
pub fn world_object_add(object: WorldObject);

/// Unlinks an object from the list OBJECTS (prev +0x2bc, next +0x2c0) and calls its destructor (vtable +0x1c, 1); its two callers (the location tick 0x420397, change_location 0x41f16f) pass only objects with the deleted mark +0x60; hooked (party.rs: a deleted hero's items to the leader).
#[game_function(0x0043_1ce0, cdecl, sure, hook = replace)]
pub fn world_object_remove(object: WorldObject);
