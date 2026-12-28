fn main() {
    println!("cargo:rerun-if-changed=../../assets/branding/icon/mcseedr-icon.ico");
    println!("cargo:rerun-if-changed=../../native/dxc/x64/dxcompiler.dll");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/branding/icon/mcseedr-icon.ico");
        resource.set("FileDescription", "MCSEEDR World Explorer");
        resource.set("ProductName", "MCSEEDR");
        resource.set("CompanyName", "GrimTech");
        resource.set(
            "LegalCopyright",
            "Copyright © 2026 Patrick Jr. and MCSEEDR contributors",
        );
        resource.set("InternalName", "mcseedr-ui");
        resource.set("OriginalFilename", "mcseedr-ui.exe");
        resource.set_language(0x0809);
        if let Err(error) = resource.compile() {
            println!("cargo:warning=icon resource was not embedded: {error}");
        }
        let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let source = manifest.join("../../native/dxc/x64/dxcompiler.dll");
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            let out = std::path::PathBuf::from(out_dir);
            let build_dir = out
                .ancestors()
                .find(|path| path.file_name().is_some_and(|name| name == "build"));
            if let Some(profile_dir) = build_dir.and_then(|path| path.parent()) {
                let target = profile_dir.join("dxcompiler.dll");
                if let Err(error) = std::fs::copy(&source, &target) {
                    println!("cargo:warning=dxcompiler.dll was not copied: {error}");
                }
            }
        }
    }
}
