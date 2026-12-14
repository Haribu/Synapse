#!/usr/bin/env bun
/**
 * bench-js-baseline.ts — Measures Synapse's current JS/Node/JSDOM extraction & RSS parsing stack
 * on the exact same RSS 2.0 + complex wild-web HTML payloads used by synapse-rs bench.
 *
 * Uses Synapse's installed packages from /Users/harrymclaren/Projects/Synapse/node_modules
 * (fast-xml-parser, jsdom, @mozilla/readability, isomorphic-dompurify, turndown).
 */
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";

const synRequire = createRequire("/Users/harrymclaren/Projects/Synapse/package.json");
const { XMLParser } = synRequire("fast-xml-parser");
const { JSDOM } = synRequire("jsdom");
const { Readability } = synRequire("@mozilla/readability");
const DOMPurifyMod = synRequire("isomorphic-dompurify");
const DOMPurify = DOMPurifyMod.default || DOMPurifyMod;
const TurndownMod = synRequire("turndown");
const TurndownService = TurndownMod.default || TurndownMod;

export const SAMPLE_RSS_XML = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>Detection Engineering &amp; Systems Weekly</title>
    <link>https://example.org</link>
    <description>Deep systems security &amp; Rust architecture</description>
    ${Array.from({ length: 25 }, (_, i) => `
    <item>
      <guid>post-${i + 1}</guid>
      <title>Zero-Copy Parsing &amp; Memory Safety in High-Throughput Daemons #${i + 1}</title>
      <link>https://example.org/posts/zero-copy-${i + 1}?utm_source=rss&amp;utm_medium=feed&amp;fbclid=IwAR12345</link>
      <dc:creator>Harry McLaren</dc:creator>
      <pubDate>Sun, 13 Dec 2026 20:00:00 GMT</pubDate>
      <description><![CDATA[<style>.kadence-column { padding: 12px; }</style><p>Why virtual DOM instantiation in V8 fragments RSS memory during background feed ingestion (${i + 1}) &mdash; and how streaming parsers fix it.</p>]]></description>
      <content:encoded><![CDATA[<article><p>Full content body for item ${i + 1} with <strong>rich formatting</strong> and inline code.</p></article>]]></content:encoded>
    </item>`).join("\n")}
    <item>
      <guid>yt-short-noise</guid>
      <title>Quick 30s tip #shorts</title>
      <link>https://www.youtube.com/shorts/abcdefghijk</link>
      <pubDate>Sun, 13 Dec 2026 20:05:00 GMT</pubDate>
    </item>
  </channel>
</rss>`;

export const SAMPLE_COMPLEX_HTML = `<!DOCTYPE html>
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
</html>`;

function getProcessRssKb(): number {
  try {
    const out = execFileSync("/bin/ps", ["-o", "rss=", "-p", String(process.pid)], { encoding: "utf8" }).trim();
    return Number.parseInt(out, 10) || 0;
  } catch {
    return Math.round(process.memoryUsage().rss / 1024);
  }
}

function percentile(sortedUs: number[], p: number): number {
  if (sortedUs.length === 0) return 0;
  const idx = Math.min(sortedUs.length - 1, Math.floor(sortedUs.length * p));
  return Math.round(sortedUs[idx]);
}

const iterations = Number.parseInt(process.argv[2] || "50", 10);

// 1. RSS XML Parsing benchmark
const xmlParser = new XMLParser({ ignoreAttributes: false, attributeNamePrefix: "@_" });
const rssTimesUs: number[] = [];
const rssStart = performance.now();
for (let i = 0; i < iterations; i++) {
  const t0 = performance.now();
  const parsed = xmlParser.parse(SAMPLE_RSS_XML);
  const items = parsed?.rss?.channel?.item || [];
  const cleaned = items
    .filter((it: any) => !String(it.link || "").includes("/shorts/"))
    .map((it: any) => ({
      title: String(it.title || ""),
      url: String(it.link || "").replace(/[?&](utm_[^=&]+|fbclid)=[^&]*/g, ""),
      snippet: String(it.description || "").replace(/<style[\s\S]*?<\/style>/gi, " ").replace(/<[^>]+>/g, " ").trim().slice(0, 300),
    }));
  if (cleaned.length !== 25) throw new Error(`Expected 25 items, got ${cleaned.length}`);
  rssTimesUs.push((performance.now() - t0) * 1000);
}
const rssTotalMs = performance.now() - rssStart;
rssTimesUs.sort((a, b) => a - b);

// 2. HTML Readability + DOMPurify + Turndown benchmark
const turndown = new TurndownService({ headingStyle: "atx", codeBlockStyle: "fenced" });
const htmlTimesUs: number[] = [];
let peakRssKb = getProcessRssKb();
const htmlStart = performance.now();
for (let i = 0; i < iterations; i++) {
  const t0 = performance.now();
  const dom = new JSDOM(SAMPLE_COMPLEX_HTML, { url: "https://systems.example.org/articles/eliminating-vdom-bloat" });
  const reader = new Readability(dom.window.document);
  const article = reader.parse();
  const cleanHtml = DOMPurify.sanitize(article?.content || "");
  const md = turndown.turndown(cleanHtml);
  dom.window.close();
  if (!md.includes("Eliminating") && !cleanHtml.includes("table")) {
    throw new Error("Extraction failed sanity check");
  }
  htmlTimesUs.push((performance.now() - t0) * 1000);
  if (i % 10 === 0) {
    peakRssKb = Math.max(peakRssKb, getProcessRssKb());
  }
}
const htmlTotalMs = performance.now() - htmlStart;
peakRssKb = Math.max(peakRssKb, getProcessRssKb());
htmlTimesUs.sort((a, b) => a - b);

console.log(
  JSON.stringify(
    {
      engine: "js-jsdom-readability-dompurify-turndown",
      runtime: `Bun ${(globalThis as any).Bun?.version ?? process.version} (Synapse JS deps)`,
      iterations,
      rssParse: {
        totalMs: Number(rssTotalMs.toFixed(2)),
        opsPerSec: Number(((iterations / rssTotalMs) * 1000).toFixed(1)),
        p50Us: percentile(rssTimesUs, 0.5),
        p99Us: percentile(rssTimesUs, 0.99),
      },
      htmlExtract: {
        totalMs: Number(htmlTotalMs.toFixed(2)),
        opsPerSec: Number(((iterations / htmlTotalMs) * 1000).toFixed(1)),
        p50Us: percentile(htmlTimesUs, 0.5),
        p99Us: percentile(htmlTimesUs, 0.99),
      },
      peakRssKiB: peakRssKb,
      peakRssMiB: Number((peakRssKb / 1024).toFixed(2)),
    },
    null,
    2,
  ),
);
