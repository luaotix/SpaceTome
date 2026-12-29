use std::{env, fs, path::PathBuf};

// Windows 8+ awareness enables layered child windows. Use the same .res format as
// the main workspace so the offline GNU toolchain needs no resource compiler.
include!("product_info.rs");
fn main() {
    println!("cargo:rerun-if-changed=../product_info.rs");
    println!("cargo:rerun-if-changed=../monitor_resources.rs");
    let xml = br#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
    <assemblyIdentity type="win32" name="APP_NAME" version="1.0.0.0"/>
    <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
    <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
        <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application></compatibility>
    <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
        <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings></application>
</assembly>"#;
    let bin = match env!("CARGO_PKG_NAME") {
        "space-data" => "SpaceData",
        "space-monitor" => "SpaceMonitor",
        _ => panic!("unexpected host"),
    };
    if bin == "SpaceData" {
        let library = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tools/zstd");
        println!("cargo:rerun-if-changed={}/libzstd.a", library.display());
        println!("cargo:rustc-link-search=native={}", library.display());
    }
    let mut res = vec![];
    record(&mut res, 0, 0, &[]);
    let manifest = std::str::from_utf8(xml).unwrap().replace("APP_NAME", bin);
    record(&mut res, 24, 1, manifest.as_bytes());
    record(&mut res, 16, 1, &version(bin));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{bin}.res"));
    fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bin={bin}={}", out.display());
}
