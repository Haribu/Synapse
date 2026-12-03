/**
 * Detects titles that are predominantly written in a non-Latin script
 * (e.g. Cyrillic, CJK, Kana, Hangul, Arabic, Hebrew, Devanagari, Thai).
 *
 * Designed to filter occasional non-English cross-posts on otherwise English feeds
 * (such as Russian-language talks on tonsky.me) while preserving English titles that
 * quote an isolated foreign term, accented Latin characters, or Greek math symbols.
 */
export function isNonEnglishTitle(title: string | null | undefined): boolean {
  if (!title) return false;
  const allLetters = title.match(/\p{L}/gu);
  if (!allLetters || allLetters.length === 0) return false;

  const latinLetters = title.match(/\p{Script=Latin}/gu);
  const latinCount = latinLetters ? latinLetters.length : 0;
  const nonLatinCount = allLetters.length - latinCount;

  return nonLatinCount >= 4 && nonLatinCount / allLetters.length >= 0.3;
}

/**
 * Purges unstarred, non-work feed items whose titles are predominantly non-Latin script.
 * Starred and work-flagged items are always preserved.
 */
export function purgeNonEnglishItemsFromDb(targetDb: {
  prepare: (sql: string) => {
    all?: (...args: any[]) => any[];
    run?: (...args: any[]) => { changes: number };
  };
}): number {
  const selectStmt = targetDb.prepare(
    `SELECT id, title FROM feed_items WHERE is_starred = 0 AND is_work = 0`
  );
  const rows = (selectStmt.all ? selectStmt.all() : []) as Array<{ id: string; title: string | null }>;

  const idsToDelete = rows
    .filter((row) => isNonEnglishTitle(row.title))
    .map((row) => row.id);

  if (idsToDelete.length === 0) return 0;

  const deleteStmt = targetDb.prepare(`DELETE FROM feed_items WHERE id = ?`);
  let deleted = 0;
  for (const id of idsToDelete) {
    const res = deleteStmt.run ? deleteStmt.run(id) : { changes: 0 };
    deleted += res.changes;
  }
  return deleted;
}
