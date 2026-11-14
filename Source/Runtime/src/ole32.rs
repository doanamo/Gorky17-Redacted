//! OLE32: COM's start and end. The game imports three functions (Source/Runtime/RESULTS.md,
//! "COM and the videos"): `CoInitialize` in its setup (`f_0040fa10`), `CoUninitialize` on the
//! way out (`f_0040fdc2`), and `CoCreateInstance` in the video player (`f_00436940`), which
//! creates DirectShow's multimedia stream to play the game's videos.
//!
//! COM objects the runtime makes don't need COM's machinery (ddraw.rs makes its own), so
//! starting and ending COM only counts.

use crate::cpu::{Cpu, stdcall_return};

const S_OK: u32 = 0;
const S_FALSE: u32 = 1;

#[derive(Default)]
pub struct Ole32 {
    /// CoInitialize calls not yet ended by CoUninitialize.
    started: u32,
}

/// Runs the OLE32 function `name`. False if it isn't one of these.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    let o = &mut crate::state().ole32;
    match name {
        "OLE32.DLL!CoInitialize" => {
            // (reserved): S_OK the first time, S_FALSE when COM is already started (Windows).
            o.started += 1;
            stdcall_return(c, 1, if o.started == 1 { S_OK } else { S_FALSE });
        }
        "OLE32.DLL!CoUninitialize" => {
            o.started = o.started.saturating_sub(1);
            stdcall_return(c, 0, 0);
        }
        _ => return false,
    }
    true
}
