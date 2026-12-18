import { describe, expect, test } from "bun:test";
import { decodeHtmlEntities, cleanArticleTitle } from "@/lib/utils/decode";

describe("decodeHtmlEntities", () => {
  test("decodes common named HTML entities and case-insensitive variants", () => {
    expect(decodeHtmlEntities("AT&amp;T &mdash; &ldquo;Fast&rdquo; &copy; 2026")).toBe(
      "AT&T — “Fast” © 2026"
    );
    expect(decodeHtmlEntities("Hello&NBSP;World &AMP; &QUOT;Test&QUOT;")).toBe(
      'Hello World & "Test"'
    );
  });

  test("decodes hex and decimal numeric character references including emoji", () => {
    expect(decodeHtmlEntities("It&#x27;s &#8217;working&#8217; &#x1F680;")).toBe(
      "It's ’working’ 🚀"
    );
  });

  test("handles empty, nullish, and XML parser object inputs safely", () => {
    expect(decodeHtmlEntities("")).toBe("");
    expect(decodeHtmlEntities(undefined)).toBe("");
    expect(decodeHtmlEntities({ "#text": "A &amp; B" })).toBe("A & B");
  });
});

describe("cleanArticleTitle", () => {
  test("strips inline HTML tags while preserving math comparisons", () => {
    expect(cleanArticleTitle("<span>Breaking:</span> AI &amp; Security")).toBe(
      "Breaking: AI & Security"
    );
    expect(cleanArticleTitle("Why a < 5 matters in   Rust")).toBe("Why a < 5 matters in Rust");
  });
});
