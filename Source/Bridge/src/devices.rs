//! The graphics devices: the driver dialog, enumerating drivers, devices and modes, applying the choice.

game_functions! {
    /// Shows the driver dialog (template 0x65); Cancel ends the game; saves the choice as rmode.
    sure 0x0040_1420 untyped show_driver_dialog;
    /// The driver dialog's procedure: fills the device list box, reads the selection on OK.
    sure 0x0040_1730 untyped driver_dialog_proc;
    /// Reads rmode back from the registry and applies the chosen device.
    sure 0x0040_5470 untyped apply_saved_device;
    /// Between apply_saved_device and apply_device: applies the chosen mode.
    guess 0x0040_5850 untyped apply_device_mode;
    /// Builds the list of graphics devices (640x480, 9-16 bits) and adds "Software Renderer" first.
    sure 0x0040_6700 untyped build_device_list;
    /// Picks a device entry from the list (0x406b40(0,1): 640x480, can run in a window, not hardware).
    sure 0x0040_6b40 untyped pick_device;
    /// Applies the chosen device: sets the Software Renderer flag 0x54b150, opens the renderer (twice if needed).
    sure 0x0040_6e10 untyped apply_device;
    /// Enumerates DirectDraw drivers (DirectDrawEnumerateExA or DirectDrawEnumerateA).
    sure 0x0043_8200 untyped enumerate_drivers;
    /// Per driver: DirectDrawCreate, IDirectDraw4, IDirect3D3, GetCaps, EnumDevices.
    sure 0x0043_8270 untyped add_driver;
    /// Per Direct3D device: skips the Null device, enumerates its display modes.
    sure 0x0043_8400 untyped device_enum_callback;
    /// Per display mode: keeps 16-bit modes the device can render, prefers 640x480x16.
    sure 0x0043_8650 untyped display_mode_enum_callback;
    /// DirectDrawEnumerateA's callback: calls add_driver.
    sure 0x0043_8780 untyped driver_enum_callback;
    /// Picks the default driver and device after the enumeration.
    guess 0x0043_87a0 untyped pick_default_driver;
    /// DirectDrawCreate and GetDisplayMode: the desktop's display mode.
    guess 0x0043_8940 untyped get_desktop_mode;
    /// The DirectX SDK framework's "change device" dialog; never called.
    sure 0x0043_89f2 untyped sdk_change_device_dialog;
}
