//! Dialog boxes, answered by the runtime: the game's dialog procedure runs, but no window is
//! shown and the runtime makes the choice a player would.
//!
//! The game has one dialog (Source/Runtime/RESULTS.md, "How the game picks its graphics
//! device"): `WinMain` always shows its driver dialog (template 0x65, procedure `f_00401730`),
//! a list box of graphics devices (control 1000), a "Disable hardware zoom" check box (0x3e9),
//! OK and Cancel. Cancel ends the game.
//!
//! **Decided** (DECISIONS.md 2026-11-14): `DialogBoxParamA` sends the procedure
//! `WM_INITDIALOG` (it fills the list box and preselects), selects the item named CHOICE, and
//! presses OK (`WM_COMMAND` with IDOK), exactly what a player clicking would cause. The game's
//! own code then reads the selection and saves it in the registry (`rmode`). The same happens
//! in deterministic mode. A real choice comes with the launcher (Phase 6).
//!
//! The dialog procedure is game code run from inside a Windows function: Recompiler Design
//! section 15 applies (nothing that needs cleanup alive while it runs). The dialog's state lives
//! in the runtime's state, not on the stack.

use crate::cpu::{Cpu, arg, read_cstr, stdcall_return};

/// The game's own rasterizer's list item: selected with --software; otherwise the first other
/// item, the Direct3D device (drawn on Metal, Phase 4b).
pub const CHOICE: &str = "Software Renderer";
/// The open dialog's handle (one at a time: dialog boxes are modal).
const DIALOG_HANDLE: u32 = 0x0009_0000;

const WM_INITDIALOG: u32 = 0x0110;
const WM_COMMAND: u32 = 0x0111;
const IDOK: u32 = 1;
const LB_ADDSTRING: u32 = 0x0180;
const LB_GETCURSEL: u32 = 0x0188;
const LB_GETCOUNT: u32 = 0x018b;
const LB_SELECTSTRING: u32 = 0x018c;
const LB_ERR: u32 = u32::MAX;

/// A list box: items (the value the game added, its text) and the selection.
#[derive(Default)]
pub struct ListBox {
    items: Vec<(u32, String)>,
    selected: Option<usize>,
}

impl ListBox {
    /// LB_ADDSTRING: adds an item at the end (the game's list box isn't sorted); its index.
    pub fn add(&mut self, value: u32, text: String) -> usize {
        self.items.push((value, text));
        self.items.len() - 1
    }

    /// LB_SELECTSTRING: selects the first item whose text starts with `prefix` (ignoring case),
    /// searching after item `start` and wrapping around; `start` -1 searches from the top.
    pub fn select_string(&mut self, start: i32, prefix: &str) -> Option<usize> {
        let n = self.items.len();
        let first = if start < 0 || start as usize >= n { 0 } else { start as usize + 1 };
        let found = (0..n).map(|k| (first + k) % n).find(|&i| {
            let text = &self.items[i].1;
            text.len() >= prefix.len() && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        });
        if found.is_some() {
            self.selected = found;
        }
        found
    }

    /// Selects the item whose text is exactly `text`.
    pub fn select_exact(&mut self, text: &str) -> Option<usize> {
        let found = self.items.iter().position(|(_, t)| t == text);
        if found.is_some() {
            self.selected = found;
        }
        found
    }

