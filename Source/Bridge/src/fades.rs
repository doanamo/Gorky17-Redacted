//! The screen copy and the fades drawn from it.

game_functions! {
    /// Draws the location once, copies it (f_004815a0) and presents darker copies (f_00481810) for a given time, until a key or click.
    guess 0x0041_ef60 untyped fade_out_location;
    /// One row of the fade: the copy's row darkened by the level, with the second picture 614400 bytes in.
    guess 0x0048_0e40 untyped fade_row;
    /// Allocates the screen copy buffer 0x6b4c64 (0x258040 bytes: four 640 pictures and 64; grows with the frame, a width patch), aligned to 32.
    sure 0x0048_1220 untyped screen_copy_alloc;
    /// Frees the screen copy buffer 0x6b4c64.
    sure 0x0048_1260 untyped screen_copy_free;
    /// Copies the locked screen (at most 640 x 480, rows of 1280 bytes) into the copy buffer (the squeeze transition's picture).
    guess 0x0048_1280 untyped screen_copy;
    /// Copies the screen into the copy buffer and prepares the second picture 614400 bytes in (f_00480c70), for fading (change_location).
    guess 0x0048_1360 untyped screen_copy_for_fade;
    /// The same as screen_copy_for_fade (fade_out_location's).
    guess 0x0048_15a0 untyped screen_copy_for_fade_2;
    /// (level, ...) draws the copy darkened by the level into the locked screen, at most 640 x 480 (fade_row; with MMX the row code at 0x480f90 through the pointer 0x6b4c60).
    guess 0x0048_1810 untyped fade_draw;
}
