//! The renderer: DirectDraw and Direct3D set-up, frames, the render target, render states and textures.

game_functions! {
    /// Reads the Direct3D device's caps, enumerates texture formats, looks up four of them.
    sure 0x0040_7560 untyped read_device_caps;
    /// Finds the texture format closest to a wanted one in the enumerated list (any as a last resort).
    sure 0x0040_7760 untyped find_texture_format;
    /// EnumTextureFormats callback: keeps palettized 8-bit and RGB formats of 8 bits or more.
    sure 0x0040_7a40 untyped texture_format_callback;
    /// IDirectDraw4::TestCooperativeLevel: whether the game still owns the screen.
    sure 0x0040_7e20 untyped owns_screen;
    /// Shows the finished frame (calls renderer_present).
    guess 0x0040_7e40 untyped present_frame;
    /// Starts drawing a frame: BeginScene, or for the Software Renderer locks the render target.
    sure 0x0040_7e80 untyped begin_frame;
    /// Ends drawing a frame: EndScene, or for the Software Renderer unlocks the render target.
    sure 0x0040_7f10 untyped end_frame;
    /// GetRenderTarget and Lock (DDSURFACEDESC2): sets the drawing pointer, pitch and size.
    sure 0x0040_7f50 untyped lock_render_target;
    /// Locks the primary surface (the screen) for drawing straight onto it; sets the screen pointer and pitch.
    sure 0x0040_80c0 untyped lock_screen;
    /// Unlocks the primary surface locked by lock_screen.
    sure 0x0040_81c0 untyped unlock_screen;
    /// Unlock and Release of the render target locked by lock_render_target.
    sure 0x0040_81e0 untyped unlock_render_target;
    /// The hardware zoom: if the driver can stretch-blit (0x54b17c, DDCAPS_BLTSTRETCH, set in apply_device unless "Disable hardware zoom") creates a 640x480 video-memory surface (0x54b1a0) that location_frame draws into while zoomed.
    sure 0x0040_8500 untyped create_zoom_surface;
    /// Releases the hardware zoom's surface (0x54b1a0) and clears 0x54b170.
    sure 0x0040_8590 untyped release_zoom_surface;
    /// The hardware zoom's end of frame: Blt of a rectangle of the zoom surface (the visible part, 0x54c170..) stretched over the whole render target.
    sure 0x0040_85c0 untyped zoom_present;
    /// Clears the render target to a color (IDirect3DViewport3::Clear2, target only).
    sure 0x0040_8650 untyped clear_target;
    /// Clears the Software Renderer's depth copy (0x54b154, rows of 0x54b158 bytes) row by row, at most the renderer's width (+8) times 2 bytes.
    guess 0x0040_8680 untyped clear_depth_mirror;
    /// Clears the back buffer and Z-buffer to a color: Direct3D's Clear2, or its own code for the Software Renderer.
    sure 0x0040_8710 untyped clear_screen;
    /// Saves the depth test setting (ZFUNC) on a stack of 8.
    sure 0x0040_8820 untyped push_depth_test;
    /// Restores the depth test setting saved by push_depth_test.
    sure 0x0040_8890 untyped pop_depth_test;
    /// Depth test on (the device's ZFUNC) or off (ZFUNC always), or the Software Renderer's own.
    sure 0x0040_8930 untyped set_depth_test;
    /// Saves the depth write setting (ZWRITEENABLE) on a stack of 8.
    sure 0x0040_8980 untyped push_depth_write;
    /// Restores the depth write setting saved by push_depth_write.
    sure 0x0040_89f0 untyped pop_depth_write;
    /// Depth write on or off (ZWRITEENABLE), or the Software Renderer's own.
    sure 0x0040_8a40 untyped set_depth_write;
    /// Saves the blend mode (set_blend_mode) on a stack of 8.
    sure 0x0040_8a90 untyped push_blend_mode;
    /// Restores the blend mode saved by push_blend_mode.
    sure 0x0040_8ab0 untyped pop_blend_mode;
    /// Sets one of six blend modes (0-5): texture blend and source/destination blend states, or the Software Renderer's own.
    sure 0x0040_8ad0 untyped set_blend_mode;
    /// Loads a texture by its number (cdecl): reads its file (name at the slot record +0x24), makes its surface and Direct3D texture (record +8); set_texture calls it at a texture's first use; called ahead for the fonts (text_edges.rs).
    guess 0x0040_90c0 untyped texture_load;
    /// Makes a texture current by its number (SetTexture, or the Software Renderer's own); -1 for none.
    sure 0x0040_a250 untyped set_texture;
    /// Frees the 512 texture slots (0x54a6cc) and their surfaces; first IDirect3D3::EvictManagedTextures.
    sure 0x0040_a330 untyped free_all_textures;
    /// Texture addressing: 0 clamp, 1 wrap (TEXTUREADDRESSU/V); remembers it (0x51c9a4); unguarded, also for the Software Renderer.
    sure 0x0040_a400 untyped set_texture_wrap;
    /// Returns the texture addressing set_texture_wrap remembered.
    sure 0x0040_a460 untyped get_texture_wrap;
    /// Specular highlights on or off (SPECULARENABLE): on only if asked, blend mode not 2 and allowed (0x51c9b0); unguarded.
    sure 0x0040_a470 untyped set_specular;
    /// A render API's view set-up (through the table at 0x64261c): the 3D picture's centre (0x545688/0x545684 = renderer width/height x 0.5) and scale (0x545690/0x54568c, x 0.996 or 0.998).
    sure 0x0040_a4c0 untyped view_setup_a;
    /// Whether the Software Renderer draws (flag 0x54b150).
    sure 0x0040_a690 untyped is_software_renderer;
    /// Another copy of view_setup_a's centre and scale set-up (from the renderer's width and height).
    sure 0x0040_b300 untyped view_setup_b;
    /// Direct3D only: draws 256x256 one-pixel triangles at known depths with the Z-buffer on, reads the Z-buffer back into the table 0x571764 (65536 16-bit values) that turns background depths into Z values; callers retry 10 times, then "DirectX initialization failure"; hooked (depth_calibration.rs) to answer as a 640x480 Z-buffer.
    sure 0x0040_bba0 untyped measure_zbuffer_depths;
    /// Clips a horizontal run (start, length) to the renderer's width (+8).
    guess 0x0040_be60 untyped clip_to_renderer_width;
    /// Another copy of view_setup_a's centre and scale set-up (from the renderer's width and height).
    sure 0x0040_d610 untyped view_setup_c;
    /// Another copy of view_setup_a's centre and scale set-up; runs while the location's characters are drawn (Software Renderer).
    sure 0x0040_e0b0 untyped view_setup_d;
    /// The renderer's constructor (one renderer object, 0x170 bytes).
    sure 0x0043_7640 untyped renderer_construct;
    /// Releases everything the renderer's setup made, back to DDSCL_NORMAL.
    sure 0x0043_7680 untyped renderer_release;
    /// Opens the renderer for a window, a device and a mode (flags 6 window, 7 full screen).
    sure 0x0043_7740 untyped renderer_open;
    /// Runs the six setup steps in order.
    sure 0x0043_77b0 untyped renderer_setup;
    /// Setup step 1: DirectDrawCreate, IDirectDraw4, SetCooperativeLevel.
    sure 0x0043_7830 untyped renderer_create_directdraw;
    /// Setup step 2: IDirect3D3, FindDevice, EnumZBufferFormats.
    sure 0x0043_78d0 untyped renderer_setup_direct3d;
    /// EnumZBufferFormats callback: takes the first 16-bit depth format.
    sure 0x0043_7a20 untyped zbuffer_format_callback;
    /// Setup step 3: display mode, primary surface and back buffer (or window, clipper, back buffer).
    sure 0x0043_7a60 untyped renderer_create_surfaces;
    /// Setup step 4: the Z-buffer surface, attached to the render target.
    sure 0x0043_7d80 untyped renderer_create_zbuffer;
    /// Setup step 5: GetDisplayMode (more than 8 bits), IDirect3D3::CreateDevice.
    sure 0x0043_7e40 untyped renderer_create_device;
    /// Setup step 6: the viewport, added to the device and made current.
    sure 0x0043_7eb0 untyped renderer_create_viewport;
    /// Shows the back buffer: Flip in full screen, Blt to the primary in a window.
    sure 0x0043_7f50 untyped renderer_present;
    /// Fills a DDSURFACEDESC2 for CreateSurface (size, flags, caps).
    guess 0x0043_e780 untyped init_surface_desc;
    /// Fills a D3DVIEWPORT2 for the renderer's size.
    guess 0x0043_e7b0 untyped init_viewport_desc;
}
