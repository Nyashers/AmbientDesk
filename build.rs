use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(kits_bin)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let candidate = dir.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/ambientdesk.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = manifest_dir.join("assets").join("ambientdesk.ico");

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; building without embedded Windows icon/VERSIONINFO");
        return;
    };

    let ico_line = if ico_path.is_file() {
        let escaped = ico_path.to_string_lossy().replace('\\', "/");
        format!("1 ICON \"{escaped}\"\n")
    } else {
        String::new()
    };

    let rc_content = format!(
        "#pragma code_page(65001)\n\
         {ico_line}\
         1 VERSIONINFO\n\
         FILEVERSION 0,5,1,0\n\
         PRODUCTVERSION 0,5,1,0\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x2L\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904b0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"AmbientDesk\"\n\
               VALUE \"FileDescription\", \"AmbientDesk - Snow Season (Desktop GPU Overlay)\"\n\
               VALUE \"FileVersion\", \"0.5.1.0\"\n\
               VALUE \"InternalName\", \"AmbientDesk\"\n\
               VALUE \"LegalCopyright\", \"AmbientDesk\"\n\
               VALUE \"OriginalFilename\", \"AmbientDesk.exe\"\n\
               VALUE \"ProductName\", \"AmbientDesk\"\n\
               VALUE \"ProductVersion\", \"0.5.1 Beta Ru\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x0409, 1200\n\
           END\n\
         END\n"
    );

    let rc_path = out_dir.join("ambientdesk.rc");
    let res_path = out_dir.join("ambientdesk.res");
    fs::write(&rc_path, rc_content).expect("write ambientdesk.rc");

    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("invoke Windows SDK rc.exe");

    if !status.success() {
        panic!("rc.exe failed with status {status}");
    }

    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
