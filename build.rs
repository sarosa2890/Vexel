use std::{path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=packaging/Vexel.ico");
    println!("cargo:rerun-if-changed=packaging/Vexel.rc");
    let kits = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let compiler = std::env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            std::fs::read_dir(kits)
                .ok()?
                .flatten()
                .map(|e| e.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Vexel.res");
    let result = Command::new(compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&out)
        .arg("packaging/Vexel.rc")
        .status()
        .expect("Windows SDK rc.exe required");
    assert!(result.success(), "resource compilation failed");
    println!("cargo:rustc-link-arg-bin=Vexel={}", out.display());
}
