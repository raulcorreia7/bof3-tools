# bof3-ffi

C11 ABI bindings (`cdylib`, `staticlib`, `rlib`) for the Breath of Fire III disc, EMI, format,
catalog and asset decoders (`bof3-catalog`, `bof3-emi`, `bof3-formats`, `bof3-assets`).

Header: [include/bof3_tools.h](include/bof3_tools.h).

- Opaque handles (`bof3_disc_t`, `bof3_emi_t`, `bof3_derived_list_t`, `bof3_catalog_builder_t`, `bof3_catalog_t`)
- Explicit fixed-width status codes (`bof3_status_t`) plus thread-local `bof3_last_error_message()`
- Caller-freed byte buffers (`bof3_bytes_t`) released via `bof3_free_bytes()`
- Packed ABI version query (`bof3_abi_version()`)
- Zero panics across FFI (`catch_unwind` at every boundary)

```sh
cargo test -p bof3-ffi
```
