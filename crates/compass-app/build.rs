fn main() {
    println!("cargo:rerun-if-changed=windows/ys-compass.rc");
    println!("cargo:rerun-if-changed=windows/ys-compass.ico");

    // gpui loads icon 1 from the exe for the window and taskbar.
    embed_resource::compile("windows/ys-compass.rc", embed_resource::NONE)
        .manifest_required()
        .expect("the exe icon needs a resource compiler");
}
