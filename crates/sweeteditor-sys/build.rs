use std::env;
use std::path::PathBuf;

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

    let mut cfg = cmake::Config::new(&sweeteditor_dir);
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