    /// Selects the first item whose text isn't `text`; returns its index and text.
    pub fn select_other(&mut self, text: &str) -> Option<(usize, String)> {
        let found = self.items.iter().position(|(_, t)| t != text);
        if found.is_some() {
            self.selected = found;
        }
        found.map(|i| (i, self.items[i].1.clone()))
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// The open dialog's controls.
#[derive(Default)]
pub struct Dialog {
    /// (control id, list box)
    list_boxes: Vec<(u32, ListBox)>,
    /// (control id, check state)
    buttons: Vec<(u32, u32)>,
    /// EndDialog's result, once the procedure has called it.
    result: Option<u32>,
}

impl Dialog {
    fn list_box(&mut self, id: u32) -> &mut ListBox {
        let i = match self.list_boxes.iter().position(|(k, _)| *k == id) {
            Some(i) => i,
            None => {
                self.list_boxes.push((id, ListBox::default()));
                self.list_boxes.len() - 1
            }
        };
        &mut self.list_boxes[i].1
    }
}

/// Calls the dialog procedure (stdcall: dialog, message, wParam, lParam), like a window
/// procedure.
fn call_dialog_proc(c: &mut Cpu, dialog_proc: u32, message: u32, wparam: u32, lparam: u32) -> u32 {
    crate::user32::call_window_proc(c, dialog_proc, DIALOG_HANDLE, message, wparam, lparam)
}

fn text(p: u32) -> String {
    if p == 0 { String::new() } else { String::from_utf8_lossy(&read_cstr(p)).into_owned() }
}

/// Runs the dialog function `function` (USER32, without the DLL name). False if it isn't one.
pub fn call(c: &mut Cpu, function: &str) -> bool {
    let s = crate::state();
    let trace = s.trace;
    let open = &mut s.user32.dialog;
    match function {
        "DialogBoxParamA" => {
            // (instance, template, parent, procedure, init parameter): the dialog's result.
            let (template, dialog_proc, param) = (arg(c, 1), arg(c, 3), arg(c, 4));
            if open.is_some() {
                eprintln!("gorky17: warning: DialogBoxParamA: a dialog is already open");
                stdcall_return(c, 5, u32::MAX);
                return true;
            }
            *open = Some(Dialog::default());
            call_dialog_proc(c, dialog_proc, WM_INITDIALOG, 0, param);
            // The player's choice: CHOICE in the dialog's list box, if there is one.
            // The first other item, the Direct3D device (drawn on Metal; with --software the
            // Software Renderer).
            let direct3d = crate::state().direct3d;
            let d = crate::state().user32.dialog.as_mut().expect("dialog state");
            let chosen = d.list_boxes.iter_mut().find_map(|(_, l)| {
                let n = l.len();
                if direct3d { l.select_other(CHOICE).map(|(i, t)| (i, n, t)) } else { l.select_exact(CHOICE).map(|i| (i, n, CHOICE.to_string())) }
            });
            match chosen {
                Some((i, n, t)) => eprintln!("gorky17: dialog {template:#x}: chose \"{t}\" (item {i} of {n})"),
                None => eprintln!("gorky17: warning: dialog {template:#x}: no choice in its list; keeping the game's preselection"),
            }
            if d.result.is_none() {
                call_dialog_proc(c, dialog_proc, WM_COMMAND, IDOK, 0);
            }
            let result = crate::state().user32.dialog.take().and_then(|d| d.result);
            if result.is_none() {
                eprintln!("gorky17: warning: dialog {template:#x}: OK didn't end it");
            }
            stdcall_return(c, 5, result.unwrap_or(u32::MAX));
        }
        "EndDialog" => {
            let result = arg(c, 1);
            if let Some(d) = open {
                d.result = Some(result);
            }
            stdcall_return(c, 2, open.is_some() as u32);
        }
        "SetWindowTextA" | "SetDlgItemTextA" => {
            // The dialog's title and button texts: nothing is shown.
            let n = if function == "SetWindowTextA" { 2 } else { 3 };
            if trace {
                eprintln!("  {function}: \"{}\"", text(arg(c, n - 1)));
            }
            stdcall_return(c, n, 1);
        }
        "CheckDlgButton" => {
            let (id, state) = (arg(c, 1), arg(c, 2));
            if let Some(d) = open {
                d.buttons.retain(|(k, _)| *k != id);
                d.buttons.push((id, state));
            }
            stdcall_return(c, 3, 1);
        }
        "IsDlgButtonChecked" => {
            let id = arg(c, 1);
            let state = open.as_ref().and_then(|d| d.buttons.iter().find(|(k, _)| *k == id)).map_or(0, |b| b.1);
            stdcall_return(c, 2, state);
        }
        "SendDlgItemMessageA" => {
            // (dialog, control, message, wParam, lParam): only list box messages so far.
            let (id, message, wparam, lparam) = (arg(c, 1), arg(c, 2), arg(c, 3), arg(c, 4));
            let Some(d) = open else {
                stdcall_return(c, 5, 0);
                return true;
            };
            let l = d.list_box(id);
            let result = match message {
                LB_ADDSTRING => {
                    let item = text(lparam);
                    if trace {
                        eprintln!("  list {id}: item \"{item}\"");
                    }
                    l.add(lparam, item) as u32
                }
                LB_SELECTSTRING => l.select_string(wparam as i32, &text(lparam)).map_or(LB_ERR, |i| i as u32),
                LB_GETCURSEL => l.selected().map_or(LB_ERR, |i| i as u32),
                LB_GETCOUNT => l.len() as u32,
                _ => {
                    eprintln!("gorky17: warning: SendDlgItemMessageA: message {message:#x} not known yet");
                    0
                }
            };
            stdcall_return(c, 5, result);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_box_selection() {
        let mut l = ListBox::default();
        assert_eq!(l.selected(), None);
        assert_eq!(l.add(0x53d538, "Software Renderer".into()), 0);
        assert_eq!(l.add(0x1000, "Primary Display Driver RGB".into()), 1);
        assert_eq!(l.add(0x2000, "Primary Display Driver HAL".into()), 2);
        // Prefix, ignoring case, from the top (-1) or after an item, wrapping around.
        assert_eq!(l.select_string(-1, "primary"), Some(1));
        assert_eq!(l.select_string(1, "Primary"), Some(2));
        assert_eq!(l.select_string(2, "Primary"), Some(1));
        assert_eq!(l.select_string(-1, "Software Renderer"), Some(0));
        // Not found: the selection stays.
        assert_eq!(l.select_string(-1, "Voodoo"), None);
        assert_eq!(l.selected(), Some(0));
        assert_eq!(l.select_exact("Primary Display Driver HAL"), Some(2));
        assert_eq!(l.select_exact("Primary"), None);
        assert_eq!((l.selected(), l.len()), (Some(2), 3));
    }
}
