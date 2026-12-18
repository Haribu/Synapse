import { describe, expect, test } from "bun:test";
import { cleanUrl } from "@/lib/services/link-cleaner";

describe("cleanUrl", () => {
  test("strips UTM, fbclid, gclid, Mailchimp, HubSpot, and newsletter trackers", () => {
    const raw =
      "https://example.com/post/?utm_source=newsletter&utm_medium=email&utm_custom=foo&fbclid=abc&gclid=xyz&mc_cid=1&mc_eid=2&_hsenc=3&ck_subscriber_id=99&mkt_tok=55";
    expect(cleanUrl(raw)).toBe("https://example.com/post");
  });

  test("preserves functional query parameters like YouTube v, t, list and search q", () => {
    expect(cleanUrl("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s&si=tracker123")).toBe(
      "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"
    );
    expect(cleanUrl("https://example.com/search?q=synapse&page=2&utm_campaign=spring")).toBe(
      "https://example.com/search?q=synapse&page=2"
    );
  });

  test("preserves URL fragments and root slash while stripping trailing slashes on paths", () => {
    expect(cleanUrl("https://example.com/")).toBe("https://example.com/");
    expect(cleanUrl("https://example.com/docs/intro/?ref=hn#install")).toBe(
      "https://example.com/docs/intro#install"
    );
  });

  test("returns malformed URLs untouched without throwing", () => {
    expect(cleanUrl("not a valid url")).toBe("not a valid url");
  });
});
