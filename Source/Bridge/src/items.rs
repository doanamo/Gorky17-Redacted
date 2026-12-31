//! Items: in a hero's bag or hands, in a chest, on the ground. An item is a world object
//! (`WorldObject::as_item`).

use bridge_macros::{game_function, game_struct, vtable};
use crate::{GameStr, Var};
use crate::models::Model;
use crate::sprites::SpriteSet;
use crate::world::WorldObject;

/// An item object.
#[game_struct]
pub struct Item {
    /// Its item id (the same for every item of one sort, such as one ammo type).
    #[at(0x58)]
    id: u32,
    /// Non-zero once it is marked deleted (used up, DELETEOBJECT); the location's tick removes it.
    #[at(0x60)]
    deleted: u32,
    /// Non-zero while a hero stands near it (on the ground; its tick looks every 10 ticks):
    /// `item_draw` pulses its alpha then, when it is `visible`.
    #[at(0x2d4)]
    hero_near: u32,
    /// Its model, as `item_draw` draws it on the ground.
    #[at(0x2ec)]
    model: Option<Model>,
    /// Where it is: points at a place number (`PLACE_BAG`, ...); 0 while held on the mouse.
    #[at(0x344)]
    place: Option<Var<u32>>,
    /// Its owner's name (`item_owner_from_script` reads it from the script variable "Owner").
    #[at(0x354)]
    owner: Option<GameStr>,
    /// Points at its kind number (`KIND_AMMO`, ...). Several items share one kind number. A
    /// weapon's is its damage type: 1, 3, 0xc, 0xb, 2, 9, 5 and 0xe are the ones an armour or a
    /// kind of enemy can be immune to (`DAMAGE_TYPES`).
    #[at(0x368)]
    kind: Option<Var<u32>>,
    /// Points at its count (ammo).
    #[at(0x36c)]
    count: Option<Var<u32>>,
    /// Points at the health points it gives (a healing item).
    #[at(0x370)]
    healing: Option<Var<i32>>,
    /// Points at an armour's value (an int): a hero wearing it takes that much less from each
    /// hit, an enemy's is its armour class (0 light, 1 medium, 2 heavy, 3 or more: none of the
    /// weapon's armour shares apply).
    #[at(0x374)]
    armour_value: Option<Var<i32>>,
    /// Point at an armour's immunities (ints, non-zero: immune), one per damage type in the
    /// order of `DAMAGE_TYPES`.
    #[at(0x378)]
    immune: [Option<Var<i32>>],
    /// Points at its script's `visible` (0 before `class_init`, which sets it in most items):
    /// while it is non-zero and a hero is near, `item_draw` pulses its alpha.
    #[at(0x3a0)]
    visible: Option<Var<u32>>,
    /// Its picture (a sprite set; the item list draws frame 1).
    #[at(0x3a4)]
    sprite: Option<SpriteSet>,
    /// A weapon's reach pattern, which its class's constructor writes and `weapon_reach` walks
    /// from the attacker's tile: `reach_step_count` steps of 5 bytes.
    #[at(0x3a8, stride = 5)]
    reach_step: [ReachStep],
    #[at(0x1730)]
    reach_step_count: i32,
    /// The tiles a hit covers, as offsets from the target tile (x, y bytes), for each of the
    /// weapon's four hit shapes (`weapon_area`): shape s's start at `AREA_SHAPE_TILES` × s.
    #[at(0x1734, stride = 2)]
    area_tile: [AreaTile],
    /// How many tiles each hit shape (0-3) covers.
    #[at(0x1a54)]
    area_tile_count: [i32],
    /// Points at a weapon's attack kind (an int): kinds 9 and 0x12 do their damage without the
    /// roll around the attacker's skill (`weapon_attack_roll`).
    #[at(0x1a68)]
    attack_kind: Option<Var<i32>>,
    /// Points at a monster attack's `secondaryWeapon` (an int; Garcia Long, two Guard attacks,
    /// Stinger Short): read only by two planner score copies, Garcia's (`SECONDARY_ATTACK_HEALTH`)
    /// and one other fighter class's.
    #[at(0x1a6c)]
    secondary: Option<Var<i32>>,
    /// Points at its damage (a weapon; the inventory's item box shows it).
    #[at(0x1a70)]
    damage: Option<Var<i32>>,
    /// Points at the percentage of its damage that light armour stops (a weapon).
    #[at(0x1a84)]
    light_armour_stops: Option<Var<i32>>,
    /// Points at the percentage of its damage that medium armour stops (a weapon).
    #[at(0x1a88)]
    medium_armour_stops: Option<Var<i32>>,
    /// Points at the percentage of its damage that heavy armour stops (a weapon).
    #[at(0x1a8c)]
    heavy_armour_stops: Option<Var<i32>>,
    /// The damage the attack's roll gave (`weapon_attack_roll`), what `weapon_hit` deals each
    /// unit it hits; below 0 for a miss.
    #[at(0x1a9c)]
    rolled_damage: i32,
    /// The enemy turns still to start before a weapon that recharges can fire again, only in
    /// those classes (`Item::has_charges`): firing sets it (vtable +0xc8: 3 or 4 by the class),
    /// `enemy_turn_start` takes one (vtable +0xc0), the weapon is ready at 0 (vtable +0xcc) and
    /// `return_control` clears it (vtable +0xd4).
    #[at(0x1ab4)]
    recharge: i32,
}

