fn main() {
    println!("cargo::rerun-if-changed=Cargo.toml");
    println!("cargo::rerun-if-changed=assets/wowrust.ico");

    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon_path = std::path::Path::new("assets/wowrust.ico");
        if icon_path.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/wowrust.ico");
            res.set("ProductName", "WowRust");
            res.set(
                "FileDescription",
                "WowRust — World of Warcraft Addon Updater",
            );
            res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
            res.set("FileVersion", env!("CARGO_PKG_VERSION"));
            if let Err(err) = res.compile() {
                println!("cargo:warning=winresource skipped: {err}");
            }
        }
    }
}
