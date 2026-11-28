//! COM's basics: HRESULT values, GUIDs (as their 16 bytes in memory) and how they print.

use super::Buffer;

/// HRESULTs: success (S_OK, S_FALSE: done, the answer is no) and failures.
pub const S_OK: u32 = 0;
pub const S_FALSE: u32 = 1;
pub const E_NOINTERFACE: u32 = 0x8000_4002;
pub const E_POINTER: u32 = 0x8000_4003;
pub const E_FAIL: u32 = 0x8000_4005;
pub const REGDB_E_CLASSNOTREG: u32 = 0x8004_0154;

/// A GUID as its 16 bytes in memory (Data1..Data3 little-endian, then Data4).
pub type Guid = [u8; 16];

/// A GUID from its four parts as written in the SDK.
pub const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]]
}

/// The GUID at a Windows pointer (zeros for null).
pub fn read_guid(p: u32) -> Guid {
    let bytes = Buffer::at(p, 16).map(|b| b.read()).unwrap_or_default();
    std::array::from_fn(|i| bytes.get(i).copied().unwrap_or(0))
}

/// A GUID as Windows prints it (lowercase, without braces).
pub fn guid_text(g: &Guid) -> String {
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    let tail: String = g[8..].iter().map(|b| format!("{b:02x}")).collect();
    format!("{d1:08x}-{d2:04x}-{d3:04x}-{}-{}", &tail[..4], &tail[4..])
}
