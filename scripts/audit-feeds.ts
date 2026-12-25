/**
 * Synapse Full RSS Feed Extraction Audit (2 articles per source)
 * Samples the 2 latest articles from every non-YouTube RSS feed (~176 articles)
 * and classifies extraction health, structural front-matter noise, and broken images.
 * Usage: bun run audit:feeds
 */

import { authenticatedFetch, resolveBaseUrl } from "./client";

type AuditStatus =
  | "FULL_OK"
  | "FRONT_MATTER_NOISE"
  | "BROKEN_IMG"
  | "RSS_TRUNCATED_UNHYDRATED"
  | "EXTRACTION_BOILERPLATE"
  | "HARD_PAYWALL"
  | "EMPTY";

interface FeedAuditEntry {
  feedId: string;
  feedTitle: string;
  category: string;
  autoFullFetch: boolean;
  status: AuditStatus;
  sampleId?: string;
  sampleTitle?: string;
  sampleUrl?: string;
  isFullFetched?: boolean;
  mdLen: number;
  htmlLen: number;
  reason?: string;
  headPreview?: string;
}

const PAYWALL_RE =
  /(?:this post is for paid subscribers|subscribe to continue reading|already a paid subscriber|become a paid subscriber|sign in to read the full|members-only story|subscriber-only)/i;
const TRUNCATED_RE =
  /(?:appeared first on|continue reading|read the full|\[\.\.\.\]|\[…\])/i;
