use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(ayurust_registered)");
    println!("cargo:rerun-if-env-changed=AYURUST_APP_FILE");
    // Build.ps1 supplies a developer-owned file outside the checkout. Only
    // the file path, never the registration itself, goes through Cargo.
    if let Some(file) = env::var_os("AYURUST_APP_FILE").filter(|s| !s.is_empty()) {
        let path = PathBuf::from(file);
        let invalid = "Expected a private registration file outside the source tree with a numeric ID and 32-digit hexadecimal hash on separate lines";
        assert!(
            path.is_absolute() && path.is_file() && path.metadata().expect(invalid).len() <= 128,
            "{invalid}"
        );
        let path = path.canonicalize().expect(invalid);
        assert!(
            !path.starts_with(env::current_dir().unwrap().canonicalize().unwrap()),
            "{invalid}"
        );
        let data = fs::read_to_string(&path).expect(invalid);
        let mut lines = data.trim_start_matches('\u{feff}').trim().lines();
        let id = lines.next().unwrap_or_default().trim();
        let hash = lines.next().unwrap_or_default().trim();
        assert!(
            lines.next().is_none()
                && id.bytes().all(|b| b.is_ascii_digit())
                && id.parse::<i32>().is_ok_and(|v| v > 0)
                && hash.len() == 32
                && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "{invalid}"
        );
        println!("cargo:rustc-cfg=ayurust_registered");
    }
    println!("cargo:rerun-if-changed=assets/AyuRust.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let path = dir.join("AyuRust.rc");
    let resource = dir.join("AyuRust.res");
    let version = env!("CARGO_PKG_VERSION");
    let parts = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    fs::write(
        &path,
        format!(
            r#"
#pragma code_page(65001)
1 ICON "assets/AyuRust.ico"
1 VERSIONINFO
 FILEVERSION {parts}
 PRODUCTVERSION {parts}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "ProductName", "AyuRust\0"
   VALUE "FileDescription", "AyuRust Desktop - independent Telegram API client\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductVersion", "{version}\0"
   VALUE "OriginalFilename", "AyuRust.exe\0"
   VALUE "InternalName", "AyuRust\0"
   VALUE "Comments", "Independent free software. GPL-3.0-or-later.\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let rc = env::var_os("RC").unwrap_or_else(|| "rc.exe".into());
    let ok = Command::new(rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg(&path)
        .status()
        .expect("Windows SDK rc.exe required. Use the x64 Native Tools Command Prompt.");
    assert!(ok.success(), "Failed to compile Windows resources");
    println!("cargo:rustc-link-arg-bin=AyuRust={}", resource.display());
}