/// Where an item on the ground is drawn (`item_draw`): x, y, z and the angle, through pointers.
#[game_struct]
pub struct ItemPlacement {
    #[at(0x330)]
    x: Option<Var<f32>>,
    #[at(0x334)]
    y: Option<Var<f32>>,
    #[at(0x338)]
    z: Option<Var<f32>>,
    #[at(0x340)]
    angle: Option<Var<f32>>,
}

/// What a weapon fires: the item id of its ammo, through a pointer (-1 instead of a pointer when
/// there is none: a weapon thrown itself, other items).
#[game_struct]
pub struct WeaponAmmo {
    #[at(0x1a7c)]
    ammo_id: Option<Var<u32>>,
}

impl Item {
    /// Where it is drawn on the ground: x, y, z and the angle, when all four pointers are set.
    pub fn placement(self) -> Option<[Var<f32>; 4]> {
        let p = ItemPlacement(self.0);
        Some([p.x().get_checked()?, p.y().get_checked()?, p.z().get_checked()?, p.angle().get_checked()?])
    }
    /// Whether it is a weapon that recharges after a shot (`recharge` is only theirs).
    pub fn recharges(self) -> bool {
        self.weapon() != 0 && self.has_charges() != 0
    }
    /// The item id of the ammo a weapon uses, if it points at one (None for a weapon thrown
    /// itself and for other items).
    pub fn ammo_id(self) -> Option<u32> {
        WeaponAmmo(self.0).ammo_id().get_checked().map(|v| v.get())
    }
}

#[vtable]
impl Item {
    /// Non-zero when the item is a weapon (vtable +0x6c; the inventory's item box shows stats
    /// only then).
    #[slot(0x6c)]
    pub fn weapon(self) -> u32;
    /// Non-zero when the item has charges (vtable +0xd0: the Shocker, the Flame Thrower, ...).
    #[slot(0xd0)]
    pub fn has_charges(self) -> u32;
    /// Non-zero when the weapon's attacks can miss (vtable +0xc4: 7 of the 72 weapon classes;
    /// the others always hit).
    #[slot(0xc4)]
    pub fn can_miss(self) -> u32;
    /// The turns its recharge still takes, 0 when it is ready (vtable +0xd8; `Item::recharge`).
    #[slot(0xd8)]
    pub fn charges(self) -> i32;
    /// The tiles a hit at tile `to` from tile `from` covers, written to `tiles` (x, y bytes each)
    /// and their count to `count`; returns the hit's range efficiency (percent), 0 or less when
    /// it can't be made (vtable +0x108, `weapon_area` unless the class has its own; the aiming
    /// mode fills its area with it, `weapon_targets` returns it to `weapon_attack_roll`; the
    /// last argument is -1 in both).
    #[slot(0x108)]
    pub fn area(self, from_x: i32, from_y: i32, to_x: i32, to_y: i32, tiles: Option<Var<u8>>, count: Option<Var<i32>>, last: i32) -> i32;
}

impl Item {
    /// The range efficiency (percent) a hit at tile `to` from tile `from` does its damage with,
    /// as `weapon_attack_roll` gets it (`area`, its tiles written to a scratch buffer on the
    /// stack); None when the hit can't be made.
    pub fn hit_efficiency(self, from: (i32, i32), to: (i32, i32)) -> Option<i32> {
        crate::value::with_stack_bytes(&[0; AREA_SCRATCH], |at| {
            let count = Var::<i32>::at(at.get());
            let tiles = Var::<u8>::at(at.get() + 4);
            let efficiency = self.area(from.0, from.1, to.0, to.1, Some(tiles), Some(count), -1);
            (efficiency > 0).then_some(efficiency)
        })
    }

