# `synapse-rs` Head-to-Head Benchmark Report

**Date:** 2026-12-14  
**Hardware:** Apple Silicon (macOS ARM64)  
**Rust Toolchain:** `rustc 1.100.1` (`--release`, `opt-level = 3`, `lto = "thin"`, `strip = true`)  
**JS Baseline:** Bun `1.3.14` executing Synapse's installed `fast-xml-parser`, `jsdom@26.1.0`, `@mozilla/readability`, `isomorphic-dompurify`, and `turndown`

## Measured Results (100 Iterations, Byte-Identical Payloads)

| Workload / Metric | Synapse Legacy JS (`JSDOM` + `Readability` + `DOMPurify` + `Turndown`) | `synapse-rs` (Native Rust ARM64) | Improvement |
| :--- | :---: | :---: | :---: |
| **HTML Readability + Sanitize + GFM Markdown (Throughput)** | `63.2` ops/sec (`1,583.42 ms` total) | **`2,498.2` ops/sec** (`40.03 ms` total) | **39.5x faster** |
| **HTML Readability + Sanitize + GFM Markdown (p50 / p99)** | `13,870 µs` / `79,941 µs` | **`236 µs`** / **`2,938 µs`** | **58.8x lower p50** · **27.2x lower p99** |
| **RSS 2.0 XML Parse (25 items + CSS strip + Shorts filter)** | `1,445.7` ops/sec (`552 µs` p50) | **`3,796.0` ops/sec** (`237 µs` p50) | **2.6x faster** |
| **SQLite WAL + FTS5 Search + `/api/stats` Aggregation** | In-process Drizzle + `better-sqlite3` | **`4,520.0` ops/sec** (`208 µs` p50 · `400 µs` p99) | **0.21 ms p50** |
| **Peak Resident Memory (RSS) Under 100-Article Load** | `617.67 MiB` (`330.8 MiB` idle Docker container) | **`15.25 MiB`** | **40.5x less peak RAM (-97.5%)** |
| **Runtime Artifact Size** | ~420 MB Docker image (`node:22-alpine` + `.next/standalone`) | **`8.0 MB`** single stripped binary (incl. SQLite3 + FTS5 + rustls) | **>50x smaller** |

## Reproduction Commands

```bash
# 1. JS / JSDOM baseline (using Synapse's installed node_modules)
bun /Users/harrymclaren/Projects/LifeOS/projects/synapse-rs/scripts/bench-js-baseline.ts 100

# 2. Native Rust release binary benchmark
/Users/harrymclaren/Projects/LifeOS/projects/synapse-rs/target/release/synapse-rs bench --iterations 100
```
