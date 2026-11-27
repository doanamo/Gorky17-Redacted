//! OLE32: COM's start and end. The game imports three functions (RUNTIME.md,
//! "COM, full screen and the message loop"): `CoInitialize` in its setup (`f_0040fa10`), `CoUninitialize` on the
//! way out (`f_0040fdc2`), and `CoCreateInstance` in the video player (`f_00436940`), which
//! creates DirectShow's multimedia stream to play the game's videos.
//!
//! COM objects the runtime makes don't need COM's machinery (ddraw.rs and amstream.rs make
//! their own), so starting and ending COM only counts, and `CoCreateInstance` knows one class.

use bridge::raw::{Cpu, arg, stdcall_return, wr32};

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
        "OLE32.DLL!CoCreateInstance" => {
            // (class, outer unknown, context, interface, out): only DirectShow's multimedia
            // stream, for the videos (amstream.rs).
            let (clsid, iid, out) = (crate::ddraw::read_guid(arg(c, 0)), crate::ddraw::read_guid(arg(c, 3)), arg(c, 4));
            match crate::amstream::create_instance(&clsid, &iid) {
                Ok(obj) => {
                    wr32(out, obj);
                    stdcall_return(c, 5, S_OK);
                }
                Err(e) => {
                    wr32(out, 0);
                    stdcall_return(c, 5, e);
                }
            }
        }
        "OLE32.DLL!CoUninitialize" => {
            o.started = o.started.saturating_sub(1);
            stdcall_return(c, 0, 0);
        }
        _ => return false,
    }
    true
}
