fn main() {
    // Linux: libgtk-layer-shell ships next to the program (lib/), so no extra package is needed
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/lib");
    }
}
