//! Rendering: the game's Direct3D 6 drawing done by Metal (`renderer`), and what improves it: the
//! render scale, sharp 3D text, the zoom, the screen locks, smooth models (`models`), see-through models drawn whole (`whole_fade`), shadow maps
//! and their soft edges (`shadows`), the characters lit by the scenery (`scenery_light`) and at each pixel (`model_light`), what their skins are made of (`materials`), where a pixel lies in the location (`ground`), specks of dust afloat in the small rooms (`dust`), drifting clouds' shadows (`clouds`), the ground mist (`mist`), the lens out of focus off the characters (`depth_of_field`), the glow around lights (`bloom`), the finished scene's colours (`colour_grade`), the squeeze and fades between locations (`screen_copies`) and the lights it takes (`lights`), which also fall on the scenery and the bodies and throw their shadows (`effect_lights`), the fire on a burning one (`fire`) on burning ground (`ground_fire`), from a flame thrower (`flame_jet`), the Medusa's plasma (`plasma_jet`), the light of a stun gun's current (`shock_light`) and where a Molotov breaks or something explodes (`fire_burst`), the smoke of grenades, shots and the guided missile (`smoke_cloud`), the fires, the embers and the marks explosions leave (`blast_fire`, `embers`, `scorch`), a hit's blood (`blood`) or the game's flame over it (`flame`), upscaled and new textures (`textures`), the pictures' 8-bit
//! colours (`full_colour`), the defeated enemies' pictures (`enemy_pictures`).

// Unsafe: Metal (objc2 bindings), and vertex data handed to it as bytes.
#[allow(unsafe_code)]
pub mod renderer;
pub mod scale;
// Unsafe: pthread_set_qos_class_self_np for its worker thread's priority.
#[allow(unsafe_code)]
pub mod text_edges;
pub mod fonts;
pub mod portraits;
pub mod item_icons;
pub mod status_icons;
pub mod cursors;
pub mod paint;
pub mod enemy_pictures;
pub mod pictures;
pub mod caption;
pub mod depth_calibration;
pub mod empty_locks;
pub mod zoom;
pub mod models;
pub mod whole_fade;
pub mod original_look;
pub mod background_plane;
pub mod sprite_depths;
pub mod full_colour;
pub mod deblock;
pub mod deband;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod scenery_detail;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod scenery_depths;
mod scenery_hulls;
pub mod upscale_model;
pub mod finer_frames;
pub mod scenery_pictures;
pub mod shadows;
pub mod scenery_light;
pub mod model_light;
pub mod materials;
pub mod ground;
pub mod fire_burst;
pub mod blast_fire;
pub mod flame_jet;
pub mod plasma_jet;
pub mod shock_light;
pub mod ground_fire;
pub mod clouds;
pub mod bloom;
pub mod colour_grade;
pub mod screen_copies;
pub mod depth_of_field;
pub mod dust;
pub mod embers;
pub mod mist;
pub mod motion_blur;
pub mod lights;
pub mod effect_lights;
pub mod flame;
pub mod fire;
pub mod scorch;
pub mod rocket_trail;
pub mod smoke_cloud;
pub mod blood;
pub mod textures;
