import { describe, expect, test } from "bun:test";
import {
  classifyHttpAccessStatus,
  computeRetryAfterDelayMs,
  discoverSafeCanonicalFeedUrls,
} from "@/lib/services/feed-resilience";

describe("classifyHttpAccessStatus", () => {
  test("classifies 2xx as ok and non-retryable", () => {
    const res = classifyHttpAccessStatus(200);
    expect(res.category).toBe("ok");
    expect(res.retryable).toBe(false);
    expect(res.preserveExcerpt).toBe(false);
  });

  test("classifies 304 as not_modified", () => {
    const res = classifyHttpAccessStatus(304);
    expect(res.category).toBe("not_modified");
    expect(res.retryable).toBe(false);
    expect(res.preserveExcerpt).toBe(true);
  });

  test("classifies 402 as paywalled, non-retryable, preserving excerpts", () => {
    const res = classifyHttpAccessStatus(402);
    expect(res.category).toBe("paywalled");
    expect(res.retryable).toBe(false);
    expect(res.preserveExcerpt).toBe(true);
    expect(res.reason).toContain("402");
  });

  test("classifies 403 as access_restricted with Cloudflare detail when present", () => {
    const cfHeaders = new Headers({ "cf-mitigated": "challenge" });
    const res = classifyHttpAccessStatus(403, cfHeaders);
    expect(res.category).toBe("access_restricted");
    expect(res.retryable).toBe(false);
    expect(res.preserveExcerpt).toBe(true);
    expect(res.reason).toContain("Cloudflare");
  });

  test("classifies 403 without Cloudflare headers cleanly", () => {
    const res = classifyHttpAccessStatus(403);
    expect(res.category).toBe("access_restricted");
    expect(res.retryable).toBe(false);
    expect(res.preserveExcerpt).toBe(true);
  });

  test("classifies 429 as rate_limited and retryable", () => {
    const res = classifyHttpAccessStatus(429);
    expect(res.category).toBe("rate_limited");
    expect(res.retryable).toBe(true);
    expect(res.preserveExcerpt).toBe(true);
  });

  test("classifies 5xx as server_error and retryable", () => {
    expect(classifyHttpAccessStatus(500).category).toBe("server_error");
    expect(classifyHttpAccessStatus(503).retryable).toBe(true);
  });

  test("classifies 404/410 as client_error and non-retryable", () => {
    const res = classifyHttpAccessStatus(404);
    expect(res.category).toBe("client_error");
    expect(res.retryable).toBe(false);
  });
});

describe("computeRetryAfterDelayMs", () => {
  test("honors numeric Retry-After seconds with deterministic jitter", () => {
    const headers = new Headers({ "Retry-After": "5" });
    const delay = computeRetryAfterDelayMs(headers, 0, { jitterRatio: 0, rng: () => 0.5 });
    expect(delay).toBe(5000);
  });

  test("clamps excessive numeric Retry-After to maxDelayMs", () => {
    const headers = new Headers({ "Retry-After": "9999" });
    const delay = computeRetryAfterDelayMs(headers, 0, { maxDelayMs: 12_000, jitterRatio: 0 });
    expect(delay).toBe(12_000);
  });

  test("honors HTTP-date Retry-After relative to nowMs", () => {
    const now = Date.UTC(2026, 11, 18, 12, 0, 0);
    const future = new Date(now + 7000).toUTCString();
    const headers = new Headers({ "Retry-After": future });
    const delay = computeRetryAfterDelayMs(headers, 0, { nowMs: now, jitterRatio: 0 });
    expect(delay).toBe(7000);
  });

  test("returns 0 for past HTTP-date Retry-After", () => {
    const now = Date.UTC(2026, 11, 18, 12, 0, 0);
    const past = new Date(now - 5000).toUTCString();
    const headers = new Headers({ "Retry-After": past });
    expect(computeRetryAfterDelayMs(headers, 0, { nowMs: now, jitterRatio: 0 })).toBe(0);
  });

  test("falls back to exponential backoff with bounded jitter when header is absent", () => {
    const low = computeRetryAfterDelayMs(undefined, 2, {
      baseDelayMs: 1000,
      maxDelayMs: 30_000,
      jitterRatio: 0.2,
      rng: () => 0,
    });
    const high = computeRetryAfterDelayMs(undefined, 2, {
      baseDelayMs: 1000,
      maxDelayMs: 30_000,
      jitterRatio: 0.2,
      rng: () => 1,
    });
    expect(low).toBe(3200);
    expect(high).toBe(4800);
  });
});

describe("discoverSafeCanonicalFeedUrls", () => {
  test("resolves canonical and relative alternate RSS/Atom/JSON feeds", () => {
    const html = `
      <head>
        <link rel="canonical" href="https://blog.example.com/posts/">
        <link rel="alternate" type="application/rss+xml" href="/rss.xml">
        <link rel="alternate" type="application/atom+xml" href="atom.xml">
        <link rel="alternate" type="application/feed+json" href="https://blog.example.com/feed.json">
      </head>
    `;
    const res = discoverSafeCanonicalFeedUrls(html, "https://example.com/old");
    expect(res.canonicalUrl).toBe("https://blog.example.com/posts/");
    expect(res.feedUrls).toEqual([
      "https://blog.example.com/rss.xml",
      "https://blog.example.com/posts/atom.xml",
      "https://blog.example.com/feed.json",
    ]);
  });

  test("rejects SSRF loopback, metadata, file, and javascript URLs", () => {
    const html = `
      <head>
        <link rel="canonical" href="http://169.254.169.254/latest/meta-data">
        <link rel="alternate" type="application/rss+xml" href="http://127.0.0.1:8080/feed.xml">
        <link rel="alternate" type="application/atom+xml" href="file:///etc/passwd">
        <link rel="alternate" type="application/rss+xml" href="javascript:alert(1)">
        <link rel="alternate" type="application/rss+xml" href="https://safe.example.com/feed.xml">
      </head>
    `;
    const res = discoverSafeCanonicalFeedUrls(html, "https://safe.example.com/");
    expect(res.canonicalUrl).toBeNull();
    expect(res.feedUrls).toEqual(["https://safe.example.com/feed.xml"]);
  });

  test("deduplicates identical feed URLs", () => {
    const html = `
      <link rel="alternate" type="application/rss+xml" href="/feed.xml">
      <link rel="alternate" type="application/rss+xml" href="https://example.com/feed.xml">
    `;
    const res = discoverSafeCanonicalFeedUrls(html, "https://example.com/blog");
    expect(res.feedUrls).toEqual(["https://example.com/feed.xml"]);
  });
});
