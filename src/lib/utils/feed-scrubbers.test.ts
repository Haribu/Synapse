import { describe, expect, test } from "bun:test";
import {
  stripTrackingPixels,
  stripNewsletterChrome,
  unwrapTrackingRedirects,
  normalizeInvisibleChars,
} from "@/lib/utils/feed-scrubbers";

describe("stripTrackingPixels", () => {
  test("removes 1x1 and 0x0 tracking pixel images and returns a clean fragment", () => {
    const html = `<p>Article body</p><img src="https://example.com/t.gif" width="1" height="1"><img src="https://example.com/z.png" width="0" height="0">`;
    const out = stripTrackingPixels(html);
    expect(out).toBe("<p>Article body</p>");
    expect(out).not.toContain("<html");
  });

  test("removes known newsletter open-beacon domains even without 1x1 attributes", () => {
    const html = `<p>Hello</p><img src="https://us1.list-manage.com/track/open.php?u=123"><img src="https://substack.com/api/v1/email/open?token=abc">`;
    expect(stripTrackingPixels(html)).toBe("<p>Hello</p>");
  });

  test("preserves legitimate content images", () => {
    const html = `<p>Chart:</p><img src="https://cdn.example.com/chart.png" width="800" height="450" alt="Chart">`;
    const out = stripTrackingPixels(html);
    expect(out).toContain("https://cdn.example.com/chart.png");
  });
});

describe("stripNewsletterChrome", () => {
  test("removes Substack subscribe widgets and unsubscribe bars while preserving body", () => {
    const html = `
      <p>View in browser</p>
      <p>Real reporting paragraph with important details.</p>
      <div class="subscription-widget-wrap"><p>Subscribe now</p></div>
      <footer>Unsubscribe or manage your preferences</footer>
    `;
    const out = stripNewsletterChrome(html);
    expect(out).toContain("Real reporting paragraph with important details.");
    expect(out).not.toContain("subscription-widget-wrap");
    expect(out).not.toContain("View in browser");
    expect(out).not.toContain("Unsubscribe");
  });
});

describe("unwrapTrackingRedirects", () => {
  test("unwraps safe Google, Outlook SafeLinks, and Substack redirects", () => {
    const html = `
      <a href="https://www.google.com/url?q=https%3A%2F%2Fexample.com%2Farticle">Google</a>
      <a href="https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2Fpost">Outlook</a>
    `;
    const out = unwrapTrackingRedirects(html);
    expect(out).toContain('href="https://example.com/article"');
    expect(out).toContain('href="https://example.org/post"');
  });

  test("refuses to unwrap SSRF or javascript: redirect targets", () => {
    const html = `
      <a href="https://www.google.com/url?q=http%3A%2F%2F127.0.0.1%2Fadmin">Local</a>
      <a href="https://www.google.com/url?q=javascript%3Aalert(1)">XSS</a>
    `;
    const out = unwrapTrackingRedirects(html);
    expect(out).not.toContain('href="http://127.0.0.1/admin"');
    expect(out).not.toContain('href="javascript:alert(1)"');
  });
});

describe("normalizeInvisibleChars", () => {
  test("strips zero-width spaces, soft hyphens, and BOM", () => {
    expect(normalizeInvisibleChars("\uFEFFHel\u200Blo\u00AD Wor\u200Dld")).toBe("Hello World");
  });
});
