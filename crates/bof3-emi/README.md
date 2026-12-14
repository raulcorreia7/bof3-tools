# bof3-emi

The EMI container and the game formats stored in it: packing, `emi.json` manifests, LZ77, area
bundles, type-8 cue tables, classification and coverage. The PlayStation formats inside the entries
(VAB, SEP, VRAM, CLUT) are in `psx-formats`; the `bof3` command line exposes the container verbs.

```sh
cargo test -p bof3-emi
```

Container, manifest contract, module map and tests:
[bof3-emi](../../docs/crates.md#bof3-emi).
