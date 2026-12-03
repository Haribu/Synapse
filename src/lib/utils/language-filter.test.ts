import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { isNonEnglishTitle, purgeNonEnglishItemsFromDb } from "./language-filter";

describe("isNonEnglishTitle", () => {
  test("detects Russian Cyrillic talk titles mixed with English tech terms", () => {
    expect(
      isNonEnglishTitle(
        "Talk: Clojure, интерфейсы и потерянные смыслы @ Организованное программирование"
      )
    ).toBe(true);
    expect(isNonEnglishTitle("Интервью про Clojure")).toBe(true);
  });

  test("detects CJK, Korean, Arabic, and Hebrew titles", () => {
    expect(isNonEnglishTitle("日本語のセキュリティ解説記事")).toBe(true);
    expect(isNonEnglishTitle("한국어 기술 블로그 포스트")).toBe(true);
    expect(isNonEnglishTitle("مقال تقني حول أمن المعلومات")).toBe(true);
    expect(isNonEnglishTitle("מדריך אבטחת מידע למפתחים")).toBe(true);
  });

  test("preserves English titles, accented Latin words, emojis, and isolated foreign terms", () => {
    expect(isNonEnglishTitle("Seven things I learnt scaling research at Monzo")).toBe(false);
    expect(isNonEnglishTitle("Café, naïve, résumé & über-fast Rust")).toBe(false);
    expect(isNonEnglishTitle('What "カイゼン" (Kaizen) teaches engineering teams')).toBe(false);
    expect(isNonEnglishTitle("Using α, β, γ in Bayesian A/B testing")).toBe(false);
    expect(isNonEnglishTitle("12345 — 🚀")).toBe(false);
    expect(isNonEnglishTitle("")).toBe(false);
    expect(isNonEnglishTitle(null)).toBe(false);
  });
});

describe("purgeNonEnglishItemsFromDb", () => {
  test("deletes unstarred non-work non-English items while preserving English, starred, and work items", () => {
    const db = new Database(":memory:");
    db.exec(`
      CREATE TABLE feed_items (
        id TEXT PRIMARY KEY,
        title TEXT,
        is_starred INTEGER NOT NULL DEFAULT 0,
        is_work INTEGER NOT NULL DEFAULT 0
      );
    `);

    const insert = db.prepare(
      `INSERT INTO feed_items (id, title, is_starred, is_work) VALUES (?, ?, ?, ?)`
    );
    insert.run(
      "ru-unread",
      "Talk: Clojure, интерфейсы и потерянные смыслы @ Организованное программирование",
      0,
      0
    );
    insert.run("ru-starred", "Интервью про Clojure (сохранено)", 1, 0);
    insert.run("ru-work", "Анализ угроз безопасности", 0, 1);
    insert.run("en-normal", "Building Resilient Detection Pipelines", 0, 0);

    const deleted = purgeNonEnglishItemsFromDb(db);
    expect(deleted).toBe(1);

    const remaining = db
      .prepare(`SELECT id FROM feed_items ORDER BY id`)
      .all() as Array<{ id: string }>;
    expect(remaining.map((r) => r.id)).toEqual(["en-normal", "ru-starred", "ru-work"]);
    db.close();
  });
});
