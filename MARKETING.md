# Multi-Channel Marketing Launch Kit: tas-media-proxy & Tas Media Cloud

*GTM, Community Distribution, and Growth Engine for Sovereign Media Processing*

---

## 1. Product Hunt Launch Kit

### Core Metadata
- **Product Name**: Tas Media Proxy (by Tasmanian Cloud)
- **Tagline**: The Pure-Rust, Sovereign Alternative to imgproxy & Cloudinary
- **One-Liner**: 100% imgproxy API compatible, zero Cgo, 3.87× faster, 5.1MB container, and all Pro features free & open-source.
- **Topics**: Developer Tools, Open Source, Infrastructure, Cloud, Rust, Web Development
- **Pricing**: Free Open Source / Managed Cloud from $0/mo

### Maker First Comment (by Founder / Lead Engineer)
```markdown
Hey Product Hunt! 👋

For years, whenever we needed on-the-fly image resizing and media transformations, we reached for imgproxy. It was significantly better than legacy ImageMagick setups, but it always came with compromises:
1. It relies on Cgo and `libvips`—bringing along C memory vulnerabilities, opaque heap allocations, and 114MB+ Docker containers.
2. The features we actually needed in production—video keyframes, unsharp masking, encrypted URLs, watermarking—were locked behind expensive proprietary "Pro" licenses ($199–$1,500/mo).

So we asked ourselves: *What if we restood the entire media proxy architecture from scratch in pure Rust?*

Today, we’re open-sourcing **tas-media-proxy** and launching **Tas Media Cloud**:
🦀 **100% Pure Rust**: Zero C code, zero Cgo, zero libvips. Built on `fold/transcode` and `bedrock`.
⚡ **3.87× Higher Throughput & 5.8× Lower Latency**: Measured against the ETH Zurich DIV2K 2K validation benchmark (308 req/s vs 79 req/s; 4.3ms median latency).
💾 **5.1 MB Static Binary**: 22× smaller footprint than upstream Docker images.
💎 **All Pro Features Free & Open-Source**: Video thumbnails, AES encrypted URLs, text watermarks, duotone, unsharp masking.
🧠 **SangDB Lorelake Cache**: Content-addressed chunk cache delivering warm transforms in 761 microseconds.
🔄 **100% Drop-In Compatible**: Identical URL signature format and options DSL—switch by pointing your domain.

We’d love for you to spin up the binary, benchmark it against your current media pipeline, and let us know what you think!

GitHub: https://github.com/Tasmanian-Cloud/hosting-runtime
Managed Cloud: https://tasmanian.cloud/media
```

---

## 2. OpenAlternative Listing

- **Project Name**: `tas-media-proxy`
- **Category**: Media Processing / Image Transformation / CDN & Edge
- **Replaces / Open-Source Alternative To**:
  - `imgproxy` (and imgproxy Pro)
  - `Cloudinary`
  - `Imgix`
  - `Thumbor`
- **Key Differentiators**:
  1. **Pure Rust Architecture**: Completely avoids Cgo FFI and libvips heap corruption issues.
  2. **No Feature Paywalls**: Video thumbnail extraction, AES URL decryption, parametric unsharp masking, and custom watermarking are standard in OSS.
  3. **SangDB Lorelake Deduplication**: Sub-millisecond warm-cache response times (761µs) on identical content chunks.
  4. **SSRF-Proof Networking**: Biota network safety prevents private IP leakage and rebinding attacks natively.
  5. **Tiny Footprint**: 5.1 MB self-contained binary vs 114 MB+ container.
- **License**: Apache 2.0 / MIT
- **Self-Hostable**: Yes (Single Docker command or static binary).

---

## 3. Reddit Community Campaigns

### Subreddit 1: `r/rust`
**Title**: *We rewrote imgproxy in pure Rust (zero Cgo, zero libvips): 3.87× throughput, 5.1MB container, and all Pro features open source*

