use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let target = env::var("TARGET").expect("TARGET");
    assert_eq!(
        target, "x86_64-pc-windows-msvc",
        "Kestrel currently supports Windows x64 MSVC only"
    );
    for path in [
        "assets/kestrel.rc",
        "assets/kestrel.ico",
        "herdr/Cargo.toml",
        "herdr/Cargo.lock",
        "herdr/build.rs",
        "herdr/src",
        "herdr/crates",
        "herdr/vendor/portable-pty/src",
        "herdr/vendor/portable-pty/Cargo.toml",
        "herdr/vendor/libghostty-vt/src",
        "herdr/vendor/libghostty-vt/pkg",
        "herdr/vendor/libghostty-vt/include",
        "herdr/vendor/libghostty-vt/build.zig",
        "herdr/vendor/libghostty-vt/build.zig.zon",
        "herdr/vendor/libghostty-vt/VERSION",
        "herdr/vendor/libghostty-vt.vendor.json",
        "herdr/assets",
        "herdr/skills/herdr/SKILL.md",
        "herdr/docs/next/api/herdr-api.schema.json",
        "vendor/lru/src",
        "vendor/lru/Cargo.toml",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=ZIG");
    for name in [
        "LIBGHOSTTY_VT_OPTIMIZE",
        "LIBGHOSTTY_VT_SIMD",
        "LIBGHOSTTY_VT_ZIG_SYSTEM_DIR",
        "LIBGHOSTTY_VT_WINDOWS_LIBC",
        "HERDR_BUILD_CHANNEL",
        "HERDR_BUILD_ID",
        "HERDR_BUILD_COMMIT",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    embed_resource::compile("assets/kestrel.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("Could not embed the Kestrel Windows icon");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let profile = env::var("PROFILE").expect("PROFILE");
    let cargo_profile = if profile == "debug" { "dev" } else { &profile };
    // Never let a prebuilt executable bypass source/dependency changes.
    let mut command = Command::new(env::var_os("CARGO").expect("CARGO"));
    command
        .current_dir(root.join("herdr"))
        .args([
            "build",
            "--locked",
            "--bin",
            "herdr",
            "--target",
            &target,
            "--profile",
            cargo_profile,
        ])
        .arg("--target-dir")
        .arg(root.join("herdr/target"))
        .env_remove("CARGO_MAKEFLAGS")
        .env_remove("MAKEFLAGS")
        .env_remove("MFLAGS")
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .env_remove("CLIPPY_ARGS")
        .env(
            "CARGO_ENCODED_RUSTFLAGS",
            "-C\u{1f}target-feature=+crt-static",
        )
        .env_remove("RUSTFLAGS")
        .env("CARGO_BUILD_JOBS", "2");
    let status = command
        .status()
        .expect("Could not start the Herdr source build");
    assert!(
        status.success(),
        "Herdr build failed. Install Rust 1.96.1 and Zig 0.16.0, set ZIG if needed, and retry. A real runtime is required."
    );
    let binary = root
        .join("herdr/target")
        .join(&target)
        .join(&profile)
        .join("herdr.exe");
    let bytes = fs::read(&binary).expect("Herdr build did not produce its Windows executable");
    assert!(
        bytes.starts_with(b"MZ") && bytes.len() > 4096,
        "Invalid Herdr executable"
    );
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("herdr-runtime.bin");
    fs::write(&output, bytes).expect("Could not stage the embedded runtime");
    println!(
        "cargo:rustc-env=KESTREL_EMBEDDED_RUNTIME={}",
        output.display()
    );
}
