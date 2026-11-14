//! DirectDraw and Direct3D (DDRAW.DLL): the graphics objects the game talks to.
//!
//! **How COM objects work here.** A COM object is a pointer to a table of method addresses
//! (its vtable); the game calls method n as `call [vtable + 4n]` with the object as the first
//! argument (stdcall). Our objects live in guest memory, made by the runtime: 8 bytes, the
//! vtable pointer and nothing else; what we know about them stays in Rust (`Object`). Each
//! vtable holds *placeholder addresses* (kernel32::placeholder), the same kind the exe's
//! imports get, named "DDRAW.DLL!IDirectDraw4::GetCaps" and so on. So a method call takes the
//! same road as a Windows function: rt_dispatch_external looks the name up and `call` below
//! runs it; `--trace` logs every one, which answers which methods the game uses; a method
//! without a stand-in stops the program with its name.
//!
//! **What the game does first** (Source/Runtime/RESULTS.md, "The device list"): `f_00438200`
//! enumerates the display drivers (`DirectDrawEnumerateA`); per driver `f_00438270` creates a
//! DirectDraw object, asks it for `IDirectDraw4` and `IDirect3D3`, reads the driver's
//! capabilities (`GetCaps`) and enumerates the Direct3D devices (`EnumDevices`); per device
//! `f_00438400` enumerates the display modes (`EnumDisplayModes`) and reads the desktop's mode
//! (`GetDisplayMode`).
//!
//! **What we report** (Phase 3 renders in software, PROJECT.md): one driver, the primary
//! display; one Direct3D device, Microsoft's software "RGB Emulation", which the game turns into
//! its "Software Renderer" entry; one display mode, 640×480 at 16 bits (RGB 565), which is also
//! the desktop's mode. The driver can draw in a window (DDCAPS2_CANRENDERWINDOWED): the game
//! requires that of the device it copies for the Software Renderer.

use crate::cpu::{Cpu, arg, fill, rd32, stdcall_return, wr32, write_bytes};
use crate::heap::Heap;

/// A GUID as its 16 bytes in memory (Data1..Data3 little-endian, then Data4).
type Guid = [u8; 16];

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]]
}

const IID_IDIRECTDRAW: Guid = guid(0x6c14db80, 0xa733, 0x11ce, [0xa5, 0x21, 0x00, 0x20, 0xaf, 0x0b, 0xe5, 0x60]);
const IID_IDIRECTDRAW4: Guid = guid(0x9c59509a, 0x39bd, 0x11d1, [0x8c, 0x4a, 0x00, 0xc0, 0x4f, 0xd9, 0x30, 0xc5]);
const IID_IDIRECT3D3: Guid = guid(0xbb223240, 0xe72b, 0x11d0, [0xa9, 0xb4, 0x00, 0xaa, 0x00, 0xc0, 0x99, 0x3e]);
/// Direct3D's software rasterizer device ("RGB Emulation").
const IID_IDIRECT3DRGBDEVICE: Guid = guid(0xa4665c60, 0x2673, 0x11cf, [0xa3, 0x1a, 0x00, 0xaa, 0x00, 0xb9, 0x33, 0x56]);

const DD_OK: u32 = 0;
const E_NOINTERFACE: u32 = 0x8000_4002;
const DDERR_INVALIDOBJECT: u32 = 0x8876_0082;
const DDERR_INVALIDPARAMS: u32 = 0x8007_0057;

/// The one display mode: the game accepts only 640×480 at more than 8 and at most 16 bits.
const MODE_WIDTH: u32 = 640;
const MODE_HEIGHT: u32 = 480;
const MODE_BITS: u32 = 16;
/// RGB 565, the 16-bit format Apple GPUs read directly (B5G6R5, PROJECT.md decision log).
const RED_MASK: u32 = 0xf800;
const GREEN_MASK: u32 = 0x07e0;
const BLUE_MASK: u32 = 0x001f;

const DDCAPS2_CANRENDERWINDOWED: u32 = 0x0008_0000;
/// DDSURFACEDESC and DDSURFACEDESC2: sizes; flags (width, height, pitch, pixel format,
/// refresh rate).
const SURFACE_DESC_SIZE: u32 = 0x6c;
const SURFACE_DESC2_SIZE: u32 = 0x7c;
const DDSD_MODE: u32 = 0x2 | 0x4 | 0x8 | 0x1000 | 0x2_0000;
const DDPF_RGB: u32 = 0x40;
/// D3DDEVICEDESC (DirectX 6): size; flags (color model, render bit depths).
const DEVICE_DESC_SIZE: u32 = 0xfc;
const D3DDD_COLORMODEL: u32 = 0x1;
const D3DDD_DEVICERENDERBITDEPTH: u32 = 0x80;
const D3DCOLOR_RGB: u32 = 2;
const DDBD_16: u32 = 0x400;

