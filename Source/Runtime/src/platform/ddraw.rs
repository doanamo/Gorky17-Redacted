//! DirectDraw and Direct3D (DDRAW.DLL): the graphics objects the game talks to.
//!
//! **How COM objects work here.** A COM object is a pointer to a table of method addresses
//! (its vtable); the game calls method n as `call [vtable + 4n]` with the object as the first
//! argument (stdcall). Our objects live in guest memory, made by the runtime: 8 bytes, the
//! vtable pointer and nothing else; what we know about them stays in Rust (`Object`). Each
//! vtable holds *placeholder addresses* (kernel32::placeholder), the same kind the exe's
//! imports get, named "DDRAW.DLL!IDirectDraw4::GetCaps" and so on. So a method call takes the
//! same road as a Windows function: the bridge looks the name up (bridge::windows) and `call` below
//! runs it; `--trace` logs every one, which answers which methods the game uses; a method
//! without a stand-in stops the program with its name.
//!
//! **What the game does first** (Runtime/Platform.md, "The device list and DirectDraw's COM objects"): `f_00438200`
//! enumerates the display drivers (`DirectDrawEnumerateA`); per driver `f_00438270` creates a
//! DirectDraw object, asks it for `IDirectDraw4` and `IDirect3D3`, reads the driver's
//! capabilities (`GetCaps`) and enumerates the Direct3D devices (`EnumDevices`); per device
//! `f_00438400` enumerates the display modes (`EnumDisplayModes`) and reads the desktop's mode
//! (`GetDisplayMode`).
//!
//! **What we report** (the software path): one driver, the primary
//! display; one Direct3D device, Microsoft's software "RGB Emulation", which the game turns into
//! its "Software Renderer" entry; one display mode, 640×480 at 16 bits (RGB 565), which is also
//! the desktop's mode. The driver can draw in a window (DDCAPS2_CANRENDERWINDOWED): the game
//! requires that of the device it copies for the Software Renderer.
//!
//! **The renderer's setup** (Runtime/Platform.md, "The renderer's setup"): `renderer_setup`
//! (`f_004377b0`) sets the cooperative level, finds the Direct3D device and a 16-bit Z-buffer
//! format, sets the display mode, creates the surfaces (primary with a back buffer, Z-buffer),
//! then the Direct3D device and its viewport. Even the Software Renderer does all of this; it
//! only draws its triangles itself. **Surfaces** are 16-bit pictures in guest memory (the game
//! locks them and writes pixels); Rust keeps their size and what is attached to them
//! (`Surface`). The Mac window stays a window (decided): the exclusive level and the display
//! mode are accepted without changing the Mac's screen. The Direct3D device and viewport only
//! record what the game sets; nothing draws through them in software mode.

use bridge::windows::com::{E_NOINTERFACE, Guid, guid_text, read_guid};
use bridge::windows::directx::*;
use bridge::Var;
use bridge::windows::types::Rect;
use bridge::windows::{Buffer, WinCall, address_of, at};
use crate::game::motion::square_marks::{self, Draw};
use crate::platform::heap::Heap;

/// The one display mode: the game accepts only 640×480 at more than 8 and at most 16 bits.
const MODE_WIDTH: u32 = 640;
const MODE_HEIGHT: u32 = 480;
const MODE_BITS: u32 = 16;
/// RGB 565, the 16-bit format Apple GPUs read directly (B5G6R5).
const RED_MASK: u32 = 0xf800;
const GREEN_MASK: u32 = 0x07e0;
const BLUE_MASK: u32 = 0x001f;

/// DDSURFACEDESC flags of a display mode (width, height, pitch, pixel format, refresh rate).
const MODE_FLAGS: u32 = DDSD_HEIGHT | DDSD_WIDTH | DDSD_PITCH | DDSD_PIXELFORMAT | DDSD_REFRESHRATE;

/// The interfaces we make objects of, with their methods in vtable order.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Interface {
    DirectDraw,
    DirectDraw4,
    Direct3D3,
    Surface4,
    /// The first IDirectDrawSurface: DirectShow's video sample surface (amstream.rs).
    Surface,
    Clipper,
    Device3,
    Viewport3,
    /// A surface's texture interface (QueryInterface on a texture surface; Direct3D path only).
    Texture2,
}


impl Interface {
    /// The interfaces QueryInterface gives between our DirectDraw objects (on Windows they are
    /// one object). The others are only made by Create* methods so far.
    const DIRECTDRAW_FAMILY: [Interface; 3] = [Interface::DirectDraw, Interface::DirectDraw4, Interface::Direct3D3];

    pub fn name(self) -> &'static str {
        match self {
            Interface::DirectDraw => "IDirectDraw",
            Interface::DirectDraw4 => "IDirectDraw4",
            Interface::Direct3D3 => "IDirect3D3",
            Interface::Surface4 => "IDirectDrawSurface4",
            Interface::Surface => "IDirectDrawSurface",
            Interface::Clipper => "IDirectDrawClipper",
            Interface::Device3 => "IDirect3DDevice3",
            Interface::Viewport3 => "IDirect3DViewport3",
            Interface::Texture2 => "IDirect3DTexture2",
        }
    }

    fn iid(self) -> Option<Guid> {
        match self {
            Interface::DirectDraw => Some(IID_IDIRECTDRAW),
            Interface::DirectDraw4 => Some(IID_IDIRECTDRAW4),
            Interface::Direct3D3 => Some(IID_IDIRECT3D3),
            _ => None,
        }
    }

    pub fn methods(self) -> Vec<&'static str> {
        match self {
            Interface::DirectDraw => IDIRECTDRAW_METHODS.to_vec(),
            Interface::DirectDraw4 => IDIRECTDRAW_METHODS.iter().chain(IDIRECTDRAW4_EXTRA.iter()).copied().collect(),
            Interface::Direct3D3 => IDIRECT3D3_METHODS.to_vec(),
            Interface::Surface4 => IDIRECTDRAWSURFACE4_METHODS.to_vec(),
            Interface::Surface => IDIRECTDRAWSURFACE4_METHODS[..36].to_vec(), // IDirectDrawSurface's own 36
            Interface::Clipper => IDIRECTDRAWCLIPPER_METHODS.to_vec(),
            Interface::Device3 => IDIRECT3DDEVICE3_METHODS.to_vec(),
            Interface::Viewport3 => IDIRECT3DVIEWPORT3_METHODS.to_vec(),
            Interface::Texture2 => IDIRECT3DTEXTURE2_METHODS.to_vec(),
        }
    }

    fn from_iid(iid: &Guid) -> Option<Interface> {
        Interface::DIRECTDRAW_FAMILY.into_iter().find(|i| i.iid() == Some(*iid))
    }
}

struct Object {
    addr: u32,
    interface: Interface,
    refs: u32,
}

/// A surface: a 16-bit picture in guest memory.
pub struct Surface {
    /// The surface object's address.
    pub addr: u32,
    pub width: u32,
    pub height: u32,
    /// Bytes per row.
    pub pitch: u32,
    /// The pixels, `pitch * height` bytes in guest memory.
    pub pixels: u32,
    /// DDSCAPS (dwCaps) as the game asked, plus what DirectDraw adds (front/back buffer).
    pub caps: u32,
    /// The pixel format (DDPIXELFORMAT, 0x20 bytes) as 8 words: RGB 565, or a depth format.
    pub format: [u32; 8],
    /// Surfaces attached to this one (a primary's back buffer, a render target's Z-buffer).
    pub attached: Vec<u32>,
    pub clipper: u32,
    /// Lock calls not yet ended by Unlock.
    pub locks: u32,
}

/// Everything DirectDraw keeps: vtables, objects, surfaces, and blocks of guest memory made once.
#[derive(Default)]
pub struct DirectDraw {
    vtables: Vec<(Interface, u32)>,
    objects: Vec<Object>,
    pub surfaces: Vec<Surface>,
    /// The cooperative level and window last set (SetCooperativeLevel).
    pub cooperative_level: (u32, u32),
    /// The viewport the game set (SetViewport2): x, y, width, height.
    pub viewport: [u32; 4],
    /// The surface the Direct3D device draws into (CreateDevice): the back buffer.
    pub render_target: u32,
    /// Frames shown (Flip calls on the primary surface).
    pub frames: u32,
    /// Pictures drawn straight onto the screen (Unlock of the primary surface).
    pub screen_updates: u32,
    /// Whether the last of them showed a line-doubled video (display.rs, the video layer; for
    /// `--trace`).
    pub video_layer: bool,
    /// The device's render states (SetRenderState), by D3DRENDERSTATETYPE; unset ones read 0.
    /// The Software Renderer draws with the game's own code, so they only need to be kept.
    pub render_states: std::collections::BTreeMap<u32, u32>,
    /// Strings and structures handed to the game's callbacks, by name.
    blocks: Vec<(&'static str, u32)>,
    /// Texture objects (IDirect3DTexture2) and the surface each belongs to.
    pub textures: std::collections::BTreeMap<u32, u32>,
    /// On the Direct3D path with --trace: every method call counted ("Interface::Method", or a draw's
    /// details), printed at the end (print_census): what the Direct3D path uses. Only with --trace:
    /// formatting its keys at every call cost about 1% of the game thread.
    pub census: std::collections::BTreeMap<String, u64>,
    /// The surface of the texture set on stage 0 (SetTexture), 0 for none.
    pub texture0: u32,
    /// Which of a vertex's texture coordinate sets stage 0 reads (D3DTSS_TEXCOORDINDEX): the
    /// effect pass over a model reads the second (Runtime/Models.md, "Effect passes over a model").
    pub texture_set: u32,
    /// On the Direct3D path: Direct3D's drawing on Metal (render/renderer.rs), made with the device.
    pub metal: Option<crate::render::renderer::Renderer>,
    /// The port's renderer (`metal`) while one of the original's looks is drawn without it
    /// (`draw_as`).
    aside: Option<crate::render::renderer::Renderer>,
    /// The original hardware look's renderer (render/original_look.rs), made when first drawn;
    /// `metal` while that look is drawn.
    hardware: Option<crate::render::renderer::Renderer>,
    /// Its shaders, compiled on a thread of their own from when the port's renderer is made: compiled
    /// at the first switch to the look, they froze the picture.
    hardware_shaders: Option<std::thread::JoinHandle<Result<crate::render::renderer::Shaders, String>>>,
}

impl DirectDraw {
    fn vtable(&mut self, heap: &mut Heap, interface: Interface) -> u32 {
        if let Some(&(_, v)) = self.vtables.iter().find(|(i, _)| *i == interface) {
            return v;
        }
        let methods = interface.methods();
        let v = heap.alloc(0, 4 * methods.len() as u32, true).expect("guest heap full");
        let entries: Vec<u32> = methods.iter().map(|m| crate::platform::kernel32::placeholder(&format!("DDRAW.DLL!{}::{m}", interface.name()))).collect();
        if let Some(table) = Buffer::at(v, 4 * entries.len() as u32) {
            table.write_dwords(&entries);
        }
        self.vtables.push((interface, v));
        v
    }

    /// A new object of `interface` with one reference.
    fn create(&mut self, heap: &mut Heap, interface: Interface) -> u32 {
        let vtable = self.vtable(heap, interface);
        let addr = heap.alloc(0, 8, true).expect("guest heap full");
        if let Some(object) = at::<Var<u32>>(addr) {
            object.set(vtable); // a COM object starts with its vtable
        }
        self.objects.push(Object { addr, interface, refs: 1 });
        if crate::state().trace {
            eprintln!("  new {} object at {addr:#x}", interface.name());
        }
        addr
    }

