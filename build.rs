use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/kestrel.rc");
    println!("cargo:rerun-if-changed=assets/kestrel.ico");
    embed_resource::compile("assets/kestrel.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("Could not embed the Kestrel Windows icon");

    // The herdr runtime is vendored directly inside this repository at `herdr/`.
    // Resolution order for the binary that gets embedded via `include_bytes!`:
    //   1. `KESTREL_HERDR_EXE` (if set and the file exists),
    //   2. an already-built `herdr/target/{release,debug}/herdr[.exe]`,
    //   3. an automatic `cargo build` of the vendored `herdr` checkout,
    //   4. a placeholder stub in OUT_DIR so the app still compiles and the
    //      runtime degrades to an inline message instead of a build failure.
    println!("cargo:rerun-if-env-changed=KESTREL_HERDR_EXE");
    println!("cargo:rerun-if-env-changed=ZIG");
    println!("cargo:rerun-if-changed=herdr/Cargo.toml");
    println!("cargo:rerun-if-changed=herdr/Cargo.lock");
    println!("cargo:rerun-if-changed=herdr/src");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let herdr_dir = manifest_dir.join("herdr");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let out_runtime = out_dir.join("herdr-runtime.bin");
    let exe_name = herdr_exe_name();
    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".to_owned());

    let mut reason = String::new();
    let located = match locate_runtime(&herdr_dir, &exe_name) {
        Ok(found) => found,
        Err(error) => {
            reason = error;
            None
        }
    };
    let binary = match located {
        Some(found) => Some(found),
        None => match build_runtime(&herdr_dir, &profile, &exe_name, &out_dir) {
            Ok(built) => built,
            Err(error) => {
                if !reason.is_empty() {
                    reason = format!("{reason}; {error}");
                } else {
                    reason = error;
                }
                None
            }
        },
    };

    match binary {
        Some(binary) => {
            fs::copy(&binary, &out_runtime)
                .unwrap_or_else(|error| panic!("Could not stage the herdr runtime: {error}"));
            println!("cargo:rustc-env=KESTREL_EMBEDDED_RUNTIME={}", out_runtime.display());
            println!("cargo:rustc-env=KESTREL_RUNTIME_STUB=0");
            println!("cargo:rerun-if-changed={}", binary.display());
        }
        None => {
            let detail = if reason.is_empty() {
                "no herdr checkout found".to_owned()
            } else {
                reason
            };
            println!("cargo:warning=herdr runtime unavailable ({detail}); embedding a placeholder so the app starts with the runtime disabled");
            // A tiny, clearly-invalid payload so `include_bytes!` has a real file
            // and the app can start, showing an inline runtime-unavailable notice.
            fs::write(&out_runtime, b"KESTREL_RUNTIME_PLACEHOLDER").expect("write stub runtime");
            println!("cargo:rustc-env=KESTREL_EMBEDDED_RUNTIME={}", out_runtime.display());
            println!("cargo:rustc-env=KESTREL_RUNTIME_STUB=1");
        }
    }
}

fn herdr_exe_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "herdr.exe"
    } else {
        "herdr"
    }
}

/// Look for a herdr binary that already exists: the `KESTREL_HERDR_EXE`
/// override, then the prebuilt release and debug artifacts.
fn locate_runtime(herdr_dir: &Path, exe_name: &str) -> Result<Option<PathBuf>, String> {
    if let Some(path) = env::var_os("KESTREL_HERDR_EXE") {
        let path = PathBuf::from(&path);
        if path.is_file() {
            return Ok(Some(path.canonicalize().unwrap_or(path)));
        }
        return Err(format!(
            "KESTREL_HERDR_EXE is set but does not point at a file: {}",
            path.display()
        ));
    }
    for profile in ["release", "debug"] {
        let candidate = herdr_dir.join("target").join(profile).join(exe_name);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Build the vendored herdr checkout and return the produced binary.
fn build_runtime(herdr_dir: &Path, profile: &str, exe_name: &str, out_dir: &Path) -> Result<Option<PathBuf>, String> {
    if !herdr_dir.join("Cargo.toml").is_file() {
        return Ok(None);
    }
    let release = profile == "release";
    let profile_dir = if release { "release" } else { "debug" };
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(herdr_dir.join("Cargo.toml"))
        .env_remove("KESTREL_HERDR_EXE");
    if release {
        command.arg("--release");
    }
    // The vendored libghostty-vt needs Zig 0.16.0. Download and cache it if needed.
    // Only when the caller has not set `ZIG` already.
    if env::var_os("ZIG").is_none() {
        match ensure_zig(&out_dir) {
            Ok(zig_path) => {
                command.env("ZIG", zig_path);
            }
            Err(err) => {
                println!("cargo:warning=Could not ensure Zig toolchain: {err}");
            }
        }
    }
    let status = command
        .status()
        .map_err(|error| format!("could not run cargo to build herdr: {error}"))?;
    if !status.success() {
        return Err(format!("cargo build of herdr failed with {status}"));
    }
    let binary = herdr_dir
        .join("target")
        .join(profile_dir)
        .join(exe_name);
    if binary.is_file() {
        Ok(Some(binary))
    } else {
        Err(format!(
            "herdr build finished but {} was not produced",
            binary.display()
        ))
    }
}

/// Download and extract Zig 0.16.0 if not already cached.
fn ensure_zig(out_dir: &Path) -> Result<PathBuf, String> {
    let zig_version = "0.16.0";
    let zig_archive = format!("zig-windows-x86_64-{}.zip", zig_version);
    let zig_url = format!("https://ziglang.org/download/{}/{}", zig_version, zig_archive);
    let zig_cache_dir = out_dir.join("zig-cache");
    let zig_extract_dir = zig_cache_dir.join(format!("zig-windows-x86_64-{}", zig_version));
    let zig_exe = zig_extract_dir.join("zig.exe");

    // If zig.exe already exists, use it
    if zig_exe.is_file() {
        return Ok(zig_exe);
    }

    fs::create_dir_all(&zig_cache_dir)
        .map_err(|e| format!("Failed to create zig cache dir: {}", e))?;

    let zip_path = zig_cache_dir.join(&zig_archive);

    // Download if not cached
    if !zip_path.is_file() {
        println!("cargo:warning=Downloading Zig {} for herdr build (169 MB, one-time download)...", zig_version);
        download_file(&zig_url, &zip_path)?;
    }

    // Extract
    println!("cargo:warning=Extracting Zig toolchain...");
    extract_zip(&zip_path, &zig_cache_dir)?;

    if zig_exe.is_file() {
        Ok(zig_exe)
    } else {
        Err(format!("zig.exe not found after extraction at {}", zig_exe.display()))
    }
}

/// Download a file from a URL to a destination path.
fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let output = Command::new("powershell")
        .arg("-NoProfile")
        .arg("-Command")
        .arg(format!(
            "Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
            url,
            dest.display()
        ))
        .output()
        .map_err(|e| format!("Failed to run PowerShell for download: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "Download failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

/// Extract a ZIP file to a destination directory.
fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let output = Command::new("powershell")
        .arg("-NoProfile")
        .arg("-Command")
        .arg(format!(
            "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
            zip_path.display(),
            dest_dir.display()
        ))
        .output()
        .map_err(|e| format!("Failed to run PowerShell for extraction: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "Extraction failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}
