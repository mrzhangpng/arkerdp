fn main() {
    println!("cargo:rerun-if-changed=assets/arkerdp.rc");
    println!("cargo:rerun-if-changed=assets/arkerdp.ico");
    #[cfg(windows)]
    {
        let _ = embed_resource::compile("assets/arkerdp.rc", embed_resource::NONE);
    }
}