    fn object(&mut self, addr: u32) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.addr == addr)
    }

    /// A block of guest memory made once and kept: `size` bytes, filled by `init` the first time.
    fn block(&mut self, heap: &mut Heap, name: &'static str, size: u32, init: impl FnOnce(u32)) -> u32 {
        if let Some(&(_, p)) = self.blocks.iter().find(|(n, _)| *n == name) {
            return p;
        }
        let p = heap.alloc(0, size, true).expect("guest heap full");
        init(p);
        self.blocks.push((name, p));
        p
    }

    fn string(&mut self, heap: &mut Heap, s: &'static str) -> u32 {
        self.block(heap, s, s.len() as u32 + 1, |p| write_at(p, s.as_bytes()))
    }

    /// A new surface object with its pixels in guest memory.
    fn create_surface(&mut self, heap: &mut Heap, width: u32, height: u32, caps: u32, format: [u32; 8]) -> u32 {
        self.create_surface_as(heap, Interface::Surface4, width, height, caps, format)
    }

    fn create_surface_as(&mut self, heap: &mut Heap, interface: Interface, width: u32, height: u32, caps: u32, format: [u32; 8]) -> u32 {
        let addr = self.create(heap, interface);
        let bits = format[3];
        let pitch = (width * bits / 8 + 3) & !3;
        let pixels = heap.alloc(0, pitch * height, true).expect("guest heap full");
        if crate::state().trace {
            eprintln!("  surface {addr:#x}: {width}x{height}, {bits} bits, caps {caps:#x}, pixels at {pixels:#x}");
        }
        self.surfaces.push(Surface { addr, width, height, pitch, pixels, caps, format, attached: Vec::new(), clipper: 0, locks: 0 });
        addr
    }

    pub fn surface(&mut self, addr: u32) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.addr == addr)
    }

    /// A video sample's surface (amstream.rs): an IDirectDrawSurface of `width` × `height` RGB
    /// 565 in system memory, as DirectShow makes one in the display's format.
    pub fn create_video_surface(&mut self, heap: &mut Heap, width: u32, height: u32) -> u32 {
        self.create_surface_as(heap, Interface::Surface, width, height, DDSCAPS_SYSTEMMEMORY | DDSCAPS_OFFSCREENPLAIN, RGB565)
    }

    /// Adds a reference to one of our objects (a COM pointer handed out again).
    pub fn add_ref(&mut self, addr: u32) {
        if let Some(o) = self.object(addr) {
            o.refs += 1;
        }
    }

    /// Whether guest address `address` lies in the screen's own picture (the primary surface).
    pub fn on_screen(&self, address: u32) -> bool {
        self.surfaces.iter().any(|s| s.caps & DDSCAPS_PRIMARYSURFACE != 0 && (s.pixels..s.pixels + s.pitch * s.height).contains(&address))
    }

    /// A screen-sized surface's memory (640×480, or wider with widescreen), for render/renderer.rs.
    fn mem(&mut self, addr: u32) -> Option<crate::render::renderer::Mem> {
        let s = self.surface(addr)?;
        ((s.width, s.height) == (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32)).then_some(crate::render::renderer::Mem { surface: addr, pixels: s.pixels, pitch: s.pitch })
    }

    /// The back surface's memory for the location drawn behind the inventory (render/renderer/behind.rs).
    fn back(&mut self) -> Option<crate::render::renderer::Mem> {
        let back = self.surfaces.iter().find(|s| s.caps & DDSCAPS_BACKBUFFER != 0)?.addr;
        self.mem(back)
    }

    /// The location is drawn next, for behind the inventory; false when it can't be.
    pub fn begin_behind(&mut self) -> bool {
        let (Some(back), Some(r)) = (self.back(), self.metal.as_mut()) else { return false };
        r.begin_behind(back);
        true
    }

    /// The location for behind the inventory is drawn.
    pub fn end_behind(&mut self) {
        if let (Some(back), Some(r)) = (self.back(), self.metal.as_mut()) {
            r.end_behind(back);
        }
    }

    /// Back from drawing without Metal (the original's look in the window): the twins of the
    /// screen surfaces set up again from guest memory (render/renderer.rs, `forget_painted`).
    pub fn forget_painted(&mut self) {
        let addrs: Vec<u32> = self.surfaces.iter().filter(|s| s.caps & (DDSCAPS_FRONTBUFFER | DDSCAPS_BACKBUFFER) != 0).map(|s| s.addr).collect();
        let mems: Vec<_> = addrs.into_iter().filter_map(|a| self.mem(a)).collect();
        if let Some(r) = self.metal.as_mut() {
            r.forget_painted(&mems);
        }
    }

    /// The renderers there are: the one drawing and those set aside. A texture the game rewrites
    /// or releases is news to each.
    fn renderers(&mut self) -> impl Iterator<Item = &mut crate::render::renderer::Renderer> {
        [&mut self.metal, &mut self.aside, &mut self.hardware].into_iter().flatten()
    }

    /// Makes the original hardware look's renderer if there is none yet, waiting for its shaders if
    /// they are still being compiled; false if it can't be made.
    fn hardware_ready(&mut self) -> bool {
        if self.hardware.is_none() {
            use crate::render::renderer::{Renderer, Shaders};
            let shaders = match self.hardware_shaders.take() {
                Some(thread) => thread.join().unwrap_or_else(|_| Err("compiling its shaders failed".into())),
                None => Shaders::original(crate::game::widescreen::width() as usize),
            };
            match shaders.and_then(|shaders| Renderer::original(crate::state().hardware_look_height, shaders)) {
                Ok(r) => self.hardware = Some(r),
                Err(e) => eprintln!("gorky17: warning: the original hardware look: {e}"),
            }
        }
        self.hardware.is_some()
    }

    /// Whether the game set up Direct3D on Metal, so the original hardware look can be drawn.
    pub fn has_direct3d(&self) -> bool {
        self.metal.is_some() || self.aside.is_some()
    }

    /// The render target's and its Z-buffer's memory, for render/renderer.rs.
    fn target_mems(&mut self) -> Option<(crate::render::renderer::Mem, Option<crate::render::renderer::Mem>)> {
        let target = self.mem(self.render_target)?;
        let depth = self.attached_with(self.render_target, DDSCAPS_ZBUFFER).and_then(|z| self.mem(z));
        Some((target, depth))
    }

    /// Fills rectangles of the render target with `color` as a Direct3D target clear does:
    /// guest memory and the Metal twin (the menu's border, empty_locks.rs). False without
    /// Direct3D on Metal or a target.
    pub fn clear_target(&mut self, rects: &[[i32; 4]], color: u32) -> bool {
        if self.metal.is_none() {
            return false;
        }
        let Some((t, d)) = self.target_mems() else { return false };
        if let Some(s) = self.surface(self.render_target) {
            for r in rects {
                s.fill_rect(r[0], r[1], r[2], r[3], rgb565(color));
            }
        }
        self.metal.as_mut().expect("metal").clear(t, d, rects, 1, color, 0.0);
        true
    }

    /// The render target's and its Z-buffer's memory (the shadow maps' pass, render/shadows/map.rs).
    pub fn target_and_depth(&mut self) -> Option<(crate::render::renderer::Mem, Option<crate::render::renderer::Mem>)> {
        self.target_mems()
    }

    /// The render target's Z-buffer memory (the shadow map study, testing/studies.rs).
    pub fn depth_mem(&mut self) -> Option<crate::render::renderer::Mem> {
        self.target_mems().and_then(|(_, d)| d)
    }

    /// The first surface attached to `addr` whose caps include `caps`.
    fn attached_with(&mut self, addr: u32, caps: u32) -> Option<u32> {
        let attached = self.surface(addr)?.attached.clone();
        attached.into_iter().find(|&a| self.surface(a).is_some_and(|s| s.caps & caps == caps))
    }
}

impl Surface {
    /// Fills the rectangle (x1, y1)-(x2, y2), right and bottom edges excluded, clipped to the
    /// surface, with one 16-bit value.
    fn fill_rect(&self, x1: i32, y1: i32, x2: i32, y2: i32, value: u16) {
        let (x1, x2) = (x1.max(0) as u32, (x2.max(0) as u32).min(self.width));
        let (y1, y2) = (y1.max(0) as u32, (y2.max(0) as u32).min(self.height));
        if x2 <= x1 {
            return;
        }
        let row = vec![value; (x2 - x1) as usize];
        for y in y1..y2 {
            if let Some(dst) = Buffer::at(self.pixels + y * self.pitch + 2 * x1, 2 * (x2 - x1)) {
                dst.write_words(&row);
            }
        }
    }
}

/// A hash of a surface's pixels (row by row without the padding), for checking frames in
/// deterministic runs.
pub fn picture_hash(s: &Surface) -> u64 {
    (0..s.height).fold(HASH_START, |h, y| hash_row(h, &Buffer::at(s.pixels + y * s.pitch, s.width * 2).map(|b| b.read()).unwrap_or_default()))
}

const HASH_START: u64 = 0xcbf2_9ce4_8422_2325;