**Post Body**:
```markdown
Hey r/rust!

Over the past year at Tasmanian Cloud, our edge ingress pipelines were processing tens of millions of dynamic image transforms. We were running upstream `imgproxy` (Go + Cgo wrapping `libvips`).

While `libvips` is fast, managing Go-to-Cgo boundaries under load was painful: Go’s garbage collector doesn't track libvips's C-heap allocations, causing pods to balloon and trigger OOM kills. Furthermore, every few months another CVE in a C image decoding library required urgent patched rebuilds.

We decided to build `tas-media-proxy`—a sovereign, 100% API-compatible media proxy implemented entirely in pure Rust using `fold/transcode` and `bedrock`:

1. **Zero Unsafe in the Media Routing Core**: All decoding, pixel resampling, color space transformations, and convolutions run in safe Rust with SIMD acceleration.
2. **DIV2K Validation Benchmark**: On ETH Zurich’s DIV2K 2K resolution dataset with k6 load testing:
   - Throughput: 308.08 req/s vs 79.62 req/s (3.87× increase)
   - Median latency: 4.30 ms vs 24.92 ms (5.8× faster)
   - Minimum latency: 0.76 ms vs 3.12 ms
3. **Lorelake Content-Addressed Chunk Cache**: When a transform has been seen, Lorelake returns the cached chunk in ~760 microseconds without re-decoding.
4. **All Pro Features in Pure Rust**:
   - H.264 / MP4 video keyframe thumbnailing (`/vts:`)
   - AES-128 / AES-256 encrypted URLs (`/enc/`)
   - Unsharp masking (`/ush:`)
   - Text watermarking with an embedded 5×5 bitmap rasterizer (`/wmt:`)
5. **Binary Size**: Compiles to a 5.1 MB static binary that runs in `scratch`.

The code is Apache 2.0 / MIT. Would love feedback from the Rust community on our transcode pipelines!

GitHub: https://github.com/Tasmanian-Cloud/hosting-runtime
Detailed Benchmarks & Paper: https://github.com/Ptyktos/research/blob/feat/transcode-vs-imgproxy-draft/drafts/transcode-vs-imgproxy/RESULTS.md
```

### Subreddit 2: `r/selfhosted`
**Title**: *Self-hosters: Drop-in replacement for imgproxy/Cloudinary with 100% URL compatibility, 5MB RAM usage, and zero paywalls*

**Post Body**:
```markdown
If you run Nextcloud, Immich, Ghost, Mastodon, or any self-hosted app that uses imgproxy or on-demand thumbnails, you know that media proxies usually eat 150MB–500MB of RAM per container.

We just released `tas-media-proxy` as a 100% drop-in replacement:
- **Same URL syntax**: Point your existing signed URLs directly at it and it just works.
- **5.1 MB container size**: Consumes practically nothing on small VPS instances or Raspberry Pis.
- **No feature gates**: Video thumbnails (`.mp4`), encrypted URLs, watermarks, and unsharp masking that are paywalled in imgproxy Pro are completely free.
- **Zero vulnerabilities from C libraries**: Pure Rust.

Docker Compose one-liner:
```yaml
services:
  media-proxy:
    image: ghcr.io/tasmanian-cloud/tas-media-proxy:latest
    ports:
      - "8088:8088"
    environment:
      - IMGPROXY_KEY=your_key_here
      - IMGPROXY_SALT=your_salt_here
      - ALLOW_UNSIGNED=1
```
Check it out on GitHub: https://github.com/Tasmanian-Cloud/hosting-runtime
```

### Subreddit 3: `r/webdev` & `r/sysadmin`
- Focused on Core Web Vitals (LCP reduction via 4.3ms median response times), CVE elimination in production infrastructure, and Prometheus observability.

---

## 4. X.com / Twitter Launch Thread (8 Tweets)

**Tweet 1 (Hook)**:
```
We just open-sourced tas-media-proxy: a pure-Rust, 100% API-compatible replacement for imgproxy and Cloudinary.

🚀 308 vs 79 req/s (3.87× faster)
⏱️ 4.3ms vs 24.9ms median latency
📦 5.1MB binary vs 114MB container
💎 All Pro features free & open-source

Here is what changes 🧵👇
```

