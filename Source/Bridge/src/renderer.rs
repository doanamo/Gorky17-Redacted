//! The renderer: DirectDraw and Direct3D set-up, frames, the render target, render states and textures.

use bridge_macros::{game_function, game_struct};
use crate::{Caller, GameStr, Var};
use crate::value::fixed;

/// How one colour channel goes into the screen's pixels: `(value >> right) << left`.
#[game_struct]
pub struct ChannelShift {
    #[at(0x0)]
    right: u32,
    #[at(0x4)]
    left: u32,
}

/// The screen's pixel format as the game's 2D drawing uses it: three channels' shifts (which is
/// red, green or blue depends on the format).
#[game_struct]
pub struct PixelFormat {
    /// Channel `index` (0-2).
    #[at(0x0, stride = 8)]
    channel: [ChannelShift],
}

/// The screen's pixel format.
pub const SCREEN_FORMAT: PixelFormat = PixelFormat(fixed(0x0053_d66c));

/// The width and height of the frame the projection is built for (640 x 480; wider with widescreen.rs). draw_main_menu draws its border at these edges, edge_scroll_smooth scrolls at the right one.
pub const PROJECTION_WIDTH: Var<i32> = Var::at(0x0051_cbc0);
pub const PROJECTION_HEIGHT: Var<i32> = Var::at(0x0051_cbc4);
/// The 3D picture's near and far planes (camera_build_projection; 600 and -600 in a battle).
pub const PROJECTION_NEAR: Var<f32> = Var::at(0x0051_cbc8);
pub const PROJECTION_FAR: Var<f32> = Var::at(0x0051_cbcc);
/// The 3D picture's centre x (the renderer's width × 0.5) and x scale (view_setup_a).
pub const VIEW_CENTRE_X: Var<f32> = Var::at(0x0054_5688);
pub const VIEW_SCALE_X: Var<f32> = Var::at(0x0054_5690);

/// The render device object.
#[game_struct]
pub struct RenderDevice {
    /// The display mode's width (640) and height (480).
    #[at(0x8)]
    mode_width: u32,
    #[at(0xc)]
    mode_height: u32,
    /// The rectangle `clear_target` gives Direct3D's Clear2: left and right (set up for 640).
    #[at(0x20)]
    clear_left: u32,
    #[at(0x28)]
    clear_right: u32,
}

pub const RENDER_DEVICE: Var<Option<RenderDevice>> = Var::at(0x0054_b138);
/// The view set-ups' factors: the centre is the width times the first (0.5); the x scale the
/// centre times the second with VIEW_SCALE_FLAG (0.996), else the third (0.998).
pub const VIEW_CENTRE_FACTOR: Var<f32> = Var::at(0x0050_8368);
pub const VIEW_SCALE_FACTOR_FLAGGED: Var<f32> = Var::at(0x0050_8340);
pub const VIEW_SCALE_FACTOR: Var<f32> = Var::at(0x0050_8338);
pub const VIEW_SCALE_FLAG: Var<bool> = Var::at(0x0054_5694);

/// 16-bit pixels in guest memory: a picture, a row or one pixel. The runtime moves through a
/// picture with these methods; the slices they lend are only valid while no game code runs.
#[game_struct]
pub struct Pixels {}

