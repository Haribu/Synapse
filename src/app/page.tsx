"use client";

import React, { useState, useEffect, useCallback, useMemo, useRef } from "react";
import { FeedSidebar } from "@/components/FeedSidebar";
import { ItemList } from "@/components/ItemList";
import { ReaderView } from "@/components/ReaderView";
import { StatsView } from "@/components/StatsView";
import { FeedManagerView } from "@/components/FeedManagerView";
import { SettingsView } from "@/components/SettingsView";
import { FeedbackModal } from "@/components/FeedbackModal";
import { AccessibilityModal } from "@/components/AccessibilityModal";
import { GuideModal } from "@/components/GuideModal";
import { CommandPaletteModal } from "@/components/CommandPaletteModal";
import { OnboardingModal } from "@/components/OnboardingModal";
import { WipCapModal, WipCapPromptState } from "@/components/WipCapModal";
import { UndoToast, UndoAction } from "@/components/UndoToast";
import {
  BacklogCandidate,
  evaluateWipCapacity,
  getLocalDateKey,
  selectTriageZeroPivotItem,
  getVideoSelectionReadPolicy,
} from "@/lib/utils/backlog-nudges";
import {
  AccessibilitySettings,
  DEFAULT_A11Y_SETTINGS,
  loadAccessibilitySettings,
  applyGlobalAccessibility,
} from "@/lib/utils/accessibility";
import { Menu, Inbox, Layers, Star, Rss, Briefcase, WifiOff } from "lucide-react";
import {
  saveArticlesToOfflineCache,
  getOfflineArticles,
  saveFeedsToOfflineCache,
  getOfflineFeeds,
  queueOfflineMutation,
  flushOfflineMutations,
} from "@/lib/services/offline-cache";
import { clusterRelatedArticles } from "@/lib/utils/clustering";

type View =
  | "all"
  | "unread"
  | "reading_queue"
  | "starred"
  | "watch_later"
  | "work"
  | "reading_list"
  | "board"
  | "stats"
  | "feed_manager"
  | "settings";

const PAGE_SIZE = 50;

const isDesktop = () =>
  typeof window !== "undefined" && window.matchMedia("(min-width: 768px)").matches;

