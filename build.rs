// The crown_court minigame module is private and intentionally left out of the public
// repository. Compile it only when its source is actually present, so a fresh clone of the
// engine builds cleanly while a working tree that has the module keeps it registered.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_crown_court)");
    if std::path::Path::new("src/minigame/crown_court/mod.rs").exists() {
        println!("cargo:rustc-cfg=has_crown_court");
    }
    // Re-probe when the module appears or disappears (the directory itself is the signal).
    println!("cargo:rerun-if-changed=src/minigame/crown_court");
}
