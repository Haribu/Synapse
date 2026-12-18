import { validateSafeUrl } from "@/lib/utils/ssrf";

export type CanonicalSource = "link-canonical" | "og-url" | "twitter-url" | null;

export interface ResolvedCanonicalResult {
  url: string | null;
  source: CanonicalSource;
}

function getAttr(tag: string, name: string): string | null {
  const re = new RegExp(`\\b${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s>]+))`, "i");
  const m = tag.match(re);
  const val = m?.[1] ?? m?.[2] ?? m?.[3];
  return val ? val.trim() : null;
}

function trySafeResolve(candidate: string | null, baseUrl: string): string | null {
  if (!candidate) return null;
  try {
    const resolved = new URL(candidate, baseUrl).toString();
    validateSafeUrl(resolved);
    return resolved;
  } catch {
    return null;
  }
}

/**
 * Resolves a page's canonical URL with strict precedence:
 *   1. `<link rel="canonical" href="...">`
 *   2. `<meta property="og:url" content="...">`
 *   3. `<meta name="twitter:url" content="...">`
 * Every candidate is resolved against `pageUrl` and validated via `validateSafeUrl()`.
 * Unsafe/SSRF candidates are skipped so resolution safely falls back to the next valid source.
 */
export function resolveCanonicalUrl(html: string, pageUrl: string): ResolvedCanonicalResult {
  const linkTags = html.match(/<link\b[^>]*>/gi) || [];
  for (const tag of linkTags) {
    const rel = (getAttr(tag, "rel") || "").toLowerCase().split(/\s+/);
    if (rel.includes("canonical")) {
      const safe = trySafeResolve(getAttr(tag, "href"), pageUrl);
      if (safe) return { url: safe, source: "link-canonical" };
    }
  }

  const metaTags = html.match(/<meta\b[^>]*>/gi) || [];
  let twitterFallback: string | null = null;

  for (const tag of metaTags) {
    const prop = (getAttr(tag, "property") || "").toLowerCase();
    const name = (getAttr(tag, "name") || "").toLowerCase();
    const content = getAttr(tag, "content");

    if (prop === "og:url") {
      const safe = trySafeResolve(content, pageUrl);
      if (safe) return { url: safe, source: "og-url" };
    }
    if (!twitterFallback && (name === "twitter:url" || prop === "twitter:url")) {
      const safe = trySafeResolve(content, pageUrl);
      if (safe) twitterFallback = safe;
    }
  }

  if (twitterFallback) {
    return { url: twitterFallback, source: "twitter-url" };
  }

  return { url: null, source: null };
}

/**
 * Discovers deduplicated, SSRF-validated RSS/Atom/JSON-Feed URLs from HTML `<link rel="alternate">` tags
 * for full-content fallback when Readability extraction is sparse on publicly accessible pages.
 */
export function discoverFeedAlternatesForSparsePage(html: string, pageUrl: string): string[] {
  const found = new Set<string>();
  const linkTags = html.match(/<link\b[^>]*>/gi) || [];

  for (const tag of linkTags) {
    const rel = (getAttr(tag, "rel") || "").toLowerCase().split(/\s+/);
    const type = (getAttr(tag, "type") || "").toLowerCase();
    if (
      (rel.includes("alternate") || rel.includes("service.feed")) &&
      (type.includes("rss+xml") ||
        type.includes("atom+xml") ||
        type.includes("feed+json") ||
        type.includes("application/xml") ||
        type.includes("text/xml"))
    ) {
      const safe = trySafeResolve(getAttr(tag, "href"), pageUrl);
      if (safe) found.add(safe);
    }
  }

  return Array.from(found);
}
