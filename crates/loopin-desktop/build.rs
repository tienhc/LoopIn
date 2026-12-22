fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/app/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/app/icon.ico")
            .set("ProductName", "LoopIn")
            .set("FileDescription", "LoopIn")
            .set("OriginalFilename", "loopin.exe")
            .compile()
            .expect("compile LoopIn Windows icon and metadata");
    }
}
