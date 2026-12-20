/**
 * Synapse Full RSS Feed Extraction Audit
 * Samples the latest article from every non-YouTube RSS feed and classifies extraction health.
 * Usage: bun run audit:feeds
 */

import { authenticatedFetch, resolveBaseUrl } from "./client";

type AuditStatus =
  | "FULL_OK"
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
  sampleTitle?: string;
  sampleUrl?: string;
  isFullFetched?: boolean;
  mdLen: number;
  htmlLen: number;
  reason?: string;
}

const PAYWALL_RE =
  /(?:this post is for paid subscribers|subscribe to continue reading|already a paid subscriber|become a paid subscriber|sign in to read the full|members-only story|subscriber-only)/i;
const TRUNCATED_RE =
  /(?:appeared first on|continue reading|read the full|\[\.\.\.\]|\[…\])/i;
const BOILERPLATE_RE =
  /(?:'s avatar|substackcdn\.com\/image\/fetch\/[^"']*w_(?:36|40),h_(?:36|40)|referrerpolicy=["']>|@media\s+[^{]+\{)/i;

async function main() {
  const baseUrl = resolveBaseUrl();
  console.log(`\n🔎 Auditing all non-YouTube RSS feeds on ${baseUrl}...\n`);

  const feedsRes = await authenticatedFetch("/api/feeds", {}, "Synapse-Feed-Audit/1.0");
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
      `/api/items?feedId=${encodeURIComponent(feed.id)}&limit=1`,
      {},
      "Synapse-Feed-Audit/1.0"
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

    const summaryItem = list[0];
    const detailRes = await authenticatedFetch(
      `/api/items/${encodeURIComponent(summaryItem.id)}`,
      {},
      "Synapse-Feed-Audit/1.0"
    );
    const detailJson = detailRes.ok ? await detailRes.json() : { item: summaryItem };
    const item = detailJson.item || detailJson;
    const html: string = item.fullContentHtml || "";
    const md: string = item.fullContentMarkdown || "";
    const isFull = Boolean(item.isFullFetched);

    let status: AuditStatus = "FULL_OK";
    let reason: string | undefined;

    if (PAYWALL_RE.test(html) || PAYWALL_RE.test(md)) {
      status = "HARD_PAYWALL";
      reason = "Publisher subscription gate detected";
    } else if (BOILERPLATE_RE.test(html)) {
      status = "EXTRACTION_BOILERPLATE";
      reason = "Avatar/chrome/CSS leak detected in HTML";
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
      sampleTitle: item.title,
      sampleUrl: item.url,
      isFullFetched: isFull,
      mdLen: md.length,
      htmlLen: html.length,
      reason,
    });
  }

  const counts: Record<AuditStatus, number> = {
    FULL_OK: 0,
    RSS_TRUNCATED_UNHYDRATED: 0,
    EXTRACTION_BOILERPLATE: 0,
    HARD_PAYWALL: 0,
    EMPTY: 0,
  };
  for (const r of results) counts[r.status]++;

  console.log(`Audited ${results.length} RSS feeds (${allFeeds.length - rssFeeds.length} YouTube feeds skipped):`);
  console.log(`  ✅ FULL_OK:                  ${counts.FULL_OK}`);
  console.log(`  ⚠️  RSS_TRUNCATED_UNHYDRATED: ${counts.RSS_TRUNCATED_UNHYDRATED}`);
  console.log(`  🧹 EXTRACTION_BOILERPLATE:   ${counts.EXTRACTION_BOILERPLATE}`);
  console.log(`  🔒 HARD_PAYWALL:             ${counts.HARD_PAYWALL}`);
  console.log(`  📭 EMPTY:                    ${counts.EMPTY}`);

  const flagged = results.filter((r) => r.status !== "FULL_OK");
  if (flagged.length > 0) {
    console.log(`\nFlagged feeds (${flagged.length}):`);
    for (const f of flagged) {
      console.log(
        `  [${f.status}] ${f.feedTitle} (autoFull=${f.autoFullFetch}, md=${f.mdLen}) — ${f.reason || ""}`
      );
    }
  }
}

main();