/// `hash` continued with a row's bytes: FNV-1a's step on 8 bytes at a time (every frame of a traced
/// run is hashed, and byte by byte that takes a good part of the frame's time), with the high half
/// folded back into the low one, as a multiplication carries a difference only upwards.
fn hash_row(hash: u64, row: &[u8]) -> u64 {
    row.chunks(8).fold(hash, |h, chunk| {
        let mut word = [0u8; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        let h = (h ^ u64::from_le_bytes(word)).wrapping_mul(0x0000_0100_0000_01b3);
        h ^ h >> 32
    })
}

/// A Direct3D color (0xAARRGGBB) as an RGB 565 pixel.
fn rgb565(color: u32) -> u16 {
    let (r, g, b) = ((color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff);
    ((r >> 3) << 11 | (g >> 2) << 5 | b >> 3) as u16
}

/// A depth from 0.0 (near) to 1.0 (far) as a 16-bit Z-buffer value.
fn depth16(z: f32) -> u16 {
    (z.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// The 16-bit RGB 565 pixel format as DDPIXELFORMAT's 8 words.
const RGB565: [u32; 8] = [0x20, DDPF_RGB, 0, MODE_BITS, RED_MASK, GREEN_MASK, BLUE_MASK, 0];
/// The texture formats we offer (EnumTextureFormats): the 16-bit ones Microsoft's software
/// device has, RGB 565, ARGB 1555, ARGB 4444. The game looks four formats up (RGB 332, an
/// 8-bit one, RGB 565, ARGB 4444) and takes the closest when one is missing.
const TEXTURE_FORMATS: [[u32; 8]; 3] = [
    RGB565,
    [0x20, DDPF_RGB | DDPF_ALPHAPIXELS, 0, 16, 0x7c00, 0x03e0, 0x001f, 0x8000],
    [0x20, DDPF_RGB | DDPF_ALPHAPIXELS, 0, 16, 0x0f00, 0x00f0, 0x000f, 0xf000],
];
/// The one depth format we offer: 16 bits, no stencil (the game takes the first 16-bit one).
const DEPTH16: [u32; 8] = [0x20, DDPF_ZBUFFER, 0, 16, 0, 0xffff, 0, 0];

/// Writes words at a pointer of ours (a pixel format block).
fn write_dwords(p: u32, words: &[u32]) {
    if let Some(b) = Buffer::at(p, 4 * words.len() as u32) {
        b.write_dwords(words);
    }
}

/// `N` words at a Windows pointer (a RECT, a D3DRECT); zeros for null.
fn read_words<const N: usize>(p: u32) -> [u32; N] {
    let words = Buffer::at(p, 4 * N as u32).map(|b| b.dwords()).unwrap_or_default();
    std::array::from_fn(|i| words.get(i).copied().unwrap_or(0))
}

/// Writes `bytes` at a pointer of ours (a block, a heap string).
fn write_at(p: u32, bytes: &[u8]) {
    if let Some(b) = Buffer::at(p, bytes.len() as u32) {
        b.write(bytes);
    }
}

/// Writes DDPIXELFORMAT's words into a structure (a pixel format block or a surface's).
fn write_format(format: &[u32; 8], word: impl Fn(u32) -> Var<u32>) {
    for (i, w) in format.iter().enumerate() {
        word(i as u32).set(*w);
    }
}

/// A Windows structure's `size` bytes set to zero (then filled in field by field).
fn clear(p: u32, size: u32) {
    if let Some(b) = Buffer::at(p, size) {
        b.fill(0);
    }
}

/// The display mode as a DDSURFACEDESC (`size` 0x6c, IDirectDraw) or DDSURFACEDESC2 (0x7c,
/// IDirectDraw4): the same fields up to 0x6c.
fn write_mode(p: u32, size: u32) {
    let Some(d) = at::<SurfaceDesc>(p) else { return };
    clear(p, size);
    d.size().set(size);
    d.flags().set(MODE_FLAGS);
    d.height().set(MODE_HEIGHT);
    d.width().set(MODE_WIDTH);
    d.pitch().set(MODE_WIDTH * MODE_BITS / 8); // bytes per row
    d.refresh_rate().set(60);
    write_format(&RGB565, |i| d.pixel_format(i));
}

/// A surface as a DDSURFACEDESC2: size, pitch, pixel format, caps, and `pixels` (0 unless
/// locked).
fn write_surface_desc(d: SurfaceDesc, size: u32, s: &Surface, pixels: u32) {
    clear(address_of(d), size);
    d.size().set(size);
    d.flags().set(DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PITCH | DDSD_PIXELFORMAT | if pixels != 0 { DDSD_LPSURFACE } else { 0 });
    d.height().set(s.height);
    d.width().set(s.width);
    d.pitch().set(s.pitch);
    d.surface().set(pixels);
    write_format(&s.format, |i| d.pixel_format(i));
    d.caps().set(s.caps);
}

/// A D3DDEVICEDESC: the software device's capabilities (`software`), or the empty hardware
/// description a software device has.
fn write_device_desc(d: DeviceDesc, software: bool) {
    clear(address_of(d), DEVICE_DESC_SIZE);
    d.size().set(DEVICE_DESC_SIZE);
    if software {
        d.flags().set(D3DDD_COLORMODEL | D3DDD_DEVICERENDERBITDEPTH);
        d.color_model().set(D3DCOLOR_RGB);
        d.render_bit_depth().set(DDBD_16); // the game checks 16 bits here
    }
}

/// The hardware device's D3DDEVICEDESC (the Direct3D path): what a good 1999 card reported, so
/// the game takes its full Direct3D path.
fn write_hardware_desc(d: DeviceDesc) {
    clear(address_of(d), DEVICE_DESC_SIZE);
    d.size().set(DEVICE_DESC_SIZE);
    // Color model, device caps, line and triangle caps, render and Z-buffer depths, max vertex count.
    d.flags().set(0x1 | 0x2 | 0x20 | 0x40 | 0x80 | 0x100 | 0x400);
    d.color_model().set(D3DCOLOR_RGB);
    // Device caps: TL vertices, DrawPrimitive, textures in video memory, hardware rasterization.
    d.dev_caps().set(0x1 | 0x10 | 0x40 | 0x200 | 0x400 | 0x800 | 0x2000 | 0x80000);
    for caps in [d.line_caps(), d.tri_caps()] {
        // D3DPRIMCAPS for lines and triangles: size, misc, raster, Z compare, source and
        // destination blend, alpha compare, shading, texture, filter, texture blend, addressing.
        let words: [u32; 14] = [0x38, 0x72, 0x71b1, 0xff, 0x1fff, 0x1fff, 0xff, 0xf_ffff, 0x0d, 0x0303_033f, 0xff, 0x1f, 0, 0];
        for (i, w) in words.iter().enumerate() {
            caps.word(i as u32).set(*w);
        }
    }
    d.render_bit_depth().set(DDBD_16);
    d.z_buffer_bit_depth().set(DDBD_16);
    d.max_vertex_count().set(0xffff);
    d.min_texture_width().set(1); // texture sizes 1..2048
    d.min_texture_height().set(1);
    d.max_texture_width().set(2048);
    d.max_texture_height().set(2048);
    d.max_texture_repeat().set(2048);
    d.max_texture_aspect_ratio().set(2048);
    d.fvf_caps().set(8); // up to 8 texture coordinates
    d.texture_op_caps().set((1 << 24) - 1); // every operation
    d.max_texture_blend_stages().set(8);
    d.max_simultaneous_textures().set(8);
}



/// Calls one of the game's enumeration callbacks; its result (1: go on, 0: stop).
fn callback(c: &mut WinCall, addr: u32, args: &[u32]) -> u32 {
    if crate::state().trace {
        eprintln!("  -> callback {addr:#x}");
    }
    c.callback(addr, args)
}

/// Runs the DDRAW.DLL function or method `name`. False if it isn't one of these.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    let Some(function) = name.strip_prefix("DDRAW.DLL!") else { return false };
    let s = crate::state();
    let (dd, heap) = (&mut s.ddraw, &mut s.k32.heap);
    match function {
        "DirectDrawEnumerateA" => {
            // (callback, context): one driver, the primary display (GUID null).
            let (cb, context) = (c.arg(0), c.arg(1));
            let description = dd.string(heap, "Primary Display Driver");
            let driver = dd.string(heap, "display");
            callback(c, cb, &[0, description, driver, context]);
            c.ret(2, DD_OK);
        }
        "DirectDrawCreate" => {
            // (driver GUID, out, outer unknown): an IDirectDraw for the primary display.
            let obj = dd.create(heap, Interface::DirectDraw);
            c.set_out(1, obj);
            c.ret(3, DD_OK);
        }
        _ => {
            let Some((interface, method)) = function.split_once("::") else { return false };
            return method_call(c, interface, method);
        }
    }
    true
}

/// A method of one of our objects (arg 0 is the object).
fn method_call(c: &mut WinCall, interface: &str, method: &str) -> bool {
    let s = crate::state();
    let (dd, heap) = (&mut s.ddraw, &mut s.k32.heap);
    let this = c.arg(0);
    let census = s.direct3d && s.trace;
    if census {
        *dd.census.entry(format!("{interface}::{method}")).or_default() += 1;
    }
    let Some(obj) = dd.object(this) else {
        eprintln!("gorky17: warning: {interface}::{method} on {this:#x}, not one of our objects");
        c.ret(1, DDERR_INVALIDOBJECT);
        return true;
    };
    match method {
        "QueryInterface" if obj.interface == Interface::Surface4 && read_guid(c.arg(1)) == IID_IDIRECT3DTEXTURE2 => {
            // (this, interface id, out): the surface as a texture (Direct3D path).
            let texture = dd.create(heap, Interface::Texture2);
            dd.textures.insert(texture, this);
            c.set_out(2, texture);
            c.ret(3, DD_OK);
        }
        "GetDDInterface" if interface == "IDirectDrawSurface4" => {
            // (this, out): the DirectDraw object that made the surface: the live IDirectDraw4,
            // with a reference for the caller.
            let owner = dd.objects.iter_mut().rev().find(|o| o.interface == Interface::DirectDraw4 && o.refs > 0);
            let addr = owner.map(|o| {
                o.refs += 1;
                o.addr
            });
            c.set_out(1, addr.unwrap_or(0));
            c.ret(2, if addr.is_some() { DD_OK } else { DDERR_INVALIDOBJECT });
        }
        "QueryInterface" => {
            // (this, interface id, out). The DirectDraw objects and Direct3D are one object on
            // Windows, so each gives the others.
            let iid = read_guid(c.arg(1));
            let family = Interface::DIRECTDRAW_FAMILY.contains(&obj.interface);
            match Interface::from_iid(&iid).filter(|_| family) {
                Some(wanted) => {
                    let obj = dd.create(heap, wanted);
                    c.set_out(2, obj);
                    c.ret(3, DD_OK);
                }
                // Screen brightness (gamma ramps), asked of the primary surface: not offered,
                // and the game goes on without it.
                None if iid == IID_IDIRECTDRAWGAMMACONTROL => {
                    if s.trace {
                        eprintln!("  {interface}::QueryInterface: IDirectDrawGammaControl not offered (no brightness control yet)");
                    }
                    c.set_out(2, 0u32);
                    c.ret(3, E_NOINTERFACE);
                }
                None => {
                    eprintln!("gorky17: warning: {interface}::QueryInterface: interface {} not known yet", guid_text(&iid));
                    c.set_out(2, 0u32);
                    c.ret(3, E_NOINTERFACE);
                }
            }
        }
        "AddRef" => {
            obj.refs += 1;
            let refs = obj.refs;
            c.ret(1, refs);
        }
        "Release" => {
            // The object stays in memory at 0 references (nothing reuses it), so a late call is
            // still caught as a method of a released object in the trace.
            obj.refs = obj.refs.saturating_sub(1);
            let refs = obj.refs;
            if refs == 0 && s.trace {
                eprintln!("  {} object at {this:#x} released", obj.interface.name());
            }
            if refs == 0 {
                dd.renderers().for_each(|r| r.forget_texture(this)); // a texture's surface: its GPU copies go too
            }
            c.ret(1, refs);
        }
        "GetCaps" if interface == "IDirectDraw4" => {
            // (this, hardware caps, emulation caps): DDCAPS, size set by the game.
            for (n, hardware) in [(1, true), (2, false)] {
                let Some(caps) = c.arg_at::<DdCaps>(n) else { continue };
                let size = caps.size().get();
                if let Some(b) = c.arg_buffer(n, size) {
                    b.part(4, size.saturating_sub(4)).fill(0);
                }
                if hardware {
                    caps.caps2().set(DDCAPS2_CANRENDERWINDOWED);
                    // The Direct3D path: stretching blits, so the game zooms with a `Blt` that
                    // Metal draws at the window's resolution (zoom.rs).
                    if s.direct3d && !s.software_zoom {
                        caps.caps().set(DDCAPS_BLTSTRETCH);
                    }
                }
            }
            c.ret(3, DD_OK);
        }
        "EnumDisplayModes" if interface == "IDirectDraw4" => {
            // (this, flags, filter, context, callback): the one mode.
            let (context, cb) = (c.arg(3), c.arg(4));
            let mode = dd.block(heap, "display mode", SURFACE_DESC2_SIZE, |_| {});
            write_mode(mode, SURFACE_DESC2_SIZE); // fresh for every call: the callback may change it
            callback(c, cb, &[mode, context]);
            c.ret(5, DD_OK);
        }
        "GetDisplayMode" if interface == "IDirectDraw" || interface == "IDirectDraw4" => {
            // (this, desc): the desktop's mode, in the size the game set (0x6c or 0x7c).
            let p = c.arg(1);
            let size = c.arg_at::<SurfaceDesc>(1).map_or(0, |d| d.size().get());
            if size == SURFACE_DESC_SIZE || size == SURFACE_DESC2_SIZE {
                write_mode(p, size);
                c.ret(2, DD_OK);
            } else {
                c.ret(2, DDERR_INVALIDPARAMS);
            }
        }
        "EnumDevices" if interface == "IDirect3D3" => {
            // (this, callback, context): callback(GUID, description, name, hardware desc,
            // software desc, context) per device, until it returns 0. Unless --no-metal, first a
            // hardware device (drawn on Metal); always Microsoft's software device,
            // which the game copies into its Software Renderer entry.
            let (cb, context) = (c.arg(1), c.arg(2));
            let mut devices = Vec::new();
            if s.direct3d {
                let device = dd.block(heap, "HAL device GUID", 16, |p| write_at(p, &IID_IDIRECT3DHALDEVICE));
                let description = dd.string(heap, "Metal");
                let name = dd.string(heap, "Direct3D HAL");
                let hal = dd.block(heap, "HAL device hardware desc", DEVICE_DESC_SIZE, |_| {});
                let hel = dd.block(heap, "HAL device software desc", DEVICE_DESC_SIZE, |_| {});
                write_hardware_desc(at(hal).expect("block"));
                write_device_desc(at(hel).expect("block"), false);
                devices.push([device, description, name, hal, hel, context]);
            }
            let device = dd.block(heap, "RGB device GUID", 16, |p| write_at(p, &IID_IDIRECT3DRGBDEVICE));
            let description = dd.string(heap, "Microsoft Direct3D RGB Software Emulation");
            let name = dd.string(heap, "RGB Emulation");
            let hal = dd.block(heap, "RGB device hardware desc", DEVICE_DESC_SIZE, |_| {});
            let hel = dd.block(heap, "RGB device software desc", DEVICE_DESC_SIZE, |_| {});
            write_device_desc(at(hal).expect("block"), false);
            write_device_desc(at(hel).expect("block"), true);
            devices.push([device, description, name, hal, hel, context]);
            for d in devices {
                if callback(c, cb, &d) == 0 {
                    break;
                }
            }
            c.ret(3, DD_OK);
        }
        "SetCooperativeLevel" if interface == "IDirectDraw4" => {
            // (this, window, level): recorded; the Mac window stays a window (decided).
            let (window, level) = (c.arg(1), c.arg(2));
            dd.cooperative_level = (level, window);
            if s.trace {
                eprintln!("  cooperative level {level:#x} for window {window:#x}");
            }
            c.ret(3, DD_OK);
        }
        "TestCooperativeLevel" if interface == "IDirectDraw4" => {
            // (this): DD_OK, the game still owns its screen (on Windows another program could
            // take it and lose the surfaces; here nothing can).
            c.ret(1, DD_OK);
        }
        "SetDisplayMode" if interface == "IDirectDraw4" => {
            // (this, width, height, bits, refresh rate, flags): only the one mode; the Mac's
            // screen isn't changed.
            let (w, h, bits) = (c.arg(1), c.arg(2), c.arg(3));
            let ok = (w, h, bits) == (MODE_WIDTH, MODE_HEIGHT, MODE_BITS);
            if !ok {
                eprintln!("gorky17: warning: SetDisplayMode {w}x{h}x{bits}: only {MODE_WIDTH}x{MODE_HEIGHT}x{MODE_BITS} exists");
            } else if s.trace {
                eprintln!("  display mode {w}x{h}x{bits}");
            }
            c.ret(6, if ok { DD_OK } else { DDERR_INVALIDMODE });
        }
        "CreateSurface" if interface == "IDirectDraw4" => {
            // (this, DDSURFACEDESC2, out, outer unknown).
            let Some(desc) = c.arg_at::<SurfaceDesc>(1).filter(|d| d.size().get() == SURFACE_DESC2_SIZE) else {
                c.ret(4, DDERR_INVALIDPARAMS);
                return true;
            };
            let flags = desc.flags().get();
            let caps = if flags & DDSD_CAPS != 0 { desc.caps().get() } else { 0 };
            let format = match (flags & DDSD_PIXELFORMAT != 0, caps & DDSCAPS_ZBUFFER != 0) {
                (true, _) => std::array::from_fn(|i| desc.pixel_format(i as u32).get()),
                (false, true) => DEPTH16, // a Z-buffer without a format: our one depth format
                (false, false) => RGB565,
            };
            let (width, height) = if caps & DDSCAPS_PRIMARYSURFACE != 0 {
                (crate::game::widescreen::width(), MODE_HEIGHT) // the primary is the screen
            } else if flags & (DDSD_WIDTH | DDSD_HEIGHT) == DDSD_WIDTH | DDSD_HEIGHT {
                // A screen-sized surface (the windowed back buffer, the Z-buffer) gets the
                // widescreen width too (widescreen.rs); Lock reports the frame's width.
                match (desc.width().get(), desc.height().get()) {
                    (MODE_WIDTH, MODE_HEIGHT) => (crate::game::widescreen::width(), MODE_HEIGHT),
                    size => size,
                }
            } else {
                eprintln!("gorky17: warning: CreateSurface without a size (flags {flags:#x}, caps {caps:#x})");
                c.ret(4, DDERR_INVALIDPARAMS);
                return true;
            };
            if format[3] != 16 {
                eprintln!("gorky17: warning: CreateSurface: {}-bit surfaces not supported yet", format[3]);
                c.ret(4, DDERR_UNSUPPORTED);
                return true;
            }
            // A flipping chain: the primary is the front buffer, with back buffers attached.
            let chain = caps & (DDSCAPS_FLIP | DDSCAPS_COMPLEX) == DDSCAPS_FLIP | DDSCAPS_COMPLEX;
            let back_buffers = if chain && flags & DDSD_BACKBUFFERCOUNT != 0 { desc.back_buffer_count().get() } else { 0 };
            let front_caps = if back_buffers > 0 { caps | DDSCAPS_FRONTBUFFER } else { caps };
            let surface = dd.create_surface(heap, width, height, front_caps, format);
            let mut last = surface;
            for _ in 0..back_buffers {
                let back_caps = (caps & !(DDSCAPS_PRIMARYSURFACE | DDSCAPS_FRONTBUFFER)) | DDSCAPS_BACKBUFFER;
                let back = dd.create_surface(heap, width, height, back_caps, format);
                dd.surface(last).expect("surface").attached.push(back);
                last = back;
            }
            c.set_out(2, surface);
            c.ret(4, DD_OK);
        }
        "CreateClipper" if interface == "IDirectDraw4" => {
            // (this, flags, out, outer unknown).
            let clipper = dd.create(heap, Interface::Clipper);
            c.set_out(2, clipper);
            c.ret(4, DD_OK);
        }
        "SetHWnd" if interface == "IDirectDrawClipper" => {
            // (this, flags, window): clipping to the window; nothing to do in our one window.
            c.ret(3, DD_OK);
        }
        "GetAttachedSurface" if interface == "IDirectDrawSurface4" => {
            // (this, DDSCAPS2, out): the first attached surface with all the asked caps.
            let wanted = c.arg_at::<Var<u32>>(1).map_or(0, |caps| caps.get());
            match dd.attached_with(this, wanted) {
                Some(a) => {
                    if let Some(o) = dd.object(a) {
                        o.refs += 1;
                    }
                    c.set_out(2, a);
                    c.ret(3, DD_OK);
                }
                None => {
                    c.set_out(2, 0u32);
                    c.ret(3, DDERR_NOTFOUND);
                }
            }
        }
        "AddAttachedSurface" if interface == "IDirectDrawSurface4" => {
            // (this, surface): the Z-buffer onto the render target.
            let other = c.arg(1);
            if let Some(o) = dd.object(other) {
                o.refs += 1;
            }
            if let Some(surface) = dd.surface(this) {
                surface.attached.push(other);
            }
            c.ret(2, DD_OK);
        }
        "GetSurfaceDesc" if interface.starts_with("IDirectDrawSurface") => {
            // (this, DDSURFACEDESC2): size, row length, pixel format and caps; no memory address
            // (that comes with Lock).
            let Some(surface) = dd.surface(this) else {
                c.ret(2, DDERR_INVALIDOBJECT);
                return true;
            };
            let Some((d, size)) = c.arg_at::<SurfaceDesc>(1).map(|d| (d, d.size().get())).filter(|&(_, size)| size == SURFACE_DESC_SIZE || size == SURFACE_DESC2_SIZE) else {
                c.ret(2, DDERR_INVALIDPARAMS);
                return true;
            };
            write_surface_desc(d, size, surface, 0);
            c.ret(2, DD_OK);
        }
        "Lock" if interface.starts_with("IDirectDrawSurface") => {
            // (this, rect or null, DDSURFACEDESC2, flags, event): the pixels' address, at the
            // rectangle's top-left corner if one is given; the game then reads and writes them
            // directly. Nothing else uses the memory meanwhile, so no waiting (DDLOCK_WAIT).
            let rect = c.arg_at::<Rect>(1);
            // Direct3D on Metal: the GPU's picture into guest memory first (render/renderer.rs).
            if let (Some(m), Some((_, d))) = (dd.mem(this), dd.target_mems()) {
                if let Some(r) = dd.metal.as_mut() {
                    r.lock(m, d);
                }
            }
            let Some(surface) = dd.surface(this) else {
                c.ret(5, DDERR_INVALIDOBJECT);
                return true;
            };
            let Some((d, size)) = c.arg_at::<SurfaceDesc>(2).map(|d| (d, d.size().get())).filter(|&(_, size)| size == SURFACE_DESC_SIZE || size == SURFACE_DESC2_SIZE) else {
                c.ret(5, DDERR_INVALIDPARAMS);
                return true;
            };
            let (x, y) = rect.map_or((0, 0), |r| (r.left().get() as u32, r.top().get() as u32));
            let bytes = surface.format[3] / 8;
            let address = surface.pixels + y * surface.pitch + x * bytes;
            write_surface_desc(d, size, surface, address);
            if surface.width == crate::game::widescreen::width() && surface.height == MODE_HEIGHT && crate::game::widescreen::enabled() {
                // The screen's surfaces: the game draws the frame's width (widescreen.rs).
                d.width().set(crate::game::widescreen::active());
            }
            surface.locks += 1;
            c.ret(5, DD_OK);
        }
        "Unlock" if interface.starts_with("IDirectDrawSurface") => {
            // (this, rect or null). The game also draws straight onto the screen (the primary
            // surface): the videos (play_video, f_00436ae0, locks it through f_004080c0). On
            // Windows that shows at once; here the window gets the picture when the primary is
            // unlocked.
            // Direct3D on Metal: what the game drew goes into the GPU's picture (render/renderer.rs);
            // a texture's surface is uploaded again.
            match (dd.mem(this), dd.target_mems()) {
                (Some(mem), Some((t, d))) => {
                    if let Some(r) = dd.metal.as_mut() {
                        r.unlock(mem, t, d);
                    }
                }
                (None, _) => dd.renderers().for_each(|r| r.texture_rewritten(this)),
                _ => {}
            }
            if let Some(surface) = dd.surface(this) {
                surface.locks = surface.locks.saturating_sub(1);
                if surface.caps & DDSCAPS_PRIMARYSURFACE != 0 && surface.locks == 0 {
                    let (pixels, pitch, w, h) = (surface.pixels, surface.pitch, surface.width, surface.height);
                    dd.screen_updates += 1;
                    crate::platform::mac::cursor::screen_shown();
                    if (w, h) == (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32) {
                        // A video the game drew (line-doubled or 1:1) goes with its picture (display.rs, the
                        // video layer).
                        let width = crate::platform::mac::display::picture_width(pitch);
                        let frame = crate::platform::mac::display::read_picture_sized(pixels, pitch, width);
                        // F1 during a video (no `draw_screen` runs): the original's look shows the game's
                        // own picture, without the layer (comparison_shots.rs, original_look.rs).
                        if s.amstream.playing_picture().is_some() {
                            crate::game::menus::comparison_shots::before_draw();
                        }
                        let video = s.amstream.playing_picture().filter(|_| !crate::render::original_look::shown()).and_then(|(surface, full, full_width, full_height, source)| {
                            let v = dd.surface(surface)?;
                            let (vw, vh) = (v.width as usize, v.height as usize);
                            let picture = crate::platform::mac::display::read_picture_sized_rows(v.pixels, v.pitch, vw, vh);
                            let mut found = crate::platform::mac::display::find_video_picture(&frame, width, &picture, (full, full_width, full_height), source, vw, vh)?;
                            found.caption = crate::render::caption::video_letters();
                            Some(found)
                        });
                        if s.trace && video.is_some() != dd.video_layer {
                            eprintln!("  video layer {} at screen {}", if video.is_some() { "on" } else { "off" }, dd.screen_updates);
                        }
                        dd.video_layer = video.is_some();
                        if let (Some(folder), Some(v)) = (s.save_screens.as_deref(), video.as_ref()) {
                            if crate::save_now(s.screens_every, s.screens_from, dd.screen_updates) {
                                crate::platform::mac::display::save_video_window(&folder.join(format!("window_{:06}.png", dd.screen_updates)), &frame, width, v);
                            }
                        }
                        // The loading spinner, which the window draws again (loading.rs).
                        let spinner = crate::game::menus::loading::shown();
                        if let (Some(folder), Some(spinner)) = (s.save_screens.as_deref(), spinner.as_deref()) {
                            if crate::save_now(s.screens_every, s.screens_from, dd.screen_updates) {
                                crate::platform::mac::display::save_picture_window(&folder.join(format!("window_{:06}.png", dd.screen_updates)), &frame, width, spinner);
                            }
                        }
                        crate::platform::mac::display::submit_screen(frame, width, video, spinner);
                    }
                    if s.trace {
                        let hash = picture_hash(dd.surface(this).expect("primary"));
                        eprintln!("  screen {}: picture {hash:016x}", dd.screen_updates);
                    }
                    if (w, h) == (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32) {
                        save_picture(s.save_screens.as_deref().filter(|_| crate::save_now(s.screens_every, s.screens_from, dd.screen_updates)), "screen", dd.screen_updates, pixels, pitch);
                    }
                }
            }
            c.ret(2, DD_OK);
        }
        "IsLost" | "Restore" if interface == "IDirectDrawSurface4" => {
            // (this): our surfaces live in guest memory and are never lost. `present_frame`
            // (f_00407e40) asks the hardware zoom's surface every frame.
            c.ret(1, DD_OK);
        }
        "Blt" if interface == "IDirectDrawSurface4" => {
            // (this, destination rect, source surface, source rect, flags, DDBLTFX): only what
            // the game's hardware zoom does (`zoom_present`, zoom.rs): a rectangle of a surface
            // stretched over the whole of this one, no effects.
            let (dest_rect, source, source_rect, flags, fx) = (c.arg(1), c.arg(2), c.arg(3), c.arg(4), c.arg(5));
            let sizes = (dd.surface(this).map(|s| (s.width, s.height)), dd.surface(source).map(|s| (s.width, s.height)));
            let (Some((dw, dh)), Some((sw, sh))) = sizes else {
                c.ret(6, DDERR_INVALIDOBJECT);
                return true;
            };
            if dest_rect != 0 || flags & !DDBLT_WAIT != 0 || fx != 0 {
                eprintln!("gorky17: warning: Blt with a destination rectangle, flags {flags:#x} or effects: not supported");
                c.ret(6, DDERR_UNSUPPORTED);
                return true;
            }
            // A screen surface is stretched over the frame's width only (widescreen.rs: the
            // first `active()` columns; the source rectangle is the camera's view of that frame).
            let wide = |w: u32, h: u32| (w, h) == (crate::game::widescreen::width(), MODE_HEIGHT);
            let dw = if wide(dw, dh) { crate::game::widescreen::active().min(dw) } else { dw };
            let rect = if source_rect != 0 { read_words::<4>(source_rect) } else { [0, 0, if wide(sw, sh) { crate::game::widescreen::active().min(sw) } else { sw }, sh] };
            let [x1, y1, x2, y2] = [rect[0].min(sw), rect[1].min(sh), rect[2].min(sw), rect[3].min(sh)];
            if x2 <= x1 || y2 <= y1 {
                c.ret(6, DDERR_INVALIDPARAMS);
                return true;
            }
            match (dd.metal.is_some(), dd.mem(source), dd.mem(this), dd.target_mems()) {
                (true, Some(from), Some(to), Some((_, depth))) => {
                    // On Metal, into the destination's twin at full resolution.
                    let exact = crate::render::zoom::exact_rect([x1, y1, x2, y2]).unwrap_or([x1, y1, x2, y2].map(|v| v as f32));
                    let r = dd.metal.as_mut().expect("metal");
                    r.sync(from);
                    r.stretch(from, exact, [x1, y1, x2, y2], to, depth, dw, crate::render::background_plane::zoom_wide());
                }
                _ => {
                    // In guest memory: nearest neighbour.
                    let (from, to) = (dd.surface(source).map(|s| (s.pixels, s.pitch)).expect("source"), dd.surface(this).map(|s| (s.pixels, s.pitch)).expect("this"));
                    let row: Vec<u32> = (0..dw).map(|x| x1 + x * (x2 - x1) / dw).collect();
                    let lines: Vec<Vec<u16>> = (0..dh).map(|y| {
                        let sy = y1 + y * (y2 - y1) / dh;
                        let source = Buffer::at(from.0 + sy * from.1, 2 * x2).map(|b| b.words()).unwrap_or_default();
                        row.iter().map(|&sx| source.get(sx as usize).copied().unwrap_or(0)).collect()
                    }).collect();
                    for (y, line) in lines.iter().enumerate() {
                        if let Some(dst) = Buffer::at(to.0 + y as u32 * to.1, 2 * line.len() as u32) {
                            dst.write_words(line);
                        }
                    }
                }
            }
            c.ret(6, DD_OK);
        }
        "SetClipper" if interface == "IDirectDrawSurface4" => {
            // (this, clipper).
            let clipper = c.arg(1);
            if let Some(surface) = dd.surface(this) {
                surface.clipper = clipper;
            }
            c.ret(2, DD_OK);
        }
        "FindDevice" if interface == "IDirect3D3" => {
            // (this, D3DFINDDEVICESEARCH, D3DFINDDEVICERESULT): our one device, the software
            // "RGB Emulation"; its hardware description is empty, so the game keeps textures in
            // system memory.
            let Some(result) = c.arg_at::<FindDeviceResult>(2).filter(|r| r.size().get() == FIND_DEVICE_RESULT_SIZE) else {
                c.ret(3, DDERR_INVALIDPARAMS);
                return true;
            };
            let guid = address_of(result.guid());
            if s.direct3d {
                // The hardware device: the game then keeps textures in video memory.
                write_at(guid, &IID_IDIRECT3DHALDEVICE);
                write_hardware_desc(result.hardware());
                write_device_desc(result.software(), false);
            } else {
                write_at(guid, &IID_IDIRECT3DRGBDEVICE);
                write_device_desc(result.hardware(), false);
                write_device_desc(result.software(), true);
            }
            c.ret(3, DD_OK);
        }
        "EnumZBufferFormats" if interface == "IDirect3D3" => {
            // (this, device GUID, callback, context): one format, 16-bit depth.
            let (cb, context) = (c.arg(2), c.arg(3));
            let format = dd.block(heap, "Z-buffer format", 4 * PIXEL_FORMAT_WORDS, |_| {});
            write_dwords(format, &DEPTH16); // fresh for every call
            callback(c, cb, &[format, context]);
            c.ret(4, DD_OK);
        }
        "CreateDevice" if interface == "IDirect3D3" => {
            // (this, device GUID, render target, out, outer unknown).
            let (device, target) = (read_guid(c.arg(1)), c.arg(2));
            if ![IID_IDIRECT3DRGBDEVICE, IID_IDIRECT3DHALDEVICE].contains(&device) || dd.surface(target).is_none() {
                eprintln!("gorky17: warning: CreateDevice {} on {target:#x}: not our device or surface", guid_text(&device));
                c.ret(5, DDERR_INVALIDPARAMS);
                return true;
            }
            let obj = dd.create(heap, Interface::Device3);
            dd.render_target = target;
            if s.direct3d && dd.metal.is_none() {
                match crate::render::renderer::Renderer::new(s.affine_textures, s.direct3d_scale, if s.smaa { 1 } else { s.msaa }, s.filter) {
                    Ok(r) => {
                        dd.metal = Some(r);
                        let width = crate::game::widescreen::width() as usize;
                        dd.hardware_shaders = Some(std::thread::spawn(move || crate::render::renderer::Shaders::original(width)));
                        if s.shadow_maps {
                            crate::render::shadows::map::compile_ahead();
                        }
                    }
                    Err(e) => {
                        eprintln!("gorky17: fatal: Direct3D on Metal: {e}");
                        std::process::exit(1);
                    }
                }
            }
            c.set_out(3, obj);
            c.ret(5, DD_OK);
        }
        "EvictManagedTextures" if interface == "IDirect3D3" => {
            // (this): free_all_textures (f_0040a330) calls it before a level loads. Our software
            // device keeps no managed textures, so there is nothing to evict.
            c.ret(1, DD_OK);
        }
        "CreateViewport" if interface == "IDirect3D3" => {
            // (this, out, outer unknown).
            let obj = dd.create(heap, Interface::Viewport3);
            c.set_out(1, obj);
            c.ret(3, DD_OK);
        }
        "GetCaps" if interface == "IDirect3DDevice3" => {
            // (this, hardware desc, software desc): as FindDevice reports the device.
            for (n, software) in [(1, false), (2, true)] {
                if let Some(d) = c.arg_at::<DeviceDesc>(n).filter(|d| d.size().get() == DEVICE_DESC_SIZE) {
                    write_device_desc(d, software);
                }
            }
            c.ret(3, DD_OK);
        }
        "EnumTextureFormats" if interface == "IDirect3DDevice3" => {
            // (this, callback, context): callback(DDPIXELFORMAT, context) per format, until it
            // returns 0.
            let (cb, context) = (c.arg(1), c.arg(2));
            let format = dd.block(heap, "texture format", 4 * PIXEL_FORMAT_WORDS, |_| {});
            for f in TEXTURE_FORMATS {
                write_dwords(format, &f);
                if callback(c, cb, &[format, context]) == 0 {
                    break;
                }
            }
            c.ret(3, DD_OK);
        }
        "GetRenderTarget" if interface == "IDirect3DDevice3" => {
            // (this, out): the surface it draws into, with a reference for the caller.
            let target = dd.render_target;
            if let Some(o) = dd.object(target) {
                o.refs += 1;
            }
            c.set_out(1, target);
            c.ret(2, DD_OK);
        }
        "SetRenderState" if interface == "IDirect3DDevice3" => {
            // (this, state, value): kept. The game sets some even with the Software Renderer
            // (texture addressing, f_0040a400), which then draws with its own code.
            let (state, value) = (c.arg(1), c.arg(2));
            dd.render_states.insert(state, value);
            if census {
                *dd.census.entry(format!("  SetRenderState {state} = {value:#x}")).or_default() += 1;
            }
            if s.trace {
                super::trace_line(format_args!("  render state {state} = {value:#x}"));
            }
            c.ret(3, DD_OK);
        }
        "GetRenderState" if interface == "IDirect3DDevice3" => {
            // (this, state, out): the value last set, 0 if never set.
            let state = c.arg(1);
            c.set_out(2, dd.render_states.get(&state).copied().unwrap_or(0));
            c.ret(3, DD_OK);
        }
        "AddViewport" | "SetCurrentViewport" if interface == "IDirect3DDevice3" => {
            // (this, viewport): one viewport, always current.
            c.ret(2, DD_OK);
        }
        "Flip" if interface == "IDirectDrawSurface4" => {
            // (this, override, flags): shows the back buffer. As on Windows, the surfaces swap
            // their memory: the front buffer object now holds the finished picture and the back
            // buffer object the old one, which the game draws over next. The finished picture
            // goes to the Mac window (display.rs, Metal).
            let (target, flags) = (c.arg(1), c.arg(2));
            let back = if target != 0 { Some(target) } else { dd.attached_with(this, DDSCAPS_BACKBUFFER) };
            let (Some(back), true) = (back, dd.surface(this).is_some()) else {
                c.ret(3, DDERR_NOTFOUND);
                return true;
            };
            // A second drawing of the same moment (render/original_look.rs): saved, not shown, nothing swapped.
            let twin = TWIN_PICTURE.lock().unwrap().take();
            if let Some(twin) = twin {
                if let Some(b) = dd.surface(back) {
                    let (pixels, pitch) = (b.pixels, b.pitch);
                    match twin {
                        // The original hardware look: from its renderer.
                        twin if dd.metal.is_some() => {
                            if let (Some(b), Some((_, d))) = (dd.mem(back), dd.target_mems()) {
                                dd.metal.as_mut().expect("metal").original_twin(twin, b, d);
                            }
                        }
                        Twin::Save(path) => {
                            save_shown(&path, 0, pixels, pitch, None, crate::game::widescreen::active(), false);
                            eprintln!("gorky17: software twin saved at frame {}: {}", dd.frames, path.display());
                        }
                        Twin::Keep => {
                            let w = crate::game::widescreen::NARROW as usize;
                            *TWIN_KEPT.lock().unwrap() = Some(crate::platform::mac::display::FadePicture::Memory(crate::platform::mac::display::read_picture_sized(pixels, pitch, w)));
                        }
                    }
                }
                c.ret(3, DD_OK);
                return true;
            }
            // DDFLIP_WAIT (1, which the game always passes): Windows shows the new picture at the
            // screen's next refresh, so the game draws one frame per refresh. Here the display's
            // own next refresh (vsync.rs), or where it isn't pacing us, deterministic runs and
            // with --no-vsync, the clock's 60 Hz (deterministic: moves on to it).
            // How long the frame waits here (the fps overlay's VSYNC, fps_overlay.rs).
            let waiting = std::time::Instant::now();
            if !s.clock.is_deterministic() {
                crate::platform::mac::vsync::background_pause();
            }
            // In the background the display link runs at 10 Hz, slower than `wait` gives up (vsync.rs QUIET): the 100 ms pause above paces the frames and the timer lines them up.
            let display = if s.clock.is_deterministic() || s.timer_flip || crate::platform::mac::window::in_background() { None } else { crate::platform::mac::vsync::wait() };
            let (refresh, at) = match display {
                Some((number, at)) => (number, s.clock.since_start(at)),
                None => s.clock.wait_for_refresh(),
            };
            // The refresh's time, for blending between ticks (frame_time.rs).
            s.frame_at = (!s.clock.is_deterministic()).then_some(at);
            let waited = waiting.elapsed();
            crate::testing::pacing::frame(dd.frames, waiting, waited);
            crate::platform::mac::cursor::frame_finished();
            crate::platform::mac::trap::game_frame();
            crate::platform::mac::autorelease::next_frame();
            crate::render::shadows::map::end_frame();
            // The original's looks shown in the window (render/original_look.rs) draw without the
            // port's renderer: their frames are shown from the back buffer and nothing swaps, so that the GPU's
            // pictures (which swap only with Metal) still belong to the same surfaces when the port's
            // look returns. Swapped, after an odd number of them the port's frames went to the twin
            // of the other surface: the first frame back showed an old picture, and the background
            // was taken for the interface pass (no MetalFX).
            let keep = crate::render::original_look::drawing();
            if !keep {
                let front_pixels = dd.surface(this).expect("front").pixels;
                let back_pixels = dd.surface(back).map(|b| std::mem::replace(&mut b.pixels, front_pixels));
                let Some(back_pixels) = back_pixels else {
                    c.ret(3, DDERR_NOTFOUND);
                    return true;
                };
                dd.surface(this).expect("front").pixels = back_pixels;
            }
            let shown = if keep { back } else { this };
            dd.frames += 1;
            let frame = dd.frames;
            let wanted = PICTURE_WANTED.lock().unwrap().take();
            crate::render::scenery_light::new_frame();
            crate::render::lights::new_frame();
            if let Some(m) = dd.metal.as_mut() {
                m.mist_frame_over();
            }
            if let (true, true, Some(b), Some((_, d))) = (keep, dd.metal.is_some(), dd.mem(back), dd.target_mems()) {
                // The original hardware look: the picture just drawn, which guest memory gets too, as
                // the Software Renderer leaves it there (the game copies the screen for its fades).
                let r = dd.metal.as_mut().expect("metal");
                r.show_original(b, d);
                r.sync(b);
                if let Some(folder) = s.save_screens.as_deref().filter(|_| crate::save_now(s.screens_every, s.screens_from, dd.frames)) {
                    let path = folder.join(format!("frame_{:06}_hardware.png", dd.frames));
                    if let Err(e) = r.save_original(back, crate::game::widescreen::NARROW as usize, &path) {
                        eprintln!("gorky17: warning: {}: {e}", path.display());
                    }
                }
            } else if dd.metal.is_some() {
                // Direct3D on Metal: the GPU's pictures swap too; the front one is shown.
                if let (Some(f), Some(b), Some((_, d))) = (dd.mem(this), dd.mem(back), dd.target_mems()) {
                    let r = dd.metal.as_mut().expect("metal");
                    r.flip(f, b, d);
                    if s.trace_game || wanted.is_some() {
                        r.sync(f); // the trace's picture hash and a wanted picture read guest memory
                    }
                    if let Some(folder) = s.save_screens.as_deref().filter(|_| crate::save_now(s.screens_every, s.screens_from, dd.frames)) {
                        r.sync(f);
                        // The GPU's picture at full resolution too, next to the 640×480 one.
                        let path = folder.join(format!("frame_{:06}_full.png", dd.frames));
                        if let Err(e) = r.save_twin(this, &path, None) {
                            eprintln!("gorky17: warning: {}: {e}", path.display());
                        }
                    }
                }
            }
            crate::testing::fps_overlay::frame_done(waited);
            crate::render::upscale_model::headroom::frame(waiting, waited, if display.is_some() { crate::platform::mac::vsync::interval() } else { s.clock.period() });
            if let Some((x, y, length, frame)) = s.find_pixels.filter(|f| f.3 == dd.frames) {
                let _ = frame;
                let screens: Vec<(u32, u32)> = dd.surfaces.iter().filter(|t| t.caps & (DDSCAPS_FRONTBUFFER | DDSCAPS_BACKBUFFER) != 0).map(|t| (t.pixels, t.pixels + t.pitch * t.height)).collect();
                let f = dd.surface(this).expect("front");
                bridge::study::find_pixels(f.pixels, f.pitch, (x, y, length), &screens);
            }
            use crate::testing::save_repair::When;
            let due = |when: When| match when {
                When::Frame(frame) => frame == dd.frames,
                When::Turn => crate::testing::script_events::turns() > 0,
            };
            if s.repair_items.as_ref().is_some_and(|r| due(r.0)) {
                if let Some((_, actions)) = s.repair_items.take() {
                    crate::testing::save_repair::run(&actions);
                }
            }
            if s.dump_reach.contains(&dd.frames) {
                crate::testing::studies::dump_reach(dd.frames);
            }
            if s.dump_items.contains(&dd.frames) {
                crate::testing::studies::dump_items(dd.frames);
            }
            if s.level_up.contains(&dd.frames) {
                crate::testing::studies::level_up();
            }
            if s.panorama.contains(&dd.frames) {
                crate::testing::studies::panorama();
            }
            if s.victory.contains(&dd.frames) {
                crate::testing::studies::victory();
            }
            if s.game_over.contains(&dd.frames) {
                crate::testing::studies::game_over();
            }
            if let Some((first, last, folder)) = s.save_globals.as_ref().filter(|g| (g.0..=g.1).contains(&dd.frames)) {
                let _ = (first, last);
                bridge::study::save_globals(folder, dd.frames);
            }
            let software = dd.metal.is_none();
            // The panel layer (widescreen.rs), taken with the picture: a copy for the saved one.
            let saving = s.save_screens.is_some() && crate::save_now(s.screens_every, s.screens_from, dd.frames);
            let layer = (saving || wanted.is_some()).then(crate::platform::mac::display::layer_copy).flatten();
            SHOWN_WIDTH.store(crate::game::widescreen::active(), std::sync::atomic::Ordering::Relaxed);
            let front = dd.surface(shown).expect("front");
            if let Some(path) = wanted {
                if (front.width, front.height) != (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32) {
                    // Not a screen frame (a video's, a menu's of another size): the next one.
                    *PICTURE_WANTED.lock().unwrap() = Some(path);
                } else if crate::game::menus::loading_fade::game_level() > 0.0 {
                    // The location still fading in (a battle entered from a save starts during
                    // it, the frame a third as bright in a window): the first frame after it.
                    *PICTURE_WANTED.lock().unwrap() = Some(path);
                } else {
                    save_shown(&path, front.addr, front.pixels, front.pitch, layer.as_ref(), crate::game::widescreen::active(), false);
                    eprintln!("gorky17: picture saved at frame {frame}: {}", path.display());
                }
            }
            if (front.width, front.height) == (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32) && software {
                crate::platform::mac::display::submit(front.pixels, front.pitch);
            }
            if (front.width, front.height) == (crate::game::widescreen::width(), crate::platform::mac::display::HEIGHT as u32) {
                let (addr, pixels, pitch) = (front.addr, front.pixels, front.pitch);
                save_picture(s.save_screens.as_deref().filter(|_| saving), "frame", dd.frames, pixels, pitch);
                if let (Some(folder), Some(layer), true) = (s.save_screens.as_deref(), layer.as_ref(), saving) {
                    // As the window shows it: the panel's layer over the frame (`shown_NNNNNN.png`).
                    save_shown(&folder.join(format!("shown_{:06}.png", dd.frames)), addr, pixels, pitch, Some(layer), crate::game::widescreen::active(), false);
                }
            }
            if s.trace_game {
                let hash = picture_hash(dd.surface(this).expect("front"));
                eprintln!("  frame {}: flags {flags:#x}, picture {hash:016x}, refresh {refresh}", dd.frames);
            }
            crate::platform::miles::frame_flipped();
            if dd.frames == 30 {
                match s.crash_test.as_deref() {
                    Some("panic") => panic!("--crash-test panic"),
                    Some("fault") => eprintln!("gorky17: read {}", bridge::windows::read_null()),
                    Some("fatal") => bridge::windows::fatal(0, "--crash-test fatal"),
                    Some("native") => eprintln!("gorky17: read {}", crate::platform::mac::crash_report::read_host_null()),
                    Some("abort") => std::process::abort(),
                    _ => {}
                }
            }
            let script_done = s.quit_after_script.is_some_and(|n| s.user32.script.is_empty() && s.user32.script_waits.frames_since(dd.frames) >= n);
            if script_done || s.quit_after_frames == Some(dd.frames) {
                eprintln!("gorky17: quitting after {} frames ({})", dd.frames, if script_done { "--quit-after-script" } else { "--quit-after-frames" });
                print_census();
                crate::platform::mac::cursor::print_check();
                crate::platform::miles::save_recording();
                std::process::exit(4);
            }
            c.ret(3, DD_OK);
        }
        "Clear2" if interface == "IDirect3DViewport3" => {
            // (this, rect count, D3DRECTs, flags, color, z, stencil): fills the rectangles of the
            // render target (D3DCLEAR_TARGET 1) with the color and of its Z-buffer
            // (D3DCLEAR_ZBUFFER 2) with the depth. No stencil (our depth format has none).
            let (count, rects, flags, color, z) = (c.arg(1), c.arg(2), c.arg(3), c.arg(4), f32::from_bits(c.arg(5)));
            let target = dd.render_target;
            let zbuffer = dd.attached_with(target, DDSCAPS_ZBUFFER);
            for i in 0..count {
                let [x1, y1, x2, y2] = read_words::<4>(rects + 16 * i).map(|v| v as i32);
                if flags & 1 != 0 {
                    if let Some(t) = dd.surface(target) {
                        t.fill_rect(x1, y1, x2, y2, rgb565(color));
                    }
                }
                if flags & 2 != 0 {
                    if let Some(zb) = zbuffer.and_then(|a| dd.surface(a)) {
                        zb.fill_rect(x1, y1, x2, y2, depth16(z));
                    }
                }
                if s.trace {
                    eprintln!("  clear {x1},{y1}-{x2},{y2} flags {flags:#x} color {color:#010x} z {z}");
                }
            }
            if let (Some((t, d)), true) = (dd.target_mems(), dd.metal.is_some()) {
                let rects: Vec<[i32; 4]> = (0..count).map(|i| read_words::<4>(rects + 16 * i).map(|v| v as i32)).collect();
                dd.metal.as_mut().expect("metal").clear(t, d, &rects, flags, color, z);
            }
            c.ret(7, DD_OK);
        }
        "SetViewport2" if interface == "IDirect3DViewport3" => {
            // (this, D3DVIEWPORT2: size, x, y, width, height, clip volume...): recorded.
            if let Some(v) = c.arg_at::<Viewport2>(1) {
                dd.viewport = [v.x().get(), v.y().get(), v.width().get(), v.height().get()];
            }
            if s.trace {
                let [x, y, w, h] = dd.viewport;
                eprintln!("  viewport {x},{y} {w}x{h}");
            }
            c.ret(2, DD_OK);
        }
        // (`direct3d` is off while the original hardware look is drawn, with a renderer of its own.)
        _ if (s.direct3d || dd.metal.is_some()) && census_args(interface, method).is_some() => {
            // The device's other calls: all counted in the census; the primitives drawn on
            // Metal, stage 0's texture, coordinate set and addressing remembered, the rest accepted.
            let n = census_args(interface, method).expect("checked");
            if method == "DrawPrimitive" || method == "DrawIndexedPrimitive" {
                // (this, type, vertex format, vertices, count, [indices, index count,] flags):
                // drawn on Metal (render/renderer.rs).
                let (kind, fvf, vertices, count) = (c.arg(1), c.arg(2), c.arg(3), c.arg(4));
                let indices: Option<Vec<u16>> = (method == "DrawIndexedPrimitive").then(|| c.arg_buffer(5, 2 * c.arg(6)).map(|b| b.words()).unwrap_or_default());
                let texture = dd.surface(dd.texture0).map(|t| crate::render::renderer::TextureSource { surface: t.addr, pixels: t.pixels, pitch: t.pitch, width: t.width, height: t.height, format: t.format, facing_arrow: crate::game::motion::facing_arrows::drawing() });
                let read = read_vertices(fvf, vertices, count, dd.texture_set);
                // The dots around the active hero's square: one line instead (square_marks.rs).
                let marks = read.as_deref().map_or(Draw::Keep, square_marks::replace);
                match (read, dd.target_mems()) {
                    // A character drawn for its picture (enemy_pictures.rs): recorded, not drawn.
                    (Some(v), _) if crate::render::enemy_pictures::recording() => {
                        if let (4, Some(own)) = (kind, indices) {
                            let (v, i) = crate::render::models::refine(kind, &v, Some(&own), c.arg(5), None, false).and_then(crate::render::models::Smoothed::mesh).unwrap_or((v, own));
                            crate::render::enemy_pictures::record(v, i, &dd.render_states, texture);
                        }
                    }
                    (Some(_), Some((t, d))) if !matches!(marks, Draw::Keep) => {
                        if let (Draw::Mesh(line), Some(m)) = (marks, dd.metal.as_mut()) {
                            m.draw(t, d, D3DPT_TRIANGLELIST, &line.points, Some(&line.triangles), &dd.render_states, None, Some((&line.covered.0, &line.covered.1)), None, None);
                        }
                    }
                    (Some(mut v), Some((t, d))) => {
                        if dd.texture_set == 1 {
                            crate::game::motion::shock_fade::dim_pass(&mut v);
                        }
                        crate::game::motion::area_markers::scale(&mut v);
                        if s.log_shadow {
                            crate::testing::studies::log_shadow_draw(kind, &v, indices.as_deref(), &dd.render_states);
                        }
                        // The port's shadows learn nothing from the original hardware look's drawing: its
                        // draws counted as samples moved the next frames' shadows.
                        if let Some(z) = d.as_ref().filter(|_| !crate::render::original_look::drawing()) {
                            crate::render::shadows::map::before_draw(z);
                        }
                        crate::render::shadows::map::collect(kind, &v, indices.as_deref(), &dd.render_states);
                        let wireframe = crate::render::models::wireframe_draw(kind, indices.as_deref(), c.arg(5));
                        let light = crate::render::scenery_light::light(kind, c.arg(5), &v);
                        let solid = dd.render_states.get(&D3DRENDERSTATE_ALPHABLENDENABLE).copied().unwrap_or(0) == 0;
                        let light = light.map(|l| match solid {
                            true => l,
                            // (Only an effect pass reads the second coordinates.)
                            false if dd.texture_set == 1 => l.over_body(),
                            false => l.see_through(),
                        });
                        let mut sources = crate::render::motion_blur::wanted().then(Vec::new);
                        let smoothed = crate::render::models::refine(kind, &v, indices.as_deref(), c.arg(5), sources.as_mut(), dd.metal.as_ref().is_some_and(|m| m.smooths_models()));
                        if sources.is_some() {
                            let drawn = match &smoothed {
                                Some(crate::render::models::Smoothed::Model(m)) => crate::render::motion_blur::Drawn::Model(m),
                                Some(crate::render::models::Smoothed::Mesh(v, i)) => crate::render::motion_blur::Drawn::Mesh(v, Some(i), sources.as_deref()),
                                None => crate::render::motion_blur::Drawn::Mesh(&v, indices.as_deref(), None),
                            };
                            crate::render::motion_blur::note_draw(kind, drawn, c.arg(5), &dd.render_states);
                        }
                        let mut states = dd.render_states.clone();
                        if wireframe {
                            states.insert(D3DRENDERSTATE_FILLMODE, D3DFILL_WIREFRAME);
                        }
                        if let Some(m) = dd.metal.as_mut() {
                            match (&smoothed, &indices) {
                                (Some(crate::render::models::Smoothed::Mesh(sv, si)), Some(original)) => m.draw(t, d, kind, sv, Some(si), &states, texture, Some((&v, original)), light, None),
                                (Some(crate::render::models::Smoothed::Model(model)), _) => m.draw(t, d, kind, &v, indices.as_deref(), &states, texture, None, light, Some(model)),
                                _ => m.draw(t, d, kind, &v, indices.as_deref(), &states, texture, None, light, None),
                            }
                        }
                    }
                    (None, _) if census => *dd.census.entry(format!("  {method}: vertex format {fvf:#x} not drawn")).or_default() += 1,
                    _ => {}
                }
            }
            if method.starts_with("Draw") {
                if census {
                    // (this, primitive type, vertex format, ...): counted by type and format.
                    let (kind, fvf) = (c.arg(1), c.arg(2));
                    let vertices = if method == "DrawPrimitive" || method == "DrawIndexedPrimitive" { c.arg(4) } else { 0 };
                    *dd.census.entry(format!("  {method} type {kind} fvf {fvf:#x}: calls")).or_default() += 1;
                    *dd.census.entry(format!("  {method} type {kind} fvf {fvf:#x}: vertices")).or_default() += vertices as u64;
                    if method == "DrawIndexedPrimitive" {
                        *dd.census.entry(format!("  {method} type {kind} fvf {fvf:#x}: indices")).or_default() += c.arg(6) as u64;
                    }
                }
            } else if method == "SetTextureStageState" {
                // (this, stage, state, value): stage 0's coordinate set and addressing are kept
                // (its addressing as the render states that are the same setting); the rest
                // counted only.
                let (stage, state, value) = (c.arg(1), c.arg(2), c.arg(3));
                if census {
                    *dd.census.entry(format!("  SetTextureStageState stage {stage} state {state} = {value:#x}")).or_default() += 1;
                }
                if stage == 0 {
                    match state {
                        // The low word is the set; the high word's flags (generated
                        // coordinates) the game never uses.
                        D3DTSS_TEXCOORDINDEX => dd.texture_set = value & 0xffff,
                        D3DTSS_ADDRESS => {
                            dd.render_states.insert(D3DRENDERSTATE_TEXTUREADDRESSU, value);
                            dd.render_states.insert(D3DRENDERSTATE_TEXTUREADDRESSV, value);
                        }
                        D3DTSS_ADDRESSU => _ = dd.render_states.insert(D3DRENDERSTATE_TEXTUREADDRESSU, value),
                        D3DTSS_ADDRESSV => _ = dd.render_states.insert(D3DRENDERSTATE_TEXTUREADDRESSV, value),
                        _ => {}
                    }
                }
            } else if method == "SetTexture" {
                let texture = c.arg(2);
                if c.arg(1) == 0 {
                    dd.texture0 = dd.textures.get(&texture).copied().unwrap_or(0);
                }
                if census {
                    let size = dd.textures.get(&texture).copied().and_then(|t| dd.surface(t)).map(|t| format!("{}x{} format {:#x}/{:#x}", t.width, t.height, t.format[1], t.format[3]));
                    *dd.census.entry(format!("  SetTexture stage {} {}", c.arg(1), size.unwrap_or_else(|| if texture == 0 { "none".into() } else { "unknown".into() }))).or_default() += 1;
                }
            }
            c.ret(n, DD_OK);
        }
        // Not yet: the bridge stops with "not implemented yet: DDRAW.DLL!I…::Method".
        _ => return false,
    }
    true
}

/// The number of arguments (with `this`) of the Direct3D methods the census arm takes (DirectX
/// 6 SDK). None: a method handled elsewhere.
fn census_args(interface: &str, method: &str) -> Option<u32> {
    let n = match (interface, method) {
        ("IDirect3DDevice3", "BeginScene" | "EndScene") => 1,
        ("IDirect3DDevice3", "SetClipStatus" | "GetClipStatus" | "ValidateDevice" | "Vertex" | "Index" | "End") => 2,
        ("IDirect3DDevice3", "SetTexture" | "GetTexture" | "SetLightState" | "GetLightState" | "SetTransform" | "GetTransform" | "MultiplyTransform") => 3,
        ("IDirect3DDevice3", "SetTextureStageState" | "GetTextureStageState" | "Begin") => 4,
        ("IDirect3DDevice3", "DrawPrimitive" | "DrawPrimitiveStrided" | "DrawPrimitiveVB" | "DrawIndexedPrimitiveVB" | "BeginIndexed") => 6,
        ("IDirect3DDevice3", "DrawIndexedPrimitive" | "DrawIndexedPrimitiveStrided") => 8,
        ("IDirect3DTexture2", "Load") => 2,
        ("IDirect3DTexture2", "GetHandle" | "PaletteChanged") => 3,
        ("IDirect3DViewport3", "Clear") => 4,
        _ => return None,
    };
    Some(n)
}

/// The game's vertices (flexible vertex format `fvf`) as render/renderer.rs takes them; None for
/// vertices that aren't pretransformed (D3DFVF_XYZRHW), which the game never sends.
fn read_vertices(fvf: u32, vertices: u32, count: u32, set: u32) -> Option<Vec<crate::render::renderer::Vertex>> {
    if fvf & 0xe != 0x4 {
        return None;
    }
    let (diffuse, specular, coordinates) = (fvf & 0x40 != 0, fvf & 0x80 != 0, (fvf >> 8) & 0xf);
    // In words: x, y, z, rhw, then the diffuse and specular colours if present, then the
    // texture coordinates (two floats each; the pair `set`, stage 0's, or the first if the
    // vertices have fewer).
    let stride = (4 + diffuse as u32 + specular as u32 + 2 * coordinates) as usize;
    let words = Buffer::at(vertices, 4 * stride as u32 * count)?.dwords();
    Some(
        words
            .chunks_exact(stride)
            .map(|v| {
                let f = |i: usize| f32::from_bits(v[i]);
                let mut at = 4;
                let mut next = |present: bool, default: u32| {
                    if present {
                        at += 1;
                        v[at - 1]
                    } else {
                        default
                    }
                };
                let d = next(diffuse, 0xffff_ffff);
                let s = next(specular, 0);
                let pair = if set < coordinates { at + 2 * set as usize } else { at };
                let (u, tv) = if coordinates > 0 { (f(pair), f(pair + 1)) } else { (0.0, 0.0) };
                crate::render::renderer::Vertex { x: f(0), y: f(1), z: f(2), rhw: f(3), diffuse: d, specular: s, u, v: tv }
            })
            .collect(),
    )
}

/// On the Direct3D path with --trace: the census of its calls, printed at the end of a run.
pub fn print_census() {
    let s = crate::state();
    if !s.direct3d || !s.trace {
        return;
    }
    eprintln!("gorky17: Direct3D census ({} frames):", s.ddraw.frames);
    for (k, n) in &s.ddraw.census {
        eprintln!("  {k}: {n}");
    }
}

/// Where to save the next frame shown, when one is wanted (`save_next_frame`).
static PICTURE_WANTED: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Saves the next frame flipped onto the screen as `path` (a 24-bit BMP), as the window shows it:
/// the game's picture (640×480, wider in widescreen) with the panel's layer over it (battle
/// replays' `picture.bmp`); while the location is fading in, the first frame after the fade.
pub fn save_next_frame(path: std::path::PathBuf) {
    *PICTURE_WANTED.lock().unwrap() = Some(path);
}

/// What the next Flip does with its picture instead of showing it (render/original_look.rs).
pub enum Twin {
    /// Saves it as this file (640 × 480; the original hardware look at its resolution).
    Save(std::path::PathBuf),
    /// Keeps it in `TWIN_KEPT`.
    Keep,
}
pub static TWIN_PICTURE: std::sync::Mutex<Option<Twin>> = std::sync::Mutex::new(None);
/// The picture of the last `Twin::Keep`.
pub static TWIN_KEPT: std::sync::Mutex<Option<crate::platform::mac::display::FadePicture>> = std::sync::Mutex::new(None);

/// Runs `draw` with the renderer of one of the original's looks in place of the port's: none for
/// the Software Renderer, or the look's own for the original hardware one (`hardware`). The
/// surfaces' guest memory is another drawing's, so that renderer takes nothing in it for what
/// it painted (`forget_painted`), and both count the window's frames on from each other. The device's
/// render states and texture are put back after, as the game's memory of them is
/// (original_look.rs): out of step, the port's next frames were drawn with the look's. False,
/// and nothing drawn, when the renderer can't be made.
pub fn draw_as(hardware: bool, draw: impl FnOnce()) -> bool {
    let dd = &mut crate::state().ddraw;
    if hardware && !dd.hardware_ready() {
        return false;
    }
    dd.aside = dd.metal.take();
    let states = (dd.render_states.clone(), dd.texture0, dd.texture_set);
    if hardware {
        dd.metal = dd.hardware.take();
        let frames = dd.aside.as_ref().map_or(0, |r| r.frames());
        if let Some(r) = dd.metal.as_mut() {
            r.go_on_from(frames);
        }
        dd.forget_painted();
    }
    draw();
    let dd = &mut crate::state().ddraw;
    if hardware {
        dd.hardware = dd.metal.take();
    }
    (dd.render_states, dd.texture0, dd.texture_set) = states;
    let frames = dd.hardware.as_ref().map_or(0, |r| r.frames());
    dd.metal = dd.aside.take();
    if let Some(r) = dd.metal.as_mut() {
        r.go_on_from(frames);
    }
    true
}

/// The width of the frame last flipped onto the screen (`widescreen::active` is the frame being
/// drawn's, which a frame sets only once it starts drawing).
static SHOWN_WIDTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The picture on the screen now, at the game's size (640×480, wider in widescreen): with the
/// interface on the GPU the frame as the window shows it, drawn from the front buffer's twin
/// (renderer.rs, `shown_picture`); else the front buffer, synced back from Metal, which holds
/// the whole interface. None before the screen is set up or while it is not a screen-sized
/// frame. Made once for each picture kept (a save's, a replay's), never per frame.
pub fn shown_picture() -> Option<(Vec<u16>, usize)> {
    let dd = &mut crate::state().ddraw;
    let front = dd.surfaces.iter().find(|s| s.caps & DDSCAPS_FRONTBUFFER != 0)?.addr;
    let mem = dd.mem(front)?;
    let w = (SHOWN_WIDTH.load(std::sync::atomic::Ordering::Relaxed) as usize).min(mem.pitch as usize / 2);
    if w == 0 {
        return None;
    }
    if shown_on_gpu() {
        return dd.metal.as_mut()?.shown_picture(front, w);
    }
    if let Some(r) = dd.metal.as_mut() {
        r.sync(mem);
    }
    Some((crate::platform::mac::display::read_picture_sized(mem.pixels, mem.pitch, w), w))
}

/// The frame shown has its interface drawn by the window, not in memory: Direct3D on Metal
/// with the interface on the GPU (render/pictures.rs).
pub fn shown_on_gpu() -> bool {
    crate::state().ddraw.metal.is_some() && crate::render::pictures::interface_enabled()
}

/// Saves the frame last flipped onto the screen as `path`, as wide as it was flipped: with
/// Direct3D on Metal as the window draws it at the GPU's full resolution (its interface, letters
/// and panel), else the game's picture with the panel's layer as the window shows it; the Mac's
/// cursor over either. False when there is no such frame yet.
pub fn save_shown_frame(path: &std::path::Path) -> bool {
    let dd = &mut crate::state().ddraw;
    let Some(front) = dd.surfaces.iter().find(|s| s.caps & DDSCAPS_FRONTBUFFER != 0).map(|s| (s.addr, s.pixels, s.pitch)) else {
        return false;
    };
    let result = match (dd.mem(front.0), dd.metal.as_mut()) {
        (Some(mem), Some(r)) => {
            r.sync(mem);
            r.save_twin(front.0, path, Some(SHOWN_WIDTH.load(std::sync::atomic::Ordering::Relaxed)))
        }
        _ => {
            let layer = crate::platform::mac::display::layer_copy();
            save_shown(path, front.0, front.1, front.2, layer.as_ref(), SHOWN_WIDTH.load(std::sync::atomic::Ordering::Relaxed), true);
            Ok(())
        }
    };
    result.inspect_err(|e| eprintln!("gorky17: warning: {}: {e}", path.display())).is_ok()
}

/// Saves a frame `width` wide as the window shows it, at the game's size: with the interface on
/// the GPU the twin of `surface` drawn as the window draws it (`shown_picture`); else the game's
/// picture and, when given, the panel's layer over it. `cursor`: the Mac's cursor over it too
/// (F2's and F3's pictures). Writes BMP when `path` ends in `.bmp` (replay `picture.bmp`), else
/// PNG. Written whole (a temporary file renamed).
fn save_shown(path: &std::path::Path, surface: u32, pixels: u32, pitch: u32, layer: Option<&crate::platform::mac::display::Layer>, width: u32, cursor: bool) {
    use crate::platform::mac::display::{read_picture_sized, save_bmp_sized, save_png_sized, with_layer};
    let w = (width as usize).min(pitch as usize / 2);
    let drawn = shown_on_gpu().then(|| crate::state().ddraw.metal.as_mut()?.shown_picture(surface, w)).flatten();
    let (mut shown, w) = drawn.unwrap_or_else(|| {
        let picture = read_picture_sized(pixels, pitch, w);
        (match layer {
            Some(layer) => with_layer(&picture, w, layer),
            None => picture,
        }, w)
    });
    if cursor {
        crate::platform::mac::cursor::draw_over_565(&mut shown, w);
    }
    let temporary = path.with_extension("tmp");
    let saved = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bmp")) {
        save_bmp_sized(&temporary, &shown, w)
    } else {
        save_png_sized(&temporary, &shown, w)
    };
    if let Err(e) = saved.and_then(|_| std::fs::rename(&temporary, path)) {
        eprintln!("gorky17: warning: can't save {}: {e}", path.display());
    }
}

/// With --save-screens: saves every 500th picture of a kind ("screen": drawn straight onto the
/// screen; "frame": flipped) as <folder>/<kind>_NNNNNN.png, to look at runs without a screen.
/// Saves a picture to `folder` (None: the caller decided not to, `crate::save_now`).
fn save_picture(folder: Option<&std::path::Path>, kind: &str, n: u32, pixels: u32, pitch: u32) {
    let Some(folder) = folder else { return };
    let file = folder.join(format!("{kind}_{n:06}.png"));
    let w = (crate::game::widescreen::active() as usize).min(pitch as usize / 2);
    if let Err(e) = crate::platform::mac::display::save_png_sized(&file, &crate::platform::mac::display::read_picture_sized(pixels, pitch, w), w) {
        eprintln!("gorky17: warning: can't save {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interfaces_and_guids() {
        // GUIDs as Windows writes them (checked against the game's own copies in .rdata,
        // which FindKnownGuids.py lists: IDirectDraw4, IDirect3D3, IDirect3DRGBDevice).
        assert_eq!(guid_text(&IID_IDIRECTDRAW4), "9c59509a-39bd-11d1-8c4a-00c04fd930c5");
        assert_eq!(guid_text(&IID_IDIRECT3D3), "bb223240-e72b-11d0-a9b4-00aa00c0993e");
        assert_eq!(guid_text(&IID_IDIRECT3DRGBDEVICE), "a4665c60-2673-11cf-a31a-00aa00b93356");
        assert_eq!(Interface::from_iid(&IID_IDIRECTDRAW4), Some(Interface::DirectDraw4));
        // Method slots the game calls (offset / 4): GetCaps 0x2c, EnumDisplayModes 0x20,
        // GetDisplayMode 0x30 on IDirectDraw4; EnumDevices 0xc on IDirect3D3.
        let dd4 = Interface::DirectDraw4.methods();
        assert_eq!((dd4.len(), dd4[0x2c / 4], dd4[0x20 / 4], dd4[0x30 / 4]), (28, "GetCaps", "EnumDisplayModes", "GetDisplayMode"));
        assert_eq!(Interface::Direct3D3.methods()[0xc / 4], "EnumDevices");
        // The renderer's setup (RendererSetup.c): SetCooperativeLevel 0x50, SetDisplayMode 0x54,
        // CreateSurface 0x18, CreateClipper 0x10 on IDirectDraw4; FindDevice 0x1c, CreateViewport
        // 0x18, CreateDevice 0x20, EnumZBufferFormats 0x28 on IDirect3D3; AddAttachedSurface 0xc,
        // GetAttachedSurface 0x30, SetClipper 0x70 on surfaces; SetHWnd 0x20 on clippers;
        // AddViewport 0x14, SetCurrentViewport 0x30 on the device; SetViewport2 0x44 on viewports.
        // And the draw calls the Direct3D path makes (DrawPrimitive 0x70, DrawIndexedPrimitive 0x74).
        let slot = |i: Interface, offset: usize| i.methods()[offset / 4];
        assert_eq!(
            [slot(Interface::DirectDraw4, 0x50), slot(Interface::DirectDraw4, 0x54), slot(Interface::DirectDraw4, 0x18), slot(Interface::DirectDraw4, 0x10)],
            ["SetCooperativeLevel", "SetDisplayMode", "CreateSurface", "CreateClipper"]
        );
        assert_eq!(
            [slot(Interface::Direct3D3, 0x1c), slot(Interface::Direct3D3, 0x18), slot(Interface::Direct3D3, 0x20), slot(Interface::Direct3D3, 0x28), slot(Interface::Direct3D3, 0x2c)],
            ["FindDevice", "CreateViewport", "CreateDevice", "EnumZBufferFormats", "EvictManagedTextures"]
        );
        assert_eq!(
            [slot(Interface::Surface4, 0xc), slot(Interface::Surface4, 0x30), slot(Interface::Surface4, 0x70), slot(Interface::Surface4, 0x64), slot(Interface::Surface4, 0x2c)],
            ["AddAttachedSurface", "GetAttachedSurface", "SetClipper", "Lock", "Flip"]
        );
        assert_eq!(slot(Interface::Clipper, 0x20), "SetHWnd");
        assert_eq!(
            [slot(Interface::Device3, 0x14), slot(Interface::Device3, 0x30), slot(Interface::Device3, 0x70), slot(Interface::Device3, 0x74)],
            ["AddViewport", "SetCurrentViewport", "DrawPrimitive", "DrawIndexedPrimitive"]
        );
        assert_eq!(slot(Interface::Viewport3, 0x44), "SetViewport2");
        assert_eq!(FIND_DEVICE_RESULT_SIZE, 0x20c); // the size the game sets
        assert_eq!(slot(Interface::Viewport3, 0x50), "Clear2");
        assert_eq!(slot(Interface::DirectDraw4, 0x68), "TestCooperativeLevel");
        // The menu (Menu.c): SetRenderState 0x58 (set_texture_wrap, also for the Software
        // Renderer), GetRenderState 0x54, BeginScene 0x24, EndScene 0x28, GetRenderTarget 0x3c,
        // SetTexture 0x98.
        assert_eq!(
            [0x58, 0x54, 0x24, 0x28, 0x3c, 0x98].map(|o| slot(Interface::Device3, o)),
            ["SetRenderState", "GetRenderState", "BeginScene", "EndScene", "GetRenderTarget", "SetTexture"]
        );
    }

    #[test]
    fn colors_and_depths() {
        let argb = |a: u32, r: u32, g: u32, b: u32| a << 24 | r << 16 | g << 8 | b;
        assert_eq!(rgb565(argb(0, 255, 255, 255)), 0xffff);
        assert_eq!(rgb565(0xff00_0000), 0); // alpha ignored
        assert_eq!(rgb565(argb(0, 255, 0, 0)), 0xf800);
        assert_eq!(rgb565(0x0000_ff00), 0x07e0);
        assert_eq!(rgb565(0x0000_00ff), 0x001f);
        assert_eq!((depth16(1.0), depth16(0.0), depth16(2.0)), (0xffff, 0, 0xffff));
    }

    #[test]
    fn a_picture_hash_sees_every_pixel() {
        let row: Vec<u8> = (0..1282u32).map(|i| (i * 7) as u8).collect(); // not a multiple of 8
        let hash = hash_row(HASH_START, &row);
        for i in 0..row.len() {
            for bit in 0..8 {
                let mut other = row.clone();
                other[i] ^= 1 << bit;
                assert_ne!(hash_row(HASH_START, &other), hash, "byte {i} bit {bit}");
            }
        }
        // The highest bits of two words changed do not cancel out.
        let mut other = row.clone();
        other[7] ^= 0x80;
        other[15] ^= 0x80;
        assert_ne!(hash_row(HASH_START, &other), hash);
    }
}
