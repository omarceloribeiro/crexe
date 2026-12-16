// Build the small Finder bridge only on native macOS builders. The packaged
// engine embeds the signed bundle so installation needs no developer tools.
fn main() {
    println!("cargo:rerun-if-changed=src/installation/mac");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    use std::{fs, path::PathBuf, process::Command};
    let app = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("CREXE.app");
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        _ => panic!("Unsupported Finder architecture"),
    };
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::copy(
        "src/installation/mac/Info.plist",
        app.join("Contents/Info.plist"),
    )
    .unwrap();
    assert!(Command::new("xcrun")
        .args([
            "swiftc",
            "-O",
            "-target",
            &format!("{arch}-apple-macos13.0"),
            "src/installation/mac/Services.swift",
            "-o"
        ])
        .arg(app.join("Contents/MacOS/CREXE"))
        .status()
        .unwrap()
        .success());
    assert!(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app)
        .status()
        .unwrap()
        .success());
}
