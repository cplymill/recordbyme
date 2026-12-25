fn main() {
    const ICON: &str = "assets/RES-Producer.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=build.rs");
    let version = format!(
        "{}.{}.{}.0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set("ProductName", "RES Producer")
        .set("FileDescription", "RES Producer")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", &version)
        .compile()
        .expect("compile RES Producer icon with the Windows SDK");
}
