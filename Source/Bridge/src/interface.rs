//! The interface over the location: its sprites, tooltips, the cursor's text, keys.

game_functions! {
    /// Draws the text buffer 0x651b50 beside the mouse (x + 40), kept left of x 638 (fixed: the 640 screen).
    guess 0x0045_5d90 untyped cursor_text_draw;
    /// Loads the interface's fonts and sprite sets, among them mouse.spr (the cursor, kept at 0x651b4c).
    guess 0x0045_a190 untyped load_interface_sprites;
    /// Per-frame key handling: Space flips the interface panel's shown flag (PANEL_SHOWN) unless game_state_blocks_save, also keys 0x0e and 0x63.
    guess 0x0045_a870 untyped game_keys_update;
    /// Draws the tooltip text buffer (0x651b50) at the mouse, white, font 2, kept on screen; replaced (item_tooltip.rs: second row).
    sure 0x0045_bef0 untyped tooltip_draw;
    /// Writes an item's tooltip into the buffer: healing item (kind 0x14) "Name +N HP", weapon with a level "Name Lv.N", else the name; replaced (item_tooltip.rs).
    sure 0x0045_c6b0 untyped item_tooltip_set;
}
