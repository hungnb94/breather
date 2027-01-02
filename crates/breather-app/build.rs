//! Links the Swift code of `shortcuts/`, which `cargo xtask bundle` compiles.

use std::env;

const LIBRARY: &str = "BREATHER_SHORTCUTS_LIBRARY";
const SWIFT_FOLDERS: &str = "BREATHER_SWIFT_FOLDERS";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={LIBRARY}");
    println!("cargo::rerun-if-env-changed={SWIFT_FOLDERS}");
    if env::var_os("CARGO_FEATURE_SHORTCUTS").is_none() {
        return;
    }
    let (Ok(library), Some(folders)) = (env::var(LIBRARY), env::var_os(SWIFT_FOLDERS)) else {
        // Enough to check the code, which needs no Swift.
        println!("cargo::warning=only `cargo xtask bundle` can link the feature `shortcuts`");
        return;
    };
    println!("cargo::rerun-if-changed={library}");
    // Nothing in Rust refers to the actions, so the linker would leave them out.
    println!("cargo::rustc-link-arg-bins=-force_load");
    println!("cargo::rustc-link-arg-bins={library}");
    println!("cargo::rustc-link-arg-bins=-Wl,-rpath,/usr/lib/swift");
    for folder in env::split_paths(&folders) {
        println!("cargo::rustc-link-search=native={}", folder.display());
    }
}
