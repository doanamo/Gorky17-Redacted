//! The graphics devices: the driver dialog, enumerating drivers, devices and modes, applying the choice.

use bridge_macros::game_function;

/// Shows the driver dialog (template 0x65); Cancel ends the game; saves the choice as rmode.
#[game_function(0x0040_1420, untyped, sure)]
pub fn show_driver_dialog();

/// The driver dialog's procedure: fills the device list box, reads the selection on OK.
#[game_function(0x0040_1730, untyped, sure)]
pub fn driver_dialog_proc();

/// Reads rmode back from the registry and applies the chosen device.
#[game_function(0x0040_5470, untyped, sure)]
pub fn apply_saved_device();

/// Between apply_saved_device and apply_device: applies the chosen mode.
#[game_function(0x0040_5850, untyped, guess)]
pub fn apply_device_mode();

/// Builds the list of graphics devices (640x480, 9-16 bits) and adds "Software Renderer" first.
#[game_function(0x0040_6700, untyped, sure)]
pub fn build_device_list();

/// Picks a device entry from the list (0x406b40(0,1): 640x480, can run in a window, not hardware).
#[game_function(0x0040_6b40, untyped, sure)]
pub fn pick_device();

/// Applies the chosen device: sets the Software Renderer flag 0x54b150, opens the renderer (twice if needed).
#[game_function(0x0040_6e10, untyped, sure)]
pub fn apply_device();

/// Enumerates DirectDraw drivers (DirectDrawEnumerateExA or DirectDrawEnumerateA).
#[game_function(0x0043_8200, untyped, sure)]
pub fn enumerate_drivers();

/// Per driver: DirectDrawCreate, IDirectDraw4, IDirect3D3, GetCaps, EnumDevices.
#[game_function(0x0043_8270, untyped, sure)]
pub fn add_driver();

/// Per Direct3D device: skips the Null device, enumerates its display modes.
#[game_function(0x0043_8400, untyped, sure)]
pub fn device_enum_callback();

/// Per display mode: keeps 16-bit modes the device can render, prefers 640x480x16.
#[game_function(0x0043_8650, untyped, sure)]
pub fn display_mode_enum_callback();

/// DirectDrawEnumerateA's callback: calls add_driver.
#[game_function(0x0043_8780, untyped, sure)]
pub fn driver_enum_callback();

/// Picks the default driver and device after the enumeration.
#[game_function(0x0043_87a0, untyped, guess)]
pub fn pick_default_driver();

/// DirectDrawCreate and GetDisplayMode: the desktop's display mode.
#[game_function(0x0043_8940, untyped, guess)]
pub fn get_desktop_mode();

/// The DirectX SDK framework's "change device" dialog; never called.
#[game_function(0x0043_89f2, untyped, sure)]
pub fn sdk_change_device_dialog();
