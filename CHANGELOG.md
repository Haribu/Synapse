# Changelog

All notable changes to **Synapse** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---
## [2.2.13] - 2026-12-30

### Fixed
- **Extended Leading-Chrome Title Window (`rust-engine/src/cleaner.rs`):** Raised `strip_leading_chrome_html()` heading-match scan from 4,500 to 12,000 bytes (guarded by >= 40 trailing body words) so large Jina navigation headers before `<h1>` are cleanly stripped across publishers.
- **The Atlantic & Squarespace Front-Matter Stripping (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Added deterministic leading-chrome strippers for Ethyca cookie consent banners, `Site Navigation` mega-menus, and Squarespace announcement / `Open Menu Close Menu` headers before `<h1>` / `# `, resolving open feedback on *The Pro-Netanyahu Mobs Are Sending a Message to Trump* and cleaning *Edinburgh Photography Workshop* articles.
- **Regression Unit Tests (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.test.ts`):** Added Rust and TypeScript unit tests covering both The Atlantic Ethyca/mega-menu and Squarespace menu fixtures.
- **Prevent Imported Read-Later Unstar Resurrection (`rust-engine/src/db.rs`):** Unstarring legacy Feedly-imported `reading_list` items (`source_context LIKE 'Imported:%'`, `is_work = 0`) now deletes the row instead of flipping `is_starred = 0` and dropping it into Deep Research. Non-imported Deep Research items retain existing behavior.

## [2.2.12] - 2026-12-26

### Fixed
- **The Register Leading `/tag/` Over-Truncation (`src/lib/utils/clean-article.ts`):** Only truncate `/tag/` blocks to EOF when they appear in the latter half of the article (`index > 300 && index > length * 0.4`); otherwise strip just the tag line/paragraph so leading tags never wipe the article body.
- **Outlook SafeLinks & Collapsed Pipe Tables (`src/lib/utils/clean-article.ts`):** Added browser-safe `unwrapSafeLinksUrl()` (no `node:dns` import) to unwrap `*.safelinks.protection.outlook.com` URLs in both Markdown (including multiline quoted titles) and HTML, plus `expandCollapsedMarkdownTables()` and `convertCollapsedMarkdownTablesInHtml()` to restore flattened single-line GFM pipe tables into real tables.
- **Unit 42 Metadata, Share Chrome, UI Icon SVGs & Check Point `CATEGORIES` (`src/lib/utils/clean-article.ts`):** Strip leading `Related Products`, `By:`, `Published:`, `Tags:` link lists, standalone `Share` links, UI action/social `.svg` icons (preserving editorial diagrams), and Check Point Research `CATEGORIES` count sidebars.
- **Dedicated xkcd Comic Extractor & Image-Primary Rendering (`src/lib/services/readability-extractor.ts`, `rust-engine/src/extractor.rs`, `src/components/ReaderView.tsx`, `src/app/api/items/[id]/hydrate/route.ts`):** Added `extractXkcdComicFromDom()` / `extract_xkcd_comic_from_doc()` to extract `#comic img` plus hover text as `<figcaption>`/`>`, and allowed HTML with `<img` elements to pass hydration and empty-state checks even when text is under 50 chars.
- **Unconditional Structural Boilerplate Stripping & Stub Detection (`src/lib/services/readability-extractor.ts`, `rust-engine/src/extractor.rs`, `src/lib/services/sync-engine.ts`):** Extracted `stripBoilerplateFromDocument()` to unconditionally remove comments, sidebars, footers, and share/action chrome even when longer than 600 chars; expanded Rust `is_boilerplate_token()` / `should_skip_element()` for Elementor footers, category widgets, related products, and share chrome; expanded `isStubOrBlocked()` / `is_footer_or_sidebar_only()` to reject footer-only, comments-only, and category-sidebar extractions; lowered `fetchViaWordPressApi()` length thresholds for legitimate short posts; and added bounded targeted re-extraction for previously poisoned items in `rehydrateAndCleanTargetedSources()`.

## [2.2.11] - 2026-12-25

### Fixed
- **Podcast & Platform Subscribe Badges (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Strip inline `Listen on Apple Podcasts`, `Watch and Listen on YouTube`, `Listen on Spotify`, and `Download via RSS` badge images/links (plus empty `<p>`/`<figure>` wrappers) without touching legitimate editorial images.
- **Medium Byline Masthead Chrome (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Strip `source=post_page---byline` avatar/publication links, squished read-time metadata (e.g. `13 min read2 hours ago`), and standalone `--` / `·` separators even after subtitle `<h2>` elements while preserving article `By:` author lines (fixes `Netflix TechBlog`, `Anton Chuvakin`, `Detect FYI`).
- **Comments-Only Extraction, Titled Permalinks & Atlantic Skip Nav (`rust-engine/src/cleaner.rs`, `rust-engine/src/extractor.rs`, `src/lib/utils/clean-article.ts`):** Added `is_comments_only_content()` rejection in both HTML and Jina extraction paths, supported optional quoted titles in `markdown_to_simple_html` links, stripped titled `[#](...commentID=...)` comment permalinks, and stripped Jina `Skip to content ## Site Navigation` leading chrome (`The Atlantic Global`).
- **Targeted Rehydrate Repair (`rust-engine/src/routes_extra.rs`, `scripts/rehydrate.ts`):** When `refetch: true`, `POST /api/admin/rehydrate` now re-fetches comments-only items (falling back to non-comments RSS snippet when upstream still fails) and returns `refetched` count; `scripts/rehydrate.ts` now supports `--since-hours <n>`.
- **Feed Audit Coverage (`scripts/audit-feeds.ts`):** Added podcast subscribe badge, Medium byline link, and comments-only head detection to `bun run audit:feeds`.

## [2.2.10] - 2026-12-25

### Fixed
- **10 Universal Hygiene Rules from 1,000-Article Overnight Audit (`rust-engine/src/cleaner.rs`):**
  - Marginal Revolution: strip leading email subscription thank-you banner and trailing `Facebook`/`#print` share lists.
  - Ars Technica: strip trailing `<a href="...#comments">N Comments</a>` links.
  - Foreign Affairs: strip leading `New Issue Out` / `Read Now` promo banner.
  - Medium (`Detect FYI`, `Netflix TechBlog`, `Anton Chuvakin`): match `policy.medium.com/medium-privacy-policy-` and `Help`/`Press` footers regardless of `Rules` order; widen duplicate `<h1>`/`<h2>` masthead search window to 4,500 chars with truncated-title prefix matching.
  - Check Point Research: remove the `{0,2000}?` regex limit on `FILTER BY YEAR` `<ul>` blocks (replaced with lazy `[\s\S]*?` + 20 KB replacement cap).
  - The Register: strip duplicated author byline `<div>` blocks even after long deks, add `opinion` to leading category tags, and strip trailing `<div><span><a href="/tag/...">` boxes while preserving `</article>`.
  - Troy Hunt: strip leading `<p>` sponsor blocks (`Presently sponsored by`, `Sponsored by`, `Brought to you by`).
  - Unit 42: strip leading `icon-clock.svg` read-time and `Related Products` chrome, plus trailing `Contact us` / `Under Attack?` links.
  - The Atlantic Global: strip leading `[x] On`, `Privacy Policy`, and Ethyca consent banners, plus trailing reCAPTCHA footer.
  - Substack: strip trailing `Terms` (`substack.com/tos`) and `Start your Substack` (`utm_content=footer`) footers.

## [2.2.9] - 2026-12-24

### Added
- **Overnight Local-LLM Hygiene Audit (`scripts/overnight-hygiene-audit.ts`):** Resumable Ollama (`qwen2.5:7b`) hygiene audit across the last 1,000 non-YouTube RSS articles with head/tail/image/mid-body ad scanning and periodic Markdown summary generation.

### Fixed
- **Inline `REG AD`, Leading `/tag/` Links & Duplicated `<p>` Bylines (`rust-engine/src/cleaner.rs`):** Strip `<p|div|span>REG AD</p|div|span>` anywhere in HTML, skip short leading `<a href=".../tag/...">` links (e.g., The Register `saas`), and skip duplicated author bylines inside leading `<p>` blocks (e.g., `Carly Page Carly Page`).
- **Medium Image Captions, Read-Time Glue & Mastheads (`rust-engine/src/cleaner.rs`):** Strip `Press enter or click to view image in full size` captions anywhere in HTML, treat `--`, `—`, and short glued `min read` lines (e.g., `42 min readNov 22, 2026`) as leading meta chrome, and strip publication mastheads/topic links appearing before a duplicate `<h1>`/`<h2>` matching `expected_title` (when >= 40 words remain).
- **Check Point `FILTER BY YEAR` with Intervening `</div>` (`rust-engine/src/cleaner.rs`):** Allow optional `</div>` closing tags between the `FILTER BY YEAR` heading and its year list `<ul>`.

## [2.2.8] - 2026-12-24

### Added
- **LLM-Backed RSS Feed Hygiene Audit (`scripts/llm-audit-feeds.ts`, `bun run audit:llm`):** Audits 2 latest articles per non-YouTube RSS feed (~176 articles) via local Ollama (`qwen2.5:7b`) or `--export-chunks` for parallel multi-agent review.

### Fixed
- **Relative `<img src="/...">` Resolution (`rust-engine/src/cleaner.rs`, `rust-engine/src/extractor.rs`, `rust-engine/src/routes_extra.rs`):** Added `clean_article_html_with_context()` to resolve relative image URLs against the article's base URL across GitHub Security Blog, RAND, Dropbox, 37signals, Daniel Miessler, and Sketchplanations.
- **Universal Front-Matter, Sponsor & Tail Chrome Truncation (`rust-engine/src/cleaner.rs`):** Driven by an 8-worker parallel LLM audit of 174 articles, stripped Substack footers (`Discussion about this post`, `Ready for more?`, `Get the app`, `Substack is the home for writing`, `Thanks for reading`), Medium top nav (`Sitemap`/`Open in app`/`Write`) and footer (`Rules`/`Terms`/`policy.medium.com`), Check Point (`FILTER BY YEAR`/`SUBSCRIBE TO CYBER INTELLIGENCE REPORTS`), Securelist `Authors` avatar list, The Atlantic cookie/footer, The DFIR Report footer, `Brought to you by` / `Sponsored by` / `Presently sponsored by` sponsor cards, multi-article `</article><article>` bleed, duplicate `<h3>` titles, trailing Register `/tag/` runs, Blogger `BlogThis!`, beehiiv badge, Schneier timestamp footers, and RAND `Topics` lists.

## [2.2.7] - 2026-12-24

### Fixed
- **ByteByteGo Nested-Link `(Sponsored)` Blocks (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Strip leading `<h[1-6]>` headings containing `(Sponsored)`/`[Sponsored]` even when wrapping nested `<a>` tags, along with the following sponsor banner image wrapper and promotional/CTA `<p>` blocks (`Rate Limits and Terms apply`, `Try ...`).
- **Cloudflare `/_image?href=...` Relative Proxy URLs (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Decode relative `/_image?href=https%3A%2F%2F...` `src` attributes back to absolute origin image URLs so hero images render cleanly instead of failing with broken-image placeholders.
- **The Register Category Tags & Duplicated Author Bylines (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Strip leading standalone category tags (`os platforms`, `storage`, etc.) and duplicated author byline `<div>` blocks (`Richard Speed Richard Speed ...`, `Mrinal KocharMrinalKochar...`).
- **Marginal Revolution Comment Thread Extraction (`rust-engine/src/extractor.rs`, `rust-engine/src/cleaner.rs`):** Excluded comment container classes/IDs (`comments-area`, `comment-list`, `comment-respond`, `comment-body`, etc.) before Readability scoring, stripped trailing `<h2>Comments</h2>` sections (when real body prose precedes them), and stripped Markdown comment permalink lines (`[#](...?commentID=...)`).

## [2.2.6] - 2026-12-24

### Fixed
- **Return `full_content_html` on `?summary=true` List Queries (`rust-engine/src/db.rs`):** Keep `full_content_markdown` omitted (`NULL`) to preserve compressed payload efficiency while returning `full_content_html` so even stale, un-reloaded mobile PWAs render full articles immediately with zero race condition or snippet truncation.
- **No-Store Caching on App Shell & Service Worker (`rust-engine/src/auth.rs`, `src/components/PwaRegister.tsx`, `public/sw.js`):** Added `Cache-Control: no-store, no-cache, must-revalidate` for `/`, `/index.html`, `/sw.js`, `/manifest.json`, and `/api/*`; called `reg.update()` with guarded `controllerchange` auto-reload in `PwaRegister.tsx`; bumped `CACHE_NAME` to `synapse-cache-v6`.
- **Debug-Mode Benchmark Test Threshold (`rust-engine/src/bench.rs`):** Use `2.0` ops/sec minimum in `debug_assertions` builds while keeping `10.0` ops/sec in release builds.

## [2.2.5] - 2026-12-24

### Fixed
- **Mid-Word Truncation & Silent Lazy-Load Failures (`src/app/page.tsx`, `src/components/ReaderView.tsx`):** Added `cache: "no-store"` with 2-attempt retry on `/api/items/:id` body fetches, preserved already-loaded article bodies across `?summary=true` list refreshes (`mergeItemsPreservingBody`), replaced silent snippet flashes with a loading skeleton while fetching, and added an inline retry banner when the full body fails to load or is missing on a `isFullFetched` item.
- **PWA Stale Shell Cache (`public/sw.js`):** Bumped `CACHE_NAME` to `synapse-cache-v5` and forced `cache: "no-store"` on `navigate` requests so mobile PWAs always pick up updated JS bundles on launch/refresh.

## [2.2.4] - 2026-12-24

### Added
- **2-Per-Source Extraction & Hygiene Audit (`scripts/audit-feeds.ts`):** Upgraded `bun run audit:feeds` to sample the 2 latest articles from every non-YouTube RSS feed (~176 articles) and flag `FRONT_MATTER_NOISE` (nav/breadcrumb/share lists, duplicate leading headings, cookie banners, action links) and `BROKEN_IMG` (`<img>` missing `src` or SVG placeholders).
- **Universal Structural Leading-Chrome Pruner (`rust-engine/src/cleaner.rs`):** Added `clean_article_html_with_title()` and DOM-based `strip_leading_chrome_html()` to prune leading nav/breadcrumb/share lists, duplicate `<h1>`/`<h2>` headings matching the article title, cookie banners, logo links, and standalone action/meta links until the first substantive prose block while preserving numbered link posts (e.g. Marginal Revolution *Assorted Links*).

### Changed
- **Expanded Extractor Boilerplate Tokens & Rehydrate Parity (`rust-engine/src/extractor.rs`, `rust-engine/src/routes_extra.rs`):** Added universal chrome class/id tokens to `is_boilerplate_token` and wired `clean_article_html_with_title(&html, Some(&title))` (plus Markdown regeneration on HTML updates) into `POST /api/admin/rehydrate`.

## [2.2.3] - 2026-12-24

### Fixed
- **Critical Reader Lazy-Load Cancellation Bug (`src/app/page.tsx`, `public/sw.js`):** Fixed the `useEffect` race condition where opening an unread article and marking it read cancelled the in-flight `/api/items/:id` request and cached the ID in `hydratedBodyIdsRef`, leaving `ReaderView` stuck displaying the short RSS snippet even when full content was already stored in SQLite. Changed the effect dependencies to `[selectedItemId, hasActiveItem, activeHasBody]` with an `inFlightBodyIdsRef` guard and bumped the Service Worker cache to `synapse-cache-v4`.
- **Feedback Reconciler Key Collision (`rust-engine/src/routes_extra.rs`):** Keyed `feedback_key()` on `(comment, article_title)` instead of `comment` alone so repeated feedback phrases across different articles (e.g. `"Didn't auto hydrate."`) never falsely auto-close each other.
- **Broken `src`-less Images & Foreign Affairs Front Matter (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Stripped broken `<img>` tags missing `src` (Foreign Affairs lazy-load remnants) and `Print` / `Save` / `More by <author>` front-matter links in both Rust and client cleaners.

## [2.2.2] - 2026-12-24

### Changed
- **Unread-First Hydration & Pagination (`rust-engine/src/routes_feeds_items.rs`, `rust-engine/src/sync.rs`):** Ordered both `post_batch_hydrate` and `hydrate_pending_items_for_feed` by `is_read ASC, published_at DESC` so unread articles always hydrate first, added `offset` and `unreadOnly` parameters to `POST /api/feeds/batch-hydrate` to prevent queue starvation behind permanently blocked items, and raised per-feed sync hydration batches to `25`.
- **Smarter Full-Text Extraction Fallback (`rust-engine/src/extractor.rs`):** Appended `?view=all` on Ars Technica URLs and triggered Jina Reader fallback whenever direct extraction returns `< 250` chars or truncation markers (`continue reading`, `read full article`, `appeared first on`), keeping whichever clean result is longer.

### Fixed
- **Marginal Revolution Menus & The Register Boilerplate (`rust-engine/src/cleaner.rs`, `src/lib/utils/clean-article.ts`):** Stripped Marginal Revolution Jina fallback navigation menus (`About Marginal Revolution`, `Archive`, `Our Books`, `Our Textbook: Modern Principles of Economics`) in both Rust and client cleaners, plus The Register author figures, `Published ... UTC` timestamps, and `### READ MORE` blocks in Rust.

## [2.2.1] - 2026-12-24

### Changed
- **Staggered YouTube Sync & Transient Retry (`rust-engine/src/sync.rs`):** Reduced YouTube pool concurrency from `2` to `1` with `750ms` polite delay and capped scheduled ticks at `18` oldest-first channels (`MAX_YOUTUBE_PER_TICK`) to eliminate simultaneous 90-feed HTTP 503 bursts. Added a per-batch YouTube circuit breaker that cleanly defers remaining channels on HTTP 503, plus a `20s` fetch timeout with up to 2 jittered retries (`1200ms`, `3000ms`) for transient network/DNS errors and HTTP `502`/`503`/`504`.
- **Service Worker Cache Invalidation (`public/sw.js`):** Bumped `CACHE_NAME` to `synapse-cache-v3` so installed PWAs pick up updated reader bundles.

### Fixed
- **Vendor "Sign in" & "Get a demo" Boilerplate (`rust-engine/src/cleaner.rs`, `rust-engine/src/extractor.rs`, `src/lib/utils/clean-article.ts`):** Stripped vendor login nav lists (`Sign in` / `Log in`) and demo CTA blocks (`Get a demo`, `Ready to see ... in action?`) in both HTML and Markdown pipelines, and strengthened the outer-wrapper penalty in `extractor.rs` so vendor blogs extract `<article>` directly without site chrome.
- **External Link Navigation in Standalone PWAs (`src/components/ReaderView.tsx`, `rust-engine/src/cleaner.rs`):** Removed the `e.preventDefault()` + `window.open(..., "noopener,noreferrer")` override on standalone PWAs that silently suppressed external link clicks on Android Chrome, allowing native `<a target="_blank" rel="noopener noreferrer">` navigation. Also enforced `rel="noopener noreferrer"` alongside `target="_blank"` on external anchors in Rust.

## [2.2.0] - 2026-12-20

### Added
- **Full RSS Feed Extraction Audit (`bun run audit:feeds` / `scripts/audit-feeds.ts`):** Samples the latest article across all non-YouTube RSS feeds and classifies extraction health (`FULL_OK`, `RSS_TRUNCATED_UNHYDRATED`, `EXTRACTION_BOILERPLATE`, `HARD_PAYWALL`, `EMPTY`).
- **Subscriber-Only Excerpt Notice Banner (`ReaderView.tsx`):** Displays an amber editorial notice with a direct **Open Original** button when a publisher gates full text behind a subscription, distinguishing paywalled excerpts from broken extractions without bypassing access controls.
- **Rust Non-English Title Filter (`cleaner.rs`, `db.rs`, `main.rs`):** Ported `is_non_english_title` and startup `purge_non_english_items()` into `synapse-rs` to filter predominantly non-Latin cross-posts while preserving accented Latin titles and emojis.

### Changed
- **Default Auto-Hydration for RSS Feeds (`api.rs`, `db.rs`, `main.rs`):** Newly created non-YouTube RSS feeds now default to `auto_full_fetch = true`, accompanied by a one-time idempotent `app_migrations` upgrade (`auto_full_fetch_rss_default_v1`) for existing RSS feeds and stricter RSS truncation marker detection (`appeared first on`, `continue reading`, `< 1200` chars).

### Fixed
- **Obsidian Vault Env Clobbering (`docker-compose.rust.yml`):** Removed empty-default overrides for `OBSIDIAN_VAULT_PATH`, `AUTH_MODE`, `ALLOWED_EMAILS`, and `SYNAPSE_API_KEY` so `docker-compose.override.yml` values persist across Rust container deploys and `Feedback-Log.md` syncs cleanly.
- **Mobile & PWA External Links (`cleaner.rs`, `clean-article.ts`, `ReaderView.tsx`):** Allowed and enforced `target="_blank" rel="noopener noreferrer"` on external `http(s)://` links in both Rust Ammonia and client DOMPurify pipelines, with a standalone-PWA `window.open` fallback in `ReaderView`.
- **Substack Front-Matter & Ars Technica Gallery Caption Duplication (`extractor.rs`, `cleaner.rs`):** Penalized outer `<div>` wrappers enclosing `<article>`, prioritized Substack `.available-content`, stripped Substack masthead/avatar HTML chrome, and added post-order DOM caption deduplication in `clean_article_html()`.

## [2.0.0-rc.1] - 2026-12-14

### Added
- **Native Rust Backend (`synapse-rs`) & Distroless Container (`Dockerfile.rust`, `docker-compose.rust.yml`):** Zero-JSDOM Axum + SQLite/FTS5 API server, Ammonia HTML sanitizer, native Readability extractor, and static Next.js SPA delivery.
- **Brotli & Gzip Compression (`tower-http`):** Enabled `CompressionLayer` across all API and static responses.
- **Lazy Article Body Loading (`GET /api/items/:id` & `?summary=true`):** List views and backlog summary queries now transfer lightweight metadata (~28 KB JSON / Brotli) and hydrate full article bodies on open in ~1–2 ms.
- **Full `StatsView` Analytics Parity (`GET /api/stats` & `POST /api/stats`):** Complete reading summary, queue clearance, category/media/written-vs-video splits, 14-day daily velocity, streak tracking, dwell-time beacon ingestion, and SQLite nerd stats.
- **Google Docs Export Route (`POST /api/items/:id/google-docs`):** Native Rust port with OAuth Bearer support and draft fallback.

### Changed
- **SQLite Performance Tuning:** Dedicated `SQLITE_OPEN_READ_ONLY` WAL read connection, 64 MB page cache, 256 MB `mmap_size`, 10-minute cached healthcheck hygiene scans, and composite covering indexes (`feed_items_read_pub_idx`, `feed_items_starred_pub_idx`, `feed_items_work_pub_idx`, `feed_items_feed_stats_idx`). Container RAM limit raised to `512M`.

### Fixed
- **Read/Star/Work/Notes Persistence (`PATCH /api/items`):** Accepted plural `ids` arrays alongside singular `id`, added `userNotes`, `tags`, and `workDispatchedAt` updates across both `feed_items` and `reading_list`, and added `Cache-Control: no-store` on `/api/*`.
- **Live DB FTS5 Sync Ingestion:** Dropped mismatched `feed_items_fts_*` triggers on startup and aligned `items_fts` triggers with the canonical `content_markdown` column; surfaced DB ingest errors instead of swallowing them.
- **ISO-8601 Timestamps & `reading_list` Merges:** Serialized `publishedAt`/`createdAt`/`lastFetchedAt` as RFC3339 strings and merged `reading_list` items into `workOnly` and `starredOnly` views.
- **Article Formatting Hardening (`extractor.rs` & `cleaner.rs`):** Dropped `nav`/`header`/`footer`/`aside`/`menu`/`form`/`svg` subtrees via `ammonia` `rm_tags` + `add_clean_content_tags`, stripped attributed non-YouTube `<iframe>`s, removed The Register `REG AD`/tag chrome and Ars Technica's `Story text` widget, and deduplicated repeated `<figcaption>` blocks.

## [1.6.6] - 2026-12-08

### Fixed

- **Nested HTML Inside Corrupted `<img>` `alt` Repair (`src/lib/utils/clean-article.ts`):**
  - Broadened the in-place `<img>` `referrerpolicy=">` repair pattern to handle corrupted `alt` captions containing embedded HTML tags (such as `</p><p>` in NCSC Substack captions), bringing `referrerLeaks` to `0` across the database.

## [1.6.5] - 2026-12-08

### Fixed

- **Quote-Aware `<img>` & `<iframe>` `referrerpolicy` Injection (`src/lib/utils/clean-article.ts`, `src/lib/services/sync-engine.ts`, `src/app/api/health/route.ts`):**
  - Replaced naive `[^>]*` tag matching with quote-aware attribute matching so literal `>` characters inside quoted `alt`/`title` attributes (e.g., Getty Images `<>` captions on Ars Technica) never terminate `<img>` early and spill `srcset`/attributes out as a giant clickable link below the image.
  - Added in-place repair for previously corrupted `<img>` tags in `cleanArticleHtml`, targeted startup cleanup in `rehydrateAndCleanTargetedSources`, `/api/health` leak tracking, and regression unit tests in `src/lib/utils/clean-article.test.ts`.
- **Prevented Startup Hygiene From Re-Marking Read Articles Unread (`src/lib/services/sync-engine.ts`):**
  - Removed the unconditional startup `UPDATE feed_items SET is_read = 0 WHERE title LIKE '%United Airlines wants you to check in%'` and stale hardcoded title resets so previously read articles never silently reappear in the Unread triage queue after container restarts.

## [1.6.4] - 2026-12-04

### Fixed

- **Labrador CMS HTML Title Cleanup (`src/lib/utils/decode.ts`, `src/lib/services/feed-fetcher.ts`, `src/lib/services/sync-engine.ts`, `src/components/ItemList.tsx`, `src/components/ReaderView.tsx`, `src/components/WipCapModal.tsx`):**
  - Added `cleanArticleTitle` to strip stray inline HTML tags (such as Labrador CMS `<span data-lab-...>` wrappers in The Register RSS titles) while decoding HTML entities and preserving non-tag `<` comparisons.
  - Wired `cleanArticleTitle` across RSS/Atom ingestion, UI title renders, and startup database rehydration (`feed_items` and `reading_list`).
- **Foreign Affairs Inline Newsletter Signup Block (`src/lib/utils/clean-article.ts`):**
  - Stripped Foreign Affairs' inline `"Our editors’ top picks, delivered free to your inbox every Friday."` / `Sign Up` / `"Note that when you provide your email address..."` newsletter capture block in both `cleanArticleHtml` and `cleanArticleMarkdown`.
- **Inline Link Whitespace Repair (`src/lib/utils/clean-article.ts`):**
  - Restored missing whitespace before and after inline HTML `<a>` and Markdown `[text](url)` links (e.g., `The Register<a ...>revealed</a> problems`) while preserving plural links (`APIs`) and parenthesized links.
  - Added regression unit tests in `src/lib/utils/clean-article.test.ts`.

## [1.6.3] - 2026-12-04

### Added

- **Closed-Loop Video Backlog Detour & Candidate Cycling (`src/components/ReaderView.tsx`, `src/app/page.tsx`):**
  - Added an **Another** button on the pre-play YouTube nudge card to cycle through queued backlog articles without deleting them.
  - Added a top and bottom **Backlog detour** return bar when jumping to a nudged article, offering 1-click **Done & Unstar/Remove · Play Video** and **Keep Saved · Play Video** actions that mark the article complete for the day, return to the original view/video, and immediately start playback.

### Fixed

- **Split Video Read Policy & Dwell Tracker Pause (`src/lib/utils/backlog-nudges.ts`, `src/hooks/useDwellTracker.ts`, `src/app/page.tsx`):**
  - Added `getVideoSelectionReadPolicy` (`immediate`, `defer_until_play`, `defer_until_leave`) so Watch Later / starred videos stay unread until Play, while unsaved nudged videos in Triage/feeds stay unread when you star them or accept the detour yet automatically mark read when you skip/scroll past them (`flushDeferredUnsavedVideo`).
  - Paused `useDwellTracker` while a video is gated behind the pre-play nudge so reading the nudge card never logs false video dwell telemetry, and moved video read-marking to playback start (`onVideoPlay`).
  - Added unit tests for `getVideoSelectionReadPolicy` and `shouldDeferAutoMarkReadOnSelect` in `src/lib/utils/backlog-nudges.test.ts`.

## [1.6.2] - 2026-12-04

### Changed

- **Pre-Play YouTube Backlog Nudge Scope & Fallback (`src/lib/utils/backlog-nudges.ts`, `src/components/ReaderView.tsx`, `src/app/page.tsx`):**
  - Removed the saved-video / Watch Later exclusion so the pre-play backlog nudge triggers on **all** YouTube videos (including Watch Later) until you clear one saved text item for the day or snooze for the session.
  - Softened `selectShortBacklogArticleForVideoNudge` so `<= 5 min` reads are preferred first, with automatic fallback to the shortest saved text article when only longer essays are queued.
  - Updated unit tests in `src/lib/utils/backlog-nudges.test.ts` and documentation in `README.md`.

## [1.6.1] - 2026-12-04

### Fixed

- **Startup Version-Upgrade Rehydration OOM (`src/lib/services/sync-engine.ts`, `docker-compose.yml`):**
  - Updated `rehydrateAndCleanTargetedSources` to query targeted article IDs first and process full HTML/Markdown payloads in 50-article batches with `setImmediate` event-loop yields every 10 items and between batches, preventing the 3,000-article startup sweep from exhausting the Node.js heap or stalling `/api/health`.
  - Increased container memory headroom in `docker-compose.yml` (`NODE_OPTIONS=--max-old-space-size=768`, `memory: 1024M`).

## [1.6.0] - 2026-12-04

### Added

- **Pre-Play YouTube Backlog Nudge (`src/lib/utils/backlog-nudges.ts`, `src/lib/utils/accessibility.ts`, `src/components/SettingsView.tsx`, `src/components/ReaderView.tsx`, `src/app/page.tsx`):**
  - Added `isVideoCandidate`, `getLocalDateKey`, `selectShortBacklogArticleForVideoNudge`, and `shouldShowVideoBacklogNudge` to match unsaved YouTube videos with the oldest short (`<= 5 min`) saved text article from Starred or Deep Research queues.
  - Rendered an inline pre-play nudge card over the YouTube click-to-load facade with 1-click jump to the saved article, 1-click **Play video** (which snoozes the nudge for the rest of the session and starts playback immediately), and an optional backlog drop action.
  - Gated the nudge to unsaved videos only, auto-clearing for the local calendar day whenever a saved text backlog item is read, unstarred, dropped, deleted, or swept via Bankruptcy.
  - Added the `enableVideoBacklogNudge` toggle (default on) under **Backlog Digestion & WIP Guardrails** in Settings and unit test coverage in `src/lib/utils/backlog-nudges.test.ts`.

## [1.5.1] - 2026-11-20

### Fixed

- **Non-English Cross-Post Filtering (`src/lib/utils/language-filter.ts`, `src/lib/services/sync-engine.ts`):**
  - Added `isNonEnglishTitle` to detect titles predominantly written in non-Latin scripts (Cyrillic, CJK, Kana, Hangul, Arabic, Hebrew, etc.) while preserving English titles with isolated foreign terms, accented Latin characters, or math symbols.
  - Wired `syncFeed` to skip ingesting non-English cross-posts (such as Russian-language talks on `tonsky.me`) and added `purgeNonEnglishItemsFromDb` to the startup hygiene sweep to remove existing unstarred, non-work non-English items.
  - Added unit tests in `src/lib/utils/language-filter.test.ts`.
- **Newsletter Sponsor Section & Inline Sponsor Stripping (`src/lib/utils/clean-article.ts`):**
  - Expanded `cleanArticleMarkdown` and `cleanArticleHtml` to strip newsletter sponsor sections (`### Sponsor`, `**Sponsor**`, `Today's Sponsor`, `Featured Sponsor`, etc.) and inline `(Sponsor)` / `[Sponsored]` list items and paragraphs from newsletters like `tl;dr sec`, Beehiiv, and Substack.
  - Added unit tests in `src/lib/utils/clean-article.test.ts` verifying both Markdown and HTML sponsor removal while preserving surrounding editorial content.
- **YouTube Reader Player Subframe Crashes (`src/components/ReaderView.tsx`):**
  - Replaced the eager YouTube `<iframe>` embed with a click-to-load thumbnail facade (`maxresdefault.jpg` with `hqdefault.jpg` fallback) so triaging Watch Later items does not spin up heavy YouTube player processes until clicked.
  - Added `key={effectiveVideoId}` on the mounted `<iframe>` so switching videos cleanly unmounts the previous player instead of reusing the same subframe process in place.

## [1.5.0] - 2026-11-16

### Added

- **Optional AI Semantic Story Grouping (`src/lib/utils/ai-clustering.ts`, `src/lib/services/ai-clustering.ts`, `src/lib/services/sync-engine.ts`):**
  - Added an opt-in, OpenAI-compatible AI clustering pass after feed syncs (`SYNAPSE_AI_BASE_URL`, `SYNAPSE_AI_API_KEY`, `SYNAPSE_AI_MODEL` defaulting to `gemini-3.5-flash-lite` when an API key is provided, plus `SYNAPSE_AI_ENABLED` override).
  - Persists validated `cluster_id` values on `feed_items` in SQLite (`src/lib/db/schema.ts`, `src/lib/db/index.ts`) and exposes `clusterId` via `GET /api/items`.
  - Enforces deterministic post-filters on all LLM-proposed groups: 48-hour timestamp window, same-feed exclusion, digest/roundup exclusion, and editorial-authority primary selection.
  - Added unit tests (`src/lib/services/ai-clustering.test.ts`) and a multi-loop evaluation script (`scripts/eval-ai-clustering.ts`).

### Changed

- **Hybrid Story Clustering Fallback (`src/lib/utils/clustering.ts`):**
  - Updated `clusterRelatedArticles` to group articles sharing a server-persisted `clusterId` first, while seamlessly falling back to deterministic keyword/CVE clustering when AI grouping is unconfigured, disabled, offline, or rate-limited.

## [1.4.11] - 2026-11-15

### Fixed

- **YouTube Shorts Purge & Unread Re-Ingestion Loop (`src/lib/services/shorts-purge.ts`, `src/lib/services/sync-engine.ts`, `src/app/api/items/route.ts`):**
  - Scoped `purgeYouTubeShortsFromDb` and the `GET /api/items` Shorts exclusion strictly to YouTube URLs (`youtube.com`, `youtu.be`), removing the broad `video_id IS NOT NULL` + `#short` HTML/snippet scan that was deleting non-YouTube newsletter articles with embedded YouTube videos (e.g. Benn Stancil's _"How to lose your mind"_) and causing `syncFeed` to re-ingest them as unread every hour.
  - Added regression unit tests in `src/lib/services/sync-engine.test.ts`.

## [1.4.10] - 2026-11-15

### Fixed

- **Corrupted CSV Table False-Positive Prevention & Repair (`src/lib/utils/clean-article.ts`):**
  - Tightened `convertCsvToMarkdownTable` so it never converts bullet lists, headings, Markdown links (`[...]`), or single-comma prose/date lines (`September 10, 2026`, `2,000`) into Markdown tables.
  - Added `repairCorruptedMarkdownTables` and HTML `<table>` stripping to automatically un-table previously corrupted bullet lists and strip The Register `READ MORE` related-story blocks (e.g., _"United Airlines wants you to check in, not your chatbot"_).
- **Persistent Star/Unstar State & One-Time Seed Gating (`src/lib/db/reconcile.ts`, `src/components/UndoToast.tsx`, `src/app/page.tsx`, `src/app/api/items/route.ts`, `src/app/api/reading-list/route.ts`):**
  - Gated one-time seed star restoration in `reconcileUserData` behind persistent setting `reconcile_starred_seed_v1 = 'done'` so container restarts never re-star items the user intentionally unstarred.
  - Removed _"The CISO's Craft: Watchmaker or Gardener?"_ from `knownStarredTitles` and explicitly ensured it is unstarred and removed across `feed_items` and `reading_list`.
  - Stabilized the 5-second `UndoToast` countdown timer using `useRef` so parent state updates do not reset or cancel the timer, and switched `commitToggleStar`, `handleDropBacklogCandidate`, `handleDeclareBankruptcy`, and `handleDeleteItem` to commit mutations immediately to the API while using `onUndo` to restore if clicked.
  - Synchronized `PATCH /api/items`, `PATCH /api/reading-list`, and `DELETE /api/reading-list` across both `feed_items` and `reading_list` by ID, URL, and title.
- **Complete Saved & Research Item Content Healing (`src/lib/services/sync-engine.ts`):**
  - Enhanced `rehydrateAndCleanTargetedSources` to repair the 10 `feedly.newsletter.local` `reading_list` items that had swapped `title` and `source_context`, synthesize clean HTML from Markdown for items with empty Elementor layout wrappers, and populate full structured HTML and Markdown for all remaining unhydrated saved/research items (including _"The Luxury of Children"_) so 100% of saved items have complete content.
- **Foreign Affairs Promo & Topic Bar Stripping (`src/lib/utils/clean-article.ts`):**
  - Stripped Foreign Affairs `Topics & Regions:` blocks, `More by [Author]` links, trailing recommendation card blocks after `</article>`, and multi-card promo clusters in Markdown.

## [1.4.9] - 2026-11-13

### Security

- **XSS Sanitization (`src/lib/utils/clean-article.ts`):** Added `isomorphic-dompurify` allowlist sanitization to `cleanArticleHtml` before rendering in `ReaderView`.
- **SSRF Redirect & DNS Rebinding Guards (`src/lib/utils/ssrf.ts`, `src/lib/services/obsidian-sync.ts`):** Added `safeFetch` with manual redirect validation (5-hop cap) and `dns.lookup` private-IP rejection, and capped remote image downloads at 15 MB.
- **Middleware Loopback & FTS5 Hardening (`src/middleware.ts`, `src/app/api/items/route.ts`):** Gated `isLocalLoopback` on `AUTH_MODE=none` or `TRUST_LOCALHOST=true`, and quoted FTS5 search terms so operators are treated literally.

### Fixed

- **Server Crash Loop from Bundled `jsdom` Worker (`next.config.ts`):** Externalized `isomorphic-dompurify` and `jsdom` via `serverExternalPackages` so Next.js does not bundle `jsdom`'s sync-XHR worker `setTimeout(() => process.exit(0), 5000)` into the main server chunk.
- **Docker Healthcheck Latency (`src/app/api/health/route.ts`):** Deferred `reconcileFeedbackWithObsidian()` via `setImmediate` and cached `hygiene` full-table `LIKE` scans and `verifyDataInvariants()` for 5 minutes.
- **Docker Build Registry & Native Bindings (`Dockerfile`, `Dockerfile.test`):** Dropped `--prefer-offline` from `npm install` so fresh registry metadata is fetched while keeping Node 22's bundled `npm` for `better-sqlite3` native compilation and suppressing `npm` update notices.

### Changed

- **Dependencies (`bun.lock`):** Updated 15 semver-compatible packages (`next` `15.5.29`, `react`/`react-dom` `19.3.1`, `marked` `18.2.0`, `fast-xml-parser` `5.12.1`, `turndown` `7.2.5`, `@radix-ui/*`, `autoprefixer`, `postcss`, `prettier`).

## [1.4.8] - 2026-11-12

### Fixed

- **Content Cleaning & Publisher Front Matter Removal (`src/lib/utils/clean-article.ts`):**
  - Stripped Foreign Affairs issue dates (e.g. `November/December 2024`), publication timestamps, unicode author bylines, audio toolbars (`Audio: Listen to this article`), action bars (`Share | Save | Print | Download`), and author affiliation bio footers.
  - Generalized "READ MORE" related story section cleaners across both Markdown and HTML to catch bold headers (`**READ MORE:**`), bulleted story links, and container classes across The Register and other syndicators.
- **Substack & Tracking URL Normalization & Read State Preservation (`src/lib/services/link-cleaner.ts`, `src/lib/services/sync-engine.ts`):**
  - Enhanced `cleanUrl` to strip Substack and syndication tracking query parameters (`r`, `publication_id`, `post_id`) and normalize trailing slashes on pathname.
  - In `syncFeed`, indexed existing feed items by `guid`, `url`, `cleanUrl(url)`, and normalized `title` (per feed) to eliminate duplicate article insertions caused by fluctuating syndication parameters.
  - Removed unconditional unread remarking (`SET is_read = 0`) from startup hygiene sweeps and added deduplication preserving read status (`is_read = 1`).
- **Hydration Diagnostics & Markdown Fallback Synthesis (`src/app/api/items/[id]/hydrate/route.ts`, `src/components/ReaderView.tsx`):**
  - Added fallback HTML synthesis from existing Markdown via `marked` when web extraction returns empty tag soup (<50 chars plain text).
  - Provided clear diagnostic error details in 422 JSON response explaining when upstream origin servers block automated extraction or return insufficient content, prompting user to view the web original.

## [1.4.7] - 2026-11-12

### Fixed

- **Reconciliation & Maintenance Sweep SQL Exception Fixes (`src/lib/db/index.ts`, `src/lib/db/reconcile.ts`, `src/lib/services/sync-engine.ts`):**
  - Corrected `reading_list` cleanup queries across `db/index.ts` and `sync-engine.ts` from `WHERE item_id = 'welcome-guide'` to `WHERE id = 'welcome-guide'`, resolving unhandled `SqliteError: no such column: item_id` that prematurely aborted startup sweeps.
  - Wrapped `feedUrlFixes` updates in `reconcile.ts` with target-existence checks and item re-linking to prevent `SQLITE_CONSTRAINT_UNIQUE` collisions from halting feed reconciliation.
  - Hardened `syncSingleFeed` to auto-mute and zero error counts for unreachable feeds (`mdsec.co.uk`) immediately upon execution, ensuring manual "Check Feed" clicks in the UI never trigger 15-second timeouts.

## [1.4.6] - 2026-11-12

### Fixed

- **Unreachable Feed Auto-Healing & Muting (`src/lib/services/sync-engine.ts`, `src/lib/db/reconcile.ts`):**
  - Auto-healed permanently unreachable Cloudflare-blocked feed (`MDSec` / `https://www.mdsec.co.uk/feed/`) during maintenance sweeps by setting `is_muted = 1`, resetting `error_count = 0`, and clearing `last_error = NULL`.
  - Prevents worker thread connection timeouts (15s–20s) and error escalation during scheduled background sync cycles and manual feed checks while preserving all historical stored articles.

## [1.4.5] - 2026-11-11

### Added

- **Centralized Script Authentication & HTTP Client (`scripts/client.ts`):**
  - Created shared CLI client utility consolidating `resolveBaseUrl()`, `resolveAllowedEmail()`, and authenticated `authenticatedFetch()` across all operational scripts (`verify-deploy.ts`, `db-check.ts`, `db-backup.ts`, `rehydrate.ts`).
- **Silent Feed Degradation Indicators (`src/components/FeedSidebar.tsx`):**
  - Added visual amber warning indicator dots next to feeds in `FeedSidebar.tsx` when `errorCount >= 5`, surfacing degraded feeds with tooltip diagnostics directly in the daily triage reading view.

### Changed

- **Adaptive Exponential Sync Backoff (`src/lib/services/sync-engine.ts`):**
  - Enhanced background sync scheduling eligibility: feeds with `>= 5` errors back off to 6-hour polling; feeds with `>= 25` errors throttle to 24-hour daily polling.
  - Prevents persistent connection timeouts and worker thread stalls during scheduled sync cycles while preserving manual on-demand force-syncs.
- **Reading Scroll Position & Session Memory (`src/components/ReaderView.tsx`):**
  - Added non-intrusive client-side session scroll memory via `sessionStorage`, seamlessly restoring reading position when navigating between articles or tabs during deep reading sessions.

## [1.4.4] - 2026-11-11

### Fixed

- **MDSec Feed Cloudflare Protection & Stalled Sync Fix (`src/lib/services/feed-fetcher.ts`):**
  - Added `mdsec.co.uk` to `isCloudflareLikely`, ensuring feed requests send real browser User-Agent and `Accept-Language` headers rather than getting challenged or stalled into 15s timeouts by Cloudflare bot protection.
- **Universal Author Headshot & Avatar Stripping (`src/lib/utils/clean-article.ts`, `src/lib/utils/clean-article.test.ts`):**
  - Expanded author image removal from The Register to all publishers across both Markdown (`cleanArticleMarkdown`) and HTML (`cleanArticleHtml`).
  - Correctly strips author avatars, headshots, profile pictures, and Gravatar thumbnails while strictly preserving adjacent paragraph prose and inline content.
- **The Register Leading "READ MORE" Frontmatter Stripping (`src/lib/utils/clean-article.ts`, `src/lib/utils/clean-article.test.ts`):**
  - Replaced brittle header-level regex with generalized parsing matching `READ MORE` story list sections regardless of markdown heading depth, bullet character, or link wrapper.
  - Added HTML cleaner rules matching `<h3>READ MORE</h3>` and `<p><strong>READ MORE</strong></p>` story lists.
- **Foreign Affairs & Bugged Article Unread Queue Restoration (`src/lib/services/sync-engine.ts`):**
  - Added "The Luxury of Children" and reported bug articles to the startup rehydration and healing pipeline (`rehydrateAndCleanTargetedSources`), clearing stale/broken stubs and re-extracting readable content.
  - Automatically remarks repaired bug articles as unread (`is_read = 0`) so they immediately surface in the user's Unread queue for review.
- **Cloudflare Access Header Support for Database Maintenance Scripts (`scripts/db-check.ts`, `scripts/db-backup.ts`):**
  - Added `resolveAllowedEmail()` to automatically inject `CF-Access-Authenticated-User-Email` when `AUTH_MODE=cloudflare` is enabled, resolving HTTP 403 errors during local `bun run db:check` and `bun run db:backup` runs.

## [1.4.3] - 2026-11-09

### Fixed

- **The Register Author Headshots & Bylines Sanitization (`src/lib/utils/clean-article.ts`, `src/lib/utils/clean-article.test.ts`):**
  - Enhanced `cleanArticleMarkdown` and `cleanArticleHtml` to strip The Register author headshots (360x360 square avatars and `Reg ... editor/writer/reporter` alt text) along with inline author names, byline links, and titles (Bug 09/11/2026).
  - Preserved adjacent paragraph text so valid body paragraphs are never clipped when an author avatar precedes the article lead.
- **Empty HTML Tag Soup & Markdown Fallback (`src/components/ReaderView.tsx`, `src/lib/services/sync-engine.ts`):**
  - Hardened `ReaderView.tsx` content rendering to evaluate plain text length (`displayHtml.replace(/<[^>]*>/g, "").trim().length < 50`) rather than raw tag string length, guaranteeing seamless fallback to full Markdown when Readability returns empty tag stubs (e.g. Hospital On Call article).
  - Added an in-place maintenance heal in `sync-engine.ts` (`rehydrateAndCleanTargetedSources`) to detect and synthesize clean HTML from stored Markdown for articles affected by empty tag soup.
- **Truncated Article Teaser & Fallback Cascade Hardening (`src/lib/services/readability-extractor.ts`, `src/lib/services/sync-engine.ts`):**
  - Added Lowy Institute / The Informer newsletter markers to `softStubMarkers` in `isStubOrBlocked` and updated `readability-extractor.ts` to trigger fallback cascades whenever reading prose (excluding markdown image URLs and links) is under 400 characters, restoring full article bodies for dynamic client-rendered articles (e.g. Lowy Institute satellite article).
  - Enforced unread queue restoration (`is_read = 0`) across `sync-engine.ts` whenever broken or unextracted articles are healed during the maintenance sweep so resolved articles immediately re-appear in the user's Unread triage queue.

## [1.4.2] - 2026-11-07

### Fixed

- **Stats & Analytics Light Mode Editorial Sanctuary Compatibility (`src/components/StatsView.tsx`):**
  - Resolved missing light mode styling across StatsView by introducing dual-theme Tailwind classes across all modules.
  - Adapted active reading dwell metrics cards, queue clearance progress modules, 7-day velocity bar charts, topic distribution bars, and Stats for Nerds SQLite storage/telemetry tables to render with high contrast and legible typography across both warm paper (`bg-slate-50/50`, `bg-white`, `border-slate-200`, `text-slate-900`) and obsidian ink (`dark:bg-slate-900`, `dark:bg-slate-950`, `dark:border-slate-800`, `dark:text-white`).
- **Phantom "General" Category & Internal Welcome Guide Purge (`src/lib/db/index.ts`, `src/lib/services/sync-engine.ts`):**
  - Removed auto-seeding of synthetic `synapse-welcome` feed and `welcome-guide` internal article from `db/index.ts`, which previously forced a phantom "General" category containing 1 internal article.
  - Added automated cleanup migration in `db/index.ts` and `sync-engine.ts` (`rehydrateAndCleanTargetedSources`) to purge historical `synapse-welcome` and `welcome-guide` records from existing databases.
  - Restored natural first-run `OnboardingModal` triggering when 0 feeds exist in the user's database.

## [1.4.1] - 2026-11-07

### Added

- **Offline Research Notes & Tags Synchronization (`src/lib/services/offline-cache.ts`, `src/components/ReaderView.tsx`):**
  - Expanded `CachedArticle` and `OfflineMutation` to support `update_notes` and `update_tags` actions.
  - Added optimistic local caching in IndexedDB for draft research notes and tags so switching articles or navigating views while completely offline (e.g. in flight) retains notes immediately.
  - Wired `ReaderView.tsx` note and tag persistence into the offline queue when offline or if the network fetch fails.
- **Offline Queue-Aware Article Filtering (`src/lib/services/offline-cache.ts`, `src/app/page.tsx`):**
  - Added `readingQueueOnly` and `readingListOnly` filters to `getOfflineArticles` so that navigating between **Reading Queue**, **Deep Research**, **Starred**, **Unread**, and **Work** views while offline correctly scopes articles to the matching queue rather than returning an unfiltered dump.
- **Comprehensive Offline Engine Unit Test Suite (`src/lib/services/offline-cache.test.ts`):**
  - Added 5 automated unit tests covering article caching, preserving draft user notes against stale remote overwrites, queue-aware filtering, optimistic mutation queueing, and `PATCH /api/items` synchronization replay.

### Fixed

- **Offline Mutation Flushing 404 Endpoint Repair (`src/lib/services/offline-cache.ts`):**
  - Repaired `flushOfflineMutations` which previously attempted to call non-existent endpoints (`/api/items/${id}/read`, `/api/items/${id}/star`, `/api/items/${id}/work`), causing replay failures.
  - Unified all offline mutations (`toggle_read`, `toggle_star`, `toggle_work`, `update_notes`, `update_tags`) onto `PATCH /api/items`, which atomically updates both `feed_items` and `reading_list` in SQLite.
- **Reading List Star Toggle Offline Fallback (`src/app/page.tsx`):**
  - Added offline check and error fallback to `commitToggleStar` for items in the Reading List / Deep Research queue, enqueuing a mutation if network connectivity is absent.

## [1.4.0] - 2026-11-07

### Added

- **Unified Reading Queue & Expandable Sub-Queues (`src/components/FeedSidebar.tsx`, `src/components/ItemList.tsx`, `src/app/page.tsx`):**
  - Consolidated text backlogs into a single, expandable **Reading Queue** (`total/totalCap`) in the sidebar and mobile `Queue` tab (strictly excluding videos, which remain in **Watch Later**).
  - Added expandable sidebar sub-views and compact in-list segmented filtering for **All**, **Deep Research** (`reading_list`, sorted by date saved), and **Starred Articles** (`starred`, sorted by published date), plus a collapsible `+ URL` quick-save button.
  - Eliminated double-counting between `reading_list` and `starred` in `src/lib/db/reconcile.ts`, `src/app/api/reading-list/route.ts`, and `src/app/api/items/route.ts` so `Deep Research + Starred Articles = Reading Queue` with zero overlap.
- **Anti-Collector Backlog Digestion Engine (`src/lib/utils/backlog-nudges.ts`, `src/components/ItemList.tsx`, `src/components/WipCapModal.tsx`):**
  - **Triage Zero Deep Read Pivot Card:** Replaces the passive `"All caught up!"` empty state in Triage (`unread`) and feed views whenever saved backlog items exist in **Deep Research** or **Starred Articles**, surfacing the oldest unfinished item with age, estimated reading time, **Read Deeply Now** action, and 1-click **Drop** action.
  - **Interleaved Serendipity (Daily Vault Spotlight in Triage):** Pins a deterministic, daily-rotating `"From Your Vault · Saved Xd ago"` spotlight card at the top of Triage (`unread`) when saved items `>= 3` days old exist, with instant **Read Now**, **Drop**, and daily dismiss (`localStorage`) controls.
  - **Live WIP Capacity Badges & "One-In, One-Out" Gate Modal (`FeedSidebar.tsx`, `WipCapModal.tsx`):** Displays live `count/cap` badges on `Reading Queue`, `Deep Research` (default cap `10`), and `Starred Articles` (default cap `15`). When starring an article or saving to Deep Research at capacity, opens a frictionless "One-In, One-Out" gate modal offering to **Drop Oldest & Save This Instead**, **Read Oldest Item Now**, or **Save Anyway (Override Cap)**.
  - **14-Day Article Half-Life Decay & Stale Bankruptcy Sweep:** Automatically marks saved items `>= 14` days old with a `"Stale · Xd"` badge and subtle visual decay (`opacity-55`) across `Reading Queue`, `Deep Research`, `Starred Articles`, and `Watch Later`, accompanied by a top **Backlog Decay Banner** with a 1-click **Declare Bankruptcy (Clear X Stale)** action protected by the 5-second `UndoToast`.
  - **Configurable WIP & Decay Guardrails (`SettingsView.tsx`, `accessibility.ts`):** Added user-adjustable controls in Settings for Daily Vault Spotlight toggle (`enableTriageSpotlight`), Starred Articles WIP cap (`readLaterCap`), Deep Research WIP cap (`researchCap`), and Half-Life Decay threshold (`staleDaysThreshold`).

## [1.3.13] - 2026-11-06

### Fixed

- **The Register Front Matter & Tail Cleanup (Feedback 03/11/2026):**
  - Stripped author bylines with redundant markdown links, forum comment counters, publication timestamps (`Published Day DD Mon YYYY // HH:MM UTC`), Google preference promos, and leading `### READ MORE` related story lists across `cleanArticleMarkdown` and `cleanArticleHtml` in `clean-article.ts`.
  - Stripped trailing tag lists, comment links, and related story card embeds.
- **Extraction Hardening Against Next.js 404 Stubs (Feedback 03/11/2026):**
  - Hardened `readability-extractor.ts` to reject Next.js 404 templates (`NEXT_HTTP_ERROR_FALLBACK`) and empty markdown (< 50 chars) from masquerading as successful extractions, preventing false `is_full_fetched = 1` status.
  - Added automatic reset and live re-extraction in `rehydrateAndCleanTargetedSources()` within `sync-engine.ts` to heal previously poisoned 404 stubs.
  - Added fallback recovery card in `ReaderView.tsx` with direct browser launch and re-extraction trigger when content is pending.
- **Reading List & Work Backlog Generic Title Healing (Feedback 05/11/2026):**
  - Added `isGenericTitle()` filter in `src/app/api/reading-list/route.ts` and `ReaderView.tsx` so anchor text like "Read More", "Continue reading", and "Link" is never saved as the definitive article title.
  - Prioritized `extracted.title` for generic links and added automatic title healing in `rehydrateAndCleanTargetedSources()`.

## [1.3.12] - 2026-11-01

### Fixed

- **Empty Feeds Auto-Recovery & Feed URL Modernization:**
  - Added automatic historical backfill in `reconcileUserData()` to copy archive articles from seed database for feeds that currently have 0 items.
  - Healed 8 legacy/broken/redirected feed URLs (Graham Cluley, Schneier on Security, Slack Engineering, James Clear, Mark Manson, Wait But Why, Sketchplanations, Dan Wang) and trimmed title whitespace.
  - Relaxed the 3-year publication cutoff in `sync-engine.ts` for feeds with zero stored articles, allowing initial hydration for long-form/infrequent essayists.
  - Enhanced Cloudflare edge protection compatibility in `feed-fetcher.ts` by using standard browser User-Agent headers for known WAF-protected domains.

## [1.3.11] - 2026-11-01

### Added

- **Local CI Pipeline Verifier (`scripts/verify-ci.ts`, `bun run test:ci`):**
  - Added a unified pre-push CI test runner that replicates remote GitHub Actions checks locally: asserts frozen lockfile parity (`bun install --frozen-lockfile`), static type correctness (`bun x tsc --noEmit`), and full unit test execution (`bun test`).
  - Integrated `scripts/verify-ci.ts` into `synapse-tester` container profile in `docker-compose.yml`, mounting `package.json`, `bun.lock`, and `tsconfig.json` read-only to catch lockfile drift before pushing.

### Fixed

- **CI Dependency & Lockfile Drift Repair (`bun.lock`):**
  - Synchronized `bun.lock` following removal of redundant `@types/marked`, resolving `bun install --frozen-lockfile` failures on remote CI workflows.

## [1.3.10] - 2026-11-01

### Removed & Refactored

- **Purged Obsolete Admin Endpoints & Reset Scripts:**
  - Removed dangerous legacy reset route `POST /api/admin/reset-stats` and accompanying `scripts/db-reset-v1.ts` (along with `npm run db:reset-v1`) to safeguard user reading sessions and floor invariants against accidental truncation.
  - Removed obsolete one-time migration endpoints `POST /api/admin/import-reading-list` and `POST /api/admin/recalibrate-stats`.
  - Removed uncalled standalone handlers `POST /api/feeds/cleanup-shorts` (fully managed by internal `sync-engine.ts`) and `POST /api/feeds/health-check` (superseded by per-feed checks).
  - Consolidated HTML sanitization imports directly to `src/lib/utils/clean-article.ts` and deleted redundant shim `clean-html.ts`.
  - Pruned obsolete `@types/marked` dependency from `package.json` in favor of native `marked` v18 types.

## [1.3.9] - 2026-11-01

### Fixed & Hardened

- **Reading List Context & Title Mapping Realignment (`src/components/ReaderView.tsx`, `src/app/api/reading-list/route.ts`):**
  - Corrected parameter mapping when queuing links from `ReaderView.tsx`: passed the link anchor text as `title` and parent newsletter title (`item.title`) as `sourceContext` so research/work item feeds render accurately.
  - Added existing-record repair in `POST /api/reading-list`: when saving a link that already exists in the database but contains contaminated parent content or titles, the endpoint automatically re-extracts readable content from the target URL and resets the title and context.
  - Expanded in-place database hygiene in `sync-engine.ts` (`rehydrateAndCleanTargetedSources`) to detect and heal historical orphaned records where `source_feed_item_id` was null, restoring authentic article headlines (e.g. Nebulock GATES method) and stripping 50KB+ newsletter bodies.

## [1.3.8] - 2026-11-01

### Fixed & Hardened

- **Hyperlink Reading List & Work Backlog Isolation (`src/app/api/reading-list/route.ts`, `src/lib/services/sync-engine.ts`):**
  - Isolated saved hyperlinks from parent article content and title by enforcing strict URL parity checks (`cleanUrl(parent.url) === cleanedUrl`) across `GET` and `POST` handlers in `/api/reading-list`.
  - Hyperlinks saved from within articles or newsletters (via `ReaderLinkMenu`) now fetch and extract their own target page title and readability content independently instead of inheriting the parent newsletter's title and entire article HTML.
  - Implemented an automated database hygiene sweep in `sync-engine.ts` (`rehydrateAndCleanTargetedSources`) that detects contaminated historical `reading_list` entries where `rl.url != fi.url` and `(rl.title = fi.title OR rl.full_content_html = fi.full_content_html)` and heals them with clean standalone link titles and direct browser view cards.
  - Added visual confirmation toasts in `ReaderView.tsx` ("Saved link to Work Backlog" / "Saved link to Research Inbox") for instant tactile feedback when saving links from context menus.
  - Added comprehensive provenance isolation unit tests in `src/lib/services/reading-list.test.ts`.

## [1.3.7] - 2026-11-01

### Fixed & Hardened

- **Unified & Hardened User-Data Floor Invariants (`src/lib/db/reconcile.ts`, `src/lib/services/backup-service.ts`):**
  - Unified data floor invariant checking under a single source of truth (`checkDatabaseInvariants`), eliminating duplicate and diverging query logic between `reconcile.ts` and `backup-service.ts`.
  - Calibrated the default work items floor to `work >= 1` (reflecting active backlog items) and introduced dynamic environment variable overrides (`DATA_FLOOR_WORK`, `DATA_FLOOR_FEEDS`, `DATA_FLOOR_SESSIONS`, `DATA_FLOOR_STARRED`) with non-negative finite integer fallback parsing.
  - Resolved false-positive 503 Service Unavailable healthcheck errors and restored container healthcheck status to `healthy`.

## [1.3.6] - 2026-11-01

### Added

- **Automated Release & Daily-Anchor Backups (`src/lib/services/backup-service.ts`, `src/app/api/health/route.ts`):** Automatically creates an atomic `VACUUM INTO` snapshot whenever `APP_VERSION` increments, throttles post-sync snapshots to once every 6 hours, refuses to prune historical backups if user-data floors or file sizes drop, and always retains a `>=24h` daily anchor snapshot.
- **User-Data Floor Invariant Gates (`src/lib/db/reconcile.ts`, `scripts/verify-deploy.ts`):** Enforces floor invariants (`feeds >= 100`, `reading_sessions >= 3000`, `starred >= 150`, `work >= 5`) in `/api/health` and `bun run verify:deploy`.

## [1.3.5] - 2026-11-01

### Fixed

- **Idle-Tab Outlier Clamping & Full Sub-Chart Telemetry (`src/lib/db/reconcile.ts`, `src/app/api/stats/route.ts`):**
  - Clamped 41 runaway idle-tab sessions (`>1800s`) in `reading_sessions` to realistic word-count reading durations (max 30m per session), restoring authentic reading duration (~35.8h / ~299k words) instead of inflated multi-day idle tabs.
  - Joined `reading_sessions` to `feeds` across Category Breakdown, Written vs. Video Split, and Most-Read Feeds Leaderboard in `/api/stats`, populating all sub-charts with historical engaged reading counts and dwell time.
  - Restored `work_dispatched_at` timestamps on previously dispatched October work digest items so Dispatched (3) and Pending (2) queues reflect true workflow state.

## [1.3.4] - 2026-11-01

### Fixed

- **Reading Analytics & Telemetry Engine Restoration (`src/app/api/stats/route.ts`):**
  - Grounded authentic reading stats (`totalWordsRead`, `estimatedMinutesRead`, `engagedArticles`, `loggedSeconds`) directly in `reading_sessions` where all 3,234 user sessions are preserved, restoring 334+ hours of logged deep reading, 430 distinct articles, and 299,000+ words read.
  - Resolved Unix Epoch Seconds (`1791120684`) vs Milliseconds timestamp mismatch in `stats/route.ts` using `toEpochMs()`, restoring 7-day daily velocity charts and consecutive reading streak calculations.
  - Reconciled Obsidian literature notes count directly from the mounted vault (`/obsidian-vault/01 - Inbox/Synapse`).

## [1.3.3] - 2026-11-01

### Fixed & Hardened

- **Data Protection & Reconciliation Layer (`src/lib/db/reconcile.ts`, `src/lib/db/index.ts`):**
  - Permanently removed dangerous pre-boot backup overwrites that risked unlinking and replacing the active SQLite database on startup.
  - Implemented an idempotent data reconciliation engine on boot: ensures all reading list items tagged `read-later` or `feedly-import` maintain `is_starred = 1`, restores user-flagged Tesco Work Digest items across `feed_items` and `reading_list`, restores missing historical starred articles from host seed/backups, and syncs exported literature notes from the mounted Obsidian vault.
- **Unified Starred Query in Reader API (`src/app/api/items/route.ts`):**
  - Updated `GET /api/items` with `starredOnly=true` so that text article requests combine both `feed_items` and `reading_list` (where `is_starred = true`), ensuring all saved text articles and newsletters render seamlessly in "Read Later (Articles)".

## [1.3.2] - 2026-11-01

### Fixed

- **Resolved Unread Queue Inundation & Epoch Millisecond Mismatch:**
  - Fixed timestamp unit mismatch in `src/app/api/admin/reset-stats/route.ts` where second-based calculation (`Date.now()/1000 - 48*3600`) was compared against millisecond database timestamps (`published_at`, `created_at`), causing the SQL `CASE` check to evaluate as true for all historical articles and marking every article as unread.
  - Added automatic startup data reconciliation in `src/lib/db/index.ts` to restore `is_read = 1` for all articles with interaction records in `reading_sessions` (`read`, `skim`, `flick`), and safely archive unstarred/non-work historical items older than 48 hours as read.

## [1.3.1] - 2026-10-31

### Added

- **Save to Work Backlog Action on Floating Link Menu (`ReaderLinkMenu.tsx`):**
  - Added "Save to Work Backlog" button with `Briefcase` icon to the floating link popover menu in `ReaderLinkMenu.tsx`.
  - Wired link menu action in `ReaderView.tsx` to `handleSaveLinkToReadingList(url, text, true)` and updated `POST /api/reading-list` to support `isWork: true` on both new and existing items so links clicked in newsletters (e.g. DEW) immediately route into the work digest backlog.

### Fixed

- **Inline Video Embed Stabilization & Overlay Elimination (`ReaderView.tsx`, `clean-article.ts`, `globals.css`):**
  - Resolved floating/hovering video overlay issue on scroll in Ars Technica and publisher articles by unwrapping `ars-video-container` and neutralizing escaped `class="absolute"` / `fixed` styling on YouTube iframes in `clean-article.ts`.
  - Styled `.reader-content iframe` in `globals.css` with a stable `width: 100% !important; aspect-ratio: 16 / 9; max-width: 100% !important;` so inline videos always retain responsive dimensions and never collapse or detach.
  - Scoped the top hero video player in `ReaderView.tsx` strictly to genuine video feeds and video items (`mediaType === 'video'` or `videoId`), ensuring text articles with inline video clips preserve their clips in their natural editorial context.
- **Leading Newsletter Sponsor & Banner Stripping (`clean-article.ts`):**
  - Stripped leading newsletter sponsor cards (e.g. OnlyCFO Brex promo) and accompanying sponsor banner images across both `cleanArticleMarkdown` and `cleanArticleHtml`.
- **Leading Publication Front Matter & Metadata Stripping (`clean-article.ts`):**
  - Stripped leading author bylines with profile links, standalone comments counter links, share/print action bars, and issue volume markers across Markdown and HTML cleaners (e.g. Foreign Affairs articles like "Putin's Strategy Is Working"), delivering a clean single-line slug and heading before article prose.
- **Dark Reading Feed URL Healing & 2005 Article Purge (`sync-engine.ts`):**
  - Healed legacy/broken Dark Reading feed URLs in SQLite to the official HTTPS endpoint `https://www.darkreading.com/rss.xml`.
  - Purged corrupted 2005 historical items ("Last Days of The True Tiger Blog!!", "Scandalous on Road") during database maintenance sweep.
  - Enforced a strict 3-year publication date guard in `syncFeed` to prevent ancient archived syndication items from ever flooding the unread feed.

### Added

- **Hardware-Bound WebAuthn Passkeys & RFC 9449 DPoP Token Defense:**
  - Implemented RFC 9449 DPoP (Demonstrating Proof-of-Possession at the Application Layer) verification engine in `src/lib/security/dpop.ts` and integrated into `src/middleware.ts`, preventing exfiltrated `SYNAPSE_API_KEY` bearer tokens from being replayed from untrusted hosts.
  - Added native DPoP client proof signing to the bundled Synapse Model Context Protocol server (`scripts/mcp-server.ts`) via `--dpop` CLI flag and `SYNAPSE_DPOP=true`.
  - Added Cloudflare Access cryptographic JWT assertion verifier in `src/lib/security/cf-access.ts` to validate edge signatures against Cloudflare JWKS when `CF_ACCESS_TEAM_NAME` is configured.
  - Added comprehensive test suites in `src/lib/security/dpop.test.ts` verifying signature validity, method/URI validation, tamper resistance, and expiration windows.
  - Documented enterprise-grade 1-tap biometric passkey login via Google/GitHub SSO and phishing-resistant FIDO2 MFA in `deploy/cloudflare/CLOUDFLARE_ZERO_TRUST.md` and updated `API.md`.

## [1.2.3] - 2026-10-29

### Fixed

- **Resolved Cross-Origin Image Suppression & Broken Asset Ergonomics:**
  - Enforced `referrerpolicy="no-referrer"` across all article `<img>` elements in `cleanArticleHtml` to bypass CDN hotlink and referer blocks on third-party publishers (WordPress, Substack, Medium).
  - Remapped Cloudflare-blocked Marginal Revolution image mirrors of Adam Nash's Census wealth chart (`us-household-median-net-worth-by-age-2024-3.webp` ➔ `.jpg`) to the unblocked original source across both HTML and Markdown cleaners.
  - Implemented an editorial broken-image fallback card with a direct `"Open original image ↗"` link in `ReaderView.tsx` so users are never left with broken or missing media.
  - Added in-place hygiene rehydration in `sync-engine.ts` targeting affected items.

## [1.2.2] - 2026-10-28

### Changed

- **Extended Evaluation Window to 90 Days & Enforced Strict Volume Floors:**
  - Extended the audit lookback window from 30 days to 90 days (3 months) to accurately assess sustained publication and engagement patterns.
  - Implemented a strict volume floor: feeds publishing fewer than 15 articles in 90 days ($< 1.25$ articles/week) are **strictly exempt** from Loud Exhaustion and Skim & Flick flags, completely safeguarding high-value, low-frequency specialist blogs and essayists (_Wait But Why_, _Dan Wang_, _SpecterOps_, _The DFIR Report_, _37signals_).
  - Raised the Loud Exhaustion threshold to require $\ge 25$ articles in 90 days with $\le 7\%$ engaged read rate and 0 starred items, cutting false positives down from 96 to 13 focused, high-volume/low-engagement culprits (_The Hacker News_, _Dark Reading_, _Malwarebytes_, _Recorded Future_).
  - Restricted Dormant / Failing classification to feeds with $\ge 10$ consecutive network/fetch errors, exempting healthy quiet publications that post infrequently.

## [1.2.1] - 2026-10-28

### Fixed

- **Feed Audit SQLite Timestamp Type Binding Fix (`/api/feeds/audit`):**
  - Resolved `SQLite3 can only bind numbers, strings, bigints, buffers, and null` error when querying 30-day article velocity in `src/lib/services/feed-audit.ts` by passing integer seconds timestamp (`Math.floor(Date.now() / 1000) - 30 * 86400`) instead of raw JavaScript `Date` object.
- **Calibrated Fatigue & Noise Heuristics (`feed-noise.ts`):**
  - Calibrated Loud Exhaustion threshold to $\le 7\%$ engaged read rate for high-volume feeds ($\ge 20$ articles), accurately identifying feeds like **The Hacker News** (259 articles, 3.8% engaged reads, 0 saves).
  - Refined Skim & Flick threshold to capture feeds with critically low reading dwell time ($< 10$s average across $\ge 8$ reads, $\le 8\%$ engaged), accurately identifying feeds like **Dark Reading** (110 articles, 5s average dwell time, 0 saves).
  - Preserved healthy status for feeds with high engaged dwell times and saved articles like **BleepingComputer** (206s average dwell, 1 save) and **The Register** (30s average dwell, 1 save).

## [1.2.0] - 2026-10-28

### Added

- **Feed Signal vs. Noise Audit & Pruning Recommendations Engine:**
  - Added deterministic heuristic evaluator `evaluateFeedNoise` (`src/lib/utils/feed-noise.ts`) and background audit service `getFeedAuditRecommendations` (`src/lib/services/feed-audit.ts`) to identify loud, low-signal, or duplicated feeds causing triage fatigue.
  - Classified candidates into four diagnostic categories:
    - **Loud Exhaustion:** High publication volume ($\ge 12$ recent or $\ge 20$ total items) with 0 engaged reads ($\ge 30$s dwell) and 0 stars.
    - **Redundant Wire:** High story duplication overlap ($\ge 45\%$) where other outlets were read instead.
    - **Skim & Flick Only:** Consistent quick dismissals ($< 12$s average dwell) without depth.
    - **Dormant / Failing:** Inactive for $\ge 90$ days or $\ge 6$ consecutive fetch errors.
  - Added `GET /api/feeds/audit` endpoint exposing candidate diagnostic verdicts, fatigue index scores (0–100), dwell statistics, and managed exceptions.
  - Added dedicated **"Feed Audit"** tab in `FeedManagerView` (`src/components/FeedManagerView.tsx`) with real-time candidate badges, full diagnostic evidence cards, one-click Unsubscribe, Mute/Pause Sync, and Whitelist (Keep) actions.
  - Added **Feed Signal vs. Noise Audit** telemetry card in `StatsView` (`src/components/StatsView.tsx`) with deep-link navigation directly into the Feed Manager Audit tab.
  - Added `isMuted` and `isAuditWhitelisted` columns to `feeds` SQLite table with automatic startup migrations (`src/lib/db/index.ts` and `src/lib/db/schema.ts`).
  - Added muted feed exemption in `syncSingleFeed` (`src/lib/services/sync-engine.ts`) to immediately bypass background network fetching for muted subscriptions.
  - Added comprehensive unit tests in `src/lib/utils/feed-noise.test.ts` verifying all diagnostic branches, specialist blog exemptions, and fatigue score boundaries.

## [1.1.5] - 2026-10-28

### Fixed

- **WordPress Kadence Inline CSS & Empty-Alt Image Preservation (Feedback `769dcf80`):**
  - Stripped unwrapped WordPress Kadence inline CSS rules (`.kt-inside-inner-col{...}`, `.kadence-column...{...}`, `@media all and (...){...}`) across `cleanArticleMarkdown`, `cleanArticleHtml`, and `extractSnippet` in `clean-article.ts` and `feed-fetcher.ts`, plus Malwarebytes Scam Guard trailing promotional blocks.
  - Added negative lookbehind `(?<!!)` to empty-link removal in `cleanArticleMarkdown` so Markdown images with empty alt text (`![](https://...)`) are preserved instead of being stripped down to bare `!` characters across 148 articles.
- **YouTube Iframe `referrerpolicy` Attribute Injection & Malformed Tag Repair (Feedback `712cfe23`):**
  - Fixed `<iframe` `referrerpolicy` injection in `cleanArticleHtml` (`clean-article.ts`) so `referrerpolicy="strict-origin-when-cross-origin"` is inserted _inside_ the opening `<iframe ...>` tag before `>` instead of after `>`.
  - Added automatic repair for malformed unclosed parent tags preceding `<iframe` (e.g., Ars Technica `<div class="relative"<iframe`) and healed previously stored `> referrerpolicy="strict-origin-when-cross-origin"` text leaks.
  - Deduped inline YouTube `<iframe>` embeds in `ReaderView.tsx` when the same `effectiveVideoId` is already rendered in the top hero video player.
- **Lowy Institute / The Interpreter Sanity.io SVG Wordmark & Title Deduplication (Feedback `ff5206e1`):**
  - Stripped Sanity.io SVG wordmarks (`269x44.svg`, `31-bligh.svg`, `[![Image 3: The Interpreter](...)](...)|<Title>`) and newline-joined duplicate titles (`<p>Title\nBody...</p>`) in `cleanArticleMarkdown` and `cleanArticleHtml`.
  - Stripped Lowy Institute tail sections (`About the author`, `Topics`, `## The Interpreter on ...`, `## More on ...`, `## Subscribe to`, `### Lowy Institute`, and cookie consent banners).
- **Feed Sync Health & YouTube 404 Fallback Resilience:**
  - Exempted the synthetic `synapse-welcome` (`synapse.local`) onboarding feed from network fetching in `sync-engine.ts`.
  - Added `/channel/UC.../videos` `ytInitialData` fallback in `feed-fetcher.ts` when YouTube's `/feeds/videos.xml` Atom endpoint returns `HTTP 404/400/5xx`, plus automatic browser User-Agent retry on `HTTP 403` and legacy feed URL auto-healing (`Marginal REVOLUTION`, `Trend Micro`).
- **Automated Startup Hygiene, Feedback Sync & Zero-`curl` Verification (`/api/health` & `verify:deploy`):**
  - Updated `/api/health` (`src/app/api/health/route.ts`) to automatically run `reconcileFeedbackWithObsidian()` and a one-time version-keyed in-place database hygiene sweep (`rehydrateAndCleanTargetedSources`) when a new `APP_VERSION` boots, exposing live `hygiene` metrics (`referrerLeaks`, `cssSnippetLeaks`, `openFeedbackCount`) verified by `bun run verify:deploy` (`scripts/verify-deploy.ts`).

## [1.1.4] - 2026-10-26

### Fixed

- **Catastrophic Regex Backtracking (ReDoS) Resolution:** Fixed nested quantifier pattern in Lowy Institute byline regex in `clean-article.ts` that caused the Node.js event loop to freeze at 100% CPU during background feed ingestion, failing health checks and causing mobile timeouts.

## [1.1.3] - 2026-10-26

### Fixed

- **Curated Queues Story Grouping Exemption:** Completely exempted curated reading queues (`isSavedView`: Research Inbox `reading_list`, Read Later `starred`, Watch Later `watch_later`, and Work `work`) from story clustering in `ItemList.tsx` and `page.tsx`. Hand-curated items remain individually visible without being hidden under primary article clusters.
- **Story Grouping Clustering Calibration:** Hardened `clustering.ts` to eliminate false-positive groupings:
  - Disallowed clustering items originating from the same feed (`itemA.feedId === itemB.feedId`).
  - Enforced a strict 48-hour publication timestamp window (`Math.abs(dateA - dateB) <= 48h`). Articles without verifiable timestamps are never grouped.
  - Significantly expanded domain stop words (`ai`, `models`, `agents`, `architecture`, `software`, `performance`, `benchmarks`, `security`, `policies`, `testing`, `analytics`, `systems`, etc.).
  - Replaced overly loose 1-keyword/4-content-word matching with high-confidence thresholds (requiring 3+ shared distinctive title keywords, verified in content, with >= 8 shared distinctive content tokens).
- **Lowy Institute / The Interpreter Content Cleaning & Deduplication:**
  - Stripped publication logos, brand headers, and wordmark images across Markdown (`![The Interpreter]`, `Image: The Interpreter`) and HTML in `clean-article.ts`.
  - Added author byline cleaners supporting linked author cards (`[Author](url)`), multi-author rows, date formats, and audio toolbars (`Listen Copy link`).
  - Added automated paragraph deduplication in `cleanArticleMarkdown` and `cleanArticleHtml` to remove repeated standfirst lead summaries, adjacent duplicate paragraphs, and redundant pullquotes.

## [1.1.2] - 2026-10-24

### Fixed

- **Touch Navigation & Quick "Save to Research" Interruption:** Added `touchmove` drag detection with an 8px movement threshold to cancel long-press timers immediately during touch scrolling, increased deliberate long-press delay to 750ms, ignored clicks/touches on `<img>` elements, auto-dismissed the link menu on container scrolling, and added a full-screen tap-outside backdrop overlay to `ReaderLinkMenu.tsx`.
- **YouTube Embed Player Error 153:** Resolved cross-origin iframe rejection by upgrading global document referrer policy from `no-referrer` to `strict-origin-when-cross-origin` in `layout.tsx`, explicitly specifying `referrerPolicy="strict-origin-when-cross-origin"` on YouTube embed iframes in `ReaderView.tsx`, and enforcing the policy on sanitized article HTML in `clean-article.ts`.

## [1.1.1] - 2026-10-24

### Fixed

- **Foreign Affairs Stub Detection & Escalation:** Added magazine issue promo teasers (`"new issue out"`, `"more by "`, and short articles dominated by author credentials) to `isStubOrBlocked` in `readability-extractor.ts`, triggering fallback cascades (Jina Reader and Wayback Machine) so full article body text is extracted.
- **Obsidian Feedback Sync Reversion Guard:** Fixed bidirectional status sync in `src/app/api/feedback/route.ts` so `PATCH` updates both SQLite and the mounted Obsidian `Feedback-Log.md`, and `GET` never reverts `implemented` items back to `open`.
- **Commit Hash Link Accuracy:** Pointed the `GIT_COMMIT` fallback in `src/lib/version.ts` to the v1.1.0 release commit (`6777148`).

## [1.1.0] - 2026-10-24

### Added

- **Interactive Git Commit & Project Links:** Linked the commit badge in `GuideModal.tsx` and `FeedSidebar.tsx` directly to the corresponding GitHub commit page, and added a direct link to the GitHub project repository in the Guide Modal footer.
- **Enterprise Cloudflare Zero Trust Documentation:** Added comprehensive deployment architecture, dual-layer validation mechanics, mobile PWA cookie preservation (`crossOrigin="use-credentials"`), AI Service Token usage, and troubleshooting matrix in `deploy/cloudflare/CLOUDFLARE_ZERO_TRUST.md` and `API.md`.

### Fixed

- **In-Body Article Figures & Charts Visibility:** Scoped `.reader-content.hide-hero-images` in `globals.css` strictly to direct-child lead elements (`> img:first-child`, `> figure:first-child`, `> div:first-child > figure`) and hero classes, preventing indiscriminate suppression of Substack and CMS embedded `<figure>` and `<picture>` charts.
- **Header Image Preference Default:** Adjusted `DEFAULT_A11Y_SETTINGS.hideHeaderImages` default to `false` in `accessibility.ts` so article figures and diagrams render by default without accidental hiding.
- **Cross-Origin Referrer Protection:** Injected `<meta name="referrer" content="no-referrer">` into the document `<head>` in `layout.tsx`, preventing third-party CDNs and media hosts from blocking embedded images based on custom domain referrers.

## [1.0.1] - 2026-10-23

### Fixed

- **Open Source Licensing Parity:** Removed outdated "All rights reserved" notice from the sidebar footer in `FeedSidebar.tsx` to align with the open-source MIT License; linked copyright text to project repository and added direct link to `LICENSE`.
- **Feedback Privacy Transparency:** Added explicit "100% Local & Private" isolation assurance indicator to the History view in `FeedbackModal.tsx`, confirming feedback stays strictly on local SQLite and Obsidian storage with zero remote telemetry.

## [1.0.0] - 2026-10-23

### Initial Open Source Release

- **Dual-Surface Reading Platform:** Human-centered distraction-free reading sanctuary paired with an agentic headless API and Model Context Protocol (MCP) server.
- **Editorial Sanctuary Typography:** Self-hosted OpenDyslexic (`public/fonts/open-dyslexic.woff`), serif, and sans typography modes with real-time slider controls for font size, line spacing, and column width.
- **Attention Dwell Telemetry:** Accurate reading time measurement against words read with automatic pause on background tab switch or 60s inactivity watchdog.
- **Multi-Device Responsive Breakpoints:** 3-tier adaptive layouts across Mobile (<768px single-pane with bottom navigation bar), Tablet (768px–1279px 2-pane split with slide-over drawer), and Desktop (≥1280px 3-pane with draggable splitters).
- **Mobile PWA & Offline Sync:** Standalone iOS Safari/Android Chrome installation, offline service worker caching, thumb-driven triage bars, and cross-device synchronization.
- **Obsidian & Markdown Export:** 1-click note export with YAML frontmatter, automatic asset downloading, and relative link rewriting directly into mounted `/obsidian-vault`, falling back to browser `.md` download.
- **Dual-Pool Background Synchronization Engine:** Isolated worker pools segregating high-throughput RSS feeds (8 workers, 25m interval) from rate-limited YouTube channels (2 workers, 2h interval).
- **Full-Text FTS5 Search & Deduplication:** SQLite FTS5 search across title, snippet, and content with automated URL canonicalization and GUID deduplication.
- **Dual-Mode Feedback Routing:** Integrated feedback modal supporting local private backlog storage and upstream GitHub issue generation.
- **Security & Zero Trust Hardening:** Comprehensive SSRF guards (RFC 1918, RFC 3927, CGNAT, Docker bridge), Cloudflare Zero Trust tunnel support, WebAuthn passkey policies, and pre-shared service token authentication for AI agents.
- **Automated Container Publishing:** Multi-arch GitHub Container Registry (GHCR) build and push workflow on release tags and main updates.
