use std::env;

use embed_resource::ParamsIncludeDirs;

fn main() {
    println!("cargo:rerun-if-changed=windows/ys-compass.rc");
    println!("cargo:rerun-if-changed=windows/ys-compass.ico");
    // embed-resource honours `RC` even when the target is Linux.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // gpui loads icon 1 from the exe for the window and taskbar.
    embed_resource::compile("windows/ys-compass.rc", ParamsIncludeDirs(["windows"]))
        .manifest_required()
        .expect("the exe icon needs a resource compiler");
}
