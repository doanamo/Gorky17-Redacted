//! The bridge between the recompiled game (Source/Native, the generated C) and the runtime.
//!
//! The runtime sees the game as named Rust items: globals and object fields as `Var`s, game
//! objects as handles (`Item`, `Hero`, `BattleMode`), game functions as Rust functions, and hooks
//! as typed handlers returning a `Flow`. Everything that knows about registers, the stack,
//! calling conventions, addresses and offsets lives here, so the runtime reads like the game's own
//! code and stays safe Rust.
//!
//! - `machine`: the guest CPU and memory, and calls into game code (private).
//! - `value`, `function`: the typed building blocks. Area modules declare items with the
//!   attributes of `bridge_macros` (Source/Bridge/macros: `game_function`, `game_struct`, `vtable`).
//! - the area modules (`battle`, `camera`, `menu`, `renderer`, `sound`, ...): the game's
//!   functions, globals and object types, grouped by what they are about. Every game function we
//!   can name is declared in one, typed or `untyped` (the analysis scripts read them,
//!   Tools/Analysis/Scripts/FunctionNames.py).
//! - `windows`: the Windows layer's door: Windows function calls as `WinCall`s for the runtime's
//!   stand-ins, game threads' start, and the generated C's other calls out (`rt_fatal`).
//! - `raw`: the machine level for modules not yet ported (goes away).
//!
//! **Rules** (Docs/PROJECT.md): the runtime names no game address and no struct offset; whatever
//! it needs gets a declaration here, with a doc comment, even when the name is a guess. Pointers
//! are fine: the runtime holds, passes and compares handles.

mod machine;
mod value;
mod function;
pub mod raw;

/// Battles: the modes, the enemies' turn, victory, the game over, the summary.
pub mod battle;
/// The camera: position, zoom, projection, scrolling, glides and eases, the screen shake.
pub mod camera;
/// The text canvas, the fonts and the game's texts.
pub mod canvas;
/// Characters (heroes, enemies, obstacles): making and drawing them.
pub mod characters;
/// The chest window.
pub mod chest;
/// The developer console and the debug keys.
pub mod console;
/// The MSVC C and C++ runtime linked into the game.
pub mod crt;
/// The graphics devices: the driver dialog, the enumeration, the choice.
pub mod devices;
/// Dialogues.
pub mod dialogue;
/// Effects: projectiles, attack effects, particles, smoke, sparks.
pub mod effects;
/// The screen copy and the fades drawn from it.
pub mod fades;
/// The player's heroes.
pub mod heroes;
/// The keyboard and mouse.
pub mod input;
/// The interface over the location: its sprites, tooltips, keys.
pub mod interface;
/// The inventory screen.
pub mod inventory;
/// Items.
pub mod items;
/// The location screen: changing location, loading, drawing a frame.
pub mod location;
/// The menu screen, saving and loading games.
pub mod menu;
/// 3D models: the view, transforms, meshes, animation.
pub mod models;
/// The battle panel's popups and its other functions.
pub mod panel;
/// The program: WinMain, start-up, the clock, the main loop, the screens.
pub mod program;
/// The renderer: DirectDraw and Direct3D, frames, render states, textures.
pub mod renderer;
/// The game's scripts, scriptlets and script commands.
pub mod script;
/// The characters' shadows.
pub mod shadows;
/// The Software Renderer: rasterizer, span routines, pixel converters.
pub mod software;
/// Sound: sound objects, positional sounds, music, speech.
pub mod sound;
/// 2D pictures: sprite sets and frames, rectangles, JPEG pictures.
pub mod sprites;
/// Studies: guest memory looked at by its addresses (the runtime's studies.rs).
pub mod study;
/// The videos.
pub mod video;
/// The Windows layer's door: calls of Windows functions and the generated C's other calls out.
pub mod windows;
/// The objects of the current location or battle.
pub mod world;

pub use function::{Caller, Convention, Flow, Function, Hook, caller, install};
pub use value::{GameStr, GuestValue, Handle, Place, Register, TextBuffer, Token, Var, place, with_game_str};

#[cfg(test)]
mod tests;
