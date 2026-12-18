import { describe, expect, test } from "bun:test";
import {
  resolveCanonicalUrl,
  discoverFeedAlternatesForSparsePage,
} from "@/lib/services/readability-canonical";

describe("resolveCanonicalUrl", () => {
  test("prefers <link rel='canonical'> over og:url and twitter:url", () => {
    const html = `
      <head>
        <meta property="og:url" content="https://example.com/og">
        <meta name="twitter:url" content="https://example.com/twitter">
        <link rel="canonical" href="https://example.com/canonical">
      </head>
    `;
    expect(resolveCanonicalUrl(html, "https://example.com/raw")).toEqual({
      url: "https://example.com/canonical",
      source: "link-canonical",
    });
  });

  test("falls back to og:url when link canonical is absent", () => {
    const html = `
      <head>
        <meta property="og:url" content="https://example.com/og-article">
        <meta name="twitter:url" content="https://example.com/twitter-article">
      </head>
    `;
    expect(resolveCanonicalUrl(html, "https://example.com/raw")).toEqual({
      url: "https://example.com/og-article",
      source: "og-url",
    });
  });

  test("falls back to twitter:url when canonical and og:url are absent", () => {
    const html = `<head><meta name="twitter:url" content="/articles/42"></head>`;
    expect(resolveCanonicalUrl(html, "https://example.com/raw")).toEqual({
      url: "https://example.com/articles/42",
      source: "twitter-url",
    });
  });

  test("skips SSRF-unsafe canonical and falls back to safe og:url", () => {
    const html = `
      <head>
        <link rel="canonical" href="http://127.0.0.1/admin">
        <meta property="og:url" content="https://example.com/safe-og">
      </head>
    `;
    expect(resolveCanonicalUrl(html, "https://example.com/page")).toEqual({
      url: "https://example.com/safe-og",
      source: "og-url",
    });
  });

  test("rejects all malicious SSRF/scheme candidates and returns null", () => {
    const html = `
      <head>
        <link rel="canonical" href="http://169.254.169.254/latest/meta-data">
        <meta property="og:url" content="file:///etc/passwd">
        <meta name="twitter:url" content="javascript:alert(1)">
      </head>
    `;
    expect(resolveCanonicalUrl(html, "https://example.com/page")).toEqual({
      url: null,
      source: null,
    });
  });

  test("returns null when no canonical metadata exists", () => {
    expect(resolveCanonicalUrl("<html><body>Hello</body></html>", "https://example.com")).toEqual({
      url: null,
      source: null,
    });
  });
});

describe("discoverFeedAlternatesForSparsePage", () => {
  test("extracts deduplicated RSS, Atom, and JSON-Feed alternates", () => {
    const html = `
      <head>
        <link rel="alternate" type="application/rss+xml" href="/rss.xml">
        <link rel="alternate" type="application/atom+xml" href="https://example.com/atom.xml">
        <link rel="alternate" type="application/feed+json" href="/feed.json">
        <link rel="alternate" type="application/rss+xml" href="https://example.com/rss.xml">
        <link rel="alternate" type="text/html" href="/mobile">
      </head>
    `;
    expect(discoverFeedAlternatesForSparsePage(html, "https://example.com/post")).toEqual([
      "https://example.com/rss.xml",
      "https://example.com/atom.xml",
      "https://example.com/feed.json",
    ]);
  });

  test("filters out SSRF-unsafe alternate feed links", () => {
    const html = `
      <link rel="alternate" type="application/rss+xml" href="http://10.0.0.1/internal.xml">
      <link rel="alternate" type="application/rss+xml" href="http://localhost:3000/rss.xml">
      <link rel="alternate" type="application/rss+xml" href="https://news.example.org/rss.xml">
    `;
    expect(discoverFeedAlternatesForSparsePage(html, "https://news.example.org/")).toEqual([
      "https://news.example.org/rss.xml",
    ]);
  });
});
