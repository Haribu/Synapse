use crate::db::{ItemFilter, SynapseDb};
use crate::extractor::extract_from_html;
use crate::feed_parser::parse_feed_bytes;
use serde_json::{json, Value};
use std::process::Command;
use std::time::Instant;

/// Byte-identical 25-item + 1-YouTube-Short RSS 2.0 XML fixture matching `scripts/bench-js-baseline.ts`.
pub fn build_sample_rss_xml() -> String {
    let mut items_xml = String::new();
    for i in 1..=25 {
        items_xml.push_str(&format!(
            r#"
    <item>
      <guid>post-{i}</guid>
      <title>Zero-Copy Parsing &amp; Memory Safety in High-Throughput Daemons #{i}</title>
      <link>https://example.org/posts/zero-copy-{i}?utm_source=rss&amp;utm_medium=feed&amp;fbclid=IwAR12345</link>
      <dc:creator>Harry McLaren</dc:creator>
      <pubDate>Sun, 13 Dec 2026 20:00:00 GMT</pubDate>
      <description><![CDATA[<style>.kadence-column {{ padding: 12px; }}</style><p>Why virtual DOM instantiation in V8 fragments RSS memory during background feed ingestion ({i}) &mdash; and how streaming parsers fix it.</p>]]></description>
      <content:encoded><![CDATA[<article><p>Full content body for item {i} with <strong>rich formatting</strong> and inline code.</p></article>]]></content:encoded>
    </item>"#
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>Detection Engineering &amp; Systems Weekly</title>
    <link>https://example.org</link>
    <description>Deep systems security &amp; Rust architecture</description>{items_xml}
    <item>
      <guid>yt-short-noise</guid>
      <title>Quick 30s tip #shorts</title>
      <link>https://www.youtube.com/shorts/abcdefghijk</link>
      <pubDate>Sun, 13 Dec 2026 20:05:00 GMT</pubDate>
    </item>
  </channel>
</rss>"#
    )
}

/// Byte-identical complex wild-web HTML fixture matching `scripts/bench-js-baseline.ts`.
pub const SAMPLE_COMPLEX_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>Eliminating Virtual DOM Bloat in Self-Hosted Feed Engines | Systems Journal</title>
  <meta property="og:title" content="Eliminating Virtual DOM Bloat in Self-Hosted Feed Engines" />
  <meta property="og:url" content="https://systems.example.org/articles/eliminating-vdom-bloat?utm_source=share" />
  <meta property="og:site_name" content="Systems Journal" />
  <meta name="author" content="Dr. Ada Lovelace" />
  <style>body { font-family: system-ui; } .ad-banner { display: block; }</style>
  <script>window.__TRACKER__ = { init: () => console.log("tracking") };</script>
</head>
<body>
  <header><nav><a href="/">Home</a> | <a href="/subscribe">Subscribe</a> | <a href="/login">Sign in</a></nav></header>
  <aside class="sidebar"><div class="ad-banner">Sponsored Webinar: Click Here!</div></aside>
  <main>
    <article class="post-content">
      <h1>Eliminating Virtual DOM Bloat in Self-Hosted Feed Engines</h1>
      <p>Modern RSS and research aggregators frequently run background feed synchronization inside the same Node.js V8 heap that serves interactive web requests. When each article boots a full <code>JSDOM</code> environment for Readability and HTML sanitization, heap fragmentation pins resident memory above 300 MiB.</p>
      <p>Moving feed parsing, HTML5 tree construction, content scoring, sanitization, and GitHub-Flavored Markdown conversion into native Rust eliminates garbage-collector pauses and shrinks resident memory by more than an order of magnitude.</p>
      <h2>Measured Memory &amp; Latency Comparison</h2>
      <table>
        <thead>
          <tr><th>Subsystem</th><th>Legacy V8 + JSDOM</th><th>Native Rust</th></tr>
        </thead>
        <tbody>
          <tr><td>Idle Resident RAM</td><td>330.8 MiB</td><td>11.4 MiB</td></tr>
          <tr><td>HTML Readability + Sanitize</td><td>18.5 ms</td><td>0.42 ms</td></tr>
          <tr><td>DNS Rebinding Protection</td><td>TOCTOU gap</td><td>Socket IP Pinned</td></tr>
        </tbody>
      </table>
      <h2>Socket-Pinned SSRF Guard Example</h2>
      <pre><code class="language-rust">let client = reqwest::Client::builder()
    .redirect(reqwest::redirect::Policy::none())
    .resolve_to_addrs(host, &amp;validated_addrs)
    .build()?;</code></pre>
      <p>Watch the full architecture walkthrough below:</p>
      <iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ" width="560" height="315"></iframe>
      <h3>Related Dispatches</h3>
      <ul>
        <li>* Airlines warn 2,000 passengers after check-in glitch, September 10, 2026</li>
        <li>* Kernel maintainers ratify Rust netdev abstractions, September 7, 2026</li>
        <li>* SQLite WAL tuning for concurrent single-node readers, August 18, 2026</li>
      </ul>
    </article>
  </main>
  <footer><p>Copyright 2026 Systems Journal. All rights reserved.</p></footer>
</body>
</html>"#;

pub fn get_process_rss_kib() -> u64 {
    let pid = std::process::id().to_string();
    if let Ok(out) = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
    {
        if let Ok(s) = String::from_utf8(out.stdout) {
            if let Ok(kb) = s.trim().parse::<u64>() {
                return kb;
            }
        }
    }
    0
}

fn percentile_us(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as f64 * p).floor() as usize).min(sorted.len() - 1);
    sorted[idx]
}

