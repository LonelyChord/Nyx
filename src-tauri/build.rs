use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn find_profile_dir(out_dir: &Path) -> Option<PathBuf> {
    let mut prev = out_dir;
    for anc in out_dir.ancestors().skip(1) {
        if prev.file_name().and_then(|n| n.to_str()) == Some("build") {
            return Some(anc.to_path_buf());
        }
        prev = anc;
    }
    None
}

fn stage_amp_proxy_dll(manifest_dir: &Path) {
    let src_dll = manifest_dir.join("c_proxy").join("amp_proxy.dll");
    if !src_dll.exists() {
        return;
    }
    if let Ok(out_dir_str) = env::var("OUT_DIR") {
        let out_dir = PathBuf::from(out_dir_str);
        let _ = fs::copy(&src_dll, out_dir.join("amp_proxy.dll"));
        if let Some(profile_dir) = find_profile_dir(&out_dir) {
            let _ = fs::copy(&src_dll, profile_dir.join("amp_proxy.dll"));
            let deps_dir = profile_dir.join("deps");
            if deps_dir.exists() {
                let _ = fs::copy(&src_dll, deps_dir.join("amp_proxy.dll"));
            }
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=c_proxy/amp_proxy.dll");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    stage_amp_proxy_dll(&manifest_dir);

    let win_attrs =
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(win_attrs))
        .expect("failed to run tauri-build");
}
