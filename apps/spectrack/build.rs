//! Links the logo into the executable, for Explorer, the taskbar and the
//! tray. `spectrack.res` is compiled from `spectrack.rc` by
//! `assets/icon.ps1` and kept in the repository: the MSVC linker reads it
//! as it is, so building needs no resource compiler and no extra crate.

fn main() {
    println!("cargo::rerun-if-changed=spectrack.res");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").expect("set by Cargo");
        println!("cargo::rustc-link-arg-bins={dir}/spectrack.res");
    }
}
