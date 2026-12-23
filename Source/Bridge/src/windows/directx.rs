//! DirectDraw's and Direct3D's structures (DirectX 6) as the game passes them: what the
//! runtime's DirectDraw stand-in (ddraw.rs) reads and fills in.

use super::WindowsData;
use super::com::{Guid, guid};
use bridge_macros::game_struct;

/// DDSURFACEDESC2, or DDSURFACEDESC (the same fields, `SURFACE_DESC_SIZE` bytes): a surface or
/// a display mode.
#[game_struct]
pub struct SurfaceDesc {
    /// `SURFACE_DESC_SIZE` or `SURFACE_DESC2_SIZE`, set by the game.
    #[at(0x0)]
    size: u32,
    /// Which fields are valid (DDSD_*).
    #[at(0x4)]
    flags: u32,
    #[at(0x8)]
    height: u32,
    #[at(0xc)]
    width: u32,
    /// Bytes per row.
    #[at(0x10)]
    pitch: u32,
    #[at(0x14)]
    back_buffer_count: u32,
    /// A display mode's refresh rate (Hz).
    #[at(0x18)]
    refresh_rate: u32,
    /// The pixels, while the surface is locked.
    #[at(0x24)]
    surface: u32,
    /// DDPIXELFORMAT, `PIXEL_FORMAT_WORDS` words: size, flags, FourCC, bits, red, green, blue
    /// and alpha masks.
    #[at(0x48)]
    pixel_format: [u32],
    /// DDSCAPS / DDSCAPS2: its first word (DDSCAPS_*).
    #[at(0x68)]
    caps: u32,
}
pub const SURFACE_DESC_SIZE: u32 = 0x6c;
pub const SURFACE_DESC2_SIZE: u32 = 0x7c;
/// DDPIXELFORMAT's words (and bytes: 4 each).
pub const PIXEL_FORMAT_WORDS: u32 = 8;

/// DDCAPS: the DirectDraw driver's capabilities (its size set by the game; the rest zero).
#[game_struct]
pub struct DdCaps {
    #[at(0x0)]
    size: u32,
    /// DDCAPS_*.
    #[at(0x4)]
    caps: u32,
    /// DDCAPS2_*.
    #[at(0x8)]
    caps2: u32,
}

/// D3DPRIMCAPS, 14 words: size, misc, raster, Z compare, source and destination blend, alpha
/// compare, shading, texture, texture filter, texture blend, texture addressing, stipple width
/// and height.
#[game_struct]
pub struct PrimCaps {
    #[at(0x0)]
    word: [u32],
}

/// D3DDEVICEDESC (DirectX 6, `DEVICE_DESC_SIZE` bytes): a Direct3D device's capabilities.
#[game_struct]
pub struct DeviceDesc {
    #[at(0x0)]
    size: u32,
    /// Which fields are valid (D3DDD_*).
    #[at(0x4)]
    flags: u32,
    #[at(0x8)]
    color_model: u32,
    /// D3DDEVCAPS_*.
    #[at(0xc)]
    dev_caps: u32,
    #[at(0x2c, inline)]
    line_caps: PrimCaps,
    #[at(0x64, inline)]
    tri_caps: PrimCaps,
    /// DDBD_*: the bit depths it draws in.
    #[at(0x9c)]
    render_bit_depth: u32,
    #[at(0xa0)]
    z_buffer_bit_depth: u32,
    #[at(0xa8)]
    max_vertex_count: u32,
    #[at(0xac)]
    min_texture_width: u32,
    #[at(0xb0)]
    min_texture_height: u32,
    #[at(0xb4)]
    max_texture_width: u32,
    #[at(0xb8)]
    max_texture_height: u32,
    #[at(0xcc)]
    max_texture_repeat: u32,
    #[at(0xd0)]
    max_texture_aspect_ratio: u32,
    /// D3DFVFCAPS_*: the low bits, how many texture coordinates a vertex may have.
    #[at(0xf0)]
    fvf_caps: u32,
    /// D3DTEXOPCAPS_*.
    #[at(0xf4)]
    texture_op_caps: u32,
    #[at(0xf8)]
    max_texture_blend_stages: u16,
    #[at(0xfa)]
    max_simultaneous_textures: u16,
}
pub const DEVICE_DESC_SIZE: u32 = 0xfc;