pub fn run_benchmark(iterations: usize) -> Value {
    let iters = iterations.max(1);
    let rss_xml = build_sample_rss_xml();
    let rss_bytes = rss_xml.as_bytes();

    // 1. RSS 2.0 XML Streaming Parse + Snippet Clean + Shorts Filter
    let mut rss_times_us: Vec<u64> = Vec::with_capacity(iters);
    let rss_t0 = Instant::now();
    for _ in 0..iters {
        let t = Instant::now();
        let parsed = parse_feed_bytes(rss_bytes, Some("https://example.org")).expect("valid rss");
        assert_eq!(parsed.items.len(), 25);
        rss_times_us.push(t.elapsed().as_micros() as u64);
    }
    let rss_total_ms = rss_t0.elapsed().as_secs_f64() * 1000.0;
    rss_times_us.sort_unstable();

    // 2. HTML5 Readability + Ammonia Sanitize + GFM Markdown + CSV Guard
    let mut html_times_us: Vec<u64> = Vec::with_capacity(iters);
    let mut peak_rss_kib = get_process_rss_kib();
    let html_t0 = Instant::now();
    for i in 0..iters {
        let t = Instant::now();
        let art = extract_from_html(
            SAMPLE_COMPLEX_HTML,
            Some("https://systems.example.org/articles/eliminating-vdom-bloat"),
        )
        .expect("valid article");
        assert!(art.content_markdown.contains("| Subsystem |"));
        assert!(!art.content_markdown.contains("| * Airlines warn"));
        html_times_us.push(t.elapsed().as_micros() as u64);
        if i % 20 == 0 {
            peak_rss_kib = peak_rss_kib.max(get_process_rss_kib());
        }
    }
    let html_total_ms = html_t0.elapsed().as_secs_f64() * 1000.0;
    peak_rss_kib = peak_rss_kib.max(get_process_rss_kib());
    html_times_us.sort_unstable();

    // 3. SQLite WAL + FTS5 Ingest, Search & Dual-Metric Stats Aggregation
    let db = SynapseDb::open_in_memory().expect("in-mem sqlite");
    let feed = db
        .insert_feed(
            "Bench Feed",
            "https://example.org/rss.xml",
            Some("https://example.org"),
            "Systems",
            "rss",
            "independent",
            false,
            false,
        )
        .unwrap();
    let parsed_once = parse_feed_bytes(rss_bytes, Some("https://example.org")).unwrap();
    db.ingest_parsed_items(&feed.id, &parsed_once.items, None)
        .unwrap();

    let mut db_times_us: Vec<u64> = Vec::with_capacity(iters);
    let db_t0 = Instant::now();
    for _ in 0..iters {
        let t = Instant::now();
        let hits = db
            .query_items(&ItemFilter {
                q: Some("Zero-Copy Daemons".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hits.len(), 25);
        let stats = db.compute_stats().unwrap();
        assert_eq!(stats.total_items, 25);
        db_times_us.push(t.elapsed().as_micros() as u64);
    }
    let db_total_ms = db_t0.elapsed().as_secs_f64() * 1000.0;
    db_times_us.sort_unstable();
    peak_rss_kib = peak_rss_kib.max(get_process_rss_kib());

    json!({
        "engine": "synapse-rs (rustc 1.100.1 native arm64)",
        "iterations": iters,
        "rssParse": {
            "totalMs": (rss_total_ms * 100.0).round() / 100.0,
            "opsPerSec": (((iters as f64) / (rss_total_ms / 1000.0)) * 10.0).round() / 10.0,
            "p50Us": percentile_us(&rss_times_us, 0.50),
            "p99Us": percentile_us(&rss_times_us, 0.99),
        },
        "htmlExtract": {
            "totalMs": (html_total_ms * 100.0).round() / 100.0,
            "opsPerSec": (((iters as f64) / (html_total_ms / 1000.0)) * 10.0).round() / 10.0,
            "p50Us": percentile_us(&html_times_us, 0.50),
            "p99Us": percentile_us(&html_times_us, 0.99),
        },
        "sqliteFtsAndStats": {
            "totalMs": (db_total_ms * 100.0).round() / 100.0,
            "opsPerSec": (((iters as f64) / (db_total_ms / 1000.0)) * 10.0).round() / 10.0,
            "p50Us": percentile_us(&db_times_us, 0.50),
            "p99Us": percentile_us(&db_times_us, 0.99),
        },
        "peakRssKiB": peak_rss_kib,
        "peakRssMiB": ((peak_rss_kib as f64 / 1024.0) * 100.0).round() / 100.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_harness_runs_cleanly() {
        let out = run_benchmark(5);
        assert_eq!(out["iterations"], 5);
        assert!(out["rssParse"]["opsPerSec"].as_f64().unwrap() > 10.0);
        let min_extract_ops = if cfg!(debug_assertions) { 2.0 } else { 10.0 };
        assert!(out["htmlExtract"]["opsPerSec"].as_f64().unwrap() > min_extract_ops);
    }
}
