fn main() {
    println!("cargo:rerun-if-changed=gear.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("gear.ico", "1");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed gear.ico resource: {e}");
        }
    }
}