/// The interfaces we make objects of, with their methods in vtable order.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Interface {
    DirectDraw,
    DirectDraw4,
    Direct3D3,
}

const IDIRECTDRAW_METHODS: [&str; 23] = [
    "QueryInterface", "AddRef", "Release", "Compact", "CreateClipper", "CreatePalette", "CreateSurface", "DuplicateSurface",
    "EnumDisplayModes", "EnumSurfaces", "FlipToGDISurface", "GetCaps", "GetDisplayMode", "GetFourCCCodes", "GetGDISurface",
    "GetMonitorFrequency", "GetScanLine", "GetVerticalBlankStatus", "Initialize", "RestoreDisplayMode", "SetCooperativeLevel",
    "SetDisplayMode", "WaitForVerticalBlank",
];
/// IDirectDraw4: IDirectDraw's methods, IDirectDraw2's GetAvailableVidMem, then its own four.
const IDIRECTDRAW4_EXTRA: [&str; 5] = ["GetAvailableVidMem", "GetSurfaceFromDC", "RestoreAllSurfaces", "TestCooperativeLevel", "GetDeviceIdentifier"];
const IDIRECT3D3_METHODS: [&str; 12] = [
    "QueryInterface", "AddRef", "Release", "EnumDevices", "CreateLight", "CreateMaterial", "CreateViewport", "FindDevice",
    "CreateDevice", "CreateVertexBuffer", "EnumZBufferFormats", "EvictManagedTextures",
];

impl Interface {
    const ALL: [Interface; 3] = [Interface::DirectDraw, Interface::DirectDraw4, Interface::Direct3D3];

    pub fn name(self) -> &'static str {
        match self {
            Interface::DirectDraw => "IDirectDraw",
            Interface::DirectDraw4 => "IDirectDraw4",
            Interface::Direct3D3 => "IDirect3D3",
        }
    }

    fn iid(self) -> Guid {
        match self {
            Interface::DirectDraw => IID_IDIRECTDRAW,
            Interface::DirectDraw4 => IID_IDIRECTDRAW4,
            Interface::Direct3D3 => IID_IDIRECT3D3,
        }
    }

    pub fn methods(self) -> Vec<&'static str> {
        match self {
            Interface::DirectDraw => IDIRECTDRAW_METHODS.to_vec(),
            Interface::DirectDraw4 => IDIRECTDRAW_METHODS.iter().chain(IDIRECTDRAW4_EXTRA.iter()).copied().collect(),
            Interface::Direct3D3 => IDIRECT3D3_METHODS.to_vec(),
        }
    }

    fn from_iid(iid: &Guid) -> Option<Interface> {
        Interface::ALL.into_iter().find(|i| i.iid() == *iid)
    }
}

struct Object {
    addr: u32,
    interface: Interface,
    refs: u32,
}

/// Everything DirectDraw keeps: vtables, objects, and blocks of guest memory made once.
#[derive(Default)]
pub struct DirectDraw {
    vtables: Vec<(Interface, u32)>,
    objects: Vec<Object>,
    /// Strings and structures handed to the game's callbacks, by name.
    blocks: Vec<(&'static str, u32)>,
}

impl DirectDraw {
    fn vtable(&mut self, heap: &mut Heap, interface: Interface) -> u32 {
        if let Some(&(_, v)) = self.vtables.iter().find(|(i, _)| *i == interface) {
            return v;
        }
        let methods = interface.methods();
        let v = heap.alloc(0, 4 * methods.len() as u32, true).expect("guest heap full");
        for (n, m) in methods.iter().enumerate() {
            wr32(v + 4 * n as u32, crate::kernel32::placeholder(&format!("DDRAW.DLL!{}::{m}", interface.name())));
        }
        self.vtables.push((interface, v));
        v
    }

