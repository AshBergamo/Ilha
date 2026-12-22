use std::{env, fs, path::PathBuf, process::Command};

// Cargo builds, tests and the packaged executable all need the same RT_GROUP_ICON.
fn main() {
    println!("cargo:rerun-if-changed=assets/obsidiana.ico");
    println!("cargo:rerun-if-changed=assets/obsidiana.rc");
    if env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-msvc") {
        return;
    }
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK root"))
                .join("Windows Kits/10")
        });
    let rc = fs::read_dir(sdk.join("bin"))
        .expect("Install the Windows 10 or 11 SDK")
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = name
                .to_str()?
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            let tool = entry.path().join("x64/rc.exe");
            tool.is_file().then_some((version, tool))
        })
        .max()
        .expect("Install the x64 Windows SDK resource compiler")
        .1;
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("obsidiana-icon.res");
    let status = Command::new(rc)
        .current_dir("assets")
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("obsidiana.rc")
        .status()
        .expect("Run the Windows SDK resource compiler");
    assert!(status.success(), "Failed to embed the Obsidiana icon");
    println!("cargo:rustc-link-arg={}", res.display());
}
