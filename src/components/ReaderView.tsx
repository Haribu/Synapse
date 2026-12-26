"use client";

import React, { useState, useEffect, useRef, useMemo } from "react";
import {
  FileText,
  ExternalLink,
  CheckCircle,
  RefreshCw,
  Sparkles,
  Zap,
  Trash2,
  AlertTriangle,
  Check,
  Play,
  BookOpen,
  Clock,
  X,
} from "lucide-react";
import { cleanArticleTitle } from "@/lib/utils/decode";
import { cleanArticleHtml } from "@/lib/utils/clean-article";
import { marked } from "marked";
import { AccessibilitySettings } from "@/lib/utils/accessibility";
import {
  BacklogCandidate,
  isVideoCandidate,
  selectShortBacklogArticleForVideoNudge,
  shouldShowVideoBacklogNudge,
} from "@/lib/utils/backlog-nudges";
import { isSponsoredContent } from "@/lib/utils/sponsored";
import { useDwellTracker } from "@/hooks/useDwellTracker";

import { ReaderTopBar } from "./reader/ReaderTopBar";
import { ReaderNotesDrawer } from "./reader/ReaderNotesDrawer";
import { ReaderPostReadCard } from "./reader/ReaderPostReadCard";
import { ReaderLinkMenu, LinkMenuState } from "./reader/ReaderLinkMenu";
import { ReaderLightbox, LightboxImage } from "./reader/ReaderLightbox";
import { ReaderMobileThumbBar } from "./reader/ReaderMobileThumbBar";
import { queueOfflineMutation } from "@/lib/services/offline-cache";

export interface ReaderItem {
  id: string;
  title: string;
  url: string;
  author?: string;
  snippet?: string;
  fullContentHtml?: string;
  fullContentMarkdown?: string;
  isFullFetched?: boolean;
  publishedAt?: string;
  feedId?: string;
  feedTitle?: string;
  feedCategory?: string;
  feedEditorialType?: string;
  mediaType?: "article" | "video" | "podcast";
  videoId?: string;
  isRead?: boolean;
  isStarred?: boolean;
  isWork?: boolean;
  userNotes?: string;
  tags?: string;
}

export interface ReaderViewProps {
  item: ReaderItem | null;
  onToggleRead: (id: string, isRead: boolean) => void;
  onToggleStar: (id: string, isStarred: boolean) => void;
  onToggleWork?: (id: string, isWork: boolean) => void;
  onBack?: () => void;
  onItemUpdated?: (updated: ReaderItem) => void;
  onPrev?: () => void;
  onNext?: () => void;
  onOpenFeedback?: () => void;
  a11ySettings?: AccessibilitySettings;
  onOpenA11y?: () => void;
  onDelete?: () => void;
  onSelectFeed?: (feedId: string) => void;
  onSelectCategory?: (category: string) => void;
  onToggleFocusReader?: () => void;
  isFocusReader?: boolean;
  workDigestName?: string;
  backlogCandidates?: BacklogCandidate[];
  onSelectBacklogCandidate?: (candidate: BacklogCandidate) => void;
  onDropBacklogCandidate?: (candidate: BacklogCandidate) => void;
  videoNudgeClearedToday?: boolean;
  videoNudgeSnoozed?: boolean;
  onSnoozeVideoNudge?: () => void;
  onStartVideoDetour?: (
    candidate: BacklogCandidate,
    videoItem: { id: string; title: string }
  ) => void;
  pendingVideoDetour?: {
    videoTitle: string;
    sourceQueue?: BacklogCandidate["sourceQueue"];
  } | null;
  onCompleteVideoDetour?: (mode: "archive" | "keep") => void;
  onDismissVideoDetour?: () => void;
  onVideoPlay?: (itemId: string) => void;
  autoPlayVideoId?: string | null;
  onAutoPlayConsumed?: () => void;
  bodyLoading?: boolean;
  bodyLoadError?: boolean;
  onRetryLoadBody?: () => void;
  onSaveToResearch?: (payload: {
    url: string;
    title: string;
    sourceFeedItemId?: string;
    sourceContext?: string;
    fullContentHtml?: string;
    fullContentMarkdown?: string;
    isWork?: boolean;
  }) => Promise<boolean>;
}

