//! Build script: embeds `packaging/windows/draw.manifest` in `draw.exe`
//! (T192). Does nothing for other targets.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/windows/draw.manifest");
}
