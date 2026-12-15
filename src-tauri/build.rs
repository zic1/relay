fn main() {
    // The dev build finds the engine at `binaries/opencode-<target triple>` (Tauri's
    // `externalBin` naming), so it needs the triple at compile time.
    println!(
        "cargo:rustc-env=RELAY_TARGET_TRIPLE={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    tauri_build::build()
}
