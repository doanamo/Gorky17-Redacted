//! The name macOS shows for the program (the Dock, the menu bar, the app switcher, Force Quit),
//! shared by the game and the launcher. Both are plain executables named `Game` and `Launcher`,
//! not app bundles, and for those macOS uses the file's name: an Info.plist linked into the
//! executable doesn't change it, nor does the process name.
//!
//! - `set_process_name`, before the window system starts: `NSProcessInfo.processName`, which
//!   winit's application menu ("Hide …", "Quit …") and the About panel read.
//! - `set_display_name`, once the application exists (`NSApplication`): LaunchServices'
//!   display name, which the Dock and the menu bar show. There is no public call for it: this is
//!   `_LSSetApplicationInformationItem` with `_kLSDisplayNameKey` (CoreServices), the call
//!   Chromium uses for its processes' names, looked up when it runs, so a macOS without it only
//!   keeps the file's name. Check it: `lsappinfo info -only name <pid>`.
//!
//! An app bundle (its Info.plist's `CFBundleName`) would name the program without either.

use std::ffi::{c_char, c_void};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: u8) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const UTF8: u32 = 0x0800_0100; // kCFStringEncodingUTF8
const RTLD_LAZY: i32 = 1;
/// `kLSDefaultSessionID`.
const DEFAULT_SESSION: i32 = -2;

/// A CFString (an NSString too: the two are the same object), released by the caller.
fn cf_string(text: &str) -> *const c_void {
    // SAFETY: a documented CoreFoundation function with the text's own bytes and length.
    unsafe { CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) }
}

/// `NSProcessInfo.processInfo.processName = name`. Call it before the window system starts.
pub fn set_process_name(name: &str) {
    let name = cf_string(name);
    // SAFETY: NSProcessInfo's documented class method and property setter; objc_msgSend is
    // called through the exact type of each method (id receiver, selector, arguments).
    unsafe {
        let send0: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let send1: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let info = send0(objc_getClass(c"NSProcessInfo".as_ptr()), sel_registerName(c"processInfo".as_ptr()));
        send1(info, sel_registerName(c"setProcessName:".as_ptr()), name);
        CFRelease(name);
    }
}

/// The name the Dock and the menu bar show. Call it once `NSApplication` exists (winit's event
/// loop is built). Answers whether macOS took it.
pub fn set_display_name(name: &str) -> bool {
    type GetAsn = unsafe extern "C" fn() -> *const c_void;
    type SetItem = unsafe extern "C" fn(i32, *const c_void, *const c_void, *const c_void, *mut c_void) -> i32;
    // SAFETY: CoreServices' symbols, used with the types Chromium declares for them (a
    // missing one leaves the name as it is); the ASN is checked before use.
    unsafe {
        let services = dlopen(c"/System/Library/Frameworks/CoreServices.framework/CoreServices".as_ptr(), RTLD_LAZY);
        if services.is_null() {
            return false;
        }
        let (get_asn, set_item, key) = (
            dlsym(services, c"_LSGetCurrentApplicationASN".as_ptr()),
            dlsym(services, c"_LSSetApplicationInformationItem".as_ptr()),
            dlsym(services, c"_kLSDisplayNameKey".as_ptr()) as *const *const c_void,
        );
        if get_asn.is_null() || set_item.is_null() || key.is_null() {
            return false;
        }
        let get_asn: GetAsn = std::mem::transmute(get_asn);
        let set_item: SetItem = std::mem::transmute(set_item);
        let asn = get_asn();
        if asn.is_null() {
            return false;
        }
        let name = cf_string(name);
        let status = set_item(DEFAULT_SESSION, asn, *key, name, std::ptr::null_mut());
        CFRelease(name);
        status == 0
    }
}
