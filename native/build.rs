use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=KESTREL_HERDR_EXE");
    let runtime = std::env::var_os("KESTREL_HERDR_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../herdr/target/release/herdr.exe"));
    let runtime = runtime.canonicalize().unwrap_or_else(|error| {
        panic!("Set KESTREL_HERDR_EXE to a compatible Windows Herdr binary, or build it in the sibling herdr checkout: {error}");
    });
    println!("cargo:rerun-if-changed={}", runtime.display());
    println!(
        "cargo:rustc-env=KESTREL_EMBEDDED_RUNTIME={}",
        runtime.display()
    );
}