impl Pixels {
    /// `n` pixels on (back when negative).
    pub fn offset(self, n: i32) -> Pixels {
        self.bytes(n.wrapping_mul(2))
    }
    /// `bytes` bytes on (rows: the pitch times the row; back when negative).
    pub fn bytes(self, bytes: i32) -> Pixels {
        Pixels(fixed(self.0.get().wrapping_add(bytes as u32)))
    }
    /// The same place in a picture that starts at `to` instead of `from`.
    pub fn moved(self, from: Pixels, to: Pixels) -> Pixels {
        Pixels(fixed(self.0.get().wrapping_sub(from.0.get()).wrapping_add(to.0.get())))
    }
    /// How many bytes on from `start` it lies (wrapping: only meaningful when `within`).
    pub fn bytes_after(self, start: Pixels) -> u32 {
        self.0.get().wrapping_sub(start.0.get())
    }
    /// Its guest address: a key for what is known about these pixels (full_colour.rs).
    pub fn address(self) -> u32 {
        self.0.get()
    }
    /// Whether it lies within the `bytes` bytes from `start`.
    pub fn within(self, start: Pixels, bytes: u32) -> bool {
        self.0.get().wrapping_sub(start.0.get()) < bytes
    }
    /// Lends the `len` pixels from here to `f` (cut where guest memory ends, at 4 GB), which must
    /// not run game code.
    pub fn with_slice<R>(self, len: usize, f: impl FnOnce(&mut [u16]) -> R) -> R {
        let len = len.min(((1usize << 32) - self.0.get() as usize) / 2);
        // SAFETY: guest memory is one mapped block of 4 GB (and a page) and the slice ends
        // within it; no game code runs while `f` holds the slice (the game thread is the one
        // running `f`).
        f(unsafe { std::slice::from_raw_parts_mut(crate::machine::base().add(self.0.get() as usize) as *mut u16, len) })
    }
    /// Sets the `len` bytes from here to 0.
    pub fn clear_bytes(self, len: u32) {
        crate::machine::fill(self.0.get(), len, 0);
    }
    /// A picture of `bytes` bytes from the game's heap (operator_new), aligned to 32 bytes as the
    /// camera's constructor aligns its zoom buffer: the block's own start is kept just before it,
    /// so the game can free it. Never freed here.
    pub fn allocate(bytes: u32) -> Option<Pixels> {
        let block = crate::crt::operator_new(bytes + 0x40)?.0.get();
        let aligned = (block + 0x23) & !0x1f;
        crate::machine::wr32(aligned - 4, block);
        Some(Pixels(fixed(aligned)))
    }
}

/// The picture the game draws into now (the render target, from the last lock): its pixels,
/// pitch in bytes and the size the lock reported.
pub const LOCKED_PIXELS: Var<Option<Pixels>> = Var::at(0x0053_d668);
pub const LOCKED_PITCH: Var<u32> = Var::at(0x0053_d664);
pub const LOCKED_WIDTH: Var<u32> = Var::at(0x0053_d52c);
pub const LOCKED_HEIGHT: Var<u32> = Var::at(0x0053_d530);
/// The pixels the text canvas is made from (`text_canvas`, with LOCKED_WIDTH, for every text).
pub const CANVAS_PIXELS: Var<Option<Pixels>> = Var::at(0x0054_b1e4);
/// Not 0 when the render API zooms (the camera then draws straight into the target).
pub const HARDWARE_ZOOM: Var<u32> = Var::at(0x0054_b1e8);

/// Calls of lock_render_target, by their return addresses: draw_main_menu's for menu_draw_software and for the picture's black border.
pub const LOCK_FOR_MENU_SOFTWARE: Caller = Caller(0x0041_6712);
pub const LOCK_FOR_MENU_BORDER: Caller = Caller(0x0041_6949);
/// draw_screen's for the inventory and for the credits, each around all that the screen draws.
pub const LOCK_FOR_INVENTORY: Caller = Caller(0x0040_5e68);
pub const LOCK_FOR_CREDITS: Caller = Caller(0x0040_5eb4);
/// draw_screen's for console_lines_draw (on every screen).
pub const LOCK_FOR_CONSOLE: Caller = Caller(0x0040_5f0a);
/// location_frame's for the background before the 3D (the game writes the whole picture) and for the interface after it.
pub const LOCK_FOR_LOCATION_BACKGROUND: Caller = Caller(0x0042_0837);
pub const LOCK_FOR_LOCATION_INTERFACE: Caller = Caller(0x0042_0a3a);
/// lock_depths' call in location_frame (its depth pass; begin_frame's is the Software Renderer's).
pub const LOCK_FOR_LOCATION_DEPTHS: Caller = Caller(0x0042_07b6);

/// Reads the Direct3D device's caps, enumerates texture formats, looks up four of them.
#[game_function(0x0040_7560, untyped, sure)]
pub fn read_device_caps();

/// Finds the texture format closest to a wanted one in the enumerated list (any as a last resort).
#[game_function(0x0040_7760, untyped, sure)]
pub fn find_texture_format();

/// EnumTextureFormats callback: keeps palettized 8-bit and RGB formats of 8 bits or more.
#[game_function(0x0040_7a40, untyped, sure)]
pub fn texture_format_callback();

/// IDirectDraw4::TestCooperativeLevel: whether the game still owns the screen.
#[game_function(0x0040_7e20, untyped, sure)]
pub fn owns_screen();

/// Shows the finished frame (calls renderer_present).
#[game_function(0x0040_7e40, untyped, guess)]
pub fn present_frame();

/// Starts drawing a frame: BeginScene, or for the Software Renderer locks the render target.
#[game_function(0x0040_7e80, untyped, sure)]
pub fn begin_frame();

