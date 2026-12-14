# bof3-assets

The all-assets extractor: it reads the disc through `psx-cd`, classifies every file and every EMI
slot with `bof3-emi`, and writes one tree of assets with `assets.jsonl` and `summary.txt`. The
decoded views, imports, coverage and tests build on the same stored bytes.

```sh
cargo test -p bof3-assets
```

Modules, output contract and tests:
[bof3-assets](../../docs/crates.md#bof3-assets); the output layout and round trips:
[asset output](../../docs/assets.md).
