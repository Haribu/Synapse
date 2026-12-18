import { JSDOM } from "jsdom";
import { validateSafeUrl } from "@/lib/utils/ssrf";

const TRACKING_PIXEL_DOMAINS = [
  "list-manage.com/track/open",
  "substack.com/api/v1/email/open",
  "substackcdn.com/open",
  "mail.beehiiv.com/o/",
  "open.beehiiv.com",
  "track.hubspot.com",
  "t.sidekickopen",
  "convertkit-mail",
  "ck.page/o/",
  "sendgrid.net/wf/open",
  "mailgun.org/o/",
  "mandrillapp.com/track/open",
  "pixel.wp.com",
  "feedburner.com/~r/",
  "doubleclick.net",
  "google-analytics.com/collect",
];

const CHROME_PATTERNS = [
  /^\s*(?:view\s+(?:this\s+email\s+)?in\s+(?:your\s+)?browser|read\s+in\s+app|open\s+in\s+browser)\s*$/i,
  /^\s*(?:unsubscribe|manage\s+(?:your\s+)?(?:preferences|subscription)|update\s+your\s+preferences)\b/i,
  /^\s*(?:subscribe\s+now|upgrade\s+to\s+paid|share\s+this\s+post|leave\s+a\s+comment|restack)\s*$/i,
];

/**
 * Strips 1x1 / 0x0 tracking pixels and known email open-tracking beacons while preserving
 * legitimate article images. Always returns an HTML fragment (never `<html><body>`).
 */
export function stripTrackingPixels(html: string): string {
  if (!html) return "";
  const dom = new JSDOM(`<body>${html}</body>`);
  const doc = dom.window.document;

  for (const img of Array.from(doc.querySelectorAll("img"))) {
    const src = (img.getAttribute("src") || "").toLowerCase();
    const w = img.getAttribute("width")?.replace(/px$/i, "").trim();
    const h = img.getAttribute("height")?.replace(/px$/i, "").trim();
    const style = (img.getAttribute("style") || "").toLowerCase();

    const isTiny =
      (w !== undefined && (w === "0" || w === "1")) ||
      (h !== undefined && (h === "0" || h === "1")) ||
      /(?:width|height)\s*:\s*(?:0|1)(?:px)?\b/.test(style) ||
      /display\s*:\s*none/.test(style);

    const isBeaconDomain = TRACKING_PIXEL_DOMAINS.some((pat) => src.includes(pat));

    if (isTiny || isBeaconDomain) {
      img.remove();
    }
  }

  return doc.body.innerHTML;
}

/**
 * Strips common newsletter chrome (Substack subscribe/share/restack widgets, Beehiiv/Ghost
 * email footers, "View in browser" / "Unsubscribe" bars) while preserving body paragraphs.
 */
export function stripNewsletterChrome(html: string): string {
  if (!html) return "";
  const dom = new JSDOM(`<body>${html}</body>`);
  const doc = dom.window.document;

  const chromeSelectors = [
    ".subscription-widget-wrap",
    ".subscription-widget",
    ".subscribe-widget",
    ".substack-post-footer",
    ".button-wrapper",
    ".beehiiv-footer",
    ".gh-post-upgrade-cta",
    ".gh-portal-triggerbtn-wrapper",
    "[data-component-name='SubscribeWidget']",
    "[data-testid='subscribe-widget']",
  ];

  for (const sel of chromeSelectors) {
    for (const el of Array.from(doc.querySelectorAll(sel))) {
      el.remove();
    }
  }

  for (const el of Array.from(doc.querySelectorAll("p, div, footer, span, a"))) {
    if (el.children.length > 2) continue;
    const text = (el.textContent || "").trim();
    if (!text || text.length > 140) continue;
    if (CHROME_PATTERNS.some((re) => re.test(text))) {
      el.remove();
    }
  }

  return doc.body.innerHTML;
}

/**
 * Unwraps common email/search redirect wrappers (`google.com/url?q=...`, `safelinks`,
 * `substack.com/redirect`, `click.convertkit`) ONLY when the decoded destination passes
 * `validateSafeUrl()`. Unsafe destinations are left untouched or neutralized.
 */
export function unwrapTrackingRedirects(html: string): string {
  if (!html) return "";
  const dom = new JSDOM(`<body>${html}</body>`);
  const doc = dom.window.document;

  for (const a of Array.from(doc.querySelectorAll("a[href]"))) {
    const rawHref = a.getAttribute("href") || "";
    try {
      const parsed = new URL(rawHref);
      const host = parsed.hostname.toLowerCase();
      let target: string | null = null;

      if ((host === "www.google.com" || host === "google.com") && parsed.pathname === "/url") {
        target = parsed.searchParams.get("q") || parsed.searchParams.get("url");
      } else if (host.endsWith("safelinks.protection.outlook.com")) {
        target = parsed.searchParams.get("url");
      } else if (host.endsWith("substack.com") && parsed.pathname.includes("/redirect")) {
        target = parsed.searchParams.get("url") || parsed.searchParams.get("r");
      } else if (parsed.searchParams.has("redirect_url") || parsed.searchParams.has("target")) {
        target = parsed.searchParams.get("redirect_url") || parsed.searchParams.get("target");
      }

      if (target) {
        const decoded = decodeURIComponent(target);
        validateSafeUrl(decoded);
        a.setAttribute("href", decoded);
      }
    } catch {
      // Invalid or unsafe redirect target — keep safe original or ignore
    }
  }

  return doc.body.innerHTML;
}

/**
 * Strips zero-width spaces, soft hyphens, and BOM characters used in tracking/obfuscation.
 */
export function normalizeInvisibleChars(text: string): string {
  if (!text) return "";
  return text.replace(/[\u200B-\u200D\uFEFF\u00AD]/g, "");
}
