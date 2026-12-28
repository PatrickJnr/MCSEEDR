fn main() {
    println!("cargo:rerun-if-changed=../../assets/branding/icon/mcseedr-icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/branding/icon/mcseedr-icon.ico");
        resource.set("FileDescription", "MCSEEDR command line");
        resource.set("ProductName", "MCSEEDR");
        resource.set("CompanyName", "GrimTech");
        resource.set(
            "LegalCopyright",
            "Copyright © 2026 Patrick Jr. and MCSEEDR contributors",
        );
        resource.set("InternalName", "mcseedr");
        resource.set("OriginalFilename", "mcseedr.exe");
        resource.set_language(0x0809);
        if let Err(error) = resource.compile() {
            println!("cargo:warning=icon resource was not embedded: {error}");
        }
    }
}