/// Ends drawing a frame: EndScene, or for the Software Renderer unlocks the render target.
#[game_function(0x0040_7f10, untyped, sure)]
pub fn end_frame();

/// GetRenderTarget and Lock (DDSURFACEDESC2): sets the drawing pointer, pitch and size.
///
/// Its arguments: where to put the pointer and the pitch, and two flags; false when the lock failed (the callers then skip their drawing and use none of what it would set).
#[game_function(0x0040_7f50, cdecl, sure, hook = replace)]
pub fn lock_render_target(pointer: u32, pitch: u32, first_flag: u32, second_flag: u32) -> bool;

/// Locks the primary surface (the screen) for drawing straight onto it: its pixels and pitch into the two variables (the game passes LOCKED_PIXELS and LOCKED_PITCH); false if it did not lock.
#[game_function(0x0040_80c0, cdecl, sure)]
pub fn lock_screen(pixels: Var<Option<Pixels>>, pitch: Var<u32>, wait: u32) -> bool;

/// Unlocks the primary surface locked by lock_screen.
#[game_function(0x0040_81c0, cdecl, sure)]
pub fn unlock_screen();

/// Unlock and Release of the render target locked by lock_render_target; hooked (quick_save.rs:
/// a toast drawn after it).
#[game_function(0x0040_81e0, cdecl, sure, hook = replace)]
pub fn unlock_render_target();

/// Starts the drawing of depths: Lock of the Z-buffer (Direct3D; the Software Renderer's depth copy otherwise): its pointer and pitch into the two variables (location_frame passes the drawing pointer and pitch lock_render_target also sets), and a flag; false when it did not lock (location_frame then skips the background's and objects' depths, and unlock_depths); hooked (background_plane.rs).
#[game_function(0x0040_8260, cdecl, sure, hook = replace)]
pub fn lock_depths(pointer: u32, pitch: u32, flag: u32) -> bool;

/// Ends the drawing of depths: Unlock of the Z-buffer (Direct3D), nothing with the Software
/// Renderer, whose depth copy the game wrote straight into. Called after the location's
/// background and objects wrote their depths, from measure_zbuffer_depths' converted pictures;
/// entry hooked (render/original_look.rs).
#[game_function(0x0040_8470, cdecl, sure, hook = entry)]
pub fn unlock_depths();

/// The hardware zoom: if the driver can stretch-blit (0x54b17c, DDCAPS_BLTSTRETCH, set in apply_device unless "Disable hardware zoom") creates a 640x480 video-memory surface (0x54b1a0) that location_frame draws into while zoomed.
#[game_function(0x0040_8500, untyped, sure)]
pub fn create_zoom_surface();

/// Releases the hardware zoom's surface (0x54b1a0) and clears 0x54b170.
#[game_function(0x0040_8590, untyped, sure)]
pub fn release_zoom_surface();

/// The hardware zoom's end of frame: Blt of a rectangle of the zoom surface (the visible part, 0x54c170..) stretched over the whole render target.
#[game_function(0x0040_85c0, untyped, sure)]
pub fn zoom_present();

/// Clears the render target to a color (IDirect3DViewport3::Clear2, target only).
#[game_function(0x0040_8650, untyped, sure)]
pub fn clear_target();

/// Clears the Software Renderer's depth copy (0x54b154, rows of 0x54b158 bytes) row by row, at most the renderer's width (+8) times 2 bytes.
#[game_function(0x0040_8680, untyped, guess)]
pub fn clear_depth_mirror();

/// Clears the back buffer and Z-buffer to a color: Direct3D's Clear2, or its own code for the Software Renderer.
#[game_function(0x0040_8710, untyped, sure)]
pub fn clear_screen();

/// Saves the depth test setting (ZFUNC) on a stack of 8.
#[game_function(0x0040_8820, untyped, sure)]
pub fn push_depth_test();

/// Restores the depth test setting saved by push_depth_test.
#[game_function(0x0040_8890, untyped, sure)]
pub fn pop_depth_test();

/// Depth test on (the device's ZFUNC) or off (ZFUNC always), or the Software Renderer's own.
#[game_function(0x0040_8930, untyped, sure)]
pub fn set_depth_test();

/// Saves the depth write setting (ZWRITEENABLE) on a stack of 8.
#[game_function(0x0040_8980, cdecl, sure)]
pub fn push_depth_write();

