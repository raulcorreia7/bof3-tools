// SPDX-License-Identifier: MIT
fn main() {
    println!("cargo::rerun-if-env-changed=OPENBOF_FFI_DIR");

    if std::env::var_os("CARGO_FEATURE_OPENBOF_FFI").is_none() {
        return;
    }

    #[cfg(unix)]
    if let Some(ffi_dir) = std::env::var_os("OPENBOF_FFI_DIR") {
        let path = std::path::Path::new(&ffi_dir);
        println!("cargo::rustc-link-arg=-Wl,-rpath,{}", path.display());
    }
}
