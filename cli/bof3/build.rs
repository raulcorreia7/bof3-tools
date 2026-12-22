// SPDX-License-Identifier: MIT
use std::path::PathBuf;
use std::process::Command;

fn pkg_config_libdir() -> PathBuf {
    let output = Command::new("pkg-config")
        .args(["--variable=libdir", "openbof_ffi"])
        .output()
        .unwrap_or_else(|err| {
            panic!(
                "feature `openbof-ffi` requires OPENBOF_FFI_DIR or pkg-config (`openbof_ffi`); \
                 failed to execute pkg-config: {err}"
            )
        });

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!(
            "feature `openbof-ffi` requires OPENBOF_FFI_DIR pointing to the directory containing \
             libopenbof_ffi, or PKG_CONFIG_PATH pointing to the directory containing \
             openbof_ffi.pc (pkg-config failed with {}: {})",
            output.status,
            stderr.trim()
        );
    }

    let libdir = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if libdir.is_empty() {
        panic!("pkg-config returned an empty libdir for `openbof_ffi`");
    }

    PathBuf::from(libdir)
}

fn main() {
    println!("cargo::rerun-if-env-changed=OPENBOF_FFI_DIR");
    println!("cargo::rerun-if-env-changed=PKG_CONFIG_PATH");

    if std::env::var_os("CARGO_FEATURE_OPENBOF_FFI").is_none() {
        return;
    }

    let ffi_dir = match std::env::var_os("OPENBOF_FFI_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => pkg_config_libdir(),
    };

    if !ffi_dir.is_dir() {
        panic!(
            "OpenBOF FFI library directory does not exist or is not a directory: {}",
            ffi_dir.display()
        );
    }

    #[cfg(target_os = "linux")]
    let expected = ffi_dir.join("libopenbof_ffi.so");
    #[cfg(target_os = "macos")]
    let expected = ffi_dir.join("libopenbof_ffi.dylib");
    #[cfg(target_os = "windows")]
    let expected = ffi_dir.join("openbof_ffi.lib");

    if !expected.is_file() {
        panic!(
            "expected OpenBOF FFI library not found at {}",
            expected.display()
        );
    }

    println!("cargo::rustc-link-search=native={}", ffi_dir.display());
    println!("cargo::rustc-link-lib=dylib=openbof_ffi");

    #[cfg(unix)]
    println!("cargo::rustc-link-arg=-Wl,-rpath,{}", ffi_dir.display());
}