    /// The tiles a hit at tile `to` from tile `from` covers (`area`, as `hit_efficiency`); none
    /// when the hit can't be made.
    pub fn hit_tiles(self, from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
        crate::value::with_stack_bytes(&[0; AREA_SCRATCH], |at| {
            let count = Var::<i32>::at(at.get());
            let efficiency = self.area(from.0, from.1, to.0, to.1, Some(Var::<u8>::at(at.get() + 4)), Some(count), -1);
            let n = if efficiency > 0 { count.get().clamp(0, (AREA_SCRATCH as i32 - 4) / 2) as u32 } else { 0 };
            (0..n).map(|i| (Var::<i8>::at(at.get() + 4 + 2 * i).get() as i32, Var::<i8>::at(at.get() + 5 + 2 * i).get() as i32)).collect()
        })
    }
}

/// A step of a weapon's reach pattern (`Item::reach_step`, walked by `weapon_reach`).
#[game_struct]
pub struct ReachStep {
    /// The tile's offset from the attacker's.
    #[at(0x0)]
    dx: i8,
    #[at(0x1)]
    dy: i8,
    /// 0 starts a line of tiles, another value goes on with it (a line stops at a unit or off the
    /// floor, and its later tiles are skipped up to the next 0); -1 is no tile but sets which way
    /// a two-wide reach widens, by its shape byte.
    #[at(0x2)]
    line: i8,
    /// The hit shape a hit there has (`weapon_area`).
    #[at(0x3)]
    shape: u8,
    /// The share of the weapon's damage a hit there does, in percent (as `battle::ReachTile`).
    #[at(0x4)]
    efficiency: u8,
}

/// A tile of a weapon's hit shape (`Item::area_tile`), as its offset from the target tile.
#[game_struct]
pub struct AreaTile {
    #[at(0x0)]
    dx: i8,
    #[at(0x1)]
    dy: i8,
}

/// The room each hit shape has in `Item::area_tile`.
pub const AREA_SHAPE_TILES: u32 = 100;

/// The attack kind of the Uzi (`cw_chaingun.s`), whose hit covers three tiles side by side.
pub const BURST_GUN_KIND: i32 = 13;

/// The attack kind of the Napalm Launcher (`cw_napalm_launcher.s`), whose hit sets its tiles burning.
pub const NAPALM_KIND: i32 = 16;

/// The scratch buffer `hit_efficiency` gives `area`: the count and the tiles, 2 bytes each (as
/// large as `weapon_targets` keeps on its stack).
const AREA_SCRATCH: usize = 0x7e0;

/// The damage types an armour or a kind of enemy can be immune to, in the order of
/// `Item::immune` and the bestiary's slots 1-8 (`fighter_take_hit`).
pub const DAMAGE_TYPES: [u32; 8] = [1, 3, 0xc, 0xb, 2, 9, 5, 0xe];

/// The monster attack kinds (`attack_kind`, the template's classType) whose hit sets a flammable
/// target burning and clears its flammable count: Garcia Long Attack (`wp_garcialong.ss`, 102)
/// and the Headnail's attack (`wp_headnail.ss`, 115). The human enemies' pistols and rifles
/// (0x7e, 0x7f) do it too but never meet a flammable hero (only the park battle has Hornets, with
/// Garcias), and so do most of the heroes' guns and explosives (`Runtime/Interface.md`, "States and the
/// status label").
pub const IGNITING_ATTACK_KINDS: [i32; 2] = [102, 115];

/// The attack kind of the Stinger's Long Attack (`wp_stingerlong.ss`), a blast of nine tiles. Its
/// reach steps name a hit shape for each direction (0 up the grid's rows, 1 right, 2 down, 3 left),
/// but only shape 0 has tiles (`Item::area_tile`).
pub const STINGER_LONG_KIND: i32 = 1005;

/// The Incubus's attack kind (`attack_kind`, `wp_incubus.ss`' classType): it throws a delayed
/// blast (`IncubusMine`) at its target square and hits nothing then; the blast goes off at the
/// start of the enemies' turn after next.
pub const INCUBUS_ATTACK_KIND: i32 = 1008;

/// The enemy attack kinds (`attack_kind`) fired from a gun the attacker holds, by their
/// animations' sounds (a shot, often an aim, a reload or shell casings): the soldiers' pistols
/// (`wp_c_kozov.ss`, `wp_c_lamare.ss`, 126) and rifles (`wp_c_nato.ss`, `wp_c_specnaz.ss`, 127),
/// the Nato captain's Energy Thrower (`wp_c_nato_cpt.ss`, the heroes' class 7), Garcia Long
/// Attack (102), Fang Long Attack (113), Lucy Distant Attack (119), Sister of Mercy (122),
/// SmokeRider Long Attack (`wp_smokeridergun.ss`, 1001), Fatman Long Attack (1007), the
/// Cripple's (1009) and Puppet Long Attack (1010). Not Jet Elmer's rockets (105, 106), fired from
/// the body.
pub const GUN_ATTACK_KINDS: [i32; 11] = [126, 127, 7, 102, 113, 119, 122, 1001, 1007, 1009, 1010];

