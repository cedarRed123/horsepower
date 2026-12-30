fn main() {
    println!("cargo:rerun-if-changed=assets/horsepower.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/horsepower.ico")
            .compile()
            .expect("embed the icon");
    }
    // The BIOS WMI interface needs administrator, so the app asks for it on launch.
    // Only the window app: the command-line tool and tests stay unelevated.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=horsepower=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=horsepower=/MANIFESTUAC:level='requireAdministrator'");
        // Static imports resolve from System32 only, before main() runs.
        println!("cargo:rustc-link-arg-bin=horsepower=/DEPENDENTLOADFLAG:0x800");
    }
}
