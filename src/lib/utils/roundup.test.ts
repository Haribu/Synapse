import { describe, expect, test, afterEach } from "bun:test";
import { isWeeklyRoundup } from "@/lib/utils/roundup";

describe("isWeeklyRoundup", () => {
  afterEach(() => {
    // No need to restore fetch as it's not used in the tests
  });

  test("returns false for undefined item", () => {
    expect(isWeeklyRoundup(undefined)).toBe(false);
  });

  test("returns false for null item", () => {
    expect(isWeeklyRoundup(null)).toBe(false);
  });

  test("returns false for empty title and snippet", () => {
    expect(isWeeklyRoundup({ title: "", snippet: "" })).toBe(false);
  });

  test("returns true for title matching 'A week in security'", () => {
    expect(isWeeklyRoundup({ title: "A week in security" })).toBe(true);
  });

  test("returns true for title matching 'The week in review'", () => {
    expect(isWeeklyRoundup({ title: "The week in review" })).toBe(true);
  });

  test("returns true for title matching 'Weekly roundup'", () => {
    expect(isWeeklyRoundup({ title: "Weekly roundup" })).toBe(true);
  });

  test("returns true for title matching 'Weekly security recap'", () => {
    expect(isWeeklyRoundup({ title: "Weekly security recap" })).toBe(true);
  });

  test("returns true for title matching 'This week in tech'", () => {
    expect(isWeeklyRoundup({ title: "This week in tech" })).toBe(true);
  });

  test("returns true for title matching 'Security roundup: the week in'", () => {
    expect(isWeeklyRoundup({ title: "Security roundup: the week in" })).toBe(true);
  });

  test("returns true for title matching 'Monthly roundup'", () => {
    expect(isWeeklyRoundup({ title: "Monthly roundup" })).toBe(true);
  });

  test("returns true for title matching 'The week at a glance'", () => {
    expect(isWeeklyRoundup({ title: "The week at a glance" })).toBe(true);
  });

  test("returns true for title matching 'Top stories of the week'", () => {
    expect(isWeeklyRoundup({ title: "Top stories of the week" })).toBe(true);
  });

  test("returns true for title matching 'Roundup: the week in'", () => {
    expect(isWeeklyRoundup({ title: "Roundup: the week in" })).toBe(true);
  });

  test("returns true for snippet matching 'Here's our weekly roundup of everything'", () => {
    expect(isWeeklyRoundup({ snippet: "Here's our weekly roundup of everything" })).toBe(true);
  });

  test("returns true for snippet matching 'A quick recap of the past week'", () => {
    expect(isWeeklyRoundup({ snippet: "A quick recap of the past week" })).toBe(true);
  });

  test("returns true for snippet matching 'In this week's roundup, we look back at'", () => {
    expect(isWeeklyRoundup({ snippet: "In this week's roundup, we look back at" })).toBe(true);
  });

  test("returns false for title not matching any pattern", () => {
    expect(isWeeklyRoundup({ title: "Single topic essay" })).toBe(false);
  });

  test("returns false for snippet not matching any pattern", () => {
    expect(isWeeklyRoundup({ snippet: "Single topic essay" })).toBe(false);
  });

  test("returns false for mixed case title not matching any pattern", () => {
    expect(isWeeklyRoundup({ title: "Single Topic Essay" })).toBe(false);
  });

  test("returns false for mixed case snippet not matching any pattern", () => {
    expect(isWeeklyRoundup({ snippet: "Single Topic Essay" })).toBe(false);
  });
});