export function ReaderView({
  item,
  onToggleRead,
  onToggleStar,
  onToggleWork,
  onBack,
  onItemUpdated,
  onPrev,
  onNext,
  onOpenFeedback,
  a11ySettings,
  onOpenA11y,
  onDelete,
  onSelectFeed,
  onSelectCategory,
  onToggleFocusReader,
  isFocusReader,
  workDigestName,
  backlogCandidates,
  onSelectBacklogCandidate,
  onDropBacklogCandidate,
  videoNudgeClearedToday,
  videoNudgeSnoozed,
  onSnoozeVideoNudge,
  onStartVideoDetour,
  pendingVideoDetour,
  onCompleteVideoDetour,
  onDismissVideoDetour,
  onVideoPlay,
  autoPlayVideoId,
  onAutoPlayConsumed,
  bodyLoading = false,
  bodyLoadError = false,
  onRetryLoadBody,
  onSaveToResearch,
}: ReaderViewProps) {
  const [hydrating, setHydrating] = useState(false);
  const [syncingObsidian, setSyncingObsidian] = useState(false);
  const [savingToResearch, setSavingToResearch] = useState(false);
  const [researchSuccess, setResearchSuccess] = useState(false);
  const [exportingGDocs, setExportingGDocs] = useState(false);
  const [obsidianSuccess, setObsidianSuccess] = useState<string | null>(null);
  const [, setGDocsUrl] = useState<string | null>(null);
  const [copiedLink, setCopiedLink] = useState(false);
  const [hydrateError, setHydrateError] = useState<string | null>(null);

  // Research notes and tags state
  const [userNotes, setUserNotes] = useState<string>(item?.userNotes || "");
  const [tags, setTags] = useState<string[]>(() => {
    if (!item?.tags) return [];
    return item.tags
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean);
  });
  const [tagInput, setTagInput] = useState("");
  const [isSavingNotes, setIsSavingNotes] = useState(false);
  const [notesSavedToast, setNotesSavedToast] = useState(false);
  const [linkSavedToast, setLinkSavedToast] = useState<string | null>(null);
  const [notesDrawerOpen, setNotesDrawerOpen] = useState(false);

  // Auto-hydrate prompt state
  const [autoHydratePrompt, setAutoHydratePrompt] = useState<{
    feedId: string;
    feedTitle: string;
  } | null>(null);
  const [enablingAutoHydrate, setEnablingAutoHydrate] = useState(false);
  const [autoHydrateSuccess, setAutoHydrateSuccess] = useState<string | null>(null);
  const [lightboxImg, setLightboxImg] = useState<LightboxImage | null>(null);
  const [videoLoaded, setVideoLoaded] = useState<boolean>(false);
  const [skippedNudgeIds, setSkippedNudgeIds] = useState<string[]>([]);

  // Responsive full content state
  const [currentFullHtml, setCurrentFullHtml] = useState<string | null>(
    item?.fullContentHtml || null
  );
  const [currentIsFullFetched, setCurrentIsFullFetched] = useState<boolean>(
    item?.isFullFetched || false
  );

  // Reading progress & auto-hide mobile chrome state
  const [scrollProgress, setScrollProgress] = useState<number>(0);
  const [mobileBarsHidden, setMobileBarsHidden] = useState<boolean>(false);
  const lastScrollTopRef = useRef<number>(0);

  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const isAtTopAtTouchStart = useRef<boolean>(false);
  const contentRef = useRef<HTMLDivElement>(null);
  const prevItemIdRef = useRef<string | null>(null);

  // Link context menu / long-press state
  const [linkMenu, setLinkMenu] = useState<LinkMenuState | null>(null);

  // Swipe gesture navigation refs
  const touchStartX = useRef<number | null>(null);
  const touchStartY = useRef<number | null>(null);

  const effectiveVideoId = item
    ? item.mediaType === "video" || item.videoId
      ? item.videoId ||
        item.url?.match(
          /(?:youtube\.com\/(?:watch\?v=|embed\/)|youtu\.be\/)([a-zA-Z0-9_-]{11})/
        )?.[1]
      : item.url?.match(
          /^(?:https?:\/\/)?(?:www\.)?(?:youtube\.com\/(?:watch\?v=|embed\/)|youtu\.be\/)([a-zA-Z0-9_-]{11})/
        )?.[1] || null
    : null;

  const videoNudgeCandidate = useMemo(
    () =>
      selectShortBacklogArticleForVideoNudge(backlogCandidates ?? [], {
        excludeIds: [...(item ? [item.id] : []), ...skippedNudgeIds],
      }),
    [backlogCandidates, item?.id, skippedNudgeIds]
  );

  const hasAlternateNudgeCandidate = useMemo(() => {
    if (!backlogCandidates || backlogCandidates.length <= 1) return false;
    const textCount = backlogCandidates.filter(
      (c) => (!item || c.id !== item.id) && !isVideoCandidate(c)
    ).length;
    return textCount > 1;
  }, [backlogCandidates, item?.id]);

  const showVideoNudge = shouldShowVideoBacklogNudge({
    enabled: a11ySettings?.enableVideoBacklogNudge ?? true,
    isVideoItem: Boolean(effectiveVideoId),
    clearedBacklogToday: Boolean(videoNudgeClearedToday),
    snoozedThisSession: Boolean(videoNudgeSnoozed),
    candidate: videoNudgeCandidate,
  });

  // Track dwell time and classify engagement (<10s flick, 10-29s skim, >=30s read)
  // Pause while gated behind the pre-play nudge so reading the nudge doesn't log fake video dwell
  useDwellTracker(item, { paused: Boolean(showVideoNudge && !videoLoaded) });

  // Sync state when item changes
  useEffect(() => {
    setCurrentFullHtml(item?.fullContentHtml || null);
    setCurrentIsFullFetched(item?.isFullFetched || false);
    setHydrateError(null);
    setUserNotes(item?.userNotes || "");
    if (item?.tags) {
      setTags(
        item.tags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean)
      );
    } else {
      setTags([]);
    }
    if (prevItemIdRef.current !== item?.id) {
      setMobileBarsHidden(false);
      setVideoLoaded(Boolean(item?.id && autoPlayVideoId === item.id));
      let savedTop = 0;
      if (typeof window !== "undefined" && item?.id) {
        try {
          savedTop = Number(sessionStorage.getItem(`synapse_scroll_${item.id}`) || 0);
        } catch {}
      }
      lastScrollTopRef.current = savedTop;
      if (scrollContainerRef.current) {
        scrollContainerRef.current.scrollTop = savedTop;
      }
      prevItemIdRef.current = item?.id || null;
    }
  }, [
    item?.id,
    item?.fullContentHtml,
    item?.isFullFetched,
    item?.userNotes,
    item?.tags,
    autoPlayVideoId,
  ]);

  useEffect(() => {
    if (item?.id && effectiveVideoId && autoPlayVideoId === item.id) {
      setVideoLoaded(true);
      onVideoPlay?.(item.id);
      onAutoPlayConsumed?.();
    }
  }, [item?.id, effectiveVideoId, autoPlayVideoId, onVideoPlay, onAutoPlayConsumed]);

  const handleReaderScroll = (e: React.UIEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    const top = el.scrollTop;
    const maxScroll = el.scrollHeight - el.clientHeight;
    if (maxScroll > 20) {
      setScrollProgress(Math.min(100, Math.max(0, (top / maxScroll) * 100)));
    } else {
      setScrollProgress(0);
    }

    if (item?.id && typeof window !== "undefined") {
      try {
        if (maxScroll > 20 && top / maxScroll >= 0.98) {
          sessionStorage.removeItem(`synapse_scroll_${item.id}`);
        } else {
          sessionStorage.setItem(`synapse_scroll_${item.id}`, String(top));
        }
      } catch {}
    }

    const delta = top - lastScrollTopRef.current;
    if (top < 48) {
      setMobileBarsHidden(false);
    } else if (delta > 12) {
      setMobileBarsHidden(true);
    } else if (delta < -10) {
      setMobileBarsHidden(false);
    }
    lastScrollTopRef.current = top;
  };

  // Auto-hydrate empty Research Inbox articles when selected
  useEffect(() => {
    if (
      item &&
      !item.feedId &&
      (!item.fullContentHtml || item.fullContentHtml.length < 50) &&
      !hydrating &&
      !hydrateError
    ) {
      handleHydrate();
    }
  }, [item?.id]);

  // Handle image clicks (lightbox) and external link taps (reliable mobile/PWA opening)
  const handleContentClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.tagName && target.tagName.toLowerCase() === "img") {
      const img = target as HTMLImageElement;
      if (img.src && !img.src.startsWith("data:")) {
        e.preventDefault();
        setLightboxImg({ src: img.src, alt: img.alt || "Article image" });
      }
      return;
    }

    const anchor = target.closest("a");
    if (anchor && anchor.href && /^https?:\/\//i.test(anchor.href)) {
      anchor.target = "_blank";
      anchor.rel = "noopener noreferrer";
      // Allow native anchor navigation on all platforms including Android/iOS standalone PWAs,
      // where e.preventDefault() + window.open(..., "noopener,noreferrer") is often suppressed.
    }
  };

  // Handle link contextmenu and touch long-press inside article body
  useEffect(() => {
    const el = contentRef.current;
    if (!el) return;

    let touchTimer: NodeJS.Timeout | null = null;
    let touchStartX = 0;
    let touchStartY = 0;

    const cancelTouch = () => {
      if (touchTimer) {
        clearTimeout(touchTimer);
        touchTimer = null;
      }
    };

    const handleContextMenu = (e: MouseEvent) => {
      const targetElement = e.target as HTMLElement;
      // Never trigger link menu on images (users tap to zoom/lightbox or right-click to copy image)
      if (targetElement.closest("img")) return;

      const anchor = targetElement.closest("a");
      if (anchor && anchor.href && /^https?:\/\//i.test(anchor.href)) {
        e.preventDefault();
        setLinkMenu({
          visible: true,
          x: e.clientX,
          y: e.clientY,
          url: anchor.href,
          text: anchor.innerText?.trim() || anchor.href,
        });
      }
    };

    const handleTouchStart = (e: TouchEvent) => {
      cancelTouch();
      const targetElement = e.target as HTMLElement;
      // Never trigger link menu on images
      if (targetElement.closest("img")) return;

      const anchor = targetElement.closest("a");
      if (anchor && anchor.href && /^https?:\/\//i.test(anchor.href) && e.touches[0]) {
        const touch = e.touches[0];
        touchStartX = touch.clientX;
        touchStartY = touch.clientY;

        // Intentional long-press: 750ms delay so casual scrolling / reading pauses never trigger the menu
        touchTimer = setTimeout(() => {
          setLinkMenu({
            visible: true,
            x: touch.clientX,
            y: touch.clientY,
            url: anchor.href,
            text: anchor.innerText?.trim() || anchor.href,
          });
          touchTimer = null;
        }, 750);
      }
    };

    const handleTouchMove = (e: TouchEvent) => {
      if (!touchTimer || !e.touches[0]) return;
      const touch = e.touches[0];
      const moveX = Math.abs(touch.clientX - touchStartX);
      const moveY = Math.abs(touch.clientY - touchStartY);

      // If finger moves more than 8px, it is a scroll gesture — cancel immediately
      if (moveX > 8 || moveY > 8) {
        cancelTouch();
      }
    };

    const handleTouchEnd = () => {
      cancelTouch();
    };

    const handleScroll = () => {
      cancelTouch();
      setLinkMenu(null);
    };

    const handleImageError = (e: Event) => {
      const target = e.target as HTMLElement;
      if (target && target.tagName && target.tagName.toLowerCase() === "img") {
        const img = target as HTMLImageElement;
        if (img.dataset.hasFailed) return;
        img.dataset.hasFailed = "true";

        const wrapper = document.createElement("div");
        wrapper.className =
          "my-4 p-4 rounded-xl border border-dashed border-slate-300 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-900/40 text-slate-700 dark:text-slate-300 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-3 text-xs select-none";

        const infoDiv = document.createElement("div");
        infoDiv.className = "flex items-center gap-2.5 min-w-0";
        infoDiv.innerHTML = `
          <div class="w-8 h-8 rounded-lg bg-amber-500/10 text-amber-600 dark:text-amber-400 flex items-center justify-center shrink-0">
            <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z" />
            </svg>
          </div>
          <div class="truncate">
            <span class="font-medium text-slate-800 dark:text-slate-200 block truncate">${img.alt ? img.alt : "Embedded article image"}</span>
            <span class="text-slate-500 dark:text-slate-400 text-[11px] block truncate">Image blocked or unavailable from origin host</span>
          </div>
        `;

        const link = document.createElement("a");
        link.href = img.src;
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        link.className =
          "inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700/60 font-medium transition-colors shrink-0 shadow-sm";
        link.innerHTML = `<span>Open original image</span> <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 6H6a2 2 0 00-2 2v10a2 2 0 002 2h10a2 2 0 002-2v-4M14 4h6m0 0v6m0-6L10 14" /></svg>`;

        wrapper.appendChild(infoDiv);
        wrapper.appendChild(link);
        img.replaceWith(wrapper);
      }
    };

    el.addEventListener("error", handleImageError, true);
    el.addEventListener("contextmenu", handleContextMenu);
    el.addEventListener("touchstart", handleTouchStart, { passive: true });
    el.addEventListener("touchmove", handleTouchMove, { passive: true });
    el.addEventListener("touchend", handleTouchEnd);
    el.addEventListener("touchcancel", handleTouchEnd);

    const scrollContainer = scrollContainerRef.current;
    scrollContainer?.addEventListener("scroll", handleScroll, { passive: true });

    return () => {
      cancelTouch();
      el.removeEventListener("error", handleImageError, true);
      el.removeEventListener("contextmenu", handleContextMenu);
      el.removeEventListener("touchstart", handleTouchStart);
      el.removeEventListener("touchmove", handleTouchMove);
      el.removeEventListener("touchend", handleTouchEnd);
      el.removeEventListener("touchcancel", handleTouchEnd);
      scrollContainer?.removeEventListener("scroll", handleScroll);
    };
  }, [item]);

  if (!item) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center text-slate-400 dark:text-slate-600 bg-[var(--background)] p-8 transition-colors">
        <FileText className="w-12 h-12 stroke-[1.2] mb-3 text-slate-300 dark:text-slate-700" />
        <p className="text-sm font-medium text-slate-700 dark:text-slate-300">
          No article selected
        </p>
        <p className="text-xs text-slate-400 dark:text-slate-500 mt-1">
          Select an article from the list or press ⌘K to jump
        </p>
      </div>
    );
  }

  // Hydrate full page
  const handleHydrate = async () => {
    if (!item) return;
    setHydrating(true);
    setHydrateError(null);
    try {
      const res = await fetch(`/api/items/${item.id}/hydrate`, { method: "POST" });
      const data = await res.json();
      const extractedHtml = data.contentHtml || data.item?.fullContentHtml;
      if (extractedHtml) {
        setCurrentFullHtml(extractedHtml);
        setCurrentIsFullFetched(true);
        if (data.feedId && data.feedTitle && !data.autoFullFetch) {
          setAutoHydratePrompt({ feedId: data.feedId, feedTitle: data.feedTitle });
        }
        if (onItemUpdated) {
          onItemUpdated({
            ...item,
            fullContentHtml: extractedHtml,
            fullContentMarkdown: data.contentMarkdown || data.item?.fullContentMarkdown,
            isFullFetched: true,
          });
        }
      } else {
        setHydrateError(
          data.details || data.error || "Could not extract full content from this URL"
        );
      }
    } catch (err: any) {
      console.error("Hydration failed", err);
      setHydrateError(err.message || "Network error fetching article");
    } finally {
      setHydrating(false);
    }
  };

  // Enable auto-hydration for the source feed
  const handleEnableAutoHydrate = async () => {
    if (!autoHydratePrompt) return;
    setEnablingAutoHydrate(true);
    try {
      await fetch(`/api/feeds/${autoHydratePrompt.feedId}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ autoFullFetch: true }),
      });
      setAutoHydrateSuccess(`Always auto-hydrating ${autoHydratePrompt.feedTitle}`);
      setAutoHydratePrompt(null);
      setTimeout(() => setAutoHydrateSuccess(null), 4000);
    } catch (err) {
      console.error("Failed to enable auto-hydrate", err);
    } finally {
      setEnablingAutoHydrate(false);
    }
  };

  // Save to Research Inbox
  const handleSaveToResearch = async () => {
    if (!item) return;
    setSavingToResearch(true);
    try {
      if (onSaveToResearch) {
        const ok = await onSaveToResearch({
          url: item.url,
          title: item.title,
          sourceFeedItemId: item.id,
          sourceContext: item.feedTitle,
          fullContentHtml: item.fullContentHtml || currentFullHtml || undefined,
          fullContentMarkdown: item.fullContentMarkdown || undefined,
        });
        if (ok) {
          setResearchSuccess(true);
          setTimeout(() => setResearchSuccess(false), 3000);
        }
        return;
      }

      const res = await fetch("/api/reading-list", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          url: item.url,
          title: item.title,
          sourceFeedItemId: item.id,
          sourceContext: item.feedTitle,
          fullContentHtml: item.fullContentHtml || currentFullHtml || undefined,
          fullContentMarkdown: item.fullContentMarkdown || undefined,
        }),
      });
      const data = await res.json();
      if (data.success) {
        setResearchSuccess(true);
        setTimeout(() => setResearchSuccess(false), 3000);
      }
    } catch (err) {
      console.error("Save to Research Inbox failed", err);
    } finally {
      setSavingToResearch(false);
    }
  };

  // Toggle Work Flag
  const handleToggleWork = async () => {
    if (!item) return;
    const nextWorkState = !item.isWork;
    if (onToggleWork) {
      onToggleWork(item.id, nextWorkState);
    } else {
      try {
        await fetch("/api/items", {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: item.id, isWork: nextWorkState }),
        });
        if (onItemUpdated) {
          onItemUpdated({ ...item, isWork: nextWorkState });
        }
      } catch (err) {
        console.error("Failed to toggle work flag", err);
      }
    }
  };

  // Sync to Obsidian
  const handleSaveObsidian = async () => {
    if (!item) return;
    setSyncingObsidian(true);
    setObsidianSuccess(null);
    try {
      const res = await fetch(`/api/items/${item.id}/obsidian`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          userNotes,
          tags,
        }),
      });
      const data = await res.json();
      if (data.success) {
        setObsidianSuccess(data.filePath);
        setTimeout(() => setObsidianSuccess(null), 4000);
      } else if (data.code === "VAULT_NOT_MOUNTED") {
        // Vault unmounted: trigger direct browser download
        const a = document.createElement("a");
        a.href = `/api/items/${item.id}/markdown`;
        a.download = `${(item.title || "article").slice(0, 50)}.md`;
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        setObsidianSuccess("Vault unmounted: Downloaded Markdown note directly to browser.");
        setTimeout(() => setObsidianSuccess(null), 4000);
      } else {
        setObsidianSuccess(`Export failed: ${data.error || "Unknown error"}`);
        setTimeout(() => setObsidianSuccess(null), 4000);
      }
    } catch (err) {
      console.error("Obsidian sync failed", err);
    } finally {
      setSyncingObsidian(false);
    }
  };

  // Persist User Notes and Tags
  const handlePersistNotesAndTags = async (nextNotes: string, nextTags: string[]) => {
    if (!item) return;
    setIsSavingNotes(true);
    try {
      const tagsString = nextTags.join(",");

      if (typeof navigator !== "undefined" && !navigator.onLine) {
        await queueOfflineMutation("update_notes", item.id, nextNotes);
        await queueOfflineMutation("update_tags", item.id, tagsString);
      } else {
        try {
          const res = await fetch("/api/items", {
            method: "PATCH",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              id: item.id,
              userNotes: nextNotes,
              tags: tagsString,
            }),
          });
          if (!res.ok) {
            await queueOfflineMutation("update_notes", item.id, nextNotes);
            await queueOfflineMutation("update_tags", item.id, tagsString);
          }
        } catch {
          await queueOfflineMutation("update_notes", item.id, nextNotes);
          await queueOfflineMutation("update_tags", item.id, tagsString);
        }
      }

      setNotesSavedToast(true);
      setTimeout(() => setNotesSavedToast(false), 2000);
      if (onItemUpdated) {
        onItemUpdated({
          ...item,
          userNotes: nextNotes,
          tags: tagsString,
        });
      }
    } catch (err) {
      console.error("Failed to save research notes/tags", err);
    } finally {
      setIsSavingNotes(false);
    }
  };

  const handleAddTag = (tagToAdd: string) => {
    const clean = tagToAdd
      .trim()
      .replace(/^#/, "")
      .toLowerCase()
      .replace(/[^a-z0-9_-]/g, "-");
    if (!clean || tags.includes(clean)) return;
    const nextTags = [...tags, clean];
    setTags(nextTags);
    setTagInput("");
    handlePersistNotesAndTags(userNotes, nextTags);
  };

  const handleRemoveTag = (tagToRemove: string) => {
    const nextTags = tags.filter((t) => t !== tagToRemove);
    setTags(nextTags);
    handlePersistNotesAndTags(userNotes, nextTags);
  };

  // Export to Google Docs
  const handleExportGoogleDocs = async () => {
    setExportingGDocs(true);
    try {
      const res = await fetch(`/api/items/${item.id}/google-docs`, { method: "POST" });
      const data = await res.json();
      if (data.documentUrl) {
        setGDocsUrl(data.documentUrl);
        window.open(data.documentUrl, "_blank");
      }
    } catch (err) {
      console.error("Google Docs export failed", err);
    } finally {
      setExportingGDocs(false);
    }
  };

  // Web Share or Clipboard
  const handleShare = async () => {
    if (navigator.share) {
      try {
        await navigator.share({
          title: item.title,
          url: item.url,
        });
        return;
      } catch (err) {
        // User cancelled or share failed, fallback to copy
      }
    }

    navigator.clipboard.writeText(item.url);
    setCopiedLink(true);
    setTimeout(() => setCopiedLink(false), 2000);
  };

  // Save Link to Reading List or Work Backlog
  const handleSaveLinkToReadingList = async (url: string, contextText: string, isWork = false) => {
    try {
      const isGeneric =
        /^(?:read\s+more|continue\s+reading|link|here|source|click\s+here|article)[\s\W]*$/i.test(
          contextText.trim()
        );
      if (!isWork && onSaveToResearch) {
        const ok = await onSaveToResearch({
          url,
          title: isGeneric ? "" : contextText,
          sourceFeedItemId: item.id,
          sourceContext: item.title,
          isWork: false,
        });
        setLinkMenu(null);
        if (ok) {
          setLinkSavedToast("Saved link to Research Inbox");
          setTimeout(() => setLinkSavedToast(null), 3000);
        }
        return;
      }

      await fetch("/api/reading-list", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          url,
          title: isGeneric ? "" : contextText,
          sourceFeedItemId: item.id,
          sourceContext: item.title,
          isWork,
        }),
      });
      setLinkMenu(null);
      setLinkSavedToast(isWork ? "Saved link to Work Backlog" : "Saved link to Research Inbox");
      setTimeout(() => setLinkSavedToast(null), 3000);
    } catch (err) {
      console.error("Failed to save to reading list", err);
    }
  };

  const handleStartVideoPlayback = () => {
    setVideoLoaded(true);
    if (item?.id) {
      onVideoPlay?.(item.id);
    }
  };

  const handleCycleVideoNudge = () => {
    if (!videoNudgeCandidate) return;
    const nextSkipped = [...skippedNudgeIds, videoNudgeCandidate.id];
    const nextCandidate = selectShortBacklogArticleForVideoNudge(backlogCandidates ?? [], {
      excludeIds: [...(item ? [item.id] : []), ...nextSkipped],
    });
    setSkippedNudgeIds(nextCandidate ? nextSkipped : []);
  };

  let displayHtml = cleanArticleHtml(currentFullHtml || item.snippet || "", item.title);
  const plainTextLen = displayHtml.replace(/<[^>]*>/g, "").trim().length;
  if ((!displayHtml || plainTextLen < 50) && item.fullContentMarkdown) {
    try {
      displayHtml = cleanArticleHtml(marked.parse(item.fullContentMarkdown) as string, item.title);
    } catch {}
  }
  if (effectiveVideoId && displayHtml) {
    const escapedVid = effectiveVideoId.replace(/[-/\\^$*+?.()|[\]{}]/g, "\\$&");
    displayHtml = displayHtml
      .replace(
        new RegExp(
          `<div[^>]*class=["'][^"']*ars-video-container[^"']*["'][^>]*>[\\s\\S]*?<iframe[^>]*${escapedVid}[^>]*>[\\s\\S]*?<\\/iframe>\\s*<\\/div>\\s*<\\/div>`,
          "gi"
        ),
        ""
      )
      .replace(
        new RegExp(
          `(?:<div[^>]*>\\s*)?<iframe[^>]*${escapedVid}[^>]*>[\\s\\S]*?<\\/iframe>(?:\\s*<\\/div>)?`,
          "gi"
        ),
        ""
      );
  }
  const hasLoadedBody = Boolean(currentFullHtml || item.fullContentMarkdown);
  const showBodySkeleton = bodyLoading && !hasLoadedBody;
  const showBodyRetryBanner =
    !bodyLoading &&
    !hasLoadedBody &&
    (bodyLoadError || (currentIsFullFetched && Boolean(item.snippet)));
  const isSnippetOnly =
    !showBodySkeleton &&
    !showBodyRetryBanner &&
    !currentIsFullFetched &&
    (!currentFullHtml || currentFullHtml.length < 500);
  const isPaywalledExcerpt =
    /(?:this post is for paid subscribers|subscribe to continue reading|already a paid subscriber|become a paid subscriber|sign in to read the full|members-only story|subscriber-only)/i.test(
      displayHtml
    ) ||
    Boolean(hydrateError && /\b(?:402|403|paywall|subscriber)\b/i.test(hydrateError));

  // Estimate reading time from plain text word count (~230 wpm)
  const plainWordCount = displayHtml
    ? displayHtml
        .replace(/<[^>]+>/g, " ")
        .trim()
        .split(/\s+/)
        .filter(Boolean).length
    : 0;
  const readingMinutes = Math.max(1, Math.round(plainWordCount / 230));

  // Accessibility & Typography formatting
  const fontClass =
    a11ySettings?.fontFamily === "dyslexic"
      ? "font-dyslexic"
      : a11ySettings?.fontFamily === "serif"
        ? "font-serif-reader"
        : a11ySettings?.fontFamily === "mono"
          ? "font-mono-reader"
          : "font-sans-reader";

  const columnWidthClass =
    a11ySettings?.columnWidth === "narrow"
      ? "max-w-xl"
      : a11ySettings?.columnWidth === "wide"
        ? "max-w-5xl"
        : "max-w-3xl";

  const readerStyle: React.CSSProperties = {
    fontSize:
      a11ySettings?.fontSize === "sm"
        ? "1rem"
        : a11ySettings?.fontSize === "base"
          ? "1.125rem"
          : a11ySettings?.fontSize === "lg"
            ? "1.3125rem"
            : a11ySettings?.fontSize === "xl"
              ? "1.5rem"
              : "1.125rem",
    lineHeight:
      a11ySettings?.lineSpacing === "normal"
        ? "1.6"
        : a11ySettings?.lineSpacing === "spacious"
          ? "2.2"
          : "1.85",
    letterSpacing:
      a11ySettings?.letterSpacing === "wide"
        ? "0.05em"
        : a11ySettings?.letterSpacing === "wider"
          ? "0.1em"
          : "normal",
  };

  // Swipe left/right and swipe down gesture navigation
  const handleSwipeTouchStart = (e: React.TouchEvent) => {
    if (e.touches.length === 1) {
      touchStartX.current = e.touches[0].clientX;
      touchStartY.current = e.touches[0].clientY;
      isAtTopAtTouchStart.current = (scrollContainerRef.current?.scrollTop || 0) <= 5;
    }
  };

  const handleSwipeTouchEnd = (e: React.TouchEvent) => {
    if (touchStartX.current === null || touchStartY.current === null) return;
    const touchEndX = e.changedTouches[0].clientX;
    const touchEndY = e.changedTouches[0].clientY;
    const diffX = touchEndX - touchStartX.current;
    const diffY = touchEndY - touchStartY.current;

    // Check for swipe down to return to feed list (only if started at top of article)
    if (isAtTopAtTouchStart.current && diffY > 60 && diffY > Math.abs(diffX) * 1.5) {
      if (onBack) {
        onBack();
        touchStartX.current = null;
        touchStartY.current = null;
        return;
      }
    }

    // Responsive swipe threshold 40px, horizontal intent > 1.2x vertical intent
    if (Math.abs(diffX) > 40 && Math.abs(diffX) > Math.abs(diffY) * 1.2) {
      if (diffX < 0) {
        // Swiped Left -> Forward (Next article)
        if (onNext) {
          if (scrollContainerRef.current) scrollContainerRef.current.scrollTop = 0;
          onNext();
        }
      } else {
        // Swiped Right -> Backwards (Previous article or back to list)
        if (onPrev) {
          if (scrollContainerRef.current) scrollContainerRef.current.scrollTop = 0;
          onPrev();
        } else if (onBack) {
          onBack();
        }
      }
    }
    touchStartX.current = null;
    touchStartY.current = null;
  };

  const handleDeleteCurrentFeed = item.feedId
    ? async () => {
        if (
          window.confirm(
            `Permanently delete the feed "${item.feedTitle || "this feed"}" and all its articles?`
          )
        ) {
          await fetch(`/api/feeds/${item.feedId}`, { method: "DELETE" });
          if (onBack) onBack();
          if (onItemUpdated) window.location.reload();
        }
      }
    : undefined;

  return (
    <div
      onTouchStart={handleSwipeTouchStart}
      onTouchEnd={handleSwipeTouchEnd}
      className="flex-1 flex flex-col h-full bg-[var(--background)] overflow-hidden relative transition-colors touch-pan-y"
    >
      {/* Editorial Reading Progress Hairline */}
      <div className="h-0.5 w-full bg-transparent z-30 shrink-0 overflow-hidden">
        <div
          className="h-full bg-blue-600 dark:bg-blue-400 transition-[width] duration-150 ease-out"
          style={{ width: `${scrollProgress}%` }}
        />
      </div>

      {/* Top Action Bar */}
      <ReaderTopBar
        item={item}
        onBack={onBack}
        onToggleRead={onToggleRead}
        onToggleStar={onToggleStar}
        onToggleWork={handleToggleWork}
        onOpenFeedback={onOpenFeedback}
        onOpenA11y={onOpenA11y}
        onDelete={onDelete}
        onDeleteFeed={handleDeleteCurrentFeed}
        hydrating={hydrating}
        currentIsFullFetched={currentIsFullFetched}
        handleHydrate={handleHydrate}
        notesDrawerOpen={notesDrawerOpen}
        setNotesDrawerOpen={setNotesDrawerOpen}
        hasNotesOrTags={userNotes.trim().length > 0 || tags.length > 0}
        savingToResearch={savingToResearch}
        researchSuccess={researchSuccess}
        handleSaveToResearch={handleSaveToResearch}
        syncingObsidian={syncingObsidian}
        handleSaveObsidian={handleSaveObsidian}
        exportingGDocs={exportingGDocs}
        handleExportGoogleDocs={handleExportGoogleDocs}
        copiedLink={copiedLink}
        handleShare={handleShare}
        onToggleFocusReader={onToggleFocusReader}
        isFocusReader={isFocusReader}
        hiddenOnScroll={mobileBarsHidden}
        workDigestName={workDigestName}
      />

      {/* Obsidian Notification Toast */}
      {obsidianSuccess && (
        <div className="absolute top-16 right-6 z-20 bg-purple-100 dark:bg-purple-950 border border-purple-300 dark:border-purple-800 text-purple-900 dark:text-purple-200 px-4 py-2.5 rounded-xl text-xs shadow-xl flex items-center gap-2 animate-in fade-in slide-in-from-top-2">
          <CheckCircle className="w-4 h-4 text-purple-600 dark:text-purple-400" />
          <span>Saved to Obsidian: {obsidianSuccess.split("/").pop()}</span>
        </div>
      )}

      {/* Link Saved Notification Toast */}
      {linkSavedToast && (
        <div className="absolute top-16 right-6 z-20 bg-blue-100 dark:bg-blue-950 border border-blue-300 dark:border-blue-800 text-blue-900 dark:text-blue-200 px-4 py-2.5 rounded-xl text-xs shadow-xl flex items-center gap-2 animate-in fade-in slide-in-from-top-2">
          <CheckCircle className="w-4 h-4 text-blue-600 dark:text-blue-400" />
          <span>{linkSavedToast}</span>
        </div>
      )}

      {/* Hydrate Error Toast */}
      {hydrateError && (
        <div className="absolute top-16 left-6 right-6 md:left-auto md:right-6 md:w-96 z-20 bg-amber-50 dark:bg-amber-950/80 border border-amber-300 dark:border-amber-800/60 text-amber-900 dark:text-amber-200 px-4 py-3 rounded-xl text-xs shadow-xl flex items-center justify-between gap-2 animate-in fade-in slide-in-from-top-2">
          <span>{hydrateError}</span>
          <button
            onClick={() => setHydrateError(null)}
            className="text-amber-700 dark:text-amber-400 font-bold p-1"
          >
            ✕
          </button>
        </div>
      )}

      {/* Main Split Workspace: Article Column + Docked Notes Drawer (on xl desktop) */}
      <div className="flex-1 flex min-h-0 overflow-hidden relative">
        {/* Article Body */}
        <div
          ref={scrollContainerRef}
          onScroll={handleReaderScroll}
          className={`flex-1 overflow-y-auto overflow-x-hidden touch-pan-y px-4 sm:px-6 md:px-10 py-6 md:py-10 ${columnWidthClass} mx-auto w-full max-w-full pb-28 md:pb-12`}
        >
          {/* Auto-Hydrate Confirmation Banner */}
          {autoHydratePrompt && (
            <div className="mb-6 p-3.5 bg-blue-50 dark:bg-blue-950/60 border border-blue-200 dark:border-blue-800 rounded-xl flex flex-col sm:flex-row items-start sm:items-center justify-between gap-3 text-xs animate-in fade-in">
              <div className="flex items-center gap-2">
                <Zap className="w-4 h-4 text-blue-600 dark:text-blue-400 shrink-0" />
                <span className="text-slate-800 dark:text-slate-200">
                  Always auto-hydrate future articles from{" "}
                  <strong>{autoHydratePrompt.feedTitle}</strong>?
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  onClick={handleEnableAutoHydrate}
                  disabled={enablingAutoHydrate}
                  className="px-3 py-1.5 bg-blue-600 hover:bg-blue-500 text-white font-semibold rounded-lg shadow-sm transition-all"
                >
                  {enablingAutoHydrate ? "Saving..." : "Always Auto-Hydrate"}
                </button>
                <button
                  onClick={() => setAutoHydratePrompt(null)}
                  className="px-2.5 py-1.5 text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200 font-medium"
                >
                  Dismiss
                </button>
              </div>
            </div>
          )}

          {/* Success toast for auto-hydrate */}
          {autoHydrateSuccess && (
            <div className="mb-6 p-3 bg-emerald-50 dark:bg-emerald-950/50 border border-emerald-200 dark:border-emerald-800 rounded-xl flex items-center gap-2 text-xs text-emerald-800 dark:text-emerald-300 animate-in fade-in">
              <Check className="w-4 h-4 text-emerald-600 dark:text-emerald-400" />
              <span>{autoHydrateSuccess}</span>
            </div>
          )}

          {/* Pending Video Detour Bar (top) */}
          {pendingVideoDetour && onCompleteVideoDetour && (
            <div className="mb-6 p-3.5 rounded-2xl bg-amber-50/90 dark:bg-amber-950/40 border border-amber-200/80 dark:border-amber-800/60 flex flex-col sm:flex-row sm:items-center justify-between gap-3 text-xs animate-in fade-in">
              <div className="flex items-start sm:items-center gap-2 min-w-0">
                <Play className="w-4 h-4 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5 sm:mt-0" />
                <span className="text-slate-800 dark:text-slate-200 truncate">
                  Backlog detour · Waiting video:{" "}
                  <strong className="font-semibold">
                    &ldquo;{cleanArticleTitle(pendingVideoDetour.videoTitle)}&rdquo;
                  </strong>
                </span>
              </div>
              <div className="flex flex-wrap items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={() => onCompleteVideoDetour("archive")}
                  className="px-3 py-1.5 rounded-xl text-xs font-bold bg-amber-500 hover:bg-amber-400 text-slate-950 shadow-sm transition-all active:scale-95 cursor-pointer"
                >
                  Done &amp;{" "}
                  {pendingVideoDetour.sourceQueue === "research_inbox" ? "Remove" : "Unstar"} · Play
                </button>
                <button
                  type="button"
                  onClick={() => onCompleteVideoDetour("keep")}
                  className="px-3 py-1.5 rounded-xl text-xs font-semibold bg-white dark:bg-slate-900 hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700 transition-all active:scale-95 cursor-pointer"
                >
                  Keep Saved · Play
                </button>
                {onDismissVideoDetour && (
                  <button
                    type="button"
                    onClick={onDismissVideoDetour}
                    aria-label="Dismiss video detour bar"
                    title="Dismiss"
                    className="p-1.5 rounded-lg text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 transition-colors cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
            </div>
          )}

          {/* Header Metadata */}
          <div className="mb-7 pb-6 border-b border-[var(--card-border)]">
            <div className="flex items-center gap-2 text-xs font-medium text-blue-600 dark:text-blue-400 mb-2.5 flex-wrap">
              {item.feedId && onSelectFeed ? (
                <button
                  onClick={() => onSelectFeed(item.feedId!)}
                  className="hover:underline font-semibold text-blue-600 dark:text-blue-400"
                  title={`View all articles from ${item.feedTitle || "this feed"}`}
                >
                  {item.feedTitle || "Feed"}
                </button>
              ) : (
                <span>{item.feedTitle || "Feed"}</span>
              )}
              {item.feedEditorialType === "vendor" && (
                <span
                  className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold uppercase tracking-wider bg-amber-500/15 text-amber-700 dark:text-amber-400 border border-amber-500/30"
                  title="Vendor blog — commercial / promotional bias"
                >
                  Vendor
                </span>
              )}
              {item.feedEditorialType === "official" && (
                <span
                  className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold uppercase tracking-wider bg-purple-500/15 text-purple-700 dark:text-purple-400 border border-purple-500/30"
                  title="Official standard or government agency"
                >
                  Official
                </span>
              )}
              {item.feedEditorialType === "community" && (
                <span
                  className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold uppercase tracking-wider bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 border border-emerald-500/30"
                  title="Community / open organization"
                >
                  Community
                </span>
              )}
              {item.feedEditorialType === "news" && (
                <span
                  className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold uppercase tracking-wider bg-sky-500/15 text-sky-700 dark:text-sky-400 border border-sky-500/30"
                  title="News publication"
                >
                  News
                </span>
              )}
              {item.feedCategory && (
                <>
                  <span className="text-slate-300 dark:text-slate-600">•</span>
                  {onSelectCategory ? (
                    <button
                      onClick={() => onSelectCategory(item.feedCategory!)}
                      className="text-slate-500 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200 hover:underline"
                      title={`View category "${item.feedCategory}"`}
                    >
                      {item.feedCategory}
                    </button>
                  ) : (
                    <span className="text-slate-500 dark:text-slate-400">{item.feedCategory}</span>
                  )}
                </>
              )}
              {item.publishedAt && (
                <>
                  <span className="text-slate-300 dark:text-slate-600">•</span>
                  <span className="text-slate-400 dark:text-slate-500">
                    {new Date(item.publishedAt).toLocaleDateString(undefined, {
                      month: "short",
                      day: "numeric",
                      year: "numeric",
                    })}
                  </span>
                </>
              )}
              {plainWordCount > 30 && (
                <>
                  <span className="text-slate-300 dark:text-slate-600">•</span>
                  <span className="text-slate-400 dark:text-slate-500 font-mono text-[11px]">
                    {readingMinutes} min read
                  </span>
                </>
              )}
            </div>

            <h1
              className={`text-2xl sm:text-3xl md:text-[32px] font-extrabold text-[var(--foreground)] tracking-tight leading-[1.2] mb-3 ${fontClass}`}
            >
              <a
                href={item.url}
                target="_blank"
                rel="noopener noreferrer"
                className="hover:text-blue-600 dark:hover:text-blue-400 hover:underline transition-colors decoration-2 underline-offset-4 group inline"
                title="Open source article"
              >
                {cleanArticleTitle(item.title)}
                <ExternalLink
                  className="inline-block w-4 h-4 ml-2 opacity-0 group-hover:opacity-70 transition-opacity align-baseline"
                  aria-hidden="true"
                />
              </a>
            </h1>

            {item.author && (
              <div className="text-xs text-slate-500 dark:text-slate-400">By {item.author}</div>
            )}

            {/* Vendor Publication Notice Banner */}
            {item.feedEditorialType === "vendor" && (
              <div className="mt-4 p-3 bg-amber-500/10 border border-amber-500/30 rounded-xl flex items-start gap-2.5 text-xs text-amber-900 dark:text-amber-300">
                <AlertTriangle className="w-4 h-4 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5" />
                <div className="leading-relaxed">
                  <span className="font-bold">Vendor Publication Notice:</span> This article is
                  published by a commercial vendor (
                  <strong className="font-semibold">{item.feedTitle || "vendor"}</strong>) and may
                  contain product marketing, promotional slant, or commercial bias.
                </div>
              </div>
            )}

            {/* Sponsored Article Notice Banner */}
            {isSponsoredContent(item) && (
              <div className="mt-4 p-3 bg-rose-500/10 border border-rose-500/30 rounded-xl flex items-start gap-2.5 text-xs text-rose-900 dark:text-rose-300">
                <AlertTriangle className="w-4 h-4 text-rose-600 dark:text-rose-400 shrink-0 mt-0.5" />
                <div className="leading-relaxed">
                  <span className="font-bold">Sponsored Content Notice:</span> This article contains
                  sponsored, paid, or promotional partner content.
                </div>
              </div>
            )}
          </div>

          {/* Embedded Video Player if YouTube (click-to-load facade + keyed iframe + optional backlog nudge) */}
          {effectiveVideoId && (
            <div
              className={`relative mb-8 rounded-xl overflow-hidden bg-black shadow-2xl border border-slate-200 dark:border-slate-800 ${
                !videoLoaded && showVideoNudge && videoNudgeCandidate
                  ? "min-h-[260px] sm:min-h-0 sm:aspect-video"
                  : "aspect-video"
              }`}
            >
              {videoLoaded ? (
                <iframe
                  key={effectiveVideoId}
                  src={`https://www.youtube.com/embed/${effectiveVideoId}?autoplay=1&rel=0`}
                  title={item.title}
                  className="w-full h-full"
                  allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture"
                  allowFullScreen
                  referrerPolicy="strict-origin-when-cross-origin"
                />
              ) : showVideoNudge && videoNudgeCandidate ? (
                <div className="relative w-full h-full min-h-[260px] flex items-center justify-center p-4 sm:p-6">
                  <img
                    src={`https://i.ytimg.com/vi/${effectiveVideoId}/maxresdefault.jpg`}
                    onError={(e) => {
                      const img = e.currentTarget;
                      if (!img.dataset.fallback) {
                        img.dataset.fallback = "1";
                        img.src = `https://i.ytimg.com/vi/${effectiveVideoId}/hqdefault.jpg`;
                      }
                    }}
                    alt={item.title}
                    className="absolute inset-0 w-full h-full object-cover opacity-30 blur-[2px] scale-105 pointer-events-none"
                    loading="lazy"
                  />
                  <div className="absolute inset-0 bg-slate-950/75 pointer-events-none" />

                  <div className="relative z-10 w-full max-w-lg rounded-2xl bg-slate-900/90 backdrop-blur-md border border-slate-700/80 p-4 sm:p-5 shadow-2xl space-y-3.5 text-left">
                    <div className="flex items-center justify-between gap-2 text-[11px] font-semibold text-amber-300">
                      <span className="inline-flex items-center gap-1.5">
                        <Clock className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                        <span>
                          Backlog First · Saved {videoNudgeCandidate.ageDays}d ago · ~
                          {videoNudgeCandidate.readingMinutes} min read
                        </span>
                      </span>
                    </div>

                    <p className="text-xs sm:text-sm font-medium text-slate-200">
                      Before you hit play — knock out a quick saved read?
                    </p>

                    <div className="rounded-xl bg-slate-950/70 border border-slate-800 px-3.5 py-2.5 space-y-1">
                      <div className="text-xs sm:text-sm font-semibold text-white line-clamp-2">
                        {cleanArticleTitle(videoNudgeCandidate.title)}
                      </div>
                      {videoNudgeCandidate.feedTitle && (
                        <div className="text-[11px] text-slate-400 truncate">
                          {videoNudgeCandidate.feedTitle}
                        </div>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2 pt-0.5">
                      <button
                        type="button"
                        onClick={() =>
                          onStartVideoDetour
                            ? onStartVideoDetour(videoNudgeCandidate, {
                                id: item.id,
                                title: item.title,
                              })
                            : onSelectBacklogCandidate?.(videoNudgeCandidate)
                        }
                        className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl text-xs font-bold bg-amber-500 hover:bg-amber-400 text-slate-950 shadow-sm transition-all active:scale-95 cursor-pointer"
                      >
                        <BookOpen className="w-3.5 h-3.5" />
                        <span>Read this first (~{videoNudgeCandidate.readingMinutes}m)</span>
                      </button>

                      <button
                        type="button"
                        onClick={() => {
                          onSnoozeVideoNudge?.();
                          handleStartVideoPlayback();
                        }}
                        className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl text-xs font-semibold bg-slate-800/90 hover:bg-slate-700 text-slate-100 border border-slate-700 transition-all active:scale-95 cursor-pointer"
                      >
                        <Play className="w-3.5 h-3.5 fill-current" />
                        <span>Play video</span>
                      </button>

                      {hasAlternateNudgeCandidate && (
                        <button
                          type="button"
                          onClick={handleCycleVideoNudge}
                          title="Suggest another saved article"
                          className="inline-flex items-center gap-1.5 px-3 py-2 rounded-xl text-xs font-medium text-slate-300 hover:text-white hover:bg-slate-800/90 border border-slate-700/80 transition-colors cursor-pointer"
                        >
                          <RefreshCw className="w-3.5 h-3.5" />
                          <span>Another</span>
                        </button>
                      )}

                      {onDropBacklogCandidate && (
                        <button
                          type="button"
                          onClick={() => onDropBacklogCandidate(videoNudgeCandidate)}
                          aria-label="Drop article from backlog"
                          title="Drop from backlog"
                          className="ml-auto p-2 rounded-xl text-slate-400 hover:text-rose-300 hover:bg-slate-800/80 border border-transparent hover:border-slate-700 transition-colors cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={handleStartVideoPlayback}
                  aria-label={`Play video: ${item.title}`}
                  className="group relative w-full h-full flex items-center justify-center bg-black cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
                >
                  <img
                    src={`https://i.ytimg.com/vi/${effectiveVideoId}/maxresdefault.jpg`}
                    onError={(e) => {
                      const img = e.currentTarget;
                      if (!img.dataset.fallback) {
                        img.dataset.fallback = "1";
                        img.src = `https://i.ytimg.com/vi/${effectiveVideoId}/hqdefault.jpg`;
                      }
                    }}
                    alt={item.title}
                    className="w-full h-full object-cover opacity-90 group-hover:opacity-100 transition-opacity"
                    loading="lazy"
                  />
                  <div className="absolute inset-0 bg-gradient-to-t from-black/50 via-transparent to-black/20 pointer-events-none" />
                  <div className="absolute flex items-center justify-center w-16 h-11 rounded-2xl bg-red-600/95 group-hover:bg-red-600 group-hover:scale-105 transition-all shadow-xl">
                    <Play className="w-6 h-6 text-white fill-white ml-0.5" />
                  </div>
                </button>
              )}
            </div>
          )}

          {/* Snippet Notice & Full Page Call-To-Action */}
          {isSnippetOnly && (
            <div className="my-6 p-4 md:p-5 rounded-2xl bg-blue-50/90 dark:bg-blue-950/40 border border-blue-200 dark:border-blue-800/50 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4 shadow-sm">
              <div className="space-y-1">
                <div className="flex items-center gap-1.5 font-bold text-xs text-blue-900 dark:text-blue-200">
                  <Sparkles className="w-4 h-4 text-blue-600 dark:text-blue-400" />
                  <span>Reading Short Feed Snippet</span>
                </div>
                <p className="text-xs text-blue-800/80 dark:text-blue-300/80">
                  This feed only provides a short preview summary. Tap below to fetch the full web
                  article with images.
                </p>
              </div>
              <div className="flex items-center gap-2 w-full sm:w-auto">
                <button
                  onClick={handleHydrate}
                  disabled={hydrating}
                  className="flex-1 sm:flex-initial min-h-[44px] px-4 py-2.5 rounded-xl text-xs font-bold bg-blue-600 hover:bg-blue-700 active:scale-95 text-white transition-all shadow-md flex items-center justify-center gap-2"
                >
                  <RefreshCw className={`w-4 h-4 ${hydrating ? "animate-spin" : ""}`} />
                  <span>{hydrating ? "Extracting Article..." : "Extract Full Page"}</span>
                </button>
                <a
                  href={item.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="min-h-[44px] min-w-[44px] px-3 py-2.5 rounded-xl text-xs font-semibold text-slate-700 dark:text-slate-300 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 hover:bg-slate-100 flex items-center justify-center gap-1.5 shadow-sm active:scale-95"
                >
                  <span>Web</span>
                  <ExternalLink className="w-3.5 h-3.5" />
                </a>
              </div>
            </div>
          )}

          {/* Empty Content State Fallback with 1-click Extraction */}
          {(!displayHtml ||
            (displayHtml.replace(/<[^>]*>/g, "").trim().length < 50 &&
              !/<img\b/i.test(displayHtml))) && (
            <div className="my-8 p-6 rounded-2xl bg-[var(--card-bg)] border border-[var(--card-border)] text-center space-y-4">
              <div className="w-12 h-12 mx-auto rounded-2xl bg-blue-50 dark:bg-blue-950/60 text-blue-600 dark:text-blue-400 flex items-center justify-center">
                <Sparkles className="w-6 h-6" />
              </div>
              <div className="max-w-md mx-auto space-y-1">
                <h3 className="font-bold text-slate-900 dark:text-white text-base">
                  Article content not yet extracted
                </h3>
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  {hydrateError ||
                    "This research article has no cached body content. Tap below to fetch and extract the full article."}
                </p>
              </div>
              <div className="flex items-center justify-center gap-3 pt-2">
                <button
                  onClick={handleHydrate}
                  disabled={hydrating}
                  className="min-h-[44px] px-5 py-2.5 rounded-xl text-xs font-bold bg-blue-600 hover:bg-blue-700 active:scale-95 text-white transition-all shadow-md flex items-center gap-2"
                >
                  <RefreshCw className={`w-4 h-4 ${hydrating ? "animate-spin" : ""}`} />
                  <span>{hydrating ? "Extracting Article..." : "Fetch Full Content"}</span>
                </button>
                <a
                  href={item.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="min-h-[44px] px-4 py-2.5 rounded-xl text-xs font-semibold text-slate-700 dark:text-slate-300 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 hover:bg-slate-100 flex items-center gap-1.5 shadow-sm active:scale-95"
                >
                  <span>Open in Web</span>
                  <ExternalLink className="w-3.5 h-3.5" />
                </a>
              </div>
            </div>
          )}

          {/* Paywall / Subscriber-Only Excerpt Notice */}
          {isPaywalledExcerpt && (
            <div className="mb-6 p-4 rounded-xl bg-amber-50/80 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800/60 flex flex-col sm:flex-row sm:items-center justify-between gap-3 text-xs">
              <div className="space-y-0.5">
                <p className="font-semibold text-amber-900 dark:text-amber-200">
                  Subscriber-only article
                </p>
                <p className="text-amber-800/80 dark:text-amber-300/80">
                  The publisher gates the full text behind a subscription. Showing the available
                  public excerpt.
                </p>
              </div>
              <a
                href={item.url}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-700 text-white font-semibold shrink-0 transition-colors"
              >
                <span>Open Original</span>
                <ExternalLink className="w-3.5 h-3.5" />
              </a>
            </div>
          )}

          {/* Body Loading Skeleton (prevents flashing 300-char mid-word snippet during lazy fetch) */}
          {showBodySkeleton && (
            <div className="my-6 space-y-4 animate-pulse" aria-live="polite" aria-busy="true">
              <div className="flex items-center gap-2 text-xs font-medium text-slate-500 dark:text-slate-400">
                <RefreshCw className="w-3.5 h-3.5 animate-spin text-blue-500" />
                <span>Loading full article...</span>
              </div>
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-11/12" />
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-full" />
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-5/6" />
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-4/5" />
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-full" />
              <div className="h-4 bg-slate-200 dark:bg-slate-800 rounded w-3/4" />
            </div>
          )}

          {/* Body Load Error / Missing Cached Body Retry Banner */}
          {showBodyRetryBanner && (
            <div className="my-6 p-4 md:p-5 rounded-2xl bg-amber-50/90 dark:bg-amber-950/40 border border-amber-200 dark:border-amber-800/60 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4 shadow-sm">
              <div className="space-y-1">
                <div className="flex items-center gap-1.5 font-bold text-xs text-amber-900 dark:text-amber-200">
                  <AlertTriangle className="w-4 h-4 text-amber-600 dark:text-amber-400" />
                  <span>Could not load full article body</span>
                </div>
                <p className="text-xs text-amber-800/80 dark:text-amber-300/80">
                  Showing preview snippet until the full article body loads.
                </p>
              </div>
              <div className="flex items-center gap-2 w-full sm:w-auto">
                <button
                  type="button"
                  onClick={onRetryLoadBody || handleHydrate}
                  disabled={hydrating}
                  className="flex-1 sm:flex-initial min-h-[44px] px-4 py-2.5 rounded-xl text-xs font-bold bg-amber-600 hover:bg-amber-700 active:scale-95 text-white transition-all shadow-md flex items-center justify-center gap-2"
                >
                  <RefreshCw className={`w-4 h-4 ${hydrating ? "animate-spin" : ""}`} />
                  <span>Tap to retry</span>
                </button>
              </div>
            </div>
          )}

          {/* Rendered HTML Content */}
          {!showBodySkeleton && (
            <div
              ref={contentRef}
              onClick={handleContentClick}
              className={`reader-content text-slate-800 dark:text-slate-200 select-text ${fontClass} ${
                a11ySettings?.hideHeaderImages ? "hide-hero-images" : ""
              }`}
              style={readerStyle}
              dangerouslySetInnerHTML={{ __html: displayHtml }}
            />
          )}

          {/* Pending Video Detour Return Card (bottom, right above Post-Read) */}
          {pendingVideoDetour && onCompleteVideoDetour && (
            <div className="mt-10 mb-2 p-5 rounded-2xl bg-amber-50/90 dark:bg-amber-950/40 border border-amber-200 dark:border-amber-800/70 shadow-sm space-y-3">
              <div className="flex items-start justify-between gap-3">
                <div className="space-y-1">
                  <div className="flex items-center gap-2 text-xs font-bold text-amber-900 dark:text-amber-300">
                    <Play className="w-4 h-4 fill-current" />
                    <span>Finished your backlog read? Return to your video</span>
                  </div>
                  <p className="text-xs text-slate-700 dark:text-slate-300">
                    Waiting video:{" "}
                    <strong className="font-semibold">
                      &ldquo;{cleanArticleTitle(pendingVideoDetour.videoTitle)}&rdquo;
                    </strong>
                  </p>
                </div>
                {onDismissVideoDetour && (
                  <button
                    type="button"
                    onClick={onDismissVideoDetour}
                    aria-label="Dismiss video detour card"
                    className="p-1 rounded-lg text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                  >
                    <X className="w-4 h-4" />
                  </button>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => onCompleteVideoDetour("archive")}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl text-xs font-bold bg-amber-500 hover:bg-amber-400 text-slate-950 shadow-sm transition-all active:scale-95 cursor-pointer"
                >
                  <CheckCircle className="w-3.5 h-3.5" />
                  <span>
                    Done &amp;{" "}
                    {pendingVideoDetour.sourceQueue === "research_inbox" ? "Remove" : "Unstar"} ·
                    Play Video
                  </span>
                </button>
                <button
                  type="button"
                  onClick={() => onCompleteVideoDetour("keep")}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl text-xs font-semibold bg-white dark:bg-slate-900 hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-800 dark:text-slate-200 border border-slate-200 dark:border-slate-700 transition-all active:scale-95 cursor-pointer"
                >
                  <Play className="w-3.5 h-3.5" />
                  <span>Keep Saved · Play Video</span>
                </button>
              </div>
            </div>
          )}

          {/* Post-Read Personal Synthesis & Obsidian Frontmatter Tags */}
          <ReaderPostReadCard
            userNotes={userNotes}
            onChangeNotes={setUserNotes}
            onPersistNotes={handlePersistNotesAndTags}
            tags={tags}
            tagInput={tagInput}
            onChangeTagInput={setTagInput}
            onAddTag={handleAddTag}
            onRemoveTag={handleRemoveTag}
            isSavingNotes={isSavingNotes}
            notesSavedToast={notesSavedToast}
            syncingObsidian={syncingObsidian}
            onSaveObsidian={handleSaveObsidian}
          />
        </div>

        {/* Slide-Out (Mobile/Tablet) or Inline Docked (Desktop xl) Research Notes & Tags */}
        <ReaderNotesDrawer
          isOpen={notesDrawerOpen}
          onClose={() => setNotesDrawerOpen(false)}
          userNotes={userNotes}
          onChangeNotes={setUserNotes}
          onPersistNotes={handlePersistNotesAndTags}
          tags={tags}
          tagInput={tagInput}
          onChangeTagInput={setTagInput}
          onAddTag={handleAddTag}
          onRemoveTag={handleRemoveTag}
          isSavingNotes={isSavingNotes}
          notesSavedToast={notesSavedToast}
          syncingObsidian={syncingObsidian}
          onSaveObsidian={handleSaveObsidian}
        />
      </div>

      {/* Floating Link Context Menu for Newsletters */}
      <ReaderLinkMenu
        linkMenu={linkMenu}
        onClose={() => setLinkMenu(null)}
        onSaveLinkToReadingList={handleSaveLinkToReadingList}
        onSaveLinkToWorkBacklog={(url, text) => handleSaveLinkToReadingList(url, text, true)}
      />

      {/* Mobile One-Handed Bottom Thumb Bar */}
      <ReaderMobileThumbBar
        itemId={item.id}
        isRead={item.isRead}
        isStarred={item.isStarred}
        isWork={item.isWork}
        hasNotesOrTags={userNotes.trim().length > 0 || tags.length > 0}
        onToggleRead={onToggleRead}
        onToggleStar={onToggleStar}
        onToggleWork={handleToggleWork}
        onOpenNotes={() => setNotesDrawerOpen(true)}
        onOpenA11y={onOpenA11y}
        onDelete={onDelete}
        onNext={onNext}
        hiddenOnScroll={mobileBarsHidden}
      />

      {/* Image Lightbox Modal */}
      <ReaderLightbox image={lightboxImg} onClose={() => setLightboxImg(null)} />
    </div>
  );
}
