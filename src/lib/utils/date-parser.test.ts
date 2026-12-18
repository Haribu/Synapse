import { describe, expect, test } from "bun:test";
import { parseFeedPublishedDate } from "@/lib/utils/date-parser";

describe("parseFeedPublishedDate", () => {
  test("parses ISO 8601 and RFC 2822 timestamps accurately", () => {
    const iso = parseFeedPublishedDate("2026-12-18T12:30:00Z");
    expect(iso?.toISOString()).toBe("2026-12-18T12:30:00.000Z");

    const rfc = parseFeedPublishedDate("Fri, 18 Dec 2026 12:30:00 GMT");
    expect(rfc?.toISOString()).toBe("2026-12-18T12:30:00.000Z");
  });

  test("parses Date objects and numeric Unix timestamps", () => {
    const d = new Date("2026-11-01T00:00:00Z");
    expect(parseFeedPublishedDate(d)?.toISOString()).toBe("2026-11-01T00:00:00.000Z");
    expect(parseFeedPublishedDate(Math.floor(d.getTime() / 1000))?.getUTCFullYear()).toBe(2026);
  });

  test("returns null for empty or invalid date strings", () => {
    expect(parseFeedPublishedDate("")).toBeNull();
    expect(parseFeedPublishedDate(null)).toBeNull();
    expect(parseFeedPublishedDate("not-a-date")).toBeNull();
  });
});
