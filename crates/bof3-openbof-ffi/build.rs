use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=OPENBOF_FFI_DIR");

    if std::env::var_os("CARGO_FEATURE_LIVE_FFI").is_none() {
        return;
    }

    let ffi_dir = std::env::var_os("OPENBOF_FFI_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("feature `live-ffi` requires OPENBOF_FFI_DIR pointing to the directory containing libopenbof_ffi.so");
        });

    if !ffi_dir.is_dir() {
        panic!("OPENBOF_FFI_DIR does not exist or is not a directory: {}", ffi_dir.display());
    }

    #[cfg(target_os = "linux")]
    let expected = ffi_dir.join("libopenbof_ffi.so");
    #[cfg(target_os = "macos")]
    let expected = ffi_dir.join("libopenbof_ffi.dylib");
    #[cfg(target_os = "windows")]
    let expected = ffi_dir.join("openbof_ffi.lib");

    if !expected.is_file() {
        panic!("expected OpenBOF FFI library not found at {}", expected.display());
    }

    println!("cargo::rustc-link-search=native={}", ffi_dir.display());
    println!("cargo::rustc-link-lib=dylib=openbof_ffi");

    #[cfg(unix)]
    println!("cargo::rustc-link-arg=-Wl,-rpath,{}", ffi_dir.display());
}
