//! DirectShow's multimedia streams (AMSTREAM.DLL): the class, interfaces, purposes and results the
//! game uses to play its videos, and the interfaces' methods in vtable order.

use super::com::{Guid, guid};

/// The multimedia stream's class, its interfaces, and the purposes of its streams.
pub const CLSID_AMMULTIMEDIASTREAM: Guid = guid(0x49c47ce5, 0x9ba4, 0x11d0, [0x82, 0x12, 0x00, 0xc0, 0x4f, 0xc3, 0x2c, 0x45]);
pub const IID_IAMMULTIMEDIASTREAM: Guid = guid(0xbebe595c, 0x9a6f, 0x11d0, [0x8f, 0xde, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
pub const IID_IDIRECTDRAWMEDIASTREAM: Guid = guid(0xf4104fce, 0x9a70, 0x11d0, [0x8f, 0xde, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
pub const MSPID_PRIMARYVIDEO: Guid = guid(0xa35ff56a, 0x9fda, 0x11d0, [0x8f, 0xdf, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
pub const MSPID_PRIMARYAUDIO: Guid = guid(0xa35ff56b, 0x9fda, 0x11d0, [0x8f, 0xdf, 0x00, 0xc0, 0x4f, 0xd9, 0x18, 0x9d]);
/// No stream of that purpose.
pub const MS_E_NOSTREAM: u32 = 0x8004_0402;
/// SetState: running.
pub const STREAMSTATE_RUN: u32 = 1;

/// The interfaces' methods in vtable order.
pub const IAMMULTIMEDIASTREAM_METHODS: [&str; 19] = [
    "QueryInterface", "AddRef", "Release", "GetInformation", "GetMediaStream", "EnumMediaStreams", "GetState", "SetState",
    "GetTime", "GetDuration", "Seek", "GetEndOfStreamEventHandle", "Initialize", "GetFilterGraph", "GetFilter",
    "AddMediaStream", "OpenFile", "OpenMoniker", "Render",
];
pub const IDIRECTDRAWMEDIASTREAM_METHODS: [&str; 15] = [
    "QueryInterface", "AddRef", "Release", "GetMultiMediaStream", "GetInformation", "SetSameFormat", "AllocateSample",
    "CreateSharedSample", "SendEndOfStream", "GetFormat", "SetFormat", "GetDirectDraw", "SetDirectDraw", "CreateSample",
    "GetTimePerFrame",
];
pub const IDIRECTDRAWSTREAMSAMPLE_METHODS: [&str; 10] = [
    "QueryInterface", "AddRef", "Release", "GetMediaStream", "GetSampleTimes", "SetSampleTimes", "Update",
    "CompletionStatus", "GetSurface", "SetRect",
];
