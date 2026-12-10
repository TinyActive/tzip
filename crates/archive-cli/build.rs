fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../archive-desktop/icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        embed_icon();
    }
}

/// Gives `tzip.exe` the TZip icon so it is not shown with the generic console-program icon in Explorer.
#[cfg(windows)]
fn embed_icon() {
    let mut res = tauri_winres::WindowsResource::new();
    res.set_icon("../archive-desktop/icons/icon.ico");
    if let Err(e) = res.compile() {
        assert!(std::env::var_os("CI").is_none(), "cannot embed the tzip.exe icon: {e}");
        println!("cargo:warning=cannot embed the tzip.exe icon: {e}");
    }
}

#[cfg(not(windows))]
fn embed_icon() {}
