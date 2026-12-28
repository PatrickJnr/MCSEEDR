use std::path::PathBuf;

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#;

fn main() {
    let icon = "../../assets/branding/icon/mcseedr-icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-env-changed=MCSEEDR_PAYLOAD");
    let payload = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("payload.bin");
    let (title, name) = match std::env::var_os("MCSEEDR_PAYLOAD").filter(|path| !path.is_empty()) {
        Some(path) => {
            println!("cargo:rerun-if-changed={}", path.display());
            std::fs::copy(&path, &payload).expect("MCSEEDR_PAYLOAD cannot be read");
            ("MCSEEDR Setup", "mcseedr-setup")
        }
        None => {
            std::fs::write(&payload, []).unwrap();
            ("MCSEEDR Uninstall", "uninstall")
        }
    };
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        }
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(icon);
        resource.set_manifest(MANIFEST);
        resource.set("FileDescription", title);
        resource.set("ProductName", "MCSEEDR");
        resource.set("CompanyName", "GrimTech");
        resource.set(
            "LegalCopyright",
            "Copyright © 2026 Patrick Jr. and MCSEEDR contributors",
        );
        resource.set("InternalName", name);
        resource.set("OriginalFilename", &format!("{name}.exe"));
        resource.set_language(0x0809);
        if let Err(error) = resource.compile() {
            println!("cargo:warning=icon resource was not embedded: {error}");
        }
    }
}