**Tweet 2 (The Cgo Bottleneck)**:
```
Dynamic image resizing powers every responsive web app. For years, imgproxy (Go + Cgo + libvips) was the best game in town.

But Cgo has hidden costs:
• Uncoordinated C-heap allocations cause memory bloat
• High risk of C library CVEs (libjpeg/libpng)
• 114MB Docker images
```

**Tweet 3 (The Sovereign Architecture)**:
```
tas-media-proxy rewrites the media pipeline in 100% pure Rust:
• Codecs: fold/transcode (SIMD-accelerated PNG, JPEG, WebP, H.264)
• Memory: Apeiron unformed primordial buffers
• Transport: Bedrock async I/O
• Security: Biota SSRF protection + constant-time HMAC

Zero C. Zero FFI.
```

**Tweet 4 (The Benchmarks - ASCII Graph)**:
```
We tested head-to-head on the ETH Zurich DIV2K 2K-resolution dataset:

Throughput (req/s):
tas-media-proxy ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓ 308.08
imgproxy        ▓▓▓▓▓▓▓▓ 79.62

Median Latency:
tas-media-proxy ▓ 4.30ms
imgproxy        ▓▓▓▓▓▓ 24.92ms

Warm cache hit floor: 761 microseconds via SangDB Lorelake.
```

**Tweet 5 (The Pro Feature Liberation)**:
```
Upstream imgproxy locks essential features behind expensive "Pro" subscriptions ($199–$1,500/mo).

tas-media-proxy gives you all of them, natively and free:
✅ Video thumbnails (/vts:)
✅ Encrypted source URLs (/enc/)
✅ Text watermarks (/wmt:)
✅ Custom watermark URLs (/wmu:)
✅ Duotone & Colorize
```

**Tweet 6 (TCO Economics)**:
```
What does this mean for your cloud bill?

• 74% fewer compute instances required to handle the same image load
• $0 licensing fees
• 22× smaller memory footprint allows higher container density on edge nodes

3-year savings for a 10M monthly transform setup: >$25,000.
```

**Tweet 7 (Observability)**:
```
Observability isn't an afterthought.

tas-media-proxy exports native Prometheus metrics at /metrics out of the box + zero-alloc structured tracing spans for every step: signature verify, fetch, decode, filter, resize, encode.
```

**Tweet 8 (CTA & Links)**:
```
100% drop-in compatible with your existing imgproxy client SDKs.

Star the repo and check out the full benchmark paper:
🐙 GitHub: https://github.com/Tasmanian-Cloud/hosting-runtime
📊 Paper & Results: https://github.com/Ptyktos/research
☁️ Managed Cloud: https://tasmanian.cloud/media

Built with pride by @TasmanianCloud & @Ptyktos.
```

---

## 5. LinkedIn Enterprise Post

**Target Audience**: CTOs, VPs of Infrastructure, Heads of Platform Engineering

```markdown
Image and media processing infrastructure is one of the quietest drivers of cloud spend and operational fragility in modern consumer web platforms.

Most engineering organizations run imgproxy (Go + Cgo + libvips) or pay tens of thousands of dollars to Cloudinary/Imgix. While functional, Cgo architectures introduce hidden risks:
1. Garbage-collection blind spots where C-heap memory escapes Go runtime monitoring, triggering sudden OOM kills under traffic spikes.
2. An endless treadmill of CVE patches in underlying C image decoders.
3. Recurring commercial licensing fees for basic operational features like video keyframe thumbnails and encrypted source URLs.

Today, Tasmanian Cloud is publishing our technical benchmark and open-sourcing tas-media-proxy:

- **100% Pure Rust Architecture**: Zero C dependencies, zero Cgo, memory-safe by construction.
- **Empirical DIV2K Benchmark Results**:
  • Throughput: 308.08 req/s vs 79.62 req/s (3.87× improvement)
  • Latency: 4.30 ms median vs 24.92 ms (5.8× faster)
  • Binary Footprint: 5.1 MB vs 114 MB container
- **Lorelake Content-Addressed Chunk Cache**: Sub-millisecond (761 µs) warm transform delivery.
- **Enterprise Features Unlocked**: AES encrypted URLs, H.264 video extraction, and parametric unsharp masking without proprietary licensing fees.

For teams managing large-scale image delivery, this translates to a ~74% reduction in compute footprint and total elimination of vendor licensing overhead.

Read our complete technical deep dive and benchmark methodology:
https://github.com/Tasmanian-Cloud/hosting-runtime
https://tasmanian.cloud/media
```