/// D3DFINDDEVICERESULT: the device FindDevice found.
#[game_struct]
pub struct FindDeviceResult {
    /// `FIND_DEVICE_RESULT_SIZE`, set by the game.
    #[at(0x0)]
    size: u32,
    /// Its GUID (16 bytes).
    #[at(0x4)]
    guid: u8,
    #[at(0x14, inline)]
    hardware: DeviceDesc,
    #[at(0x110, inline)]
    software: DeviceDesc,
}
pub const FIND_DEVICE_RESULT_SIZE: u32 = 0x20c;

/// D3DVIEWPORT2 (its start): the viewport's rectangle on the render target.
#[game_struct]
pub struct Viewport2 {
    #[at(0x0)]
    size: u32,
    #[at(0x4)]
    x: u32,
    #[at(0x8)]
    y: u32,
    #[at(0xc)]
    width: u32,
    #[at(0x10)]
    height: u32,
}

impl WindowsData for SurfaceDesc {}
impl WindowsData for DdCaps {}
impl WindowsData for PrimCaps {}
impl WindowsData for DeviceDesc {}
impl WindowsData for FindDeviceResult {}
impl WindowsData for Viewport2 {}

/// The interfaces and devices the game asks for.
pub const IID_IDIRECTDRAW: Guid = guid(0x6c14db80, 0xa733, 0x11ce, [0xa5, 0x21, 0x00, 0x20, 0xaf, 0x0b, 0xe5, 0x60]);
pub const IID_IDIRECTDRAW4: Guid = guid(0x9c59509a, 0x39bd, 0x11d1, [0x8c, 0x4a, 0x00, 0xc0, 0x4f, 0xd9, 0x30, 0xc5]);
pub const IID_IDIRECT3D3: Guid = guid(0xbb223240, 0xe72b, 0x11d0, [0xa9, 0xb4, 0x00, 0xaa, 0x00, 0xc0, 0x99, 0x3e]);
pub const IID_IDIRECT3DTEXTURE2: Guid = guid(0x93281502, 0x8cf8, 0x11d0, [0x89, 0xab, 0x00, 0xa0, 0xc9, 0x05, 0x41, 0x29]);
/// Screen brightness (gamma ramps).
pub const IID_IDIRECTDRAWGAMMACONTROL: Guid = guid(0x69c11c3e, 0xb46b, 0x11d1, [0xad, 0x7a, 0x00, 0xc0, 0x4f, 0xc2, 0x9b, 0x4e]);
/// Direct3D's software rasterizer device ("RGB Emulation").
pub const IID_IDIRECT3DRGBDEVICE: Guid = guid(0xa4665c60, 0x2673, 0x11cf, [0xa3, 0x1a, 0x00, 0xaa, 0x00, 0xb9, 0x33, 0x56]);
/// A hardware Direct3D device ("Direct3D HAL").
pub const IID_IDIRECT3DHALDEVICE: Guid = guid(0x84e63de0, 0x46aa, 0x11cf, [0x81, 0x6f, 0x00, 0x00, 0xc0, 0x20, 0x15, 0x6e]);

/// HRESULTs.
pub const DD_OK: u32 = 0;
pub const DDERR_UNSUPPORTED: u32 = 0x8000_4001;
pub const DDERR_INVALIDPARAMS: u32 = 0x8007_0057;
pub const DDERR_INVALIDMODE: u32 = 0x8876_0078;
pub const DDERR_INVALIDOBJECT: u32 = 0x8876_0082;
pub const DDERR_NOTFOUND: u32 = 0x8876_00ff;

/// DDSURFACEDESC2 flags: which fields are valid.
pub const DDSD_CAPS: u32 = 0x1;
pub const DDSD_HEIGHT: u32 = 0x2;
pub const DDSD_WIDTH: u32 = 0x4;
pub const DDSD_PITCH: u32 = 0x8;
pub const DDSD_BACKBUFFERCOUNT: u32 = 0x20;
pub const DDSD_LPSURFACE: u32 = 0x800;
pub const DDSD_PIXELFORMAT: u32 = 0x1000;
pub const DDSD_REFRESHRATE: u32 = 0x2_0000;