    /// A new object of `interface` with one reference.
    fn create(&mut self, heap: &mut Heap, interface: Interface) -> u32 {
        let vtable = self.vtable(heap, interface);
        let addr = heap.alloc(0, 8, true).expect("guest heap full");
        wr32(addr, vtable);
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
        self.block(heap, s, s.len() as u32 + 1, |p| write_bytes(p, s.as_bytes()))
    }
}

/// The display mode as a DDSURFACEDESC (`size` 0x6c, IDirectDraw) or DDSURFACEDESC2 (0x7c,
/// IDirectDraw4): the same fields up to 0x6c.
fn write_mode(p: u32, size: u32) {
    fill(p, size, 0);
    for (offset, v) in [
        (0x00, size),
        (0x04, DDSD_MODE),
        (0x08, MODE_HEIGHT),
        (0x0c, MODE_WIDTH),
        (0x10, MODE_WIDTH * MODE_BITS / 8), // pitch: bytes per row
        (0x18, 60),                         // refresh rate
        // DDPIXELFORMAT at 0x48: size, flags, FourCC, bits, red, green, blue, alpha masks.
        (0x48, 0x20),
        (0x4c, DDPF_RGB),
        (0x54, MODE_BITS),
        (0x58, RED_MASK),
        (0x5c, GREEN_MASK),
        (0x60, BLUE_MASK),
    ] {
        wr32(p + offset, v);
    }
}

/// A D3DDEVICEDESC: the software device's capabilities (`software`), or the empty hardware
/// description a software device has.
fn write_device_desc(p: u32, software: bool) {
    fill(p, DEVICE_DESC_SIZE, 0);
    wr32(p, DEVICE_DESC_SIZE);
    if software {
        wr32(p + 0x04, D3DDD_COLORMODEL | D3DDD_DEVICERENDERBITDEPTH);
        wr32(p + 0x08, D3DCOLOR_RGB);
        wr32(p + 0x9c, DDBD_16); // dwDeviceRenderBitDepth: the game checks 16 bits here
    }
}

fn read_guid(p: u32) -> Guid {
    let mut g = [0u8; 16];
    for (i, b) in g.iter_mut().enumerate() {
        *b = crate::cpu::rd8(p + i as u32);
    }
    g
}

fn guid_text(g: &Guid) -> String {
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    let tail: String = g[8..].iter().map(|b| format!("{b:02x}")).collect();
    format!("{d1:08x}-{d2:04x}-{d3:04x}-{}-{}", &tail[..4], &tail[4..])
}

/// Calls one of the game's enumeration callbacks; its result (1: go on, 0: stop).
fn callback(c: &mut Cpu, addr: u32, args: &[u32]) -> u32 {
    if crate::state().trace {
        eprintln!("  -> callback {addr:#x}");
    }
    crate::call_guest(c, addr, args)
}

/// Runs the DDRAW.DLL function or method `name`. False if it isn't one of these.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    let Some(function) = name.strip_prefix("DDRAW.DLL!") else { return false };
    let s = crate::state();
    let (dd, heap) = (&mut s.ddraw, &mut s.k32.heap);
    match function {
        "DirectDrawEnumerateA" => {
            // (callback, context): one driver, the primary display (GUID null).
            let (cb, context) = (arg(c, 0), arg(c, 1));
            let description = dd.string(heap, "Primary Display Driver");
            let driver = dd.string(heap, "display");
            callback(c, cb, &[0, description, driver, context]);
            stdcall_return(c, 2, DD_OK);
        }
        "DirectDrawCreate" => {
            // (driver GUID, out, outer unknown): an IDirectDraw for the primary display.
            let out = arg(c, 1);
            let obj = dd.create(heap, Interface::DirectDraw);
            wr32(out, obj);
            stdcall_return(c, 3, DD_OK);
        }
        _ => {
            let Some((interface, method)) = function.split_once("::") else { return false };
            return method_call(c, interface, method);
        }
    }
    true
}

