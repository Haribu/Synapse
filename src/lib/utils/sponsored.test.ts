import { describe, expect, test, afterEach } from "bun:test";
import { isSponsoredContent } from "@/lib/utils/sponsored";

describe("isSponsoredContent", () => {
  afterEach(() => {
    // Restore the original fetch function
    delete globalThis.fetch;
  });

  test("returns false for undefined item", () => {
    expect(isSponsoredContent(undefined)).toBe(false);
  });

  test("returns false for null item", () => {
    expect(isSponsoredContent(null)).toBe(false);
  });

  test("returns false for empty item", () => {
    expect(isSponsoredContent({})).toBe(false);
  });

  test("returns true for author with 'sponsor' keyword", () => {
    expect(isSponsoredContent({ author: "Sponsor Content" })).toBe(true);
  });

  test("returns true for author with 'partner content' keyword", () => {
    expect(isSponsoredContent({ author: "Partner Content" })).toBe(true);
  });

  test("returns true for author with 'advertorial' keyword", () => {
    expect(isSponsoredContent({ author: "Advertorial" })).toBe(true);
  });

  test("returns true for author with 'paid post' keyword", () => {
    expect(isSponsoredContent({ author: "Paid Post" })).toBe(true);
  });

  test("returns true for author with 'promoted' keyword", () => {
    expect(isSponsoredContent({ author: "Promoted" })).toBe(true);
  });

  test("returns true for title with '[sponsored]' prefix", () => {
    expect(isSponsoredContent({ title: "[Sponsored] Article" })).toBe(true);
  });

  test("returns true for title with 'sponsored by' keyword", () => {
    expect(isSponsoredContent({ title: "Sponsored by XYZ" })).toBe(true);
  });

  test("returns true for title with 'presented by' keyword", () => {
    expect(isSponsoredContent({ title: "Presented by XYZ" })).toBe(true);
  });

  test("returns true for title with 'partner perspectives' keyword", () => {
    expect(isSponsoredContent({ title: "Partner Perspectives" })).toBe(true);
  });

  test("returns true for title with 'partner spotlight' keyword", () => {
    expect(isSponsoredContent({ title: "Partner Spotlight" })).toBe(true);
  });

  test("returns true for title with 'sponsored content' keyword", () => {
    expect(isSponsoredContent({ title: "Sponsored Content" })).toBe(true);
  });

  test("returns true for title with 'sponsored article' keyword", () => {
    expect(isSponsoredContent({ title: "Sponsored Article" })).toBe(true);
  });

  test("returns true for snippet with 'sponsored' keyword", () => {
    expect(isSponsoredContent({ snippet: "Sponsored Article" })).toBe(true);
  });

  test("returns true for snippet with 'this article is sponsored by' keyword", () => {
    expect(isSponsoredContent({ snippet: "This article is sponsored by XYZ" })).toBe(true);
  });

  test("returns true for snippet with 'sponsored by' keyword", () => {
    expect(isSponsoredContent({ snippet: "Sponsored by XYZ" })).toBe(true);
  });

  test("returns true for snippet with 'in partnership with' keyword", () => {
    expect(isSponsoredContent({ snippet: "In partnership with XYZ" })).toBe(true);
  });

  test("returns true for snippet with 'paid partnership' keyword", () => {
    expect(isSponsoredContent({ snippet: "Paid Partnership" })).toBe(true);
  });

  test("returns true for snippet with 'a message from our sponsor' keyword", () => {
    expect(isSponsoredContent({ snippet: "A message from our sponsor" })).toBe(true);
  });

  test("returns true for snippet with 'partner content' keyword", () => {
    expect(isSponsoredContent({ snippet: "Partner Content" })).toBe(true);
  });

  test("returns true for snippet with 'register now to join webinar' keyword", () => {
    expect(isSponsoredContent({ snippet: "Register now to join webinar" })).toBe(true);
  });

  test("returns true for snippet with 'schedule a demo' keyword", () => {
    expect(isSponsoredContent({ snippet: "Schedule a demo" })).toBe(true);
  });
});