/// DDSCAPS: what a surface is.
pub const DDSCAPS_BACKBUFFER: u32 = 0x4;
pub const DDSCAPS_COMPLEX: u32 = 0x8;
pub const DDSCAPS_FLIP: u32 = 0x10;
pub const DDSCAPS_FRONTBUFFER: u32 = 0x20;
pub const DDSCAPS_OFFSCREENPLAIN: u32 = 0x40;
pub const DDSCAPS_PRIMARYSURFACE: u32 = 0x200;
pub const DDSCAPS_SYSTEMMEMORY: u32 = 0x800;
pub const DDSCAPS_ZBUFFER: u32 = 0x2_0000;

/// DDPIXELFORMAT flags: alpha, RGB, depth.
pub const DDPF_ALPHAPIXELS: u32 = 0x1;
pub const DDPF_RGB: u32 = 0x40;
pub const DDPF_ZBUFFER: u32 = 0x400;

/// DDCAPS: blits can stretch. DDCAPS2: can draw into a window.
pub const DDCAPS_BLTSTRETCH: u32 = 0x200;
pub const DDCAPS2_CANRENDERWINDOWED: u32 = 0x0008_0000;

/// Blt flags: wait until the blit can be done.
pub const DDBLT_WAIT: u32 = 0x0100_0000;

/// D3DDEVICEDESC flags (color model, render bit depths), its color model, and a bit depth.
pub const D3DDD_COLORMODEL: u32 = 0x1;
pub const D3DDD_DEVICERENDERBITDEPTH: u32 = 0x80;
pub const D3DCOLOR_RGB: u32 = 2;
pub const DDBD_16: u32 = 0x400;

/// D3DPRIMITIVETYPE: separate triangles.
pub const D3DPT_TRIANGLELIST: u32 = 4;

/// Render states (D3DRENDERSTATETYPE) and the wireframe fill mode.
pub const D3DRENDERSTATE_ZENABLE: u32 = 7;
pub const D3DRENDERSTATE_FILLMODE: u32 = 8;
pub const D3DRENDERSTATE_ZWRITEENABLE: u32 = 14;
pub const D3DRENDERSTATE_TEXTUREMAG: u32 = 17;
pub const D3DRENDERSTATE_TEXTUREMIN: u32 = 18;
pub const D3DRENDERSTATE_SRCBLEND: u32 = 19;
pub const D3DRENDERSTATE_DESTBLEND: u32 = 20;
pub const D3DRENDERSTATE_TEXTUREMAPBLEND: u32 = 21;
pub const D3DRENDERSTATE_ZFUNC: u32 = 23;
/// D3DCMPFUNC (ZFUNC's values): pass when the new depth is less.
pub const D3DCMP_LESS: u32 = 2;
/// D3DCMPFUNC: pass when the new depth is less or equal.
pub const D3DCMP_LESSEQUAL: u32 = 4;
pub const D3DRENDERSTATE_ALPHABLENDENABLE: u32 = 27;
pub const D3DRENDERSTATE_SPECULARENABLE: u32 = 29;
pub const D3DRENDERSTATE_TEXTUREADDRESSU: u32 = 44;
pub const D3DRENDERSTATE_TEXTUREADDRESSV: u32 = 45;
pub const D3DFILL_WIREFRAME: u32 = 2;
/// Texture stage states (D3DTEXTURESTAGESTATETYPE) the game sets on stage 0: which of a vertex's
/// texture coordinate sets the stage reads, and its addressing (both axes, or one). Stage 0's
/// addressing is the same setting as D3DRENDERSTATE_TEXTUREADDRESSU and V.
pub const D3DTSS_TEXCOORDINDEX: u32 = 11;
pub const D3DTSS_ADDRESS: u32 = 12;
pub const D3DTSS_ADDRESSU: u32 = 13;
pub const D3DTSS_ADDRESSV: u32 = 14;

