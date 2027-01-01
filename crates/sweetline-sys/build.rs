use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let sweetline_dir = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("vendor")
        .join("SweetLine");

    assert!(
        sweetline_dir.join("CMakeLists.txt").exists(),
        "SweetLine submodule not found at {}. Run `git submodule update --init --recursive`.",
        sweetline_dir.display()
    );

    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        sweetline_dir.join("CMakeLists.txt").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        sweetline_dir.join("include/sweetline/c_sweetline.h").display()
    );

    // Build ONLY the SweetLine C++17 engine library (never bundle or embed any syntax JSON files).
    // Always use Release profile so Windows MSVC links cleanly against release CRT (/MD).
    let mut cfg = cmake::Config::new(&sweetline_dir);
    cfg.profile("Release")
        .define("SWEETLINE_BUILD_STATIC", "ON")
        .define("SWEETLINE_BUILD_SHARED", "OFF")
        .define("SWEETLINE_MERGE_STATIC_LIBS", "ON")
        .define("SWEETLINE_BUILD_TESTS", "OFF")
        .define("SWEETLINE_BUILD_ANDROID_JNI", "OFF")
        .define("SWEETLINE_BUILD_WASM_EMBIND", "OFF")
        .define("SWEETLINE_BUILD_APPLE_FRAMEWORK", "OFF");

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

    println!("cargo:rustc-link-lib=static=sweetline_static");

    match (target_os.as_str(), target_env.as_str()) {
        ("windows", "msvc") => {
            println!("cargo:rustc-link-lib=dylib=ws2_32");
        }
        ("windows", "gnu") => {
            println!("cargo:rustc-link-lib=dylib=ws2_32");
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
