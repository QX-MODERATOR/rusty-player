fn main() {
    println!("cargo:rerun-if-changed=assets/rusty-music.ico");
    winresource::WindowsResource::new().set_icon("assets/rusty-music.ico").set("ProductName", "Rusty Music").set("FileDescription", "Rusty Music").compile().unwrap();
}
