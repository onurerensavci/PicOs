// Gives the Windows program its icon and file details, so it looks like an app in
// Explorer and on the taskbar rather than a blank console program.
fn main() {
    println!("cargo:rerun-if-changed=assets/picotools.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/picotools.ico")
            .set("ProductName", "PicoTools")
            .set("FileDescription", "PicoTools - SD card toolbox for Pico Launcher")
            .set("LegalCopyright", "Free for non-commercial use");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not add the Windows icon: {e}");
        }
    }
}