/// Restores the depth write setting saved by push_depth_write.
#[game_function(0x0040_89f0, cdecl, sure)]
pub fn pop_depth_write();

/// Depth write on or off (ZWRITEENABLE), or the Software Renderer's own.
#[game_function(0x0040_8a40, cdecl, sure)]
pub fn set_depth_write(on: u32);

/// Saves the blend mode (set_blend_mode) on a stack of 8.
#[game_function(0x0040_8a90, cdecl, sure)]
pub fn push_blend_mode();

/// Restores the blend mode saved by push_blend_mode.
#[game_function(0x0040_8ab0, cdecl, sure)]
pub fn pop_blend_mode();

/// Sets one of six blend modes (0-5): texture blend and source/destination blend states, or the Software Renderer's own.
#[game_function(0x0040_8ad0, cdecl, sure)]
pub fn set_blend_mode(mode: u32);

/// The current blend mode (set_blend_mode's last).
pub const BLEND_MODE: Var<u32> = Var::at(0x0054_b1dc);
/// The blend mode that lays the source over the picture by its alpha (SRCALPHA, INVSRCALPHA,
/// MODULATEALPHA): items pulsing near a hero, dying bodies fading out.
pub const BLEND_ALPHA: u32 = 2;
/// The blend mode that adds the source to the picture (the menu's text).
pub const BLEND_ADD: u32 = 1;
/// The blend mode that darkens the picture by the source (the menu's shadows: their text drawn white in it).
pub const BLEND_SHADOW: u32 = 3;

/// Loads a texture by its number for the renderer the Software Renderer flag picks: its file (name
/// at the slot record +0x24; with the flag, the software variant where there is one: another
/// file), its header once (then only the pixels; a header read from the other renderer's file
/// makes the read run past the file's end, a fatal error), its form for that renderer (record +8
/// the Direct3D texture, +0x20 the software one); set_texture calls it at a texture's first use;
/// called ahead for the fonts (text_edges.rs); hooked (original_look.rs).
#[game_function(0x0040_90c0, cdecl, guess, hook = replace)]
pub fn texture_load(number: u32);

/// The texture slots: a record per texture number (`TEXTURE_SLOT_COUNT` of them).
#[game_struct]
pub struct TextureSlots {
    #[at(0x0)]
    slot: [Option<TextureRecord>],
}

/// A texture slot's record.
#[game_struct]
pub struct TextureRecord {
    /// Its Direct3D texture (0 until texture_load made it).
    #[at(0x8)]
    texture: u32,
    /// Its file's name.
    #[at(0x24)]
    name: Option<GameStr>,
    /// Its file's header.
    #[at(0x28)]
    header: Option<TextureHeader>,
}

/// A texture's file header as the loader read it (0x60 bytes).
#[game_struct]
pub struct TextureHeader {
    /// Non-zero once read: `texture_load` then reads only the pixels.
    #[at(0x0)]
    read: u32,
}

pub const TEXTURE_SLOTS: TextureSlots = TextureSlots(fixed(0x0054_a6cc));
pub const TEXTURE_SLOT_COUNT: u32 = 512;

/// Makes a texture current by its number (SetTexture, or the Software Renderer's own); -1 for none.
#[game_function(0x0040_a250, untyped, sure)]
pub fn set_texture();

/// Frees the 512 texture slots (0x54a6cc) and their surfaces; first IDirect3D3::EvictManagedTextures.
#[game_function(0x0040_a330, untyped, sure)]
pub fn free_all_textures();

/// Texture addressing: 0 clamp, 1 wrap (TEXTUREADDRESSU/V); remembers it (0x51c9a4); unguarded, also for the Software Renderer.
#[game_function(0x0040_a400, untyped, sure)]
pub fn set_texture_wrap();

/// Returns the texture addressing set_texture_wrap remembered.
#[game_function(0x0040_a460, untyped, sure)]
pub fn get_texture_wrap();

/// Specular highlights on or off (SPECULARENABLE): on only if asked, blend mode not 2 and allowed (0x51c9b0); unguarded.
#[game_function(0x0040_a470, untyped, sure)]
pub fn set_specular();

/// A render API's view set-up (through the table at 0x64261c): the 3D picture's centre (0x545688/0x545684 = renderer width/height x 0.5) and scale (0x545690/0x54568c, x 0.996 or 0.998).
#[game_function(0x0040_a4c0, untyped, sure)]
pub fn view_setup_a();