/// The soldiers' guns' attack kinds: the pistols of Kozov and Lamare (`wp_c_kozov.ss`,
/// `wp_c_lamare.ss`, 126) and the rifles of the Nato soldiers and the Specnaz (`wp_c_nato.ss`,
/// `wp_c_specnaz.ss`, 127). Their classes' reach patterns hit at 100% to 6 squares, where the
/// heroes' rifle and pistol (attack kinds 2 and 1) drop after 3.
pub const SOLDIER_GUN_KINDS: [i32; 2] = [126, 127];

/// The share of its maximum health below which Garcia's planner score (its class's copy,
/// f_004dfe40) weighs its secondary attacks (`Item::secondary`: the Long Attack) and from which
/// up only its other ones (the Short Attack): 0.5.
pub const SECONDARY_ATTACK_HEALTH: Var<f64> = Var::at(0x0050_8cc8);

/// The place number of a hero's bag.
pub const PLACE_BAG: u32 = 1;
/// The place number of a hero's hand.
pub const PLACE_HAND: u32 = 0xb;
/// The kind number of ammo: the item keeps a count, and taking more adds to a stack.
pub const KIND_AMMO: u32 = 10;
/// The kind number of armour (the vests): it is worn from the inventory screen's armour slot;
/// neither use mode applies it.
pub const KIND_ARMOUR: u32 = 0x1e;
/// A kind number of plain items, which are given with `set_item_owner` and keep their object;
/// the healing items have it.
pub const KIND_PLAIN: u32 = 0x14;
/// The item id of the Explosives (`cw_explosives.s`, string.tab 1010; no script makes them).
pub const EXPLOSIVES: u32 = 1010;
/// The item id of the Time Bomb (`cw_time_bomb.s`, string.tab 34).
pub const TIME_BOMB: u32 = 34;
/// The item id of the Axe (`cw_axe.s`, string.tab 42).
pub const AXE: u32 = 42;
/// The item id of the Crowbar (`cw_crowbar.s`, string.tab 44).
pub const CROWBAR: u32 = 44;
/// The item id of the Baseball Bat (`cw_baseball.s`, string.tab 76).
pub const BASEBALL_BAT: u32 = 76;
/// The item id of the Petrol Bottle (`cw_gasoline.s`, string.tab 1030).
pub const PETROL_BOTTLE: u32 = 1030;
/// The item id of the Stun Gun (`cw_shocker.s`, string.tab 52).
pub const STUN_GUN: u32 = 52;
/// The item id of the combat gas antidote (`ci_gas_antidotes.s`, string.tab 1044).
pub const GAS_ANTIDOTE: u32 = 0x414;

/// The item id of the tranquilizer antidote (`ci_tranqualizing_antidotes.s`, string.tab 1047).
pub const TRANQUILIZER_ANTIDOTE: u32 = 1047;

impl Item {
    /// The item as a world object.
    pub fn object(self) -> WorldObject {
        WorldObject(self.0)
    }
    /// True for a chest (`ci_box.s`, the only script with a `cnt_itm`).
    pub fn is_chest(self) -> bool {
        let Some(script) = self.object().script().get() else { return false };
        script.entries(1000).any(|e| e.value_type().get() == crate::script::SCRIPT_INT && e.name_text().as_deref() == Some("cnt_itm"))
    }
    /// True for a chest (`is_chest`) that is open and empty. A chest has `funcID`, what a click on it does, 1 while closed, 7 while open with items
    /// in it, and 2 with `cnt_itm` 0 once open and empty (its `Open` on an empty chest,
    /// `chest_take_items` once the last row is taken).
    pub fn is_empty_open_chest(self) -> bool {
        let Some(script) = self.object().script().get() else { return false };
        let (mut function, mut count) = (None, None);
        for entry in script.entries(1000).filter(|e| e.value_type().get() == crate::script::SCRIPT_INT) {
            match entry.name_text().as_deref() {
                Some("funcID") => function = function.or(Some(entry.value().get())),
                Some("cnt_itm") => count = count.or(Some(entry.value().get())),
                _ => {}
            }
        }
        function == Some(2) && count == Some(0)
    }
    /// Its kind number, or 0 when its kind pointer is not a real pointer.
    pub fn kind_number(self) -> u32 {
        // A broken kind pointer must not be followed.
        self.kind().get_checked().map_or(0, |kind| kind.get())
    }
    /// Puts it in its owner's bag (what a right click on the held item does).
    pub fn put_in_bag(self) {
        if let Some(place) = self.place().get() {
            place.set(PLACE_BAG);
        }
    }
}