/// A method of one of our objects (arg 0 is the object).
fn method_call(c: &mut Cpu, interface: &str, method: &str) -> bool {
    let s = crate::state();
    let (dd, heap) = (&mut s.ddraw, &mut s.k32.heap);
    let this = arg(c, 0);
    let Some(obj) = dd.object(this) else {
        eprintln!("gorky17: warning: {interface}::{method} on {this:#x}, not one of our objects");
        stdcall_return(c, 1, DDERR_INVALIDOBJECT);
        return true;
    };
    match method {
        "QueryInterface" => {
            // (this, interface id, out). The DirectDraw objects and Direct3D are one object on
            // Windows, so each gives the others.
            let (iid, out) = (read_guid(arg(c, 1)), arg(c, 2));
            match Interface::from_iid(&iid) {
                Some(wanted) => {
                    let obj = dd.create(heap, wanted);
                    wr32(out, obj);
                    stdcall_return(c, 3, DD_OK);
                }
                None => {
                    eprintln!("gorky17: warning: {interface}::QueryInterface: interface {} not known yet", guid_text(&iid));
                    wr32(out, 0);
                    stdcall_return(c, 3, E_NOINTERFACE);
                }
            }
        }
        "AddRef" => {
            obj.refs += 1;
            let refs = obj.refs;
            stdcall_return(c, 1, refs);
        }
        "Release" => {
            // The object stays in memory at 0 references (nothing reuses it), so a late call is
            // still caught as a method of a released object in the trace.
            obj.refs = obj.refs.saturating_sub(1);
            let refs = obj.refs;
            if refs == 0 && s.trace {
                eprintln!("  {} object at {this:#x} released", obj.interface.name());
            }
            stdcall_return(c, 1, refs);
        }
        "GetCaps" if interface == "IDirectDraw4" => {
            // (this, hardware caps, emulation caps): DDCAPS, size set by the game.
            for (p, hardware) in [(arg(c, 1), true), (arg(c, 2), false)] {
                if p == 0 {
                    continue;
                }
                let size = rd32(p);
                fill(p + 4, size.saturating_sub(4), 0);
                if hardware {
                    wr32(p + 8, DDCAPS2_CANRENDERWINDOWED); // dwCaps2
                }
            }
            stdcall_return(c, 3, DD_OK);
        }
        "EnumDisplayModes" if interface == "IDirectDraw4" => {
            // (this, flags, filter, context, callback): the one mode.
            let (context, cb) = (arg(c, 3), arg(c, 4));
            let mode = dd.block(heap, "display mode", SURFACE_DESC2_SIZE, |_| {});
            write_mode(mode, SURFACE_DESC2_SIZE); // fresh for every call: the callback may change it
            callback(c, cb, &[mode, context]);
            stdcall_return(c, 5, DD_OK);
        }
        "GetDisplayMode" if interface.starts_with("IDirectDraw") => {
            // (this, desc): the desktop's mode, in the size the game set (0x6c or 0x7c).
            let p = arg(c, 1);
            let size = if p == 0 { 0 } else { rd32(p) };
            if size == SURFACE_DESC_SIZE || size == SURFACE_DESC2_SIZE {
                write_mode(p, size);
                stdcall_return(c, 2, DD_OK);
            } else {
                stdcall_return(c, 2, DDERR_INVALIDPARAMS);
            }
        }
        "EnumDevices" if interface == "IDirect3D3" => {
            // (this, callback, context): callback(GUID, description, name, hardware desc,
            // software desc, context) for the one device.
            let (cb, context) = (arg(c, 1), arg(c, 2));
            let device = dd.block(heap, "RGB device GUID", 16, |p| write_bytes(p, &IID_IDIRECT3DRGBDEVICE));
            let description = dd.string(heap, "Microsoft Direct3D RGB Software Emulation");
            let name = dd.string(heap, "RGB Emulation");
            let hal = dd.block(heap, "RGB device hardware desc", DEVICE_DESC_SIZE, |_| {});
            let hel = dd.block(heap, "RGB device software desc", DEVICE_DESC_SIZE, |_| {});
            write_device_desc(hal, false);
            write_device_desc(hel, true);
            callback(c, cb, &[device, description, name, hal, hel, context]);
            stdcall_return(c, 3, DD_OK);
        }
        // Not yet: rt_dispatch_external stops with "not implemented yet: DDRAW.DLL!I…::Method".
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interfaces_and_guids() {
        // GUIDs as Windows writes them (checked against the game's own copies in .rdata:
        // FindKnownGuids.py lists IDirectDraw4 at 0x513618, IDirect3D3 at 0x513938,
        // IDirect3DRGBDevice at 0x513958).
        assert_eq!(guid_text(&IID_IDIRECTDRAW4), "9c59509a-39bd-11d1-8c4a-00c04fd930c5");
        assert_eq!(guid_text(&IID_IDIRECT3D3), "bb223240-e72b-11d0-a9b4-00aa00c0993e");
        assert_eq!(guid_text(&IID_IDIRECT3DRGBDEVICE), "a4665c60-2673-11cf-a31a-00aa00b93356");
        assert_eq!(Interface::from_iid(&IID_IDIRECTDRAW4), Some(Interface::DirectDraw4));
        // Method slots the game calls (offset / 4): GetCaps 0x2c, EnumDisplayModes 0x20,
        // GetDisplayMode 0x30 on IDirectDraw4; EnumDevices 0xc on IDirect3D3.
        let dd4 = Interface::DirectDraw4.methods();
        assert_eq!((dd4.len(), dd4[0x2c / 4], dd4[0x20 / 4], dd4[0x30 / 4]), (28, "GetCaps", "EnumDisplayModes", "GetDisplayMode"));
        assert_eq!(Interface::Direct3D3.methods()[0xc / 4], "EnumDevices");
    }
}
