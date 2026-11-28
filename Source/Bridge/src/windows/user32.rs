//! USER32's values (winuser.h): window messages, virtual keys and the mouse messages' key flags,
//! window fields, message and window-position flags, the dialog's control and list box messages.

// Window messages.
pub const WM_CREATE: u32 = 0x0001;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SHOWWINDOW: u32 = 0x0018;
pub const WM_ACTIVATEAPP: u32 = 0x001c;
pub const WM_NCCREATE: u32 = 0x0081;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_SYSCHAR: u32 = 0x0106;
pub const WM_INITDIALOG: u32 = 0x0110;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_MBUTTONDOWN: u32 = 0x0207;

// Virtual keys.
pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;

/// The MK_* flags of mouse messages' wParam: the buttons and keys held.
pub const MK_LBUTTON: u32 = 0x01;
pub const MK_RBUTTON: u32 = 0x02;
pub const MK_SHIFT: u32 = 0x04;
pub const MK_CONTROL: u32 = 0x08;
pub const MK_MBUTTON: u32 = 0x10;

/// PeekMessage: take the message off the queue.
pub const PM_REMOVE: u32 = 1;

/// GetWindowLongA/SetWindowLongA indexes.
pub const GWL_WNDPROC: i32 = -4;
pub const GWL_HINSTANCE: i32 = -6;
pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;
pub const GWL_USERDATA: i32 = -21;

/// SetWindowPos: keep the window's size.
pub const SWP_NOSIZE: u32 = 0x1;

// Dialogs: the OK button, list box messages and LB_ERR.
pub const IDOK: u32 = 1;
pub const LB_ADDSTRING: u32 = 0x0180;
pub const LB_GETCURSEL: u32 = 0x0188;
pub const LB_GETCOUNT: u32 = 0x018b;
pub const LB_SELECTSTRING: u32 = 0x018c;
pub const LB_ERR: u32 = u32::MAX;
