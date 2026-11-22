# tas-media-proxy

Sovereign pure-Rust media proxy for Tasmanian Cloud (100% imgproxy API compatible, zero Cgo, IotaDB/Lorelake cache, Biota SSRF guards) Ptyktos primitives underneath.

## What it is

tas-media-proxy is part of the Ptyktos substrate — a Rust-native stack extracted from
the Ptyktos fold monorepo and now published as a stand-alone crate.

## Build

```sh
cargo build --release
```

## Surfaces

| Surface | Where |
|---|---|
| Crate root | `src/lib.rs` |
| Binary (if any) | `src/bin/<bin>` |

## Integration

Pin via Cargo:

```toml
[dependencies]
tas-media-proxy = { path = "../tas-media-proxy" }
```

Ptyktos substrate: crates.io: `tas-media-proxy`

## License

SPDX: `Apache-2.0`. Ptyktos substrate (fold-extracted).
