use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let sweeteditor_dir = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("vendor")
        .join("SweetEditor");

    assert!(
        sweeteditor_dir.join("CMakeLists.txt").exists(),
        "SweetEditor submodule not found at {}. Run `git submodule update --init --recursive`.",
        sweeteditor_dir.display()
    );

    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir.join("CMakeLists.txt").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir.join("include/sweeteditor/c_api.h").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir
            .join("include/sweeteditor/decoration.h")
            .display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir
            .join("include/sweeteditor/protocol_codec.h")
            .display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir.join("src/decoration.cpp").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir.join("src/layout.cpp").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir
            .join("cmake/SweetEditorThirdParty.cmake")
            .display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweeteditor_dir
            .join("src/editor_core.cpp")
            .display()
    );

    // Stage SweetEditor's CMake/include/src tree into OUT_DIR so we can quote upstream
    // third-party include paths for Windows workspaces with spaces without dirtying the submodule.
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let staged_dir = out_dir.join("sweeteditor-src");
    stage_sweeteditor_sources(&sweeteditor_dir, &staged_dir);

    let mut cfg = cmake::Config::new(&staged_dir);
    // Always build SweetEditor in Release mode so MSVC links against release CRT (/MD),
    // matching Rust's default MSVC runtime in both debug and release Cargo profiles.
    cfg.profile("Release")
        .define("SWEETEDITOR_BUILD_STATIC", "ON")
        .define("SWEETEDITOR_BUILD_SHARED", "OFF")
        .define("SWEETEDITOR_BUILD_TESTS", "OFF")
        .define("SWEETEDITOR_BUILD_WASM_C_ABI", "OFF")
        .define("SWEETEDITOR_BUILD_WASM_EMBIND", "OFF")
        .define("SWEETEDITOR_BUILD_ANDROID_JNI", "OFF")
        .define("SWEETEDITOR_BUILD_APPLE_FRAMEWORK", "OFF");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    let dst = cfg.build();

    let lib_dir = dst.join("lib");
    let lib64_dir = dst.join("lib64");
    if lib_dir.exists() {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    }
    if lib64_dir.exists() {
        println!("cargo:rustc-link-search=native={}", lib64_dir.display());
    }

    println!("cargo:rustc-link-lib=static=sweeteditor_static");

    match (target_os.as_str(), target_env.as_str()) {
        ("windows", "msvc") => {
            println!("cargo:rustc-link-lib=dylib=DbgHelp");
        }
        ("windows", "gnu") => {
            println!("cargo:rustc-link-lib=dylib=DbgHelp");
            println!("cargo:rustc-link-lib=dylib=stdc++");
        }
        ("macos", _) => {
            println!("cargo:rustc-link-lib=dylib=c++");
        }
        _ => {
            println!("cargo:rustc-link-lib=dylib=stdc++");
        }
    }
}

fn stage_sweeteditor_sources(upstream: &Path, staged: &Path) {
    fs::create_dir_all(staged).expect("create staged sweeteditor dir");
    sync_file_if_changed(
        &upstream.join("CMakeLists.txt"),
        &staged.join("CMakeLists.txt"),
    );
    sync_dir_recursive(&upstream.join("cmake"), &staged.join("cmake"));
    sync_dir_recursive(&upstream.join("include"), &staged.join("include"));
    sync_dir_recursive(&upstream.join("src"), &staged.join("src"));

    // Point SweetEditorThirdParty.cmake directly at upstream `3dparty/` (avoids copying ~21 MB)
    // and quote each include path so Windows paths containing spaces work reliably.
    let upstream_3p = upstream
        .join("3dparty")
        .to_string_lossy()
        .replace('\\', "/");
    let third_party_cmake = staged.join("cmake/SweetEditorThirdParty.cmake");
    let raw_3p = fs::read_to_string(&third_party_cmake).expect("read SweetEditorThirdParty.cmake");
    let patched_3p: String = raw_3p
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if let Some(rest) = trimmed
                .strip_prefix("include(${CMAKE_CURRENT_LIST_DIR}/../3dparty/")
                .and_then(|s| s.strip_suffix(')'))
            {
                format!("include(\"{upstream_3p}/{rest}\")")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert!(
        patched_3p.contains(&upstream_3p),
        "failed to rewrite 3dparty path in SweetEditorThirdParty.cmake"
    );
    write_bytes_if_changed(&third_party_cmake, patched_3p.as_bytes());
}

fn sync_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create staged subdirectory");
    for entry in fs::read_dir(src).expect("read upstream dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            sync_dir_recursive(&src_path, &dst_path);
        } else if ty.is_file() {
            sync_file_if_changed(&src_path, &dst_path);
        }
    }
}

fn sync_file_if_changed(src: &Path, dst: &Path) {
    let bytes = fs::read(src).expect("read upstream file");
    write_bytes_if_changed(dst, &bytes);
}

fn write_bytes_if_changed(dst: &Path, bytes: &[u8]) {
    if let Ok(existing) = fs::read(dst)
        && existing == bytes
    {
        return;
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(dst, bytes).expect("write staged file");
}
