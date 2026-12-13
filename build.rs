fn main() {
    println!("cargo:rerun-if-changed=ui/kitclip.ico");
    winresource::WindowsResource::new()
        .set_icon("ui/kitclip.ico")
        .set("FileDescription", "Kitclip")
        .set("ProductName", "Kitclip")
        .set("OriginalFilename", "Kitclip.exe")
        .compile()
        .expect("Build Windows resources");
}
