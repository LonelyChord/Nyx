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

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let src_tauri = manifest_dir.join("..").join("src-tauri");
    let src_dll = src_tauri.join("c_proxy").join("amp_proxy.dll");
    let app_manifest = src_tauri.join("app.manifest");

    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=src/shaders.hlsl");
    println!("cargo:rerun-if-changed={}", src_dll.display());
    println!("cargo:rerun-if-changed={}", app_manifest.display());

    if src_dll.exists() {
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

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        if env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "msvc" {
            let _ = embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional();
        }
    }
}
