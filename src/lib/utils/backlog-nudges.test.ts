import { describe, expect, test } from "bun:test";
import {
  getItemAgeDays,
  isItemStale,
  estimateItemReadingMinutes,
  evaluateWipCapacity,
  selectTriageZeroPivotItem,
  selectDailyVaultSpotlight,
  getStaleBacklogItems,
  getLocalDateKey,
  isVideoCandidate,
  selectShortBacklogArticleForVideoNudge,
  shouldShowVideoBacklogNudge,
  shouldDeferAutoMarkReadOnSelect,
  getVideoSelectionReadPolicy,
  BacklogCandidate,
} from "./backlog-nudges";

const NOW_MS = new Date("2026-11-07T12:00:00Z").getTime();
const DAY_MS = 24 * 60 * 60 * 1000;

describe("backlog-nudges utilities", () => {
  test("getItemAgeDays handles ISO strings, Unix seconds, and epoch milliseconds", () => {
    const fiveDaysAgoIso = new Date(NOW_MS - 5 * DAY_MS).toISOString();
    expect(getItemAgeDays({ publishedAt: fiveDaysAgoIso }, NOW_MS)).toBe(5);

    const tenDaysAgoSeconds = Math.floor((NOW_MS - 10 * DAY_MS) / 1000);
    expect(getItemAgeDays({ createdAt: tenDaysAgoSeconds }, NOW_MS)).toBe(10);

    const twoDaysAgoMs = NOW_MS - 2 * DAY_MS;
    expect(getItemAgeDays({ publishedAt: twoDaysAgoMs }, NOW_MS)).toBe(2);

    // Future timestamps clamp to 0
    expect(getItemAgeDays({ publishedAt: NOW_MS + DAY_MS }, NOW_MS)).toBe(0);
  });

  test("isItemStale identifies items older than or equal to the 14-day half-life threshold", () => {
    const freshItem = { publishedAt: new Date(NOW_MS - 7 * DAY_MS).toISOString() };
    const boundaryItem = { publishedAt: new Date(NOW_MS - 14 * DAY_MS).toISOString() };
    const ancientItem = { publishedAt: new Date(NOW_MS - 25 * DAY_MS).toISOString() };

    expect(isItemStale(freshItem, 14, NOW_MS)).toBe(false);
    expect(isItemStale(boundaryItem, 14, NOW_MS)).toBe(true);
    expect(isItemStale(ancientItem, 14, NOW_MS)).toBe(true);
  });

  test("estimateItemReadingMinutes calculates read duration from HTML, Markdown, or snippet", () => {
    const words460 = Array.from({ length: 460 }, () => "synapse").join(" ");
    expect(estimateItemReadingMinutes({ fullContentMarkdown: words460 }, 230)).toBe(2);

    const html690 = `<article><p>${Array.from({ length: 690 }, () => "word").join(" ")}</p></article>`;
    expect(estimateItemReadingMinutes({ fullContentHtml: html690 }, 230)).toBe(3);

    // Empty unhydrated item defaults to 3 min
    expect(estimateItemReadingMinutes({})).toBe(3);
  });

  test("evaluateWipCapacity computes cap status and near-cap warning accurately", () => {
    const under = evaluateWipCapacity(5, 15);
    expect(under.isAtOrOverCap).toBe(false);
    expect(under.isNearCap).toBe(false);

    const near = evaluateWipCapacity(13, 15);
    expect(near.isAtOrOverCap).toBe(false);
    expect(near.isNearCap).toBe(true);

    const full = evaluateWipCapacity(15, 15);
    expect(full.isAtOrOverCap).toBe(true);
    expect(full.isNearCap).toBe(false);
  });

  test("selectTriageZeroPivotItem surfaces the oldest intentional save first", () => {
    const items: BacklogCandidate[] = [
      {
        id: "recent-star",
        title: "Recent Starred Article",
        url: "https://example.com/1",
        publishedAt: new Date(NOW_MS - 2 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
      {
        id: "old-research",
        title: "Deep Research Paper",
        url: "https://example.com/2",
        publishedAt: new Date(NOW_MS - 9 * DAY_MS).toISOString(),
        sourceQueue: "research_inbox",
      },
      {
        id: "mid-star",
        title: "Mid Starred Article",
        url: "https://example.com/3",
        publishedAt: new Date(NOW_MS - 5 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
    ];

    const pivot = selectTriageZeroPivotItem(items, NOW_MS);
    expect(pivot).not.toBeNull();
    expect(pivot?.id).toBe("old-research");
    expect(pivot?.ageDays).toBe(9);
  });

  test("selectDailyVaultSpotlight filters by minAgeDays and respects dismissedItemIds", () => {
    const items: BacklogCandidate[] = [
      {
        id: "fresh-1",
        title: "Saved Today",
        url: "https://example.com/fresh",
        publishedAt: new Date(NOW_MS - 1 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
      {
        id: "aged-1",
        title: "Saved 6 Days Ago",
        url: "https://example.com/aged-1",
        publishedAt: new Date(NOW_MS - 6 * DAY_MS).toISOString(),
        sourceQueue: "research_inbox",
      },
    ];

    const spotlight = selectDailyVaultSpotlight(items, {
      minAgeDays: 3,
      nowMs: NOW_MS,
      dateKey: "2026-11-07",
    });
    expect(spotlight?.id).toBe("aged-1");

    // When dismissed, returns null since fresh-1 is < 3 days old
    const afterDismiss = selectDailyVaultSpotlight(items, {
      minAgeDays: 3,
      nowMs: NOW_MS,
      dateKey: "2026-11-07",
      dismissedItemIds: ["aged-1"],
    });
    expect(afterDismiss).toBeNull();
  });

  test("getStaleBacklogItems returns only items meeting or exceeding stale threshold", () => {
    const list = [
      { id: "1", publishedAt: new Date(NOW_MS - 4 * DAY_MS).toISOString() },
      { id: "2", publishedAt: new Date(NOW_MS - 14 * DAY_MS).toISOString() },
      { id: "3", publishedAt: new Date(NOW_MS - 30 * DAY_MS).toISOString() },
    ];
    const stale = getStaleBacklogItems(list, 14, NOW_MS);
    expect(stale.map((i) => i.id)).toEqual(["2", "3"]);
  });

  test("getLocalDateKey formats single-digit month and day with zero padding", () => {
    const localDate = new Date(2026, 2, 5, 9, 15, 0);
    expect(getLocalDateKey(localDate)).toBe("2026-03-05");
  });

  test("isVideoCandidate detects video mediaType, videoId, and YouTube URLs", () => {
    expect(isVideoCandidate({ mediaType: "video", url: "https://example.com/talk" })).toBe(true);
    expect(isVideoCandidate({ videoId: "dQw4w9WgXcQ", url: "https://example.com/post" })).toBe(
      true
    );
    expect(isVideoCandidate({ url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" })).toBe(true);
    expect(isVideoCandidate({ url: "https://youtu.be/dQw4w9WgXcQ" })).toBe(true);
    expect(
      isVideoCandidate({
        mediaType: "article",
        url: "https://example.com/deep-dive",
      })
    ).toBe(false);
  });

  test("selectShortBacklogArticleForVideoNudge prefers oldest short text read and falls back to shortest text read", () => {
    const short2Min = Array.from({ length: 460 }, () => "word").join(" ");
    const short4Min = Array.from({ length: 920 }, () => "word").join(" ");
    const long8Min = Array.from({ length: 1840 }, () => "word").join(" ");
    const long15Min = Array.from({ length: 3450 }, () => "word").join(" ");

    const items: BacklogCandidate[] = [
      {
        id: "old-video",
        title: "Old Saved Video",
        url: "https://www.youtube.com/watch?v=abc123def45",
        mediaType: "video",
        videoId: "abc123def45",
        publishedAt: new Date(NOW_MS - 20 * DAY_MS).toISOString(),
        sourceQueue: "watch_later",
      },
      {
        id: "old-long-15m",
        title: "Old Long Essay 15m",
        url: "https://example.com/long-15m",
        fullContentMarkdown: long15Min,
        publishedAt: new Date(NOW_MS - 18 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
      {
        id: "mid-long-8m",
        title: "Mid Long Essay 8m",
        url: "https://example.com/long-8m",
        fullContentMarkdown: long8Min,
        publishedAt: new Date(NOW_MS - 12 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
      {
        id: "old-short-4m",
        title: "Old Short Read 4m",
        url: "https://example.com/short-4m",
        fullContentMarkdown: short4Min,
        publishedAt: new Date(NOW_MS - 10 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
      {
        id: "old-short-2m-research",
        title: "Old Short Research 2m",
        url: "https://example.com/short-2m-research",
        fullContentMarkdown: short2Min,
        publishedAt: new Date(NOW_MS - 10 * DAY_MS).toISOString(),
        sourceQueue: "research_inbox",
      },
      {
        id: "recent-short-2m",
        title: "Recent Short Read",
        url: "https://example.com/recent-short",
        fullContentMarkdown: short2Min,
        publishedAt: new Date(NOW_MS - 2 * DAY_MS).toISOString(),
        sourceQueue: "read_later",
      },
    ];

    const picked = selectShortBacklogArticleForVideoNudge(items, { nowMs: NOW_MS });
    expect(picked?.id).toBe("old-short-2m-research");
    expect(picked?.ageDays).toBe(10);
    expect(picked?.readingMinutes).toBe(2);

    const afterExclude = selectShortBacklogArticleForVideoNudge(items, {
      nowMs: NOW_MS,
      excludeIds: ["old-short-2m-research"],
    });
    expect(afterExclude?.id).toBe("old-short-4m");

    const customMax = selectShortBacklogArticleForVideoNudge(items, {
      nowMs: NOW_MS,
      maxReadingMinutes: 16,
    });
    expect(customMax?.id).toBe("old-long-15m");

    // When no <= 5m articles exist, falls back to shortest saved text article (8m before 15m), never a video
    const fallbackShortest = selectShortBacklogArticleForVideoNudge(
      items.filter(
        (i) => i.id === "old-video" || i.id === "old-long-15m" || i.id === "mid-long-8m"
      ),
      { nowMs: NOW_MS }
    );
    expect(fallbackShortest?.id).toBe("mid-long-8m");
    expect(fallbackShortest?.readingMinutes).toBe(8);

    const videosOnly = selectShortBacklogArticleForVideoNudge(
      items.filter((i) => i.id === "old-video"),
      { nowMs: NOW_MS }
    );
    expect(videosOnly).toBeNull();
  });

  test("shouldShowVideoBacklogNudge enforces all gates", () => {
    const candidate: BacklogCandidate = {
      id: "art-1",
      title: "Quick Read",
      url: "https://example.com/quick",
    };

    const base = {
      enabled: true,
      isVideoItem: true,
      clearedBacklogToday: false,
      snoozedThisSession: false,
      candidate,
    };

    expect(shouldShowVideoBacklogNudge(base)).toBe(true);
    expect(shouldShowVideoBacklogNudge({ ...base, enabled: false })).toBe(false);
    expect(shouldShowVideoBacklogNudge({ ...base, isVideoItem: false })).toBe(false);
    expect(shouldShowVideoBacklogNudge({ ...base, clearedBacklogToday: true })).toBe(false);
    expect(shouldShowVideoBacklogNudge({ ...base, snoozedThisSession: true })).toBe(false);
    expect(shouldShowVideoBacklogNudge({ ...base, candidate: null })).toBe(false);
  });

  test("shouldDeferAutoMarkReadOnSelect defers for Watch Later videos and nudged videos", () => {
    const videoItem: BacklogCandidate = {
      id: "vid-1",
      title: "Talk Video",
      url: "https://www.youtube.com/watch?v=abc123def45",
      mediaType: "video",
      videoId: "abc123def45",
    };
    const articleItem: BacklogCandidate = {
      id: "art-1",
      title: "Saved Essay",
      url: "https://example.com/essay",
      mediaType: "article",
    };
    const backlogCandidates: BacklogCandidate[] = [articleItem];

    // Text articles never defer, even in watch_later
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: articleItem,
        selectedView: "watch_later",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates,
      })
    ).toBe(false);

    // Watch Later videos always defer, even when nudge is disabled or cleared
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "watch_later",
        enableVideoBacklogNudge: false,
        clearedBacklogToday: true,
        snoozedThisSession: true,
        backlogCandidates: [],
      })
    ).toBe(true);

    // Unread/all videos defer when the pre-play nudge will show
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates,
      })
    ).toBe(true);

    // Unread/all videos do not defer when nudge is suppressed or backlog is empty
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "unread",
        enableVideoBacklogNudge: false,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates,
      })
    ).toBe(false);
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: true,
        snoozedThisSession: false,
        backlogCandidates,
      })
    ).toBe(false);
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: true,
        backlogCandidates,
      })
    ).toBe(false);
    expect(
      shouldDeferAutoMarkReadOnSelect({
        item: videoItem,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates: [],
      })
    ).toBe(false);
  });

  test("getVideoSelectionReadPolicy splits Watch Later (play) from unsaved nudged videos (leave)", () => {
    const unsavedVideo: BacklogCandidate = {
      id: "vid-1",
      title: "Talk Video",
      url: "https://www.youtube.com/watch?v=abc123def45",
      mediaType: "video",
      videoId: "abc123def45",
      isStarred: false,
    };
    const starredVideo: BacklogCandidate = { ...unsavedVideo, id: "vid-2", isStarred: true };
    const articleItem: BacklogCandidate = {
      id: "art-1",
      title: "Saved Essay",
      url: "https://example.com/essay",
      mediaType: "article",
    };

    expect(
      getVideoSelectionReadPolicy({
        item: articleItem,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates: [articleItem],
      })
    ).toBe("immediate");

    expect(
      getVideoSelectionReadPolicy({
        item: unsavedVideo,
        selectedView: "watch_later",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates: [articleItem],
      })
    ).toBe("defer_until_play");

    expect(
      getVideoSelectionReadPolicy({
        item: starredVideo,
        selectedView: "all",
        enableVideoBacklogNudge: false,
        clearedBacklogToday: true,
        snoozedThisSession: true,
        backlogCandidates: [],
      })
    ).toBe("defer_until_play");

    expect(
      getVideoSelectionReadPolicy({
        item: unsavedVideo,
        selectedView: "unread",
        enableVideoBacklogNudge: true,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates: [articleItem],
      })
    ).toBe("defer_until_leave");

    expect(
      getVideoSelectionReadPolicy({
        item: unsavedVideo,
        selectedView: "unread",
        enableVideoBacklogNudge: false,
        clearedBacklogToday: false,
        snoozedThisSession: false,
        backlogCandidates: [articleItem],
      })
    ).toBe("immediate");
  });
});
