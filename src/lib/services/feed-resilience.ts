import { validateSafeUrl } from "@/lib/utils/ssrf";

export type HttpAccessCategory =
  | "ok"
  | "paywalled"
  | "access_restricted"
  | "rate_limited"
  | "not_modified"
  | "server_error"
  | "client_error";

export interface HttpAccessClassification {
  status: number;
  category: HttpAccessCategory;
  retryable: boolean;
  preserveExcerpt: boolean;
  reason: string;
}

/**
 * Classifies HTTP status codes for resilient feed & article fetching.
 * HTTP 402/403 are marked non-retryable with preserveExcerpt=true so feeds retain RSS summaries
 * instead of entering retry loops or overwriting valid excerpts.
 */
export function classifyHttpAccessStatus(
  status: number,
  headers?: Headers
): HttpAccessClassification {
  if (status >= 200 && status < 300) {
    return { status, category: "ok", retryable: false, preserveExcerpt: false, reason: "OK" };
  }
  if (status === 304) {
    return {
      status,
      category: "not_modified",
      retryable: false,
      preserveExcerpt: true,
      reason: "Not Modified",
    };
  }
  if (status === 402) {
    return {
      status,
      category: "paywalled",
      retryable: false,
      preserveExcerpt: true,
      reason: "HTTP 402 Payment Required (paywalled content)",
    };
  }
  if (status === 403) {
    const isCloudflare =
      Boolean(headers?.get("cf-mitigated")) || /cloudflare/i.test(headers?.get("server") || "");
    const detail = isCloudflare
      ? "HTTP 403 Access Restricted (Cloudflare/bot challenge)"
      : "HTTP 403 Access Restricted (paywall or forbidden)";
    return {
      status,
      category: "access_restricted",
      retryable: false,
      preserveExcerpt: true,
      reason: detail,
    };
  }
  if (status === 429) {
    return {
      status,
      category: "rate_limited",
      retryable: true,
      preserveExcerpt: true,
      reason: "HTTP 429 Too Many Requests",
    };
  }
  if (status >= 500 && status < 600) {
    return {
      status,
      category: "server_error",
      retryable: true,
      preserveExcerpt: true,
      reason: `HTTP ${status} Server Error`,
    };
  }
  return {
    status,
    category: "client_error",
    retryable: false,
    preserveExcerpt: true,
    reason: `HTTP ${status} Client Error`,
  };
}

export interface RetryBackoffOptions {
  baseDelayMs?: number;
  maxDelayMs?: number;
  jitterRatio?: number;
  nowMs?: number;
  rng?: () => number;
}

/**
 * Computes bounded, jittered backoff delay in ms for HTTP 429 / transient retries.
 * Honors numeric seconds and HTTP-date `Retry-After` headers while clamping to [0, maxDelayMs].
 */
export function computeRetryAfterDelayMs(
  headers: Headers | undefined,
  attempt: number,
  opts: RetryBackoffOptions = {}
): number {
  const baseDelayMs = Math.max(50, opts.baseDelayMs ?? 1000);
  const maxDelayMs = Math.max(baseDelayMs, opts.maxDelayMs ?? 30_000);
  const jitterRatio = Math.min(0.5, Math.max(0, opts.jitterRatio ?? 0.2));
  const nowMs = opts.nowMs ?? Date.now();
  const rng = opts.rng ?? Math.random;

  let delayMs: number | null = null;
  const retryAfter = headers?.get("retry-after")?.trim();

  if (retryAfter) {
    if (/^\d+$/.test(retryAfter)) {
      delayMs = parseInt(retryAfter, 10) * 1000;
    } else {
      const parsedDate = Date.parse(retryAfter);
      if (!Number.isNaN(parsedDate)) {
        delayMs = Math.max(0, parsedDate - nowMs);
      }
    }
  }

  if (delayMs === null) {
    const safeAttempt = Math.max(0, attempt);
    delayMs = baseDelayMs * Math.pow(2, safeAttempt);
  }

  const clamped = Math.min(maxDelayMs, Math.max(0, delayMs));
  if (clamped === 0 || jitterRatio === 0) return Math.round(clamped);

  const jitterSpan = clamped * jitterRatio;
  const offset = (rng() * 2 - 1) * jitterSpan;
  return Math.round(Math.min(maxDelayMs, Math.max(0, clamped + offset)));
}

/**
 * Resolves `<link rel="canonical">` and `<link rel="alternate">` RSS/Atom/JSON-Feed links
 * from HTML, validating every candidate through `validateSafeUrl()` to block SSRF.
 */
export function discoverSafeCanonicalFeedUrls(
  html: string,
  baseUrl: string
): { canonicalUrl: string | null; feedUrls: string[] } {
  let canonicalUrl: string | null = null;
  const feedSet = new Set<string>();

  const linkTags = html.match(/<link\b[^>]*>/gi) || [];

  for (const tag of linkTags) {
    const relMatch = tag.match(/\brel\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i);
    const hrefMatch = tag.match(/\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i);
    const typeMatch = tag.match(/\btype\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i);

    const rel = (relMatch?.[1] ?? relMatch?.[2] ?? relMatch?.[3] ?? "").toLowerCase().trim();
    const href = (hrefMatch?.[1] ?? hrefMatch?.[2] ?? hrefMatch?.[3] ?? "").trim();
    const type = (typeMatch?.[1] ?? typeMatch?.[2] ?? typeMatch?.[3] ?? "").toLowerCase().trim();

    if (!rel || !href) continue;

    const relTokens = rel.split(/\s+/);

    if (!canonicalUrl && relTokens.includes("canonical")) {
      try {
        const resolved = new URL(href, baseUrl).toString();
        validateSafeUrl(resolved);
        canonicalUrl = resolved;
      } catch {
        // Reject unsafe or invalid canonical URL
      }
    }

    if (
      (relTokens.includes("alternate") || relTokens.includes("service.feed")) &&
      (type.includes("rss+xml") ||
        type.includes("atom+xml") ||
        type.includes("feed+json") ||
        type.includes("application/xml") ||
        type.includes("text/xml"))
    ) {
      try {
        const resolved = new URL(href, canonicalUrl || baseUrl).toString();
        validateSafeUrl(resolved);
        feedSet.add(resolved);
      } catch {
        // Reject unsafe or invalid feed URL
      }
    }
  }

  return { canonicalUrl, feedUrls: Array.from(feedSet) };
}
