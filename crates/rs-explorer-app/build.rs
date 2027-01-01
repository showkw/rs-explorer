fn main() {
    // GPUI 0.3.0 (`gpui_platform_windows`) already embeds the Windows PerMonitorV2 DPI
    // and Common Controls v6 application manifest (resource ID 24). Keep this build script
    // ready for future custom application icons / version metadata without duplicating ID 24.
    println!("cargo:rerun-if-changed=build.rs");
}
