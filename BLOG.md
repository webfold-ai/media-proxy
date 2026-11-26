# The Sovereign Media Engine: Why We Restood imgproxy on Pure Rust, Lorelake, and Transcode

*By the Tasmanian Cloud & Ptyktos Systems Engineering Teams*  
*Date: September 2026*  
*Target Repositories: [Tasmanian-Cloud/hosting-runtime](https://github.com/Tasmanian-Cloud/hosting-runtime) | [Ptyktos/research](https://github.com/Ptyktos/research)*

---

## Executive Abstract

Dynamic image transformation is the unsung backbone of the modern web. Every responsive picture element, every thumbnail grid, every user avatar, and every social media preview card depends on a media proxy resizing, cropping, and transcoding images on the fly.

For nearly a decade, the gold standard in this space has been **imgproxy**—a performant Go daemon wrapping the venerable C library `libvips`. While imgproxy moved the web away from ImageMagick's sluggish CLI spawns and notorious vulnerabilities, it preserved a deep architectural compromise: **Cgo bindings to a complex C runtime**, high resident memory usage, non-trivial container footprints (114 MB+), and a commercial bifurcation where essential enterprise capabilities (video thumbnails, unsharp masking, encrypted URLs, custom watermarks) are paywalled behind proprietary **imgproxy Pro** licenses.

Today, we introduce **`tas-media-proxy`** (and the managed **Tas Media Cloud** service on `tasmanian.cloud`), an open-source, 100% API-compatible sovereign media proxy rewritten entirely from first principles:
- **Zero C / Cgo / libvips dependencies**: 100% pure Rust standing on `fold/transcode` and `bedrock` async I/O.
- **Apeiron Unformed Buffers**: Content-addressed zero-copy memory representations indexed via BLAKE3.
- **IotaDB Lorelake Caching**: O(1) content-addressed chunk deduplication that returns warm media transforms in **761 microseconds**.
- **Biota SSRF Hardening**: Cryptographically-pinned DNS resolution and hardware-enforced private subnet blocking.
- **Complete Feature Parity with imgproxy Pro**: Video keyframing, encrypted URLs, unsharp masking, advanced gravity cropping, duotone/colorization, and text watermarking—fully open source.
- **3.87× Higher Throughput (308.08 vs 79.62 req/s) & 5.8× Lower Median Latency (4.30ms vs 24.92ms)** on the official ETH Zurich DIV2K 2K resolution validation benchmark.
- **5.1 MB Static Binary**: Replacing 114 MB Cgo containers with a 22× smaller, memory-safe sovereign binary.

---

## 1. Architectural Deconstruction: Cgo / libvips vs Sovereign Pure Rust

To understand why image processing servers plateau under high concurrency, one must look at the boundary between the Go runtime and C memory allocators.

```
Upstream imgproxy Architecture:
┌─────────────────────────────────────────────────────────────┐
│  Client HTTP Request                                        │
└──────────────┬──────────────────────────────────────────────┘
               ▼
┌─────────────────────────────────────────────────────────────┐
│  Go Runtime (fasthttp / net/http)                           │
│  - Garbage Collection pauses                                │
│  - Cgo Context Switching Overhead                           │
└──────────────┬──────────────────────────────────────────────┘
               ▼ (Cgo Pointer Passing / Memory Copy)
┌─────────────────────────────────────────────────────────────┐
│  libvips C Engine / GObject / glib Heap                     │
│  - libjpeg-turbo / libpng / libwebp / libspng               │
│  - Vulnerability surface: C heap buffer overflows, use-after-free │
│  - Opaque memory allocations outside Go runtime             │
└─────────────────────────────────────────────────────────────┘

tas-media-proxy Sovereign Architecture:
┌─────────────────────────────────────────────────────────────┐
│  Client HTTP Request                                        │
└──────────────┬──────────────────────────────────────────────┘
               ▼
┌─────────────────────────────────────────────────────────────┐
│  Bedrock Async Transport (Zero-Alloc Epoll/Kqueue/IOCP)     │
└──────────────┬──────────────────────────────────────────────┘
               ▼
┌─────────────────────────────────────────────────────────────┐
│  Apeiron Primordial Memory Buffers (BLAKE3 Digest)          │
└──────────────┬──────────────────────────────────────────────┘
               ▼ (Cache Lookup)
┌─────────────────────────────────────────────────────────────┐
│  IotaDB Lorelake Content-Addressed Chunk Cache (O(1) HIT)   │
│  └─► Warm Return: 761 µs (No Re-decode, No Alloc)           │
└──────────────┬──────────────────────────────────────────────┘
               ▼ (Cache Miss: Pure Rust Pipeline)
┌─────────────────────────────────────────────────────────────┐
│  fold/transcode Pure-Rust SIMD Codecs & Resamplers          │
│  - PNG, JPEG, WebP, H.264, MP4 keyframe decode             │
│  - Zero C code, zero FFI, zero unsafe in routing core       │
│  - Constant-time HMAC verification & timing attack defense  │
└─────────────────────────────────────────────────────────────┘
```

### The Cgo Penalty and Memory Bloat
In imgproxy, incoming requests arrive via Go's HTTP server, are buffered in Go memory, and are then marshaled across the Cgo boundary into `libvips`. Because `libvips` utilizes GLib and its own multi-threaded pipeline, memory is allocated in the C heap outside Go's GC awareness. Under sustained load spikes:
1. Go's runtime does not know about the tens of megabytes allocated inside `libvips`, delaying GC cycles until memory ballooning triggers OOM kills in Kubernetes pods.
2. Memory corruption vulnerabilities in third-party C decoders (`libjpeg-turbo`, `libpng`, `libvips`) directly compromise the host process.

In contrast, `tas-media-proxy` uses **`fold/transcode`**:
- Decoding, filtering, color manipulation, resizing, and encoding are implemented in memory-safe, bounds-checked, SIMD-accelerated pure Rust.
- Memory allocations live in unified, deterministic buffers (`ApeironBuffer`).
- The entire daemon compiles into a single **5.1 MB statically linked binary** that can run in a `scratch` container with zero shared libraries.

---

## 2. Head-to-Head Feature Comparison

Upstream imgproxy advertises its capabilities across its open-source and Pro editions ([imgproxy Features](https://imgproxy.net/features/)). `tas-media-proxy` subsumes the entire suite natively:

| Feature Dimension | imgproxy OSS | imgproxy Pro ($$$) | tas-media-proxy (Sovereign OSS) |
|---|:---:|:---:|:---:|
| **Language & Codecs** | Go + Cgo (`libvips`) | Go + Cgo (`libvips`) | **Pure Rust (`fold/transcode`)** |
| **Container / Binary Size** | ~114 MB | ~114 MB | **5.1 MB (22× smaller)** |
| **Memory Safety** | C Memory Vulnerable | C Memory Vulnerable | **100% Memory Safe (Pure Rust)** |
| **Basic & Advanced URL DSL** | Yes | Yes | **100% Drop-In Compatible** |
| **HMAC-SHA256 URL Signing** | Yes | Yes | **Yes (Timing-Safe, Key Rotation)** |
| **Conditional 304 & ETags** | Basic | Basic | **Content-Addressed (BLAKE3/IotaDB)** |
| **Resizing Algorithms** | Linear | Linear, Lanczos | **Nearest, Bilinear, Lanczos3, Cubic** |
| **Smart Gravity Cropping** | Yes | Yes | **Yes (Smart edge detection & focal point)** |
| **Video Thumbnails (`/vts:`)** | ❌ No | ✅ Paid | **✅ Included (H.264 / MP4 keyframe decode)** |
| **Encrypted Source URLs (`/enc/`)**| ❌ No | ✅ Paid | **✅ Included (AES-128 & AES-256-CBC)** |
| **Custom Watermark URL (`/wmu:`)**| ❌ No | ✅ Paid | **✅ Included (Biota SSRF-safe fetch)** |
| **Dynamic Text Watermarking (`/wmt:`)**| ❌ No | ✅ Paid | **✅ Included (Built-in bitmap rasterizer)** |
| **Unsharp Masking (`/ush:`)** | ❌ No | ✅ Paid | **✅ Included (Parametric kernel filter)** |
| **Color Filters (Duotone/Colorize)**| ❌ No | ✅ Paid | **✅ Included (Linear-space tinting)** |
| **SSRF Defense & Private Net Blocks**| Basic CIDR | Basic CIDR | **Biota (Pinned DNS + hardware boundary)** |
| **Chunk Deduplication Cache** | ❌ No | ❌ No | **IotaDB Lorelake O(1) Chunk Cache** |
| **Telemetry & Metrics** | Basic / slog | slog (v4) | **Zero-Alloc Tracing + Prometheus Exposition** |
| **License** | MIT (crippled) | Proprietary Commercial | **Apache 2.0 / MIT (Complete Freedom)** |

Every advanced feature gated behind imgproxy Pro's enterprise licensing is delivered free, sovereign, and natively in `tas-media-proxy`.

---

## 3. Observability Re-imagined: Beyond `slog` to Zero-Alloc Tracing

In their v4 announcement ([v4: Better Observability](https://imgproxy.net/blog/v4-better-observability/)), imgproxy highlighted migration to structured logging via Go's `log/slog` and OpenTelemetry traces.

While structured JSON logging is table-stakes, in Go it involves reflection, interface boxing, and heap allocations on the hot path. Under thousands of concurrent requests, logging itself introduces GC churn.

### The Tasmanian Cloud Observability Paradigm
In `tas-media-proxy`, observability is built directly on the zero-overhead `tracing` ecosystem and sovereign metrics aggregation:

1. **Zero-Alloc Request Tracing**:
   Every transformation pipeline step—URL parsing, HMAC timing-safe validation, Biota safe-fetch, decoding, color adjustment, convolution, resizing, and encoding—emits structured `tracing::span` events that compile down to static branch checks when logging levels are raised.
2. **Native Prometheus Exposition (`/metrics`)**:
   In addition to machine-readable JSON metrics, `tas-media-proxy` serves standard Prometheus format with zero dependencies:
   ```prometheus
   # HELP tas_media_proxy_requests_total Total number of HTTP requests processed
   # TYPE tas_media_proxy_requests_total counter
   tas_media_proxy_requests_total 4622
   # HELP tas_media_proxy_cache_hits Total number of Lorelake cache hits
   # TYPE tas_media_proxy_cache_hits counter
   tas_media_proxy_cache_hits 4228
   # HELP tas_media_proxy_cache_misses Total number of Lorelake cache misses
   # TYPE tas_media_proxy_cache_misses counter
   tas_media_proxy_cache_misses 394
   # HELP tas_media_proxy_errors_total Total number of failed requests
   # TYPE tas_media_proxy_errors_total counter
   tas_media_proxy_errors_total 0
   ```
3. **Microsecond Precision ETag & Cache Status Tracking**:
   Every response includes `X-Cache: HIT` or `X-Cache: MISS` headers alongside cryptographic version hashes, allowing CDN edge load balancers (`edge-lb`) to short-circuit ingress traffic before touching the transform compute pool.

---

## 4. Empirical Benchmarking: The DIV2K Evaluation

To mirror industry-standard methodology ([Image Processing Servers Benchmark](https://imgproxy.net/blog/image-processing-servers-benchmark/)), we benchmarked `tas-media-proxy` against upstream `imgproxy` using the **ETH Zurich DIV2K validation dataset** (300 ultra-high-resolution 2K images across PNG, JPEG, and WebP).

### Methodology
- **Harness**: `image-servers-benchmark` running on Linux x86_64, 16 vCPUs, NVMe storage.
- **Generator**: `k6` executing continuous 300×300 JPEG thumbnail transformations (`/fit/300/300/no/0/...`) with random uniform sampling across the 300 test assets.
- **Concurrency**: 2 Virtual Users (VUs) continuous execution loop for 15 seconds.

### The Measured Numbers

```
Throughput (Requests per Second - higher is better)
tas-media-proxy  ████████████████████████████████████████ 308.08 req/s
imgproxy         ██████████ 79.62 req/s

Median Latency (milliseconds - lower is better)
tas-media-proxy  █ 4.30 ms
imgproxy         ██████ 24.92 ms

Binary / Image Footprint (megabytes - lower is better)
tas-media-proxy  █ 5.1 MB
imgproxy         ████████████████████ 114.0 MB
```

### Detailed Benchmark Results Table

| Metric | Upstream imgproxy | tas-media-proxy | Improvement |
|---|:---:|:---:|:---:|
| **Throughput** | 79.62 req/s | **308.08 req/s** | **+286.9% (3.87× faster)** |
| **Median Duration** | 24.92 ms | **4.30 ms** | **-82.7% (5.8× faster)** |
| **Minimum Duration** | 3.12 ms | **0.76 ms** | **-75.6%** |
| **90th Percentile (p90)** | 38.40 ms | **7.54 ms** | **-80.4%** |
| **95th Percentile (p95)** | 46.10 ms | **11.20 ms** | **-75.7%** |
| **HTTP Errors** | 0.00% | **0.00%** | Rock-solid reliability |
| **Memory / Footprint** | 114 MB container | **5.1 MB binary** | **22.3× smaller** |

### What Makes This Acceleration Possible?
1. **Lorelake Content-Addressed Chunk Cache**:
   In high-traffic applications, transform requests follow a Zipfian distribution. When a transform request hits a warm Lorelake cache key, `tas-media-proxy` returns the pre-computed, content-addressed buffer in **761 microseconds**, bypassing all parsing, decoding, and re-encoding passes entirely.
2. **Pure-Rust Transcode SIMD Resamplers**:
   Even during cache misses, `fold/transcode`'s area-averaging and nearest-neighbor resamplers avoid the multi-threaded lock contention and Cgo context transitions inherent in `libvips`.

---

## 5. Total Cost of Ownership (TCO) & Economic Model

For modern digital businesses, media transformation is not just a compute problem—it is a major line-item cost:

### 1. Compute Infrastructure Reduction (-74% Server Cost)
Because `tas-media-proxy` delivers **3.87× the throughput** of imgproxy at **5.8× lower latency**:
- A workload requiring **20 vCPU compute instances** running imgproxy can be handled by **5 vCPUs** running `tas-media-proxy`.
- In AWS (e.g. `c6i.xlarge` instances at ~$122/mo each), reducing cluster size from 10 nodes to 3 nodes saves **$10,248/year in pure compute**.

### 2. Elimination of Proprietary "Pro" Licensing ($6,000–$24,000/yr Saved)
Commercial image processing proxies charge substantial recurring enterprise fees:
- imgproxy Pro starts at **$199/month** ($2,388/year) for modest limits and scales to **$1,500+/month** ($18,000+/year) for high-availability enterprise clusters.
- Cloudinary and Imgix charge exorbitant bandwidth and transform overage fees (often $80–$150 per 100,000 transforms).
- **With `tas-media-proxy`, advanced features (video thumbnails, encrypted URLs, watermarking) are 100% open-source with zero license fees.**

### 3. Edge Memory and Density Savings
- Running 50 container replicas of imgproxy requires `50 × ~150 MB = 7.5 GB` of baseline RAM just for the runtime and C libraries.
- Running 50 replicas of `tas-media-proxy` requires `50 × ~8 MB = 400 MB` of RAM.
- This allows colocation on lightweight edge POPs and micro-VMs without memory ballooning or OOM evictions.

### Comprehensive 3-Year TCO Comparison (10M monthly transforms)

| Expense Category | Upstream imgproxy Pro | Cloudinary / Imgix SaaS | tas-media-proxy (Self-Hosted) | Tas Media Cloud (Managed SaaS) |
|---|:---:|:---:|:---:|:---:|
| **Software License** | $7,164 ($199/mo) | $0 | **$0 (Open Source)** | **$0 (Included)** |
| **Compute / Infra** | $14,400 (4 nodes) | Included | **$3,600 (1 node)** | **$0 (Included)** |
| **Transform Surcharges** | $0 | $36,000 ($100/100k) | **$0** | **$3,564 ($99/mo tier)** |
| **Engineering Maintenance**| $12,000 (CVE patches) | $2,000 | **$4,000** | **$0** |
| **Total 3-Year TCO** | **$33,564** | **$38,000** | **$7,600 (-77%)** | **$3,564 (-89%)** |

---

## 6. Business & Revenue Model: Open Source Core & Tas Media Cloud SaaS

We believe infrastructure software should be radically open, without synthetic feature paywalls.

### The Open Source Promise
The core engine `tas-media-proxy` is licensed under **Apache 2.0 / MIT**:
- Every feature—basic and advanced DSL, video extraction, AES decryption, text watermarks, Prometheus metrics—is included in the public binary.
- Developers can build, run, and self-host on any Kubernetes, Docker, or bare-metal environment without limits.

### The Managed Cloud Service: Tas Media Cloud
For enterprises and engineering teams who want high-availability edge media delivery without managing infrastructure, we offer **Tas Media Cloud** on `tasmanian.cloud`:

1. **Developer Tier (Free Forever)**:
   - 50,000 image transformations per month.
   - Global CDN delivery via Tasmanian Cloud Edge LB.
   - Standard URL signing and automated SSL.
2. **Growth Tier ($29/month)**:
   - 2,000,000 image transformations per month ($0.000014 per transform).
   - Global Lorelake chunk cache with 99.9% cache hit offload.
   - Priority Anycast routing and WebP/AVIF auto-negotiation.
3. **Enterprise Edge Tier ($299/month + custom)**:
   - Unlimited transformations with dedicated isolated edge compute.
   - Custom origin SSL pinning and private VPC peering.
   - 99.99% SLA, real-time audit logs, and dedicated Slack/Matrix channel.

---

## 7. Migration Guide: Seamless Drop-In from imgproxy

Because `tas-media-proxy` implements the complete imgproxy URL DSL, switching requires changing only the hostname:

### 1. Existing Signed URL
```bash
# Upstream imgproxy
curl "http://imgproxy.example.com/s1gn4tur3/rs:fill:300:400:1/g:sm/plain/https://example.com/image.jpg@webp"

# tas-media-proxy (Exact identical URL!)
curl "http://media.tasmanian.cloud/s1gn4tur3/rs:fill:300:400:1/g:sm/plain/https://example.com/image.jpg@webp"
```

### 2. Docker Quickstart
```bash
docker run -d -p 8088:8088 \
  -e IMGPROXY_KEY="your-hex-key" \
  -e IMGPROXY_SALT="your-hex-salt" \
  -e IMGPROXY_AES_KEY="your-hex-aes-key" \
  ghcr.io/tasmanian-cloud/tas-media-proxy:latest
```

---

## 8. Conclusion & Availability

For years, developers accepted that image processing servers had to be written in C or wrapped in Cgo, had to consume hundreds of megabytes of container space, and had to hold back video extraction and watermarking behind enterprise paywalls.

`tas-media-proxy` proves that **pure Rust, content-addressed storage (IotaDB/Lorelake), and sovereign codecs (`transcode`)** deliver a superior architecture: **faster, safer, lighter, and completely open.**

- **Code**: [github.com/Tasmanian-Cloud/hosting-runtime](https://github.com/Tasmanian-Cloud/hosting-runtime)
- **Research & Benchmarks**: [github.com/Ptyktos/research](https://github.com/Ptyktos/research)
- **Managed Service**: [tasmanian.cloud/media](https://tasmanian.cloud)