const BOILERPLATE_RE =
  /(?:'s avatar|substackcdn\.com\/image\/fetch\/[^"']*w_(?:32|36|40),h_(?:32|36|40)|referrerpolicy=["']>|@media\s+[^{]+\{|\b(?:listen|watch(?:\s+and\s+listen)?|subscribe|download|follow)\s+(?:on|via|to|in)\s+(?:apple\s+podcasts?|spotify|youtube|rss|pocket\s+casts?|overcast|google\s+podcasts?)\b|source=post_page---byline)/i;
const COMMENTS_ONLY_HEAD_RE =
  /^(?:\s*(?:print|comments)\b[\s\S]{0,120})?(?:<h[1-6][^>]*>\s*comments\s*<\/h[1-6]>|commentid=|permalink to this comment)/i;
const NAV_KW_RE =
  /\b(?:home|about|blog|news|sign\s*in|log\s*in|subscribe|search|archive|demo|contact|products|solutions|categories|menu|skip\s+to)\b/i;
const LEADING_ACTION_RE =
  /^(?:share|print|save|listen|copy\s+link|sign\s*in|log\s*in|get\s+a\s+demo|subscribe|read\s+more:?|skip\s+to(?:\s+main)?\s+content|published\s+[a-z]+\s+\d{1,2}\s+[a-z]+\s+\d{4}|\d+\s*min\s*read)$/i;

function normalizeTitle(s: string): string {
  return s.toLowerCase().replace(/[^a-z0-9]+/g, " ").trim();
}

function detectBrokenImg(html: string): string | null {
  const imgs = html.match(/<img\b(?:[^>"']|"[^"]*"|'[^']*')*>/gi) || [];
  for (const tag of imgs) {
    if (!/\bsrc\s*=\s*(?:"[^"]+"|'[^']+'|[^\s>"']+)/i.test(tag)) {
      return "<img> missing src attribute";
    }
    if (/src\s*=\s*["']data:image\/svg\+xml/i.test(tag)) {
      return "<img> uses data:image/svg+xml placeholder";
    }
  }
  return null;
}

function detectFrontMatterNoise(html: string, title: string): string | null {
  const head = html.slice(0, 1800);

  // 1. Leading <ul>/<ol> nav menu list with >= 3 short links in the head
  const listMatch = head.match(/<(?:ul|ol)\b[^>]*>([\s\S]{0,1600}?)<\/(?:ul|ol)>/i);
  if (listMatch && listMatch.index !== undefined && listMatch.index < 900) {
    const beforePlain = head
      .slice(0, listMatch.index)
      .replace(/<[^>]+>/g, " ")
      .replace(/\s+/g, " ")
      .trim();
    if (beforePlain.length < 180) {
      const lis = [...listMatch[1].matchAll(/<li\b[^>]*>([\s\S]*?)<\/li>/gi)];
      if (lis.length >= 3) {
        const texts = lis.map((m) =>
          m[1].replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim()
        );
        const linkCount = lis.filter((m) => /<a\b/i.test(m[1])).length;
        const avgLen =
          texts.reduce((sum, t) => sum + t.length, 0) / texts.length;
        const kwHits = texts.filter((t) => NAV_KW_RE.test(t)).length;
        if (linkCount / lis.length >= 0.75 && (avgLen < 32 || kwHits >= 2)) {
          return `Leading nav/menu list (${lis.length} items, kwHits=${kwHits}, avgLen=${avgLen.toFixed(0)}): ${texts.slice(0, 4).join(" | ")}`;
        }
      }
    }
  }

  // 2. Duplicate leading <h1>/<h2> matching article title
  const hMatch = head.match(/<h[1-2]\b[^>]*>([\s\S]*?)<\/h[1-2]>/i);
  if (hMatch && hMatch.index !== undefined && hMatch.index < 450 && title) {
    const hText = normalizeTitle(hMatch[1].replace(/<[^>]+>/g, " "));
    const tNorm = normalizeTitle(title);
    if (tNorm.length >= 8 && hText === tNorm) {
      return `Duplicate leading heading matches title`;
    }
  }

  // 3. Standalone leading action/meta chrome (<p>, <a>, <span>, <h3>)
  const firstBlocks = [
    ...head.slice(0, 1000).matchAll(/<(?:p|h[3-6]|span|a)\b[^>]*>([\s\S]{1,120}?)<\/(?:p|h[3-6]|span|a)>/gi),
  ];
  for (const b of firstBlocks.slice(0, 6)) {
    const txt = b[1].replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim();
    if (LEADING_ACTION_RE.test(txt)) {
      return `Leading action/meta chrome: "${txt}"`;
    }
  }

  return null;
}

async function main() {
  const baseUrl = resolveBaseUrl();
  console.log(`\n🔎 Auditing 2 latest articles per non-YouTube RSS feed on ${baseUrl}...\n`);

  const feedsRes = await authenticatedFetch("/api/feeds", {}, "Synapse-Feed-Audit/2.0");
  if (!feedsRes.ok) {
    console.error(`Failed to fetch /api/feeds: HTTP ${feedsRes.status}`);
    process.exit(1);
  }
  const feedsJson = await feedsRes.json();
  const allFeeds: any[] = Array.isArray(feedsJson) ? feedsJson : feedsJson.feeds || [];
  const rssFeeds = allFeeds.filter((f) => (f.feedType || "rss") !== "youtube");

  const results: FeedAuditEntry[] = [];

  for (const feed of rssFeeds) {
    const itemsRes = await authenticatedFetch(
      `/api/items?feedId=${encodeURIComponent(feed.id)}&limit=2&summary=true`,
      {},
      "Synapse-Feed-Audit/2.0"
    );
    if (!itemsRes.ok) {
      results.push({
        feedId: feed.id,
        feedTitle: feed.title,
        category: feed.category || "Uncategorized",
        autoFullFetch: Boolean(feed.autoFullFetch),
        status: "EMPTY",
        mdLen: 0,
        htmlLen: 0,
        reason: `HTTP ${itemsRes.status}`,
      });
      continue;
    }

    const itemsJson = await itemsRes.json();
    const list: any[] = Array.isArray(itemsJson) ? itemsJson : itemsJson.items || [];
    if (list.length === 0) {
      results.push({
        feedId: feed.id,
        feedTitle: feed.title,
        category: feed.category || "Uncategorized",
        autoFullFetch: Boolean(feed.autoFullFetch),
        status: "EMPTY",
        mdLen: 0,
        htmlLen: 0,
        reason: "0 articles stored",
      });
      continue;
    }

    for (const summaryItem of list) {
      const detailRes = await authenticatedFetch(
        `/api/items/${encodeURIComponent(summaryItem.id)}`,
        {},
        "Synapse-Feed-Audit/2.0"
      );
      const detailJson = detailRes.ok ? await detailRes.json() : { item: summaryItem };
      const item = detailJson.item || detailJson;
      const html: string = item.fullContentHtml || "";
      const md: string = item.fullContentMarkdown || "";
      const isFull = Boolean(item.isFullFetched);

      let status: AuditStatus = "FULL_OK";
      let reason: string | undefined;

      const brokenImg = detectBrokenImg(html);
      const fmNoise = detectFrontMatterNoise(html, item.title || "");

      if (PAYWALL_RE.test(html) || PAYWALL_RE.test(md)) {
        status = "HARD_PAYWALL";
        reason = "Publisher subscription gate detected";
      } else if (BOILERPLATE_RE.test(html)) {
        status = "EXTRACTION_BOILERPLATE";
        reason = "Avatar/badge/byline/CSS leak detected in HTML";
      } else if (
        COMMENTS_ONLY_HEAD_RE.test(html.slice(0, 600)) ||
        COMMENTS_ONLY_HEAD_RE.test(md.slice(0, 600))
      ) {
        status = "EXTRACTION_BOILERPLATE";
        reason = "Comments-only extraction detected at article head";
      } else if (brokenImg) {
        status = "BROKEN_IMG";
        reason = brokenImg;
      } else if (fmNoise) {
        status = "FRONT_MATTER_NOISE";
        reason = fmNoise;
      } else if (!isFull && (md.length < 1200 || TRUNCATED_RE.test(md) || !feed.autoFullFetch)) {
        status = "RSS_TRUNCATED_UNHYDRATED";
        reason = `isFullFetched=false, autoFullFetch=${Boolean(feed.autoFullFetch)}, mdLen=${md.length}`;
      } else if (md.length < 300 && html.replace(/<[^>]+>/g, "").trim().length < 300) {
        status = "RSS_TRUNCATED_UNHYDRATED";
        reason = `Very short body (${md.length} chars)`;
      }

      results.push({
        feedId: feed.id,
        feedTitle: feed.title,
        category: feed.category || "Uncategorized",
        autoFullFetch: Boolean(feed.autoFullFetch),
        status,
        sampleId: item.id,
        sampleTitle: item.title,
        sampleUrl: item.url,
        isFullFetched: isFull,
        mdLen: md.length,
        htmlLen: html.length,
        reason,
        headPreview:
          status === "FRONT_MATTER_NOISE" || status === "BROKEN_IMG"
            ? html.slice(0, 240).replace(/\s+/g, " ")
            : undefined,
      });
    }
  }

  const counts: Record<AuditStatus, number> = {
    FULL_OK: 0,
    FRONT_MATTER_NOISE: 0,
    BROKEN_IMG: 0,
    RSS_TRUNCATED_UNHYDRATED: 0,
    EXTRACTION_BOILERPLATE: 0,
    HARD_PAYWALL: 0,
    EMPTY: 0,
  };
  for (const r of results) counts[r.status]++;

  console.log(
    `Audited ${results.length} articles across ${rssFeeds.length} RSS feeds (${allFeeds.length - rssFeeds.length} YouTube feeds skipped):`
  );
  console.log(`  ✅ FULL_OK:                  ${counts.FULL_OK}`);
  console.log(`  🧭 FRONT_MATTER_NOISE:       ${counts.FRONT_MATTER_NOISE}`);
  console.log(`  🖼️  BROKEN_IMG:               ${counts.BROKEN_IMG}`);
  console.log(`  🧹 EXTRACTION_BOILERPLATE:   ${counts.EXTRACTION_BOILERPLATE}`);
  console.log(`  ⚠️  RSS_TRUNCATED_UNHYDRATED: ${counts.RSS_TRUNCATED_UNHYDRATED}`);
  console.log(`  🔒 HARD_PAYWALL:             ${counts.HARD_PAYWALL}`);
  console.log(`  📭 EMPTY:                    ${counts.EMPTY}`);

  const flagged = results.filter((r) => r.status !== "FULL_OK");
  if (flagged.length > 0) {
    console.log(`\nFlagged articles (${flagged.length}):`);
    for (const f of flagged) {
      console.log(
        `  [${f.status}] ${f.feedTitle} — "${(f.sampleTitle || "").slice(0, 55)}" (md=${f.mdLen}) — ${f.reason || ""}`
      );
      if (f.headPreview) {
        console.log(`     HEAD: ${f.headPreview}`);
      }
    }
  }
}

main();