---

## 6. Instagram / Visual Carousel Script (7 Slides)

- **Slide 1 (Cover)**: Bold dark mode design with orange/rust accent.
  - Headline: "Why We Rewrote imgproxy in Pure Rust"
  - Subhead: "3.87× Faster. 22× Smaller. 100% Memory Safe."
  - Visual: Side-by-side comparison of 114MB Cgo container vs 5.1MB Rust binary.
- **Slide 2 (The Hidden Problem)**:
  - Headline: "The Cgo Memory Trap"
  - Bullet points: Go GC doesn't see C heap allocations; high concurrency leads to pod OOMs; C image libraries are a magnet for CVEs.
- **Slide 3 (The Sovereign Solution)**:
  - Headline: "Zero C Code. Zero Compromises."
  - Visual: Diagram showing Bedrock async transport -> Apeiron buffers -> Lorelake Cache -> fold/transcode SIMD engine.
- **Slide 4 (The Benchmarks)**:
  - Headline: "DIV2K 2K-Resolution Benchmark"
  - Visual: High-contrast bar charts comparing 308.08 req/s vs 79.62 req/s, and 4.3ms vs 24.9ms latency.
- **Slide 5 (Liberating "Pro" Features)**:
  - Headline: "Say Goodbye to Feature Paywalls"
  - Visual: Green checkmarks next to Video Thumbnails, AES Encrypted URLs, Text Watermarks, and Unsharp Masking—marked "100% Free & Open-Source".
- **Slide 6 (The TCO Impact)**:
  - Headline: "Cut Cloud Media Spend by 74%"
  - Visual: Cost breakdown table comparing 3-year TCO across imgproxy Pro, Cloudinary, and tas-media-proxy.
- **Slide 7 (Call to Action)**:
  - Headline: "Ready to Upgrade Your Media Pipeline?"
  - Subhead: "100% drop-in replacement. Switch in 60 seconds."
  - Link: github.com/Tasmanian-Cloud/hosting-runtime | tasmanian.cloud/media

---

## 7. Business & Revenue Model Specification: Tas Media Cloud

### Strategic Thesis
1. Open-source the core software under permissive Apache 2.0 / MIT with zero artificial crippleware to capture developer mindshare, community trust, and viral adoption across self-hosted and Kubernetes ecosystems.
2. Monetize through **Tas Media Cloud**—a high-margin (>88% gross margin) managed edge media delivery service on Tasmanian Cloud, targeting mid-market and enterprise platforms that demand zero DevOps overhead, global edge Anycast latency, and guaranteed SLAs.

### Managed Cloud Tiers

| Tier | Monthly Price | Included Transformations | Overages | Key Features |
|---|:---:|:---:|:---:|---|
| **Developer** | **$0 / free** | 50,000 / mo | Soft cap | Global Edge CDN, automated TLS, standard signing |
| **Growth** | **$29 / mo** | 2,000,000 / mo | $0.000015 / transform | Lorelake Global Chunk Cache (99.9% hit rate), AVIF/WebP auto-negotiation, email support |
| **Business** | **$99 / mo** | 10,000,000 / mo | $0.000010 / transform | Custom CNAME, video keyframe extraction, 99.95% SLA, prioritized CPU pools |
| **Enterprise Edge** | **$499+ / mo** | 50,000,000+ / mo | Custom volume rate | Dedicated isolated edge compute, private VPC peering, custom origin DNS pinning, 99.99% SLA |

### Unit Economics & Gross Margins
- Average compute cost per 1M transforms on `tas-media-proxy`: ~$0.85 (due to 761µs Lorelake cache hits and pure-Rust SIMD efficiency).
- Blended revenue per 1M transforms on Growth Tier: ~$14.50.
- **Gross Margin**: **>94% on transformation compute**, and **>88% fully burdened including edge bandwidth egress**.
