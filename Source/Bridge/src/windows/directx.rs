//! DirectDraw's and Direct3D's structures (DirectX 6) as the game passes them: what the
//! runtime's DirectDraw stand-in (ddraw.rs) reads and fills in.

use super::WindowsData;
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
