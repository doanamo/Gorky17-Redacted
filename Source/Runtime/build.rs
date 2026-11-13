//! Links the recompiled game and our C into the executable. Both are made by BuildGame.sh:
//! <Build>/Objects/game.o (the game, never committed) and <Build>/Objects/native.o.
//! The folder is GORKY_OBJECTS, or Build/Objects at the project root.

use std::path::PathBuf;

fn main() {
    let objects = std::env::var("GORKY_OBJECTS").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../Build/Objects")
    });
    for object in ["game.o", "native.o"] {
        let path = objects.join(object);
        if !path.exists() {
            panic!("{} is missing: run BuildGame.sh first", path.display());
        }
        println!("cargo:rustc-link-arg={}", path.display());
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-env-changed=GORKY_OBJECTS");
    println!("cargo:rerun-if-changed=../Native/entry_hooks.txt");
}