/// (user, target hero, item): a healing item (kind 0x14) applied by hero_apply_healing_item on the target (with the user, whose id decides the bonus), then out of the user's hand (hero_unequip_item on the user: an item in someone else's bag stays where it is) and marked deleted (+0x60); 1 if used, 0 for a missing hero or another kind.
#[game_function(0x0047_b900, cdecl, sure)]
pub fn use_healing_item(user: crate::heroes::Hero, target: crate::heroes::Hero, item: Item) -> u32;

/// (hero, item): true for ammo (kind 10) or when another item with the same id and owner exists; the give modes open the count dialog then.
#[game_function(0x0047_d810, untyped, sure)]
pub fn hero_has_more_of_item();

/// The item object with a given item id (+0x58) owned by a given hero name (+0x354), searching the global item list; null if none.
#[game_function(0x0047_d880, cdecl, sure)]
pub fn find_owner_item_stack(id: u32, owner: GameStr) -> Option<Item>;

/// Reads the item's script variable "Owner" into +0x354 (a default name if it has none).
#[game_function(0x004a_d240, untyped, sure)]
pub fn item_owner_from_script();

/// Sets the item's script variable "Owner" (arg: the new owner's name), then item_owner_from_script; the give and SetOwner use it.
#[game_function(0x004a_dad0, thiscall, sure)]
pub fn set_item_owner(this: Item, owner: GameStr);

/// Draws an item lying on the ground (vtable +0x50 of class 0x50b540; only when its place +0x344 is 0): position through the pointers at +0x330/+0x334/+0x338, angle +0x340, scale +0x33c; while it is `visible` and a hero is near, its alpha pulses with the clock (|sin|); hooked (empty_chests.rs, lying_weapons.rs).
#[game_function(0x004a_db20, thiscall, sure, hook = replace)]
pub fn item_draw(this: Item);

/// item_draw's call of object_draw while its alpha pulses (in blend mode 2).
pub const ITEM_PULSE_DRAW: crate::Caller = crate::Caller(0x004a_dc00);

/// item_draw's call of object_draw when its alpha doesn't pulse.
pub const ITEM_DRAW: crate::Caller = crate::Caller(0x004a_dc27);

/// Sets an item's place: 1 bag, 0xb hand, 0xd armour; 0 runs a branch that also changes the owner (not studied).
#[game_function(0x004a_dd00, thiscall, sure)]
pub fn item_set_place(this: Item, place: u32);

/// Makes a weapon (.wpn; object_load) by its script's classType: 72 classes, 0x01-0x18 the
/// heroes' weapons, 0x65-0x7f and 0x3e9-0x3fc the monsters' attacks (one class each, 0x7e the
/// pistols and 0x7f the rifles of the human enemies), each a constructor that calls
/// weapon_init, then fills the weapon's reach list (tiles, shape, range efficiency) and its
/// hit areas.
#[game_function(0x004b_4c10, untyped, guess)]
pub fn weapon_create();

/// Fastcall on a Stun Gun (vtable +0xc8 of its class, 0x50c5f8, classType 24, the Stun Gun's alone): it has fired: `recharge` to 4; hooked (stun_gun_recharge.rs).
#[game_function(0x004b_9ca0, fastcall, sure, hook = replace)]
pub fn stun_gun_fired(this: Item);

/// The weapon classes' shared constructor: binds the script variables classType (the attack
/// kind, +0x1a68), secondaryWeapon, max_damage (the damage, +0x1a70), longAttack,
/// attackEffectDelay, ammoUsed, extraExperience, lightArmor, mediumArmor and heavyArmor (the
/// armour shares, +0x1a84-0x1a8c) by pointer, so a script's later assignment is what counts.
#[game_function(0x004c_de30, untyped, guess)]
pub fn weapon_init();

/// Fastcall on the Medusa's Short Attack, her stun (vtable +0xc8 of its class, 0x510edc, that attack's alone; `wp_medusashort.ss`): it has fired: `recharge` to 4; hooked (stun_gun_recharge.rs).
#[game_function(0x004d_6570, fastcall, sure, hook = replace)]
pub fn medusa_stun_fired(this: Item);
