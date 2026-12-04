An image proxy written in Rust. It fetches a remote image, resizes or converts it as the URL asks, and serves the result over HTTP. It reads the same URL format as imgproxy.

![media-proxy](assets/social-card.png)

## Status

Preview. Version comes from a parent workspace (`version.workspace = true`) that is not in this repository, so the crate does not build from a fresh clone of this repository alone. It is not published (`publish` is inherited from that workspace too; treat it as not on crates.io). The author of this README change did not build or run it.

The code has about 30 unit and integration tests (counted from `#[test]` attributes; not run here). A load test against imgproxy is written up in [`BENCHMARK_RESULTS.md`](BENCHMARK_RESULTS.md). It was run once on one machine with two virtual users for 15 seconds. It has not been repeated, so do not treat it as a general performance claim.

## What it does

A client asks for a URL that encodes the source image and the wanted operations: resize mode, size, gravity and output format. The proxy checks the URL signature, fetches the source image, applies the operations with the image codecs from the `transcode` crate, and returns the result. It answers conditional requests with `304` and an ETag.

Results are cached by content hash, so a repeated request for the same transform reuses stored bytes. The cache uses the Lorelake store from `iotadb`, reached through the `bedrock` crate.

Outbound fetches are guarded against server-side request forgery. Private and local addresses are blocked unless you turn that off, and the resolved address is pinned for the connection. Signatures use HMAC-SHA256 and the check runs in constant time. Key rotation is supported.

Other endpoints: `/health` (also `/healthz`) and `/metrics`.

## Quick start

Not verified (see Status). From the source, the binary `tas-media-proxy` listens on `0.0.0.0:8088` unless `BIND` is set. Configuration is by environment variables, read in `src/main.rs`:

| Variable | Purpose |
|---|---|
| `BIND` | listen address |
| `IMGPROXY_KEY`, `IMGPROXY_SALT` | URL signing key and salt (also `TAS_MEDIA_PROXY_KEY`, `TAS_MEDIA_PROXY_SALT`) |
| `ALLOW_UNSIGNED` | accept unsigned URLs (do not use on a public network) |
| `MAX_SOURCE_SIZE` | largest source image accepted |
| `ALLOW_LOCAL_FS`, `ALLOW_PRIVATE_NETWORKS` | relax the fetch guards |

Other variables are in `src/main.rs`. A `Dockerfile` is included.

## Scope and non-goals

- Covers the imgproxy URL format that `src/options.rs` parses. It does not claim to match every imgproxy option. Check that file for the options you need.
- Image formats are limited to what `transcode` can decode and encode.
- It is not a CDN. Put a CDN in front of it for public traffic.
- `BLOG.md` and `MARKETING.md` are draft promotional text. They are not part of the technical documentation.

## Licence

Apache-2.0, as declared in `Cargo.toml`. See [`LICENSE`](LICENSE).

## Attribution


## Security contact

Email security@webfold.ai. Do not open a public issue for a vulnerability.