/// The interfaces' methods in vtable order.
pub const IDIRECTDRAW_METHODS: [&str; 23] = [
    "QueryInterface", "AddRef", "Release", "Compact", "CreateClipper", "CreatePalette", "CreateSurface", "DuplicateSurface",
    "EnumDisplayModes", "EnumSurfaces", "FlipToGDISurface", "GetCaps", "GetDisplayMode", "GetFourCCCodes", "GetGDISurface",
    "GetMonitorFrequency", "GetScanLine", "GetVerticalBlankStatus", "Initialize", "RestoreDisplayMode", "SetCooperativeLevel",
    "SetDisplayMode", "WaitForVerticalBlank",
];
/// IDirectDraw4: IDirectDraw's methods, IDirectDraw2's GetAvailableVidMem, then its own four.
pub const IDIRECTDRAW4_EXTRA: [&str; 5] = ["GetAvailableVidMem", "GetSurfaceFromDC", "RestoreAllSurfaces", "TestCooperativeLevel", "GetDeviceIdentifier"];
pub const IDIRECT3D3_METHODS: [&str; 12] = [
    "QueryInterface", "AddRef", "Release", "EnumDevices", "CreateLight", "CreateMaterial", "CreateViewport", "FindDevice",
    "CreateDevice", "CreateVertexBuffer", "EnumZBufferFormats", "EvictManagedTextures",
];
/// IDirectDrawSurface4: IDirectDrawSurface's 36 methods, then IDirectDrawSurface2's, 3's and 4's.
pub const IDIRECTDRAWSURFACE4_METHODS: [&str; 45] = [
    "QueryInterface", "AddRef", "Release", "AddAttachedSurface", "AddOverlayDirtyRect", "Blt", "BltBatch", "BltFast",
    "DeleteAttachedSurface", "EnumAttachedSurfaces", "EnumOverlayZOrders", "Flip", "GetAttachedSurface", "GetBltStatus",
    "GetCaps", "GetClipper", "GetColorKey", "GetDC", "GetFlipStatus", "GetOverlayPosition", "GetPalette", "GetPixelFormat",
    "GetSurfaceDesc", "Initialize", "IsLost", "Lock", "ReleaseDC", "Restore", "SetClipper", "SetColorKey",
    "SetOverlayPosition", "SetPalette", "Unlock", "UpdateOverlay", "UpdateOverlayDisplay", "UpdateOverlayZOrder",
    "GetDDInterface", "PageLock", "PageUnlock", "SetSurfaceDesc", "SetPrivateData", "GetPrivateData", "FreePrivateData",
    "GetUniquenessValue", "ChangeUniquenessValue",
];
pub const IDIRECTDRAWCLIPPER_METHODS: [&str; 9] = [
    "QueryInterface", "AddRef", "Release", "GetClipList", "GetHWnd", "Initialize", "IsClipListChanged", "SetClipList", "SetHWnd",
];
pub const IDIRECT3DDEVICE3_METHODS: [&str; 42] = [
    "QueryInterface", "AddRef", "Release", "GetCaps", "GetStats", "AddViewport", "DeleteViewport", "NextViewport",
    "EnumTextureFormats", "BeginScene", "EndScene", "GetDirect3D", "SetCurrentViewport", "GetCurrentViewport",
    "SetRenderTarget", "GetRenderTarget", "Begin", "BeginIndexed", "Vertex", "Index", "End", "GetRenderState",
    "SetRenderState", "GetLightState", "SetLightState", "SetTransform", "GetTransform", "MultiplyTransform",
    "DrawPrimitive", "DrawIndexedPrimitive", "SetClipStatus", "GetClipStatus", "DrawPrimitiveStrided",
    "DrawIndexedPrimitiveStrided", "DrawPrimitiveVB", "DrawIndexedPrimitiveVB", "ComputeSphereVisibility", "GetTexture",
    "SetTexture", "GetTextureStageState", "SetTextureStageState", "ValidateDevice",
];
pub const IDIRECT3DTEXTURE2_METHODS: [&str; 6] = ["QueryInterface", "AddRef", "Release", "GetHandle", "PaletteChanged", "Load"];
pub const IDIRECT3DVIEWPORT3_METHODS: [&str; 21] = [
    "QueryInterface", "AddRef", "Release", "Initialize", "GetViewport", "SetViewport", "TransformVertices", "LightElements",
    "SetBackground", "GetBackground", "SetBackgroundDepth", "GetBackgroundDepth", "Clear", "AddLight", "DeleteLight",
    "NextLight", "GetViewport2", "SetViewport2", "SetBackgroundDepth2", "GetBackgroundDepth2", "Clear2",
];
