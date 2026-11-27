//! The effects of battles and the world: projectiles, attack effects, particles, smoke, sparks.

use bridge_macros::game_function;

/// Tick of the sparks circling a character (class 0x5087a0, +0x24): 10 sparks of 0x20 bytes at +0x348, angle += speed (within one turn), height += rising speed.
#[game_function(0x0042_5f10, untyped, guess)]
pub fn sparks_update();

/// Late draw of class 0x5087a0 (+0x54): a model at +0x330 and the 10 sparks as sprites at points computed from their angle and height.
#[game_function(0x0042_60a0, untyped, guess)]
pub fn sparks_draw();

/// Starts a battle attack's effect by its kind (switch on the first word; 0x19, 0x1c, 0x1d, 0x1e, 0x2b, 0x31 make the enemy effects named below); passed as a callback by the enemies' attack code (0x4876f6-0x48d5f8).
#[game_function(0x0048_63c0, untyped, guess)]
pub fn attack_effect_start();

/// Sprays a hit character's blood: a ParticleHit (particle_hit_init) at the wound, along the line from the attacker, with the character's blood_particle_count, _size, blood_vspeed, blood_speed (and deltas).
#[game_function(0x0049_1510, untyped, guess)]
pub fn character_hit_blood();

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

/// Late draw of the rocket launcher's missile (+0x54 of class 0x509320): the projectile sprite, the model at +0x2e0 with angles +0x2f8, its exhaust behind it (from +0x2e0 minus the direction +0x2ec).
#[game_function(0x0049_c3f0, untyped, guess)]
pub fn rocket_draw();

/// Tick of a thrown projectile (+0x24: grenades, Molotov, napalm): x, y, z at +0x2e0 on an arc from the start +0x330 by the time +0x390, spin +0x320.
#[game_function(0x0049_ca40, untyped, guess)]
pub fn projectile_update_arc();

/// Tick of an enemy attack's particle stream (class 0x50a870, attack kinds 0x19, 0x1d, 0x2b): up to 180 particles of 0x1c bytes at +0x2d0 (count +0x16a4) move by their velocity, new ones start at the attacker's "two_hands" point.
#[game_function(0x0049_fdc0, untyped, guess)]
pub fn hand_stream_update();

/// Late draw of the hand stream: each particle projected and drawn as a screen sprite (draw_sprite).
#[game_function(0x004a_0270, untyped, guess)]
pub fn hand_stream_draw();

/// hand_stream_update for class 0x50a938 (attack kind 0x1e): up to 70 particles at +0x2cc, count +0xaa4.
#[game_function(0x004a_0bf0, untyped, guess)]
pub fn hand_spray_update();

/// Late draw of the hand spray, as hand_stream_draw.
#[game_function(0x004a_0fb0, untyped, guess)]
pub fn hand_spray_draw();

/// Tick of an enemy attack's beam (class 0x50aad8, attack kind 0x1c): adds one randomly jittered point a tick (+0x314, 12 bytes each, count +0x7c4, up to 100) from the attacker's hands.
#[game_function(0x004a_2d00, untyped, guess)]
pub fn growing_beam_update();

/// Late draw of the growing beam: its length is the point count times a step.
#[game_function(0x004a_3000, untyped, guess)]
pub fn growing_beam_draw();

/// Late draw of class 0x50aedc: a 32x32 grid of burning cells at +0x2cc, sprite frames chosen by the tick count (tick-locked).
#[game_function(0x004a_6a70, untyped, guess)]
pub fn burning_ground_draw();

/// Tick of the energy beam (class 0x50b06c): angle +0x2e8 += step within one turn, alpha +0x2ec += +0x2f0.
#[game_function(0x004a_7260, untyped, guess)]
pub fn energy_beam_update();

/// Late draw of the energy beam: model at +0x2fc turned by the angle +0x2e8, alpha +0x2ec.
#[game_function(0x004a_7350, untyped, guess)]
pub fn energy_beam_draw();

/// Late draw of the lightning strike (class 0x50b134): bolts from fixed points, texture frame by the tick count.
#[game_function(0x004a_7ac0, untyped, guess)]
pub fn lightning_draw();

/// Tick of an enemy attack's effect on a map tile (class 0x50b388, attack kind 0x31): angle +0x2fc += 0.05 within one turn.
#[game_function(0x004a_9820, untyped, guess)]
pub fn spinning_tile_update();

/// Late draw of it: a shape turned by +0x2fc on the tile at +0x2e0, +0x2e4.
#[game_function(0x004a_9b90, untyped, guess)]
pub fn spinning_tile_draw();

/// Tick of a sprite particle (smoke and other sprites: BitmapEffect 0x508f4c, P2PBitmapEffect 0x5090d4): x, y, z +0x2d0 += velocity +0x2dc, frame from +0x2f8, alpha +0x304 fades, size +0x2f0 grows.
#[game_function(0x004c_b800, untyped, guess)]
pub fn sprite_particle_update();

/// Late draw of a sprite particle: sprite_draw_world at +0x2d0 with frame +0x300, size +0x2f0 x +0x2ec, alpha +0x304.
#[game_function(0x004c_b8b0, untyped, guess)]
pub fn sprite_particle_draw();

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
#[game_function(0x004c_c8b0, untyped, guess)]
pub fn particles_update();

/// Late draw of classes 0x509ad4, 0x50f3e0: each live particle as a sprite at its own x, y, z.
#[game_function(0x004c_ca30, untyped, guess)]
pub fn particles_draw_flat();

/// Constructor of a ParticleHit (class 0x509b98, the blood of a hit; 12 args: wound, direction point, count, size, spread, vspeed, delta, speed, delta, sprite, 2 counters): each particle at the wound, a random angle in the fan, one random speed (blood.rs reseeds it).
#[game_function(0x004c_cbe0, untyped, guess)]
pub fn particle_hit_init();

/// Late draw of class 0x509b98: each live particle as a sprite at the origin +0x2e4 plus its x, y, z scaled (computed on the stack).
#[game_function(0x004c_ce20, untyped, guess)]
pub fn particles_draw();

/// Tick of a smoke trail (class 0x5094b0, behind rockets and missiles): adds a puff, jitters the 32 puffs of a ring at +0x320 (16 bytes each) by random steps.
#[game_function(0x004c_d2b0, untyped, guess)]
pub fn smoke_trail_update();

/// Adds a puff at a point to a smoke trail's ring (called by the rocket's tick with its exhaust point).
#[game_function(0x004c_d3d0, untyped, guess)]
pub fn smoke_trail_add();

/// Late draw of a smoke trail: each puff of the ring with sprite_draw_world, size and alpha falling along the trail.
#[game_function(0x004c_d4a0, untyped, guess)]
pub fn smoke_trail_draw();
