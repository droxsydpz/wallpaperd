fn main() {
    embed_icon();
    // Embed the application manifest (Windows 10+ compatibility, per-monitor DPI).
    // Without it Windows refuses to create layered child windows, which the
    // 24H2+ desktop layout needs.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("wallpaperd.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    }
}

/// Embed assets/icon.ico as icon resource 1 (Explorer, the taskbar and LoadIconW use it).
fn embed_icon() {
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id(&icon.display().to_string(), "1");
        if let Err(e) = res.compile() {
            println!("cargo:warning=couldn't embed the icon: {e}");
        }
    }
}