/// Whether the game draws with the Software Renderer (non-zero: the flag 0x54b150 set): the
/// question the game's code outside the drawing helpers asks (the helpers and the loaders read the
/// flag itself); hooked (original_look.rs).
#[game_function(0x0040_a690, cdecl, sure, hook = replace)]
pub fn renderer_is_software() -> u32;

/// Another copy of view_setup_a's centre and scale set-up (from the renderer's width and height).
#[game_function(0x0040_b300, untyped, sure)]
pub fn view_setup_b();

/// Direct3D only: draws 256x256 one-pixel triangles at known depths with the Z-buffer on, reads the Z-buffer back into the table 0x571764 (65536 16-bit values) that turns background depths into Z values; callers retry 10 times, then "DirectX initialization failure"; hooked (depth_calibration.rs) to answer as a 640x480 Z-buffer.
///
/// Its arguments: the table (0x571764), the doubles A and B of Z = A · value / 65536 + B (each as its low and high word), and 0.
/// With the Software Renderer it draws them with the game's own rasterizer into its depth copy
/// instead, so the table differs: render/original_look.rs measures both.
#[game_function(0x0040_bba0, cdecl, sure, hook = replace)]
pub fn measure_zbuffer_depths(table: u32, scale_low: u32, scale_high: u32, offset_low: u32, offset_high: u32, last: u32) -> u32;

/// The bytes of measure_zbuffer_depths' table (65536 16-bit values).
pub const DEPTH_TABLE_BYTES: u32 = 0x2_0000;

/// Clips a horizontal run (start, length) to the renderer's width (+8).
#[game_function(0x0040_be60, untyped, guess)]
pub fn clip_to_renderer_width();

/// Another copy of view_setup_a's centre and scale set-up (from the renderer's width and height).
#[game_function(0x0040_d610, cdecl, sure)]
pub fn view_setup_c();

/// Another copy of view_setup_a's centre and scale set-up; runs while the location's characters are drawn (Software Renderer).
#[game_function(0x0040_e0b0, untyped, sure)]
pub fn view_setup_d();

/// The renderer's constructor (one renderer object, 0x170 bytes).
#[game_function(0x0043_7640, untyped, sure)]
pub fn renderer_construct();

/// Releases everything the renderer's setup made, back to DDSCL_NORMAL.
#[game_function(0x0043_7680, untyped, sure)]
pub fn renderer_release();

/// Opens the renderer for a window, a device and a mode (flags 6 window, 7 full screen).
#[game_function(0x0043_7740, untyped, sure)]
pub fn renderer_open();

/// Runs the six setup steps in order.
#[game_function(0x0043_77b0, untyped, sure)]
pub fn renderer_setup();

/// Setup step 1: DirectDrawCreate, IDirectDraw4, SetCooperativeLevel.
#[game_function(0x0043_7830, untyped, sure)]
pub fn renderer_create_directdraw();

/// Setup step 2: IDirect3D3, FindDevice, EnumZBufferFormats.
#[game_function(0x0043_78d0, untyped, sure)]
pub fn renderer_setup_direct3d();

/// EnumZBufferFormats callback: takes the first 16-bit depth format.
#[game_function(0x0043_7a20, untyped, sure)]
pub fn zbuffer_format_callback();

/// Setup step 3: display mode, primary surface and back buffer (or window, clipper, back buffer).
#[game_function(0x0043_7a60, untyped, sure)]
pub fn renderer_create_surfaces();

/// Setup step 4: the Z-buffer surface, attached to the render target.
#[game_function(0x0043_7d80, untyped, sure)]
pub fn renderer_create_zbuffer();

/// Setup step 5: GetDisplayMode (more than 8 bits), IDirect3D3::CreateDevice.
#[game_function(0x0043_7e40, untyped, sure)]
pub fn renderer_create_device();

/// Setup step 6: the viewport, added to the device and made current.
#[game_function(0x0043_7eb0, untyped, sure)]
pub fn renderer_create_viewport();

/// Shows the back buffer: Flip in full screen, Blt to the primary in a window.
#[game_function(0x0043_7f50, untyped, sure)]
pub fn renderer_present();

/// Fills a DDSURFACEDESC2 for CreateSurface (size, flags, caps).
#[game_function(0x0043_e780, untyped, guess)]
pub fn init_surface_desc();

/// Fills a D3DVIEWPORT2 for the renderer's size.
#[game_function(0x0043_e7b0, untyped, guess)]
pub fn init_viewport_desc();
