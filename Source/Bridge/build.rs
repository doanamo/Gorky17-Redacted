//! Writes the hooked functions (declared_hooks.rs) to $OUT_DIR/hooks.txt, one line each
//! ("0x0041b920 replace draw_sprite_frame"), for the startup check in function.rs.

include!("declared_hooks.rs");

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=declared_hooks.rs");
    let hooks = declared_hooks(std::path::Path::new("src")).unwrap_or_else(|e| panic!("hooked functions: {e}"));
    let text: String = hooks
        .iter()
        .map(|h| format!("{:#010x} {} {}\n", h.address, if h.replace { "replace" } else { "entry" }, h.name))
        .collect();
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("hooks.txt");
    std::fs::write(&out, text).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}
