//! Smooth motion at any frame rate: what the game moves once per tick (the camera, characters,
//! effects and blood, popups, the screen shake, the facing arrows' pulse, the brackets and status
//! placed by a character's screen rectangle, the UI at the mouse) drawn where it is at the frame's
//! moment, the interaction markers' pulse drawn at its exact size instead of whole pixels, the
//! electrified look's fade-out, and a character held up in an attack following the claw.

pub mod camera;
pub mod camera_return;
pub mod frame_time;
pub mod characters;
pub mod walk_ease;
pub mod stride;
pub mod feet;
pub mod effects;
pub mod blood;
pub mod ui_mouse;
pub mod screen_shake;
pub mod facing_arrows;
pub mod area_markers;
pub mod square_marks;
pub mod popup_slide;
pub mod screen_rects;
pub mod shock_fade;
pub mod claw_lift;
pub mod missing_idles;