export default function HomePage() {
  const [feeds, setFeeds] = useState<any[]>([]);
  const [boards, setBoards] = useState<any[]>([]);
  const [items, setItems] = useState<any[]>([]);
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null);
  const [itemsLoading, setItemsLoading] = useState(false);
  const [loadingBodyId, setLoadingBodyId] = useState<string | null>(null);
  const [bodyLoadErrorId, setBodyLoadErrorId] = useState<string | null>(null);
  const [bodyRetryNonce, setBodyRetryNonce] = useState(0);
  const [limit, setLimit] = useState(PAGE_SIZE);

  const [selectedView, setSelectedView] = useState<View>("unread");
  const [feedManagerTab, setFeedManagerTab] = useState<
    "all" | "audit" | "empty" | "unreachable" | "autofetch" | "duplicates" | "logs"
  >("all");
  const [selectedFeedId, setSelectedFeedId] = useState<string | null>(null);
  const [selectedCategory, setSelectedCategory] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");

  const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);
  const [feedbackModalOpen, setFeedbackModalOpen] = useState(false);
  const [guideModalOpen, setGuideModalOpen] = useState(false);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [a11yModalOpen, setA11yModalOpen] = useState(false);
  const [onboardingModalOpen, setOnboardingModalOpen] = useState(false);
  const [onboardingIsDryRun, setOnboardingIsDryRun] = useState(false);
  const [a11ySettings, setA11ySettings] = useState<AccessibilitySettings>(DEFAULT_A11Y_SETTINGS);

  const [sidebarWidth, setSidebarWidth] = useState<number>(256);
  const [itemListWidth, setItemListWidth] = useState<number>(360);
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(false);
  const [itemListCollapsed, setItemListCollapsed] = useState<boolean>(false);
  const [undoAction, setUndoAction] = useState<UndoAction | null>(null);
  const [isOffline, setIsOffline] = useState(false);
  const [displayedItems, setDisplayedItems] = useState<any[]>([]);
  const [userProfile, setUserProfile] = useState<any>(null);
  const [savedStarredItems, setSavedStarredItems] = useState<BacklogCandidate[]>([]);
  const [savedWatchLaterCount, setSavedWatchLaterCount] = useState<number>(0);
  const [savedResearchItems, setSavedResearchItems] = useState<BacklogCandidate[]>([]);
  const [wipCapPrompt, setWipCapPrompt] = useState<WipCapPromptState | null>(null);
  const [backlogClearedToday, setBacklogClearedToday] = useState<boolean>(false);
  const [videoNudgeSnoozed, setVideoNudgeSnoozed] = useState<boolean>(false);
  const [pendingVideoDetour, setPendingVideoDetour] = useState<{
    videoItemId: string;
    videoTitle: string;
    articleCandidate: BacklogCandidate;
    returnView: View;
    returnFeedId: string | null;
    returnCategory: string | null;
  } | null>(null);
  const [autoPlayVideoId, setAutoPlayVideoId] = useState<string | null>(null);
  const deferredUnsavedVideoRef = useRef<{ id: string; relatedIds: string[] } | null>(null);

  const backlogCandidates = useMemo(
    () => [...savedResearchItems, ...savedStarredItems],
    [savedResearchItems, savedStarredItems]
  );

  const markBacklogClearedToday = useCallback(() => {
    setBacklogClearedToday(true);
    try {
      localStorage.setItem("synapse_backlog_cleared_date", getLocalDateKey());
    } catch {}
  }, []);

  const handleSnoozeVideoNudge = useCallback(() => {
    setVideoNudgeSnoozed(true);
    try {
      sessionStorage.setItem("synapse_video_nudge_snoozed", "1");
    } catch {}
  }, []);

  const formatResearchFeedTitle = (sourceContext?: string | null) => {
    if (!sourceContext) return "Deep Research";
    const trimmed = sourceContext.trim();
    if (!trimmed || /^(read more|continue reading|link|article|source|here)$/i.test(trimmed)) {
      return "Deep Research";
    }
    return `Newsletter: ${trimmed}`;
  };

  const refreshBacklogSummary = useCallback(async () => {
    if (typeof navigator !== "undefined" && !navigator.onLine) return;
    try {
      const [starredRes, watchRes, researchRes] = await Promise.all([
        fetch("/api/items?starredOnly=true&textOnly=true&limit=500&summary=true"),
        fetch("/api/items?starredOnly=true&videoOnly=true&limit=500&summary=true"),
        fetch("/api/reading-list?summary=true"),
      ]);
      const [starredData, watchData, researchData] = await Promise.all([
        starredRes.json(),
        watchRes.json(),
        researchRes.json(),
      ]);
      const researchList: BacklogCandidate[] = Array.isArray(researchData.items)
        ? researchData.items.map((it: any) => ({
            ...it,
            feedTitle: formatResearchFeedTitle(it.sourceContext),
            publishedAt: it.createdAt,
            sourceQueue: "research_inbox" as const,
          }))
        : [];
      setSavedResearchItems(researchList);

      const researchUrls = new Set(researchList.map((it) => it.url));
      if (Array.isArray(starredData.items)) {
        setSavedStarredItems(
          starredData.items
            .filter((it: any) => !researchUrls.has(it.url))
            .map((it: any) => ({
              ...it,
              sourceQueue: "read_later" as const,
            }))
        );
      }
      if (Array.isArray(watchData.items)) {
        setSavedWatchLaterCount(watchData.items.length);
      }
    } catch (e) {
      console.warn("Failed to refresh backlog summary", e);
    }
  }, []);

  const refreshUserProfile = useCallback(async () => {
    try {
      const res = await fetch("/api/profile");
      const data = await res.json();
      if (data.profile) setUserProfile(data.profile);
    } catch (e) {
      console.warn("Failed to load user profile", e);
    }
  }, []);

  const handleOpenOnboardingPreview = useCallback(() => {
    setOnboardingIsDryRun(true);
    setOnboardingModalOpen(true);
  }, []);

  useEffect(() => {
    const loaded = loadAccessibilitySettings();
    setA11ySettings(loaded);
    applyGlobalAccessibility(loaded);

    const savedSb = localStorage.getItem("synapse_sidebar_width");
    if (savedSb) setSidebarWidth(Math.max(200, Math.min(450, parseInt(savedSb, 10))));
    const savedIl = localStorage.getItem("synapse_itemlist_width");
    if (savedIl) setItemListWidth(Math.max(260, Math.min(600, parseInt(savedIl, 10))));
    const savedSbCollapsed = localStorage.getItem("synapse_sidebar_collapsed");
    if (savedSbCollapsed === "true") setSidebarCollapsed(true);
    try {
      setBacklogClearedToday(
        localStorage.getItem("synapse_backlog_cleared_date") === getLocalDateKey()
      );
      setVideoNudgeSnoozed(sessionStorage.getItem("synapse_video_nudge_snoozed") === "1");
    } catch {}
    refreshUserProfile();

    // Check for onboarding / welcome preview URL flag (?onboarding=preview, ?welcome=preview, etc.)
    if (typeof window !== "undefined") {
      const params = new URLSearchParams(window.location.search);
      const isWelcomePreview =
        params.get("onboarding") === "preview" ||
        params.get("welcome") === "preview" ||
        params.get("preview") === "onboarding" ||
        params.get("preview") === "welcome" ||
        params.get("dryRun") === "true" ||
        params.has("welcome_preview");

      if (isWelcomePreview) {
        setOnboardingIsDryRun(true);
        setOnboardingModalOpen(true);
      }
    }
  }, [refreshUserProfile]);

  const startResizeSidebar = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onPointerMove = (moveEvent: PointerEvent) => {
      const newW = Math.max(200, Math.min(450, startW + (moveEvent.clientX - startX)));
      setSidebarWidth(newW);
    };
    const onPointerUp = () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      setSidebarWidth((finalW) => {
        localStorage.setItem("synapse_sidebar_width", String(finalW));
        return finalW;
      });
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
  };

  const startResizeItemList = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = itemListWidth;
    const onPointerMove = (moveEvent: PointerEvent) => {
      const newW = Math.max(260, Math.min(600, startW + (moveEvent.clientX - startX)));
      setItemListWidth(newW);
    };
    const onPointerUp = () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      setItemListWidth((finalW) => {
        localStorage.setItem("synapse_itemlist_width", String(finalW));
        return finalW;
      });
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
  };

  const refreshFeedsAndBoards = useCallback(async () => {
    if (typeof navigator !== "undefined" && !navigator.onLine) {
      const cached = await getOfflineFeeds();
      if (cached && cached.length > 0) setFeeds(cached);
      return;
    }

    try {
      const [feedsRes, boardsRes] = await Promise.all([fetch("/api/feeds"), fetch("/api/boards")]);
      const feedsData = await feedsRes.json();
      const boardsData = await boardsRes.json();
      if (feedsData.feeds) {
        setFeeds(feedsData.feeds);
        saveFeedsToOfflineCache(feedsData.feeds);
        if (feedsData.feeds.length === 0) {
          setOnboardingModalOpen(true);
        }
      }
      if (boardsData.boards) setBoards(boardsData.boards);
    } catch (err) {
      console.warn("Failed to load feeds/boards online, falling back to cache", err);
      const cached = await getOfflineFeeds();
      if (cached && cached.length > 0) setFeeds(cached);
    }
  }, []);

  // Load items for the current view. Never auto-selects: selection is the user's call
  // (auto-selecting on mobile trapped the reader open with no way back to the list).
  const refreshItems = useCallback(async () => {
    try {
      setItemsLoading(true);

      const filterOptions = {
        unreadOnly: selectedView === "unread",
        starredOnly: selectedView === "starred" || selectedView === "watch_later",
        videoOnly: selectedView === "watch_later",
        textOnly: selectedView === "starred",
        workOnly: selectedView === "work",
        readingQueueOnly: selectedView === "reading_queue",
        readingListOnly: selectedView === "reading_list",
        feedId: selectedFeedId || undefined,
        category: selectedCategory || undefined,
        searchQuery: searchQuery || undefined,
      };

      if (typeof navigator !== "undefined" && !navigator.onLine) {
        const cached = await getOfflineArticles(filterOptions);
        setItems(cached);
        return;
      }

      if (selectedView === "reading_queue") {
        const [rlRes, starRes] = await Promise.all([
          fetch("/api/reading-list?summary=true"),
          fetch("/api/items?starredOnly=true&textOnly=true&limit=500&summary=true"),
        ]);
        const [rlData, starData] = await Promise.all([rlRes.json(), starRes.json()]);
        const loadedReadingList = (rlData.items || []).map((it: any) => ({
          ...it,
          feedTitle: formatResearchFeedTitle(it.sourceContext),
          publishedAt: it.createdAt,
          sourceQueue: "research_inbox" as const,
        }));
        const rlUrls = new Set(loadedReadingList.map((it: any) => it.url));
        const loadedStarred = (starData.items || [])
          .filter((it: any) => !rlUrls.has(it.url))
          .map((it: any) => ({
            ...it,
            sourceQueue: "read_later" as const,
          }));
        const combined = [...loadedReadingList, ...loadedStarred].sort((a, b) => {
          const timeA = a.publishedAt ? new Date(a.publishedAt).getTime() : 0;
          const timeB = b.publishedAt ? new Date(b.publishedAt).getTime() : 0;
          return timeB - timeA;
        });
        setItems((prev) => mergeItemsPreservingBody(prev, combined));
        saveArticlesToOfflineCache(combined);
        return;
      }

      if (selectedView === "reading_list") {
        const res = await fetch("/api/reading-list?summary=true");
        const data = await res.json();
        const loadedReadingList = (data.items || []).map((it: any) => ({
          ...it,
          feedTitle: formatResearchFeedTitle(it.sourceContext),
          publishedAt: it.createdAt,
          sourceQueue: "research_inbox" as const,
        }));
        setItems((prev) => mergeItemsPreservingBody(prev, loadedReadingList));
        saveArticlesToOfflineCache(loadedReadingList);
        return;
      }

      const params = new URLSearchParams();
      const effectiveLimit =
        selectedView === "starred" || selectedView === "watch_later" ? 500 : limit;
      params.set("limit", String(effectiveLimit));
      params.set("summary", "true");
      if (selectedView === "unread") params.set("unreadOnly", "true");
      if (selectedView === "starred") {
        params.set("starredOnly", "true");
        params.set("textOnly", "true");
      }
      if (selectedView === "watch_later") {
        params.set("starredOnly", "true");
        params.set("videoOnly", "true");
      }
      if (selectedView === "work") params.set("workOnly", "true");
      if (selectedFeedId) params.set("feedId", selectedFeedId);
      if (selectedCategory) params.set("category", selectedCategory);
      if (searchQuery.trim().length > 0) params.set("q", searchQuery.trim());

      const res = await fetch(`/api/items?${params.toString()}`);
      const data = await res.json();

      if ((!data.items || data.items.length === 0) && selectedFeedId && !searchQuery.trim()) {
        // Empty feed: hydrate it from the network once.
        try {
          await fetch(`/api/feeds/${selectedFeedId}/check`, { method: "POST" });
          const refetched = await fetch(`/api/items?${params.toString()}`);
          const refetchedData = await refetched.json();
          const itemsResult = refetchedData.items || [];
          setItems((prev) => mergeItemsPreservingBody(prev, itemsResult));
          saveArticlesToOfflineCache(itemsResult);
          refreshFeedsAndBoards();
        } catch (fetchErr) {
          console.warn("Background feed hydrate check failed", fetchErr);
          setItems([]);
        }
      } else {
        const rawItems = data.items || [];
        const itemsResult =
          selectedView === "starred"
            ? rawItems.map((it: any) => ({ ...it, sourceQueue: "read_later" as const }))
            : rawItems;
        setItems((prev) => mergeItemsPreservingBody(prev, itemsResult));
        saveArticlesToOfflineCache(itemsResult);
      }
    } catch (err) {
      console.warn("Failed to load items online, falling back to cache", err);
      const cached = await getOfflineArticles({
        unreadOnly: selectedView === "unread",
        starredOnly: selectedView === "starred" || selectedView === "watch_later",
        videoOnly: selectedView === "watch_later",
        textOnly: selectedView === "starred",
        workOnly: selectedView === "work",
        readingQueueOnly: selectedView === "reading_queue",
        readingListOnly: selectedView === "reading_list",
        feedId: selectedFeedId || undefined,
        category: selectedCategory || undefined,
        searchQuery: searchQuery || undefined,
      });
      setItems(cached);
    } finally {
      setItemsLoading(false);
    }
  }, [selectedView, selectedFeedId, selectedCategory, searchQuery, limit, refreshFeedsAndBoards]);

  useEffect(() => {
    refreshFeedsAndBoards();
    refreshBacklogSummary();
  }, [refreshFeedsAndBoards, refreshBacklogSummary]);

  useEffect(() => {
    refreshItems();
  }, [refreshItems]);

  // Desktop only: show the first article in the right-hand pane.
  useEffect(() => {
    if (
      isDesktop() &&
      !selectedItemId &&
      items.length > 0 &&
      selectedView !== "stats" &&
      selectedView !== "feed_manager"
    ) {
      setSelectedItemId(items[0].id);
    }
  }, [items, selectedItemId, selectedView]);

  const activeItem = items.find((it) => it.id === selectedItemId) || null;
  const activeIndex = items.findIndex((it) => it.id === selectedItemId);
  const activeHasBody = Boolean(
    activeItem?.fullContentHtml || activeItem?.fullContentMarkdown
  );
  const hasActiveItem = Boolean(activeItem);
  const inFlightBodyIdsRef = useRef<Set<string>>(new Set());

  // Preserve already-loaded article bodies when list endpoints return ?summary=true payloads
  const mergeItemsPreservingBody = useCallback((prev: any[], incoming: any[]) => {
    const prevById = new Map<string, any>();
    for (const p of prev) {
      if (p?.id && (p.fullContentHtml || p.fullContentMarkdown)) {
        prevById.set(p.id, p);
      }
    }
    if (prevById.size === 0) return incoming;
    return incoming.map((it) => {
      if (!it?.id || it.fullContentHtml || it.fullContentMarkdown) return it;
      const existing = prevById.get(it.id);
      if (!existing) return it;
      return {
        ...it,
        fullContentHtml: existing.fullContentHtml,
        fullContentMarkdown: existing.fullContentMarkdown,
        isFullFetched: it.isFullFetched ?? existing.isFullFetched,
      };
    });
  }, []);

  // Lazy-load full HTML/Markdown body on article open so list endpoints stay lightweight (?summary=true).
  // Deliberately depends only on selection/body presence (NOT `items`) so marking an article read/starred
  // while the fetch is in flight never cancels the response and leaves the Reader stuck on the snippet.
  useEffect(() => {
    if (!selectedItemId || !hasActiveItem || activeHasBody) {
      if (selectedItemId && activeHasBody && bodyLoadErrorId === selectedItemId) {
        setBodyLoadErrorId(null);
      }
      return;
    }
    if (typeof navigator === "undefined" || !navigator.onLine) return;
    if (inFlightBodyIdsRef.current.has(selectedItemId)) return;

    const targetId = selectedItemId;
    let cancelled = false;
    inFlightBodyIdsRef.current.add(targetId);
    setLoadingBodyId(targetId);
    setBodyLoadErrorId((prev) => (prev === targetId ? null : prev));

    const fetchWithRetry = async () => {
      let lastErr: unknown = null;
      for (let attempt = 0; attempt < 3; attempt++) {
        try {
          const res = await fetch(`/api/items/${targetId}`, { cache: "no-store" });
          if (res.ok) {
            const data = await res.json();
            if (data?.item) return data.item;
          }
          lastErr = new Error(`HTTP ${res.status}`);
        } catch (err) {
          lastErr = err;
        }
        if (attempt < 2) {
          await new Promise((resolve) => setTimeout(resolve, 400));
        }
      }
      throw lastErr || new Error("Failed to load full article body");
    };

    fetchWithRetry()
      .then((full) => {
        if (cancelled) return;
        setItems((prev) =>
          prev.map((it) =>
            it.id === targetId
              ? {
                  ...it,
                  fullContentHtml: full.fullContentHtml ?? it.fullContentHtml,
                  fullContentMarkdown: full.fullContentMarkdown ?? it.fullContentMarkdown,
                  isFullFetched: full.isFullFetched ?? it.isFullFetched,
                  userNotes: full.userNotes ?? it.userNotes,
                  tags: full.tags ?? it.tags,
                }
              : it
          )
        );
        saveArticlesToOfflineCache([full]);
        setBodyLoadErrorId((prev) => (prev === targetId ? null : prev));
      })
      .catch(() => {
        if (!cancelled) {
          setBodyLoadErrorId(targetId);
        }
      })
      .finally(() => {
        inFlightBodyIdsRef.current.delete(targetId);
        setLoadingBodyId((prev) => (prev === targetId ? null : prev));
      });

    return () => {
      cancelled = true;
    };
  }, [selectedItemId, hasActiveItem, activeHasBody, bodyRetryNonce]);

  const totalUnread = useMemo(
    () => feeds.reduce((sum, f) => sum + (f.unreadCount || 0), 0),
    [feeds]
  );

  const viewTitle = useMemo(() => {
    if (selectedFeedId) return feeds.find((f) => f.id === selectedFeedId)?.title || "Feed";
    if (selectedCategory) return selectedCategory;
    if (selectedView === "reading_queue") return "Reading Queue";
    if (selectedView === "starred") return "Starred Articles";
    if (selectedView === "watch_later") return "Watch Later (Videos)";
    if (selectedView === "work") return "Work Items";
    if (selectedView === "unread") return "Triage";
    if (selectedView === "reading_list") return "Deep Research";
    return "All Articles";
  }, [selectedView, selectedFeedId, selectedCategory, feeds]);

  useEffect(() => {
    const handleOnline = async () => {
      setIsOffline(false);
      const flushed = await flushOfflineMutations();
      if (flushed > 0) {
        console.log(`[Offline Sync] Replayed ${flushed} offline mutations to server`);
      }
      refreshFeedsAndBoards();
      refreshItems();
    };
    const handleOffline = () => {
      setIsOffline(true);
    };

    if (typeof window !== "undefined") {
      setIsOffline(!navigator.onLine);
      window.addEventListener("online", handleOnline);
      window.addEventListener("offline", handleOffline);
    }

    return () => {
      if (typeof window !== "undefined") {
        window.removeEventListener("online", handleOnline);
        window.removeEventListener("offline", handleOffline);
      }
    };
  }, [refreshFeedsAndBoards, refreshItems]);

  const isCuratedView =
    selectedView === "reading_queue" ||
    selectedView === "starred" ||
    selectedView === "watch_later" ||
    selectedView === "reading_list" ||
    selectedView === "work";

  const clusters = useMemo(() => {
    if (a11ySettings?.disableGrouping || isCuratedView) {
      return items.map((item) => ({ primary: item, relatedStories: [] }));
    }
    return clusterRelatedArticles(items);
  }, [items, a11ySettings?.disableGrouping, isCuratedView]);

  const patchItem = async (idOrIds: string | string[], body: Record<string, any>) => {
    const rawIds = Array.isArray(idOrIds) ? idOrIds : [idOrIds];
    const ids = rawIds.filter((x): x is string => typeof x === "string" && x.trim().length > 0);
    if (ids.length === 0) return;

    if (typeof navigator !== "undefined" && !navigator.onLine) {
      for (const id of ids) {
        if (body.isRead !== undefined) queueOfflineMutation("toggle_read", id, body.isRead);
        if (body.isStarred !== undefined) queueOfflineMutation("toggle_star", id, body.isStarred);
        if (body.isWork !== undefined) queueOfflineMutation("toggle_work", id, body.isWork);
        if (body.userNotes !== undefined) queueOfflineMutation("update_notes", id, body.userNotes);
        if (body.tags !== undefined) queueOfflineMutation("update_tags", id, body.tags);
      }
      return;
    }

    try {
      const res = await fetch("/api/items", {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ids, ...body }),
      });
      if (!res.ok) throw new Error("HTTP error");
    } catch {
      for (const id of ids) {
        if (body.isRead !== undefined) queueOfflineMutation("toggle_read", id, body.isRead);
        if (body.isStarred !== undefined) queueOfflineMutation("toggle_star", id, body.isStarred);
        if (body.isWork !== undefined) queueOfflineMutation("toggle_work", id, body.isWork);
        if (body.userNotes !== undefined) queueOfflineMutation("update_notes", id, body.userNotes);
        if (body.tags !== undefined) queueOfflineMutation("update_tags", id, body.tags);
      }
    }
  };

  const flushDeferredUnsavedVideo = useCallback(
    (excludeId?: string) => {
      const pending = deferredUnsavedVideoRef.current;
      if (!pending || pending.id === excludeId) return;
      deferredUnsavedVideoRef.current = null;
      const idsToMark = Array.from(new Set([pending.id, ...pending.relatedIds]));
      patchItem(idsToMark, { isRead: true })
        .then(() => {
          const markSet = new Set(idsToMark);
          setItems((prev) => prev.map((it) => (markSet.has(it.id) ? { ...it, isRead: true } : it)));
          refreshFeedsAndBoards();
        })
        .catch((err) => {
          console.error("Failed to mark skipped video read", err);
        });
    },
    [refreshFeedsAndBoards]
  );

  const handleToggleRead = async (id: string, isRead: boolean, cascade: boolean = true) => {
    if (deferredUnsavedVideoRef.current?.id === id) {
      deferredUnsavedVideoRef.current = null;
    }
    try {
      let idsToUpdate = [id];

      // When marking as read, cascade to grouped stories in the same cluster.
      // When marking as unread (undo), strictly affect only the targeted article.
      if (isRead && cascade) {
        const cluster = clusters.find((c) => c.primary.id === id);
        if (cluster && cluster.relatedStories.length > 0) {
          const unreadRelatedIds = cluster.relatedStories.filter((r) => !r.isRead).map((r) => r.id);
          idsToUpdate = [id, ...unreadRelatedIds];
        }
      }

      await patchItem(idsToUpdate, { isRead });
      const updateSet = new Set(idsToUpdate);
      setItems((prev) => prev.map((it) => (updateSet.has(it.id) ? { ...it, isRead } : it)));
      if (isRead) {
        const savedIds = new Set([...savedStarredItems, ...savedResearchItems].map((it) => it.id));
        const savedUrls = new Set(
          [...savedStarredItems, ...savedResearchItems].map((it) => it.url).filter(Boolean)
        );
        const completedSaved = idsToUpdate.some((targetId) => {
          if (savedIds.has(targetId)) return true;
          const matched = items.find((it) => it.id === targetId);
          return Boolean(matched?.url && savedUrls.has(matched.url));
        });
        if (completedSaved) {
          markBacklogClearedToday();
        }
      }
      refreshFeedsAndBoards();
    } catch (err) {
      console.error("Failed to toggle read", err);
    }
  };

  const commitToggleStar = async (id: string, isStarred: boolean) => {
    if (isStarred && deferredUnsavedVideoRef.current?.id === id) {
      deferredUnsavedVideoRef.current = null;
    }
    try {
      const targetItem =
        items.find((i) => i.id === id) ||
        savedStarredItems.find((i) => i.id === id) ||
        savedResearchItems.find((i) => i.id === id);

      // Update local state immediately so rapid view switches or multi-unstar clicks never show stale state
      setItems((prev) =>
        prev.map((it) =>
          it.id === id || (targetItem?.url && it.url === targetItem.url) ? { ...it, isStarred } : it
        )
      );
      if (!isStarred) {
        const wasSaved =
          savedStarredItems.some(
            (it) => it.id === id || (targetItem?.url && it.url === targetItem.url)
          ) ||
          savedResearchItems.some(
            (it) => it.id === id || (targetItem?.url && it.url === targetItem.url)
          );
        if (wasSaved) {
          markBacklogClearedToday();
        }
        setSavedStarredItems((prev) =>
          prev.filter((it) => it.id !== id && (!targetItem?.url || it.url !== targetItem.url))
        );
      }

      // Always patch /api/items (which updates both feed_items and reading_list by ID, URL, and title)
      await patchItem(id, { isStarred });
      refreshBacklogSummary();
    } catch (err) {
      console.error("Failed to toggle star", err);
    }
  };

  const handleToggleStar = async (id: string, isStarred: boolean) => {
    if (!isStarred) {
      await commitToggleStar(id, false);
      return;
    }

    const targetItem = items.find((i) => i.id === id);
    const isVideo =
      targetItem?.mediaType === "video" ||
      Boolean(targetItem?.videoId) ||
      Boolean(targetItem?.url && /youtube\.com|youtu\.be/i.test(targetItem.url));

    const cap = a11ySettings.readLaterCap ?? 15;
    const status = evaluateWipCapacity(savedStarredItems.length, cap);

    if (!isVideo && status.isAtOrOverCap) {
      const oldest = selectTriageZeroPivotItem(savedStarredItems);
      setWipCapPrompt({
        queueType: "read_later",
        queueLabel: "Read Later",
        currentCount: savedStarredItems.length,
        cap,
        oldestItem: oldest,
        pendingTitle: targetItem?.title || "Selected Article",
        onSwapOldestAndSave: async () => {
          setWipCapPrompt(null);
          if (oldest) {
            await commitToggleStar(oldest.id, false);
          }
          await commitToggleStar(id, true);
        },
        onReadOldestNow: () => {
          setWipCapPrompt(null);
          if (oldest) {
            selectView("starred");
            setSelectedItemId(oldest.id);
          }
        },
        onSaveAnyway: async () => {
          setWipCapPrompt(null);
          await commitToggleStar(id, true);
        },
      });
      return;
    }

    await commitToggleStar(id, true);
  };

  const commitSaveToResearch = async (payload: {
    url: string;
    title: string;
    sourceFeedItemId?: string;
    sourceContext?: string;
    fullContentHtml?: string;
    fullContentMarkdown?: string;
    isWork?: boolean;
  }): Promise<boolean> => {
    try {
      const res = await fetch("/api/reading-list", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const data = await res.json();
      if (data.success) {
        refreshBacklogSummary();
        if (selectedView === "reading_list") {
          refreshItems();
        }
        return true;
      }
      return false;
    } catch (err) {
      console.error("Save to Research Inbox failed", err);
      return false;
    }
  };

  const handleSaveToResearchWithCap = async (payload: {
    url: string;
    title: string;
    sourceFeedItemId?: string;
    sourceContext?: string;
    fullContentHtml?: string;
    fullContentMarkdown?: string;
    isWork?: boolean;
  }): Promise<boolean> => {
    const cap = a11ySettings.researchCap ?? 10;
    const status = evaluateWipCapacity(savedResearchItems.length, cap);
    const alreadyExists = savedResearchItems.some((r) => r.url === payload.url);

    if (!alreadyExists && status.isAtOrOverCap) {
      const oldest = selectTriageZeroPivotItem(savedResearchItems);
      return new Promise<boolean>((resolve) => {
        setWipCapPrompt({
          queueType: "research_inbox",
          queueLabel: "Research Inbox",
          currentCount: savedResearchItems.length,
          cap,
          oldestItem: oldest,
          pendingTitle: payload.title || payload.url,
          onSwapOldestAndSave: async () => {
            setWipCapPrompt(null);
            if (oldest) {
              await fetch(`/api/reading-list?id=${oldest.id}`, { method: "DELETE" });
            }
            const ok = await commitSaveToResearch(payload);
            resolve(ok);
          },
          onReadOldestNow: () => {
            setWipCapPrompt(null);
            if (oldest) {
              selectView("reading_list");
              setSelectedItemId(oldest.id);
            }
            resolve(false);
          },
          onSaveAnyway: async () => {
            setWipCapPrompt(null);
            const ok = await commitSaveToResearch(payload);
            resolve(ok);
          },
        });
      });
    }

    return commitSaveToResearch(payload);
  };

  const handleSelectBacklogCandidate = (candidate: BacklogCandidate) => {
    setSelectedView("reading_queue");
    setSelectedFeedId(null);
    setSelectedCategory(null);
    setSelectedItemId(candidate.id);
  };

  const handleStartVideoDetour = (
    candidate: BacklogCandidate,
    videoItem: { id: string; title: string }
  ) => {
    if (deferredUnsavedVideoRef.current?.id === videoItem.id) {
      deferredUnsavedVideoRef.current = null;
    }
    setPendingVideoDetour({
      videoItemId: videoItem.id,
      videoTitle: videoItem.title,
      articleCandidate: candidate,
      returnView: selectedView,
      returnFeedId: selectedFeedId,
      returnCategory: selectedCategory,
    });
    handleSelectBacklogCandidate(candidate);
  };

  const handleCompleteVideoDetour = async (mode: "archive" | "keep") => {
    const detour = pendingVideoDetour;
    if (!detour) return;

    markBacklogClearedToday();
    setPendingVideoDetour(null);

    if (mode === "archive") {
      if (detour.articleCandidate.sourceQueue === "research_inbox") {
        await handleDropBacklogCandidate(detour.articleCandidate);
      } else {
        if (!detour.articleCandidate.isRead) {
          await handleToggleRead(detour.articleCandidate.id, true, false);
        }
        await commitToggleStar(detour.articleCandidate.id, false);
      }
    } else if (!detour.articleCandidate.isRead) {
      await handleToggleRead(detour.articleCandidate.id, true, false);
    }

    setAutoPlayVideoId(detour.videoItemId);
    setSelectedView(detour.returnView);
    setSelectedFeedId(detour.returnFeedId);
    setSelectedCategory(detour.returnCategory);
    setSelectedItemId(detour.videoItemId);
  };

  const handleDropBacklogCandidate = async (candidate: BacklogCandidate) => {
    const candidateUrl = candidate.url;
    markBacklogClearedToday();

    if (candidate.sourceQueue === "research_inbox") {
      const removedResearch = savedResearchItems.find((it) => it.id === candidate.id);
      setSavedResearchItems((prev) =>
        prev.filter((it) => it.id !== candidate.id && (!candidateUrl || it.url !== candidateUrl))
      );
      setSavedStarredItems((prev) =>
        prev.filter((it) => it.id !== candidate.id && (!candidateUrl || it.url !== candidateUrl))
      );
      setItems((prev) =>
        prev.filter((it) => it.id !== candidate.id && (!candidateUrl || it.url !== candidateUrl))
      );

      // Commit immediately so navigating away or re-rendering within 5s never drops the mutation
      try {
        await Promise.all([
          fetch(`/api/reading-list?id=${candidate.id}`, { method: "DELETE" }),
          patchItem(candidate.id, { isStarred: false }),
        ]);
        refreshBacklogSummary();
      } catch (err) {
        console.error("Failed to drop research candidate", err);
      }

      setUndoAction({
        id: candidate.id,
        message: `Dropped "${candidate.title.slice(0, 28)}..." from Research`,
        onUndo: async () => {
          if (removedResearch) {
            await commitSaveToResearch({
              url: removedResearch.url,
              title: removedResearch.title,
              sourceContext: removedResearch.author || undefined,
              fullContentHtml: removedResearch.fullContentHtml || undefined,
              fullContentMarkdown: removedResearch.fullContentMarkdown || undefined,
              isWork: Boolean(removedResearch.isWork),
            });
          }
          refreshBacklogSummary();
        },
        onCommit: () => {},
      });
    } else {
      setSavedStarredItems((prev) =>
        prev.filter((it) => it.id !== candidate.id && (!candidateUrl || it.url !== candidateUrl))
      );
      setSavedResearchItems((prev) =>
        prev.filter((it) => it.id !== candidate.id && (!candidateUrl || it.url !== candidateUrl))
      );

      // Commit immediately against the backend
      await commitToggleStar(candidate.id, false);

      setUndoAction({
        id: candidate.id,
        message: `Unstarred "${candidate.title.slice(0, 28)}..."`,
        onUndo: async () => {
          await commitToggleStar(candidate.id, true);
        },
        onCommit: () => {},
      });
    }
  };

  const handleDeclareBankruptcy = async (staleItems: any[]) => {
    if (!staleItems || staleItems.length === 0) return;
    markBacklogClearedToday();
    const staleIds = staleItems.map((it) => it.id);
    const staleSet = new Set(staleIds);
    const previousItems = [...items];

    const researchItemsToRestore = staleItems.filter(
      (it) =>
        selectedView === "reading_list" ||
        it.sourceQueue === "research_inbox" ||
        (!it.feedId && !it.isStarred)
    );
    const researchIds = researchItemsToRestore.map((it) => it.id);
    const starredIds = staleItems.filter((it) => !researchIds.includes(it.id)).map((it) => it.id);

    setItems((prev) => prev.filter((it) => !staleSet.has(it.id)));
    setSavedResearchItems((prev) => prev.filter((it) => !staleSet.has(it.id)));
    setSavedStarredItems((prev) => prev.filter((it) => !staleSet.has(it.id)));
    if (selectedItemId && staleSet.has(selectedItemId)) {
      setSelectedItemId(null);
    }

    try {
      await Promise.all([
        ...researchIds.map((id) => fetch(`/api/reading-list?id=${id}`, { method: "DELETE" })),
        ...(starredIds.length > 0 ? [patchItem(starredIds, { isStarred: false })] : []),
      ]);
      refreshBacklogSummary();
    } catch (err) {
      console.error("Failed to execute bankruptcy sweep", err);
    }

    setUndoAction({
      id: `bankruptcy-queue-${Date.now()}`,
      message: `Cleared ${staleIds.length} stale item${staleIds.length === 1 ? "" : "s"} from queue`,
      onUndo: async () => {
        setItems(previousItems);
        try {
          await Promise.all([
            ...researchItemsToRestore.map((it) =>
              commitSaveToResearch({
                url: it.url,
                title: it.title,
                sourceContext: it.author || undefined,
                fullContentHtml: it.fullContentHtml || undefined,
                fullContentMarkdown: it.fullContentMarkdown || undefined,
                isWork: it.isWork,
              })
            ),
            ...(starredIds.length > 0 ? [patchItem(starredIds, { isStarred: true })] : []),
          ]);
          refreshBacklogSummary();
        } catch (err) {
          console.error("Failed to undo bankruptcy sweep", err);
        }
      },
      onCommit: () => {},
    });
  };

  const handleToggleWork = async (id: string, isWork: boolean) => {
    try {
      const targetItem = items.find((i) => i.id === id);
      const isFromReadingList =
        selectedView === "reading_list" || (targetItem && !targetItem.feedId);

      if (isFromReadingList) {
        await fetch("/api/reading-list", {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id, isWork }),
        });
      } else {
        await patchItem(id, { isWork });
      }
      setItems((prev) =>
        prev.map((it) =>
          it.id === id
            ? { ...it, isWork, workDispatchedAt: isWork ? it.workDispatchedAt : null }
            : it
        )
      );
    } catch (err) {
      console.error("Failed to toggle work flag", err);
    }
  };

  const handleVideoPlay = useCallback(
    (videoItemId: string) => {
      if (deferredUnsavedVideoRef.current?.id === videoItemId) {
        deferredUnsavedVideoRef.current = null;
      }
      const target = items.find((it) => it.id === videoItemId);
      if (target && !target.isRead) {
        handleToggleRead(videoItemId, true, false);
      }
    },
    [items]
  );

  // Opening an article marks it read, cascading to related stories if it is a cluster primary.
  // Watch Later / starred videos wait until Play; unsaved nudged videos mark read when skipped/left.
  const handleSelectItem = (item: any, relatedStories?: any[]) => {
    flushDeferredUnsavedVideo(item.id);
    setSelectedItemId(item.id);
    const policy = getVideoSelectionReadPolicy({
      item,
      selectedView,
      enableVideoBacklogNudge: a11ySettings.enableVideoBacklogNudge ?? true,
      clearedBacklogToday: backlogClearedToday,
      snoozedThisSession: videoNudgeSnoozed,
      backlogCandidates,
    });
    if (selectedView !== "reading_list") {
      const related =
        relatedStories || clusters.find((c) => c.primary.id === item.id)?.relatedStories || [];
      const unreadRelatedIds = related.filter((r: any) => !r.isRead).map((r: any) => r.id);

      if (!item.isRead || unreadRelatedIds.length > 0) {
        if (policy === "defer_until_leave") {
          deferredUnsavedVideoRef.current = { id: item.id, relatedIds: unreadRelatedIds };
        } else if (policy === "immediate") {
          const idsToMark = Array.from(new Set([item.id, ...unreadRelatedIds]));
          patchItem(idsToMark, { isRead: true })
            .then(() => {
              const markSet = new Set(idsToMark);
              setItems((prev) =>
                prev.map((it) => (markSet.has(it.id) ? { ...it, isRead: true } : it))
              );
              refreshFeedsAndBoards();
            })
            .catch((err) => {
              console.error("Failed to cascade mark read", err);
            });
        }
      }
    }
  };

  const handleDeleteItem = async (id: string) => {
    const removedItem = items.find((it) => it.id === id);
    if (!removedItem) return;
    if (
      selectedView === "reading_list" ||
      (selectedView === "reading_queue" && removedItem.sourceQueue === "research_inbox")
    ) {
      // Optimistically hide from UI and commit immediately so navigation never drops the delete
      markBacklogClearedToday();
      setItems((prev) => prev.filter((it) => it.id !== id));
      setSavedResearchItems((prev) => prev.filter((it) => it.id !== id));
      if (selectedItemId === id) setSelectedItemId(null);

      try {
        await fetch(`/api/reading-list?id=${id}`, { method: "DELETE" });
        refreshBacklogSummary();
      } catch (err) {
        console.error("Failed to commit deletion", err);
      }

      // Offer 5-second undo toast
      setUndoAction({
        id,
        message: `Deleted "${removedItem.title.slice(0, 28)}..."`,
        onUndo: async () => {
          setItems((prev) => [removedItem, ...prev]);
          await commitSaveToResearch({
            url: removedItem.url,
            title: removedItem.title,
            sourceContext: removedItem.author || undefined,
            fullContentHtml: removedItem.fullContentHtml || undefined,
            fullContentMarkdown: removedItem.fullContentMarkdown || undefined,
            isWork: removedItem.isWork,
          });
          refreshBacklogSummary();
        },
        onCommit: () => {},
      });
    }
  };

  const handleDeleteFeed = (feedId: string) => {
    const feedToDelete = feeds.find((f) => f.id === feedId);
    const feedTitle = feedToDelete?.title || "feed";
    const originalFeeds = [...feeds];
    setFeeds((prev) => prev.filter((f) => f.id !== feedId));
    if (selectedFeedId === feedId) {
      setSelectedFeedId(null);
      setSelectedItemId(null);
    }

    setUndoAction({
      id: feedId,
      message: `Deleted feed "${feedTitle.slice(0, 24)}"`,
      onUndo: () => {
        setFeeds(originalFeeds);
      },
      onCommit: async () => {
        try {
          await fetch(`/api/feeds/${feedId}`, { method: "DELETE" });
          refreshFeedsAndBoards();
          refreshItems();
        } catch (err) {
          console.error("Failed to delete feed", err);
        }
      },
    });
  };

  const currentNavItems = displayedItems.length > 0 ? displayedItems : items;
  const activeNavIndex = currentNavItems.findIndex((it) => it.id === selectedItemId);

  const goToNavIndex = (index: number) => {
    if (index >= 0 && index < currentNavItems.length) handleSelectItem(currentNavItems[index]);
  };
  const handleNext = () => {
    if (activeNavIndex >= 0 && activeNavIndex < currentNavItems.length - 1) {
      goToNavIndex(activeNavIndex + 1);
    } else if (activeIndex >= 0 && activeIndex < items.length - 1) {
      handleSelectItem(items[activeIndex + 1]);
    }
  };
  const handlePrev = () => {
    if (activeNavIndex > 0) {
      goToNavIndex(activeNavIndex - 1);
    } else if (activeIndex > 0) {
      handleSelectItem(items[activeIndex - 1]);
    }
  };

  const handleMarkAllRead = async () => {
    const scope = selectedFeedId
      ? `"${viewTitle}"`
      : selectedCategory
        ? `the "${selectedCategory}" category`
        : "everything";
    if (!window.confirm(`Mark all articles in ${scope} as read?`)) return;
    try {
      await fetch("/api/items/mark-all-read", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ feedId: selectedFeedId, category: selectedCategory }),
      });
      setSelectedItemId(null);
      await Promise.all([refreshItems(), refreshFeedsAndBoards()]);
    } catch (err) {
      console.error("Mark all read failed", err);
    }
  };

  const selectView = (view: View, id?: string | null, category?: string | null) => {
    flushDeferredUnsavedVideo();
    setSelectedView(view);
    setSelectedFeedId(id || null);
    setSelectedCategory(category || null);
    setSelectedItemId(null);
    setSearchQuery("");
    setLimit(PAGE_SIZE);
    setMobileSidebarOpen(false);
  };

  // Keyboard navigation (desktop) - strictly obeys active list filters (displayedItems)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCommandPaletteOpen((prev) => !prev);
        return;
      }
      if (["INPUT", "TEXTAREA"].includes((e.target as HTMLElement).tagName)) return;
      if (e.key === "j" || e.key === "ArrowDown") {
        e.preventDefault();
        if (activeNavIndex === -1 && currentNavItems.length > 0) {
          handleSelectItem(currentNavItems[0]);
        } else if (activeNavIndex < currentNavItems.length - 1) {
          goToNavIndex(activeNavIndex + 1);
        }
      } else if (e.key === "k" || e.key === "ArrowUp") {
        e.preventDefault();
        if (activeNavIndex > 0) {
          goToNavIndex(activeNavIndex - 1);
        }
      } else if (e.key === "m" && activeItem) {
        e.preventDefault();
        handleToggleRead(activeItem.id, !activeItem.isRead);
      } else if (e.key === "s" && activeItem) {
        e.preventDefault();
        handleToggleStar(activeItem.id, !activeItem.isStarred);
      } else if (e.key === "Escape") {
        setSelectedItemId(null);
      } else if (e.key === "A" && e.shiftKey) {
        e.preventDefault();
        handleMarkAllRead();
      } else if (e.key === "[") {
        e.preventDefault();
        setSidebarCollapsed((prev) => {
          const next = !prev;
          localStorage.setItem("synapse_sidebar_collapsed", String(next));
          return next;
        });
      } else if (e.key === "]") {
        e.preventDefault();
        if (selectedItemId) {
          setItemListCollapsed((prev) => !prev);
        }
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentNavItems, selectedItemId, activeItem, activeNavIndex]);

  const readingOnMobile =
    !!selectedItemId &&
    selectedView !== "stats" &&
    selectedView !== "feed_manager" &&
    selectedView !== "settings";

  const tabs: {
    key: string;
    label: string;
    icon: React.ReactNode;
    active: boolean;
    onClick: () => void;
    badge?: number;
  }[] = [
    {
      key: "unread",
      label: "Triage",
      icon: <Inbox className="w-5 h-5" />,
      active: selectedView === "unread" && !selectedFeedId && !selectedCategory,
      onClick: () => selectView("unread"),
      badge: totalUnread,
    },
    {
      key: "all",
      label: "All",
      icon: <Layers className="w-5 h-5" />,
      active: selectedView === "all" && !selectedFeedId && !selectedCategory,
      onClick: () => selectView("all"),
    },
    {
      key: "starred",
      label: "Queue",
      icon: <Star className="w-5 h-5" />,
      active:
        selectedView === "reading_queue" ||
        selectedView === "starred" ||
        selectedView === "reading_list",
      onClick: () => selectView("reading_queue"),
      badge: savedStarredItems.length + savedResearchItems.length,
    },
    {
      key: "work",
      label: "Work",
      icon: <Briefcase className="w-5 h-5" />,
      active: selectedView === "work",
      onClick: () => selectView("work"),
    },
    {
      key: "feeds",
      label: "Feeds",
      icon: <Rss className="w-5 h-5" />,
      active: mobileSidebarOpen,
      onClick: () => setMobileSidebarOpen(true),
    },
  ];

  return (
    <div className="flex flex-col w-full h-full overflow-hidden bg-[var(--background)] text-[var(--foreground)] transition-colors">
      {isOffline && (
        <div className="bg-amber-500/15 dark:bg-amber-500/20 border-b border-amber-500/30 px-4 py-1.5 text-xs text-amber-800 dark:text-amber-200 flex items-center justify-between z-30 shrink-0 animate-in fade-in">
          <div className="flex items-center gap-2 font-medium">
            <WifiOff className="w-3.5 h-3.5 text-amber-600 dark:text-amber-400 shrink-0" />
            <span>
              Offline Mode — Browsing local cached articles. Read and star actions will sync when
              back online.
            </span>
          </div>
        </div>
      )}
      <main className="flex flex-1 min-h-0 w-full overflow-hidden relative">
        {mobileSidebarOpen && (
          <div
            onClick={() => setMobileSidebarOpen(false)}
            className="fixed inset-0 z-40 bg-black/60 backdrop-blur-sm xl:hidden animate-in fade-in"
          />
        )}

        <div
          className={`fixed inset-y-0 left-0 z-50 transform xl:relative xl:translate-x-0 transition-transform duration-200 ease-in-out flex-shrink-0 ${
            sidebarCollapsed ? "xl:hidden" : ""
          } ${
            mobileSidebarOpen
              ? "translate-x-0 pointer-events-auto visible"
              : "-translate-x-full pointer-events-none invisible xl:visible xl:pointer-events-auto xl:translate-x-0"
          }`}
        >
          <FeedSidebar
            width={sidebarWidth}
            feeds={feeds}
            boards={boards}
            totalUnread={totalUnread}
            readLaterCount={savedStarredItems.length}
            readLaterCap={a11ySettings.readLaterCap ?? 15}
            watchLaterCount={savedWatchLaterCount}
            researchCount={savedResearchItems.length}
            researchCap={a11ySettings.researchCap ?? 10}
            selectedCategory={selectedCategory}
            selectedFeedId={selectedFeedId}
            selectedView={selectedView}
            onSelectView={(view, id) => selectView(view as View, id)}
            onSelectCategory={(cat) => selectView("all", null, cat)}
            onRefreshFeeds={() => {
              refreshFeedsAndBoards();
              refreshItems();
              refreshBacklogSummary();
            }}
            onCloseMobile={() => setMobileSidebarOpen(false)}
            onOpenGuide={() => setGuideModalOpen(true)}
            onOpenFeedback={() => setFeedbackModalOpen(true)}
            onOpenCommandPalette={() => setCommandPaletteOpen(true)}
          />
        </div>

        {/* Draggable Splitter: Sidebar / ItemList (Wide Touch & Mouse Hit Area) */}
        {!sidebarCollapsed && (
          <div
            onPointerDown={startResizeSidebar}
            className="hidden xl:flex w-3 -mx-1 items-center justify-center cursor-col-resize shrink-0 z-20 select-none touch-none group"
            title="Drag to resize sidebar"
          >
            <div className="w-0.5 h-full group-hover:w-1 group-hover:bg-blue-500/60 group-active:bg-blue-600 transition-all rounded-full" />
          </div>
        )}

        {selectedView === "stats" ? (
          <div className="flex-1 flex flex-col h-full overflow-hidden">
            <div className="xl:hidden h-14 border-b border-slate-200 dark:border-slate-800 px-4 flex items-center bg-white dark:bg-slate-950">
              <button
                onClick={() => setMobileSidebarOpen(true)}
                className="min-w-[44px] min-h-[44px] flex items-center justify-center text-slate-600 dark:text-slate-400 rounded-md"
              >
                <Menu className="w-5 h-5" />
              </button>
              <span className="font-bold text-sm ml-2">Stats &amp; Analytics</span>
            </div>
            <StatsView
              onNavigateView={(view, tab) => {
                setSelectedView(view);
                if (view === "feed_manager" && tab) {
                  setFeedManagerTab(tab as any);
                }
                setSelectedItemId(null);
              }}
            />
          </div>
        ) : selectedView === "feed_manager" ? (
          <div className="flex-1 flex flex-col h-full overflow-hidden">
            <div className="xl:hidden h-14 border-b border-slate-200 dark:border-slate-800 px-4 flex items-center bg-white dark:bg-slate-950">
              <button
                onClick={() => setMobileSidebarOpen(true)}
                className="min-w-[44px] min-h-[44px] flex items-center justify-center text-slate-600 dark:text-slate-400 rounded-md"
              >
                <Menu className="w-5 h-5" />
              </button>
              <span className="font-bold text-sm ml-2">Manage Feeds</span>
            </div>
            <FeedManagerView
              initialTab={feedManagerTab}
              onFeedListChanged={() => {
                refreshFeedsAndBoards();
                refreshItems();
              }}
              onSelectFeed={(feedId) => {
                setSelectedView("all");
                setSelectedFeedId(feedId);
                setSelectedCategory(null);
                setSearchQuery("");
              }}
            />
          </div>
        ) : selectedView === "settings" ? (
          <div className="flex-1 flex flex-col h-full overflow-hidden">
            <div className="xl:hidden h-14 border-b border-slate-200 dark:border-slate-800 px-4 flex items-center bg-white dark:bg-slate-950">
              <button
                onClick={() => setMobileSidebarOpen(true)}
                className="min-w-[44px] min-h-[44px] flex items-center justify-center text-slate-600 dark:text-slate-400 rounded-md"
              >
                <Menu className="w-5 h-5" />
              </button>
              <span className="font-bold text-sm ml-2">Settings</span>
            </div>
            <SettingsView
              settings={a11ySettings}
              onSettingsChange={setA11ySettings}
              onOpenGuide={() => setGuideModalOpen(true)}
              onOpenOnboardingPreview={handleOpenOnboardingPreview}
            />
          </div>
        ) : (
          <div className="flex-1 flex h-full overflow-hidden relative">
            <div
              className={`w-full md:w-auto h-full ${selectedItemId ? (itemListCollapsed ? "hidden" : "hidden md:block") : "block"}`}
            >
              <ItemList
                width={itemListWidth}
                items={items}
                title={viewTitle}
                selectedView={selectedView}
                unreadCount={items.filter((i) => !i.isRead).length}
                selectedItemId={selectedItemId}
                searchQuery={searchQuery}
                loading={itemsLoading}
                hasMore={selectedView !== "reading_list" && items.length >= limit}
                onSearchChange={setSearchQuery}
                onSelectItem={handleSelectItem}
                onToggleRead={handleToggleRead}
                onToggleStar={handleToggleStar}
                onSelectView={(v) => {
                  setSelectedView(v);
                  setSelectedFeedId(null);
                  setSelectedCategory(null);
                }}
                onOpenSidebar={() => setMobileSidebarOpen(true)}
                onMarkAllRead={handleMarkAllRead}
                onRefresh={() => {
                  refreshItems();
                  refreshFeedsAndBoards();
                  refreshBacklogSummary();
                }}
                onLoadMore={() => setLimit((l) => l + PAGE_SIZE)}
                onOpenFeedback={() => setFeedbackModalOpen(true)}
                onDeleteFeed={selectedFeedId ? () => handleDeleteFeed(selectedFeedId) : undefined}
                onDisplayedItemsChange={setDisplayedItems}
                a11ySettings={a11ySettings}
                onToggleCollapseSidebar={() => {
                  setSidebarCollapsed((prev) => {
                    const next = !prev;
                    localStorage.setItem("synapse_sidebar_collapsed", String(next));
                    return next;
                  });
                }}
                isSidebarCollapsed={sidebarCollapsed}
                workDigestName={userProfile?.workDigestName || "Work"}
                backlogCandidates={backlogCandidates}
                onSelectBacklogCandidate={handleSelectBacklogCandidate}
                onDropBacklogCandidate={handleDropBacklogCandidate}
                onDeclareBankruptcy={handleDeclareBankruptcy}
              />
            </div>

            {/* Draggable Splitter: ItemList / ReaderView (Wide Touch & Mouse Hit Area) */}
            {!itemListCollapsed && (
              <div
                onPointerDown={startResizeItemList}
                className="hidden md:flex w-3 -mx-1 items-center justify-center cursor-col-resize shrink-0 z-20 select-none touch-none group"
                title="Drag to resize article list"
              >
                <div className="w-0.5 h-full group-hover:w-1 group-hover:bg-blue-500/60 group-active:bg-blue-600 transition-all rounded-full" />
              </div>
            )}

            <div
              className={`flex-1 h-full min-w-0 ${selectedItemId ? "block" : "hidden md:block"}`}
            >
              <ReaderView
                item={activeItem}
                onToggleRead={handleToggleRead}
                onToggleStar={handleToggleStar}
                onToggleWork={handleToggleWork}
                onSaveToResearch={handleSaveToResearchWithCap}
                onBack={() => {
                  flushDeferredUnsavedVideo();
                  setSelectedItemId(null);
                }}
                onPrev={activeNavIndex > 0 || activeIndex > 0 ? handlePrev : undefined}
                onNext={
                  (activeNavIndex >= 0 && activeNavIndex < currentNavItems.length - 1) ||
                  (activeIndex >= 0 && activeIndex < items.length - 1)
                    ? handleNext
                    : undefined
                }
                onOpenFeedback={() => setFeedbackModalOpen(true)}
                a11ySettings={a11ySettings}
                onOpenA11y={() => setA11yModalOpen(true)}
                onDelete={
                  (selectedView === "reading_list" ||
                    (selectedView === "reading_queue" &&
                      (activeItem as any)?.sourceQueue === "research_inbox")) &&
                  activeItem
                    ? () => handleDeleteItem(activeItem.id)
                    : undefined
                }
                onSelectFeed={(feedId) => selectView("all", feedId)}
                onSelectCategory={(cat) => selectView("all", null, cat)}
                onItemUpdated={(updated) => {
                  setItems((prev) =>
                    prev.map((it) => (it.id === updated.id ? { ...it, ...updated } : it))
                  );
                }}
                bodyLoading={loadingBodyId === activeItem?.id}
                bodyLoadError={bodyLoadErrorId === activeItem?.id}
                onRetryLoadBody={() => {
                  if (activeItem?.id) {
                    inFlightBodyIdsRef.current.delete(activeItem.id);
                    setBodyLoadErrorId(null);
                    setBodyRetryNonce((n) => n + 1);
                  }
                }}
                onToggleFocusReader={() => setItemListCollapsed((prev) => !prev)}
                isFocusReader={itemListCollapsed}
                workDigestName={userProfile?.workDigestName || "Work"}
                backlogCandidates={backlogCandidates}
                onSelectBacklogCandidate={handleSelectBacklogCandidate}
                onDropBacklogCandidate={handleDropBacklogCandidate}
                videoNudgeClearedToday={backlogClearedToday}
                videoNudgeSnoozed={videoNudgeSnoozed}
                onSnoozeVideoNudge={handleSnoozeVideoNudge}
                onStartVideoDetour={handleStartVideoDetour}
                pendingVideoDetour={
                  pendingVideoDetour && activeItem?.id === pendingVideoDetour.articleCandidate.id
                    ? {
                        videoTitle: pendingVideoDetour.videoTitle,
                        sourceQueue: pendingVideoDetour.articleCandidate.sourceQueue,
                      }
                    : null
                }
                onCompleteVideoDetour={handleCompleteVideoDetour}
                onDismissVideoDetour={() => setPendingVideoDetour(null)}
                onVideoPlay={handleVideoPlay}
                autoPlayVideoId={autoPlayVideoId}
                onAutoPlayConsumed={() => setAutoPlayVideoId(null)}
              />
            </div>
          </div>
        )}
      </main>

      {/* Mobile bottom navigation: hidden while reading an article */}
      {!readingOnMobile && (
        <nav
          className="md:hidden shrink-0 grid grid-cols-5 border-t border-slate-200 dark:border-slate-800/80 bg-[var(--surface)]/95 backdrop-blur-md"
          style={{ paddingBottom: "env(safe-area-inset-bottom)" }}
        >
          {tabs.map((t) => (
            <button
              key={t.key}
              onClick={t.onClick}
              className={`relative min-h-[56px] flex flex-col items-center justify-center gap-0.5 text-[11px] font-semibold active:scale-95 transition-all ${
                t.active ? "text-blue-600 dark:text-blue-400" : "text-slate-500 dark:text-slate-400"
              }`}
              aria-label={t.label}
            >
              {t.icon}
              <span>{t.label}</span>
              {t.badge ? (
                <span className="absolute top-1.5 left-1/2 ml-2 text-[9px] leading-none px-1.5 py-0.5 rounded-full bg-blue-600 text-white font-mono">
                  {t.badge > 999 ? "999+" : t.badge}
                </span>
              ) : null}
            </button>
          ))}
        </nav>
      )}

      {/* Command Palette (Cmd+K / Ctrl+K) */}
      <CommandPaletteModal
        isOpen={commandPaletteOpen}
        onClose={() => setCommandPaletteOpen(false)}
        feeds={feeds}
        activeItem={activeItem}
        onSelectView={(view, id, cat) => selectView(view as View, id, cat)}
        onToggleRead={
          activeItem ? () => handleToggleRead(activeItem.id, !activeItem.isRead) : undefined
        }
        onToggleStar={
          activeItem ? () => handleToggleStar(activeItem.id, !activeItem.isStarred) : undefined
        }
        onToggleWork={
          activeItem ? () => handleToggleWork(activeItem.id, !activeItem.isWork) : undefined
        }
        onOpenA11y={() => setA11yModalOpen(true)}
        onOpenFeedback={() => setFeedbackModalOpen(true)}
        onOpenOnboardingPreview={handleOpenOnboardingPreview}
        workDigestName={userProfile?.workDigestName || "Work"}
      />

      {/* Persistent Feedback / Friction / Idea Modal */}
      <FeedbackModal
        isOpen={feedbackModalOpen}
        onClose={() => setFeedbackModalOpen(false)}
        articleTitle={activeItem?.title}
        articleId={activeItem?.id}
        currentView={
          a11yModalOpen
            ? "Settings / Accessibility"
            : guideModalOpen
              ? "System Guide"
              : selectedView === "stats"
                ? "Stats & Analytics"
                : selectedView === "feed_manager"
                  ? "Manage Feeds"
                  : selectedFeedId
                    ? `Feed: ${feeds.find((f) => f.id === selectedFeedId)?.title || selectedFeedId}`
                    : selectedCategory
                      ? `Category: ${selectedCategory}`
                      : selectedView === "reading_queue"
                        ? "Reading Queue"
                        : selectedView === "reading_list"
                          ? "Deep Research"
                          : selectedView === "starred"
                            ? "Starred Articles"
                            : selectedView === "watch_later"
                              ? "Watch Later (Videos)"
                              : selectedView === "work"
                                ? "Work Items"
                                : selectedView === "unread"
                                  ? "Unread"
                                  : "All Articles"
        }
      />

      {/* Reading & Accessibility Settings Modal */}
      <AccessibilityModal
        isOpen={a11yModalOpen}
        onClose={() => setA11yModalOpen(false)}
        settings={a11ySettings}
        onSettingsChange={setA11ySettings}
      />

      {/* Synapse Workflow & System Guide Modal */}
      <GuideModal isOpen={guideModalOpen} onClose={() => setGuideModalOpen(false)} />

      {/* First-Run Onboarding Modal */}
      <OnboardingModal
        isOpen={onboardingModalOpen}
        isDryRun={onboardingIsDryRun}
        onClose={() => {
          setOnboardingModalOpen(false);
          setOnboardingIsDryRun(false);
          if (typeof window !== "undefined") {
            const url = new URL(window.location.href);
            let cleaned = false;
            for (const key of ["onboarding", "welcome", "preview", "dryRun", "welcome_preview"]) {
              if (url.searchParams.has(key)) {
                url.searchParams.delete(key);
                cleaned = true;
              }
            }
            if (cleaned) {
              const cleanSearch = url.searchParams.toString();
              const newUrl = url.pathname + (cleanSearch ? `?${cleanSearch}` : "") + url.hash;
              window.history.replaceState({}, "", newUrl);
            }
          }
        }}
        onCompleted={refreshFeedsAndBoards}
      />

      {/* WIP Cap ("One-In, One-Out") Gate Modal */}
      <WipCapModal promptState={wipCapPrompt} onClose={() => setWipCapPrompt(null)} />

      {/* 5-Second Undo Toast */}
      <UndoToast action={undoAction} onClear={() => setUndoAction(null)} />
    </div>
  );
}
