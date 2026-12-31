//! Fixes and improvements to the game's own behaviour, by area: each is a hook on the game's code
//! (hooks.rs), with a switch that brings the original back (Docs/Features.md).

pub mod battle;
pub mod items;
pub mod menus;
pub mod motion;
pub mod widescreen;
pub mod span_patch;
pub mod walk_corners;
pub mod idle_lines;
pub mod marker_positions;
pub mod party_level;
pub mod restored_lines;
pub mod speaker_name;
pub mod speaker_ring;
pub mod texts;
