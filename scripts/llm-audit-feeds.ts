/**
 * Synapse Local-LLM RSS Feed Hygiene Audit (2 articles per non-YouTube RSS source)
 * Uses local Ollama (default: qwen2.5:7b) with structured JSON output to inspect
 * every source's head HTML, tail HTML, and image URLs for extraction defects
 * that deterministic regex audits miss.
 *
 * Usage: bun run audit:llm
 * Env:   SYNAPSE_AUDIT_MODEL=qwen2.5:7b
 *        OLLAMA_BASE_URL=http://127.0.0.1:11434
 */

import { writeFileSync, mkdirSync } from "node:fs";
import { dirname } from "node:path";
import { authenticatedFetch, resolveBaseUrl } from "./client";

type IssueType =
  | "FRONT_MATTER_CHROME"
  | "SPONSOR_AD_BLOCK"
  | "COMMENTS_OR_JUNK_BODY"
  | "TAIL_NOISE"
  | "BROKEN_OR_RELATIVE_IMG"
  | "TRUNCATED_OR_PAYWALL";

interface AuditIssue {
  type: IssueType;
  location: "head" | "tail" | "body";
  quote: string;
  reason: string;
}

interface ArticleAuditResult {
  feedId: string;
  feedTitle: string;
  category: string;
  id: string;
  title: string;
  url: string;
  isFullFetched: boolean;
  htmlLen: number;
  plainLen: number;
  badImgs: string[];
  verdict: "CLEAN" | "DIRTY" | "ERROR";
  issues: AuditIssue[];
  error?: string;
}

const MODEL = process.env.SYNAPSE_AUDIT_MODEL || "qwen2.5:7b";
const OLLAMA_URL = (process.env.OLLAMA_BASE_URL || "http://127.0.0.1:11434").replace(/\/+$/, "");
const REPORT_PATH =
  process.env.SYNAPSE_AUDIT_REPORT ||
  "/Users/harrymclaren/.gemini/antigravity/brain/de53ca29-7f0f-45bd-b746-ea00ac34ab41/scratch/llm-audit-report.json";
const CONCURRENCY = 2;

const SYSTEM_PROMPT = `You are a strict RSS article extraction hygiene auditor.
Inspect the provided article's head HTML, tail HTML, metadata, and badImgs list.
Respond ONLY with valid JSON matching this exact schema:
{
  "verdict": "CLEAN" | "DIRTY",
  "issues": [
    {
      "type": "FRONT_MATTER_CHROME" | "SPONSOR_AD_BLOCK" | "COMMENTS_OR_JUNK_BODY" | "TAIL_NOISE" | "BROKEN_OR_RELATIVE_IMG" | "TRUNCATED_OR_PAYWALL",
      "location": "head" | "tail" | "body",
      "quote": "exact short offending snippet (<= 100 chars)",
      "reason": "brief 1-sentence explanation"
    }
  ]
}

Flag as DIRTY ONLY for real extraction defects:
- FRONT_MATTER_CHROME: navigation menus, Sign in/Log in/Get a demo, Sitemap/Open in app/Write, cookie/privacy consent banners, duplicate title heading, standalone Print/Save/Share/Category tag, duplicated author byline (e.g. "Jane Doe Jane Doe REPORTER"), "Published ... UTC" timestamp bar, "READ MORE" box before the article prose.
- SPONSOR_AD_BLOCK: newsletter sponsor cards ("(Sponsored)", "[Sponsored]", "Rate Limits and Terms apply", "Brought to you by", giant sponsor promo banner/CTA).
- COMMENTS_OR_JUNK_BODY: reader comment threads ("Comments", usernames + timestamps + permalinks like "[#](...commentID=)"), or footer/contact-only extraction.
- TAIL_NOISE: trailing "Comments", "Most Read", "Related Articles", "Sign up for our newsletter", "Ready to see X in action?", "Topics & Regions", author bio cards, or vendor demo CTAs.
- BROKEN_OR_RELATIVE_IMG: any entry in badImgs (missing src, relative src="/...", or data:image/svg+xml placeholder).
- TRUNCATED_OR_PAYWALL: clearly truncated RSS stub (plainLen < 300 on non-logo post, "Continue reading", "appeared first on") or paywall ("paid subscribers", "subscribe to continue reading").

Do NOT flag as DIRTY:
- Normal article subtitles/deks.
- Normal hyperlinks inside prose paragraphs.
- Numbered link posts (like Marginal Revolution Assorted Links).
- Legitimate article images with https:// or http:// absolute src URLs.
- Short event notices that are genuinely complete event descriptions (e.g. Scottish Cyber Community Events).
- If verdict is CLEAN, "issues" must be [].`;

function stripHtml(html: string): string {
  return html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim();
}

function scanBadImgs(html: string): string[] {
  const bad: string[] = [];
  const imgs = html.match(/<img\b(?:[^>"']|"[^"]*"|'[^']*')*>/gi) || [];
  for (const tag of imgs) {
    const srcMatch = tag.match(/\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+))/i);
    if (!srcMatch) {
      bad.push(`MISSING_SRC: ${tag.slice(0, 120)}`);
      continue;
    }
    const src = (srcMatch[1] ?? srcMatch[2] ?? srcMatch[3] ?? "").trim();
    if (!src) {
      bad.push(`EMPTY_SRC: ${tag.slice(0, 120)}`);
    } else if (/^data:image\/svg\+xml/i.test(src)) {
      bad.push(`SVG_PLACEHOLDER: ${src.slice(0, 100)}`);
    } else if (src.startsWith("/") && !src.startsWith("//")) {
      bad.push(`RELATIVE_SRC: ${src.slice(0, 120)}`);
    }
  }
  return bad.slice(0, 5);
}

async function judgeWithOllama(payload: {
  feedTitle: string;
  title: string;
  url: string;
  isFullFetched: boolean;
  htmlLen: number;
  plainLen: number;
  badImgs: string[];
  headHtml: string;
  tailHtml: string;
}): Promise<{ verdict: "CLEAN" | "DIRTY"; issues: AuditIssue[] }> {
  const userContent = JSON.stringify(payload);
  const res = await fetch(`${OLLAMA_URL}/api/chat`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      model: MODEL,
      stream: false,
      format: "json",
      options: { temperature: 0, num_ctx: 4096 },
      messages: [
        { role: "system", content: SYSTEM_PROMPT },
        { role: "user", content: userContent },
      ],
    }),
  });
  if (!res.ok) {
    throw new Error(`Ollama HTTP ${res.status}: ${(await res.text()).slice(0, 200)}`);
  }
  const data: any = await res.json();
  const content: string = data?.message?.content || "";
  const parsed = JSON.parse(content);
  const verdict = parsed?.verdict === "DIRTY" ? "DIRTY" : "CLEAN";
  const issues: AuditIssue[] = Array.isArray(parsed?.issues)
    ? parsed.issues.map((iss: any) => ({
        type: String(iss?.type || "FRONT_MATTER_CHROME") as IssueType,
        location: (["head", "tail", "body"].includes(iss?.location) ? iss.location : "head") as
          | "head"
          | "tail"
          | "body",
        quote: String(iss?.quote || "").slice(0, 140),
        reason: String(iss?.reason || "").slice(0, 200),
      }))
    : [];
  // Guarantee deterministic badImgs are always surfaced even if the model omits them
  if (payload.badImgs.length > 0 && !issues.some((i) => i.type === "BROKEN_OR_RELATIVE_IMG")) {
    issues.push({
      type: "BROKEN_OR_RELATIVE_IMG",
      location: "body",
      quote: payload.badImgs[0].slice(0, 120),
      reason: `Detected ${payload.badImgs.length} broken/relative/placeholder <img> tag(s).`,
    });
  }
  return {
    verdict: issues.length > 0 ? "DIRTY" : verdict,
    issues,
  };
}

async function main() {
  const baseUrl = resolveBaseUrl();
  console.log(`\n🤖 Local-LLM Hygiene Audit on ${baseUrl} using Ollama model "${MODEL}" (${OLLAMA_URL})...\n`);

  const feedsRes = await authenticatedFetch("/api/feeds", {}, "Synapse-LLM-Audit/1.0");
  if (!feedsRes.ok) {
    console.error(`Failed to fetch /api/feeds: HTTP ${feedsRes.status}`);
    process.exit(1);
  }
  const feedsJson: any = await feedsRes.json();
  const allFeeds: any[] = Array.isArray(feedsJson) ? feedsJson : feedsJson.feeds || [];
  const rssFeeds = allFeeds.filter((f) => (f.feedType || "rss") !== "youtube");

  const targets: { feed: any; item: any }[] = [];
  for (const feed of rssFeeds) {
    const itemsRes = await authenticatedFetch(
      `/api/items?feedId=${encodeURIComponent(feed.id)}&limit=2&summary=false`,
      {},
      "Synapse-LLM-Audit/1.0"
    );
    if (!itemsRes.ok) continue;
    const itemsJson: any = await itemsRes.json();
    const list: any[] = Array.isArray(itemsJson) ? itemsJson : itemsJson.items || [];
    for (const item of list) {
      targets.push({ feed, item });
    }
  }

  console.log(`Collected ${targets.length} articles across ${rssFeeds.length} non-YouTube RSS feeds.`);

  if (process.argv.includes("--export-chunks")) {
    const outDir = dirname(REPORT_PATH);
    mkdirSync(outDir, { recursive: true });
    const numChunks = 8;
    const chunkSize = Math.ceil(targets.length / numChunks);
    for (let c = 0; c < numChunks; c++) {
      const slice = targets.slice(c * chunkSize, (c + 1) * chunkSize).map(({ feed, item }) => {
        const html: string = item.fullContentHtml || "";
        return {
          feedTitle: feed.title,
          id: item.id,
          title: item.title || "",
          url: item.url || "",
          isFullFetched: Boolean(item.isFullFetched),
          htmlLen: html.length,
          plainLen: stripHtml(html).length,
          badImgs: scanBadImgs(html),
          headHtml: html.slice(0, 900),
          tailHtml: html.length > 900 ? html.slice(-600) : "",
        };
      });
      const chunkPath = `${outDir}/audit-chunk-${c + 1}.json`;
      writeFileSync(chunkPath, JSON.stringify(slice, null, 2));
      console.log(`  Wrote ${slice.length} articles -> ${chunkPath}`);
    }
    return;
  }

  console.log(`Running LLM judge (concurrency=${CONCURRENCY})...\n`);

  const results: ArticleAuditResult[] = new Array(targets.length);
  let nextIdx = 0;
  let done = 0;
  const startedAt = Date.now();

  async function worker() {
    while (true) {
      const i = nextIdx++;
      if (i >= targets.length) break;
      const { feed, item } = targets[i];
      const html: string = item.fullContentHtml || "";
      const plainLen = stripHtml(html).length;
      const badImgs = scanBadImgs(html);
      const headHtml = html.slice(0, 1100);
      const tailHtml = html.length > 1100 ? html.slice(-700) : "";

      try {
        const judged = await judgeWithOllama({
          feedTitle: feed.title,
          title: item.title || "",
          url: item.url || "",
          isFullFetched: Boolean(item.isFullFetched),
          htmlLen: html.length,
          plainLen,
          badImgs,
          headHtml,
          tailHtml,
        });
        results[i] = {
          feedId: feed.id,
          feedTitle: feed.title,
          category: feed.category || "Uncategorized",
          id: item.id,
          title: item.title || "",
          url: item.url || "",
          isFullFetched: Boolean(item.isFullFetched),
          htmlLen: html.length,
          plainLen,
          badImgs,
          verdict: judged.verdict,
          issues: judged.issues,
        };
      } catch (err: any) {
        results[i] = {
          feedId: feed.id,
          feedTitle: feed.title,
          category: feed.category || "Uncategorized",
          id: item.id,
          title: item.title || "",
          url: item.url || "",
          isFullFetched: Boolean(item.isFullFetched),
          htmlLen: html.length,
          plainLen,
          badImgs,
          verdict: "ERROR",
          issues: [],
          error: err?.message || String(err),
        };
      }

      done++;
      if (done % 20 === 0 || done === targets.length) {
        const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
        const dirtySoFar = results.filter((r) => r?.verdict === "DIRTY").length;
        const errSoFar = results.filter((r) => r?.verdict === "ERROR").length;
        console.log(`  [${done}/${targets.length}] ${elapsed}s elapsed — DIRTY=${dirtySoFar}, ERROR=${errSoFar}`);
      }
    }
  }

  await Promise.all(Array.from({ length: CONCURRENCY }, () => worker()));

  mkdirSync(dirname(REPORT_PATH), { recursive: true });
  writeFileSync(REPORT_PATH, JSON.stringify({ model: MODEL, total: results.length, results }, null, 2));

  const cleanCount = results.filter((r) => r.verdict === "CLEAN").length;
  const dirtyResults = results.filter((r) => r.verdict === "DIRTY");
  const errorResults = results.filter((r) => r.verdict === "ERROR");

  const typeCounts = new Map<string, number>();
  for (const r of dirtyResults) {
    for (const iss of r.issues) {
      typeCounts.set(iss.type, (typeCounts.get(iss.type) || 0) + 1);
    }
  }

  console.log(`\n========================================================`);
  console.log(`Local-LLM Audit Complete (${results.length} articles, model=${MODEL})`);
  console.log(`  ✅ CLEAN: ${cleanCount}`);
  console.log(`  ⚠️  DIRTY: ${dirtyResults.length}`);
  console.log(`  ❌ ERROR: ${errorResults.length}`);
  console.log(`  📄 Report: ${REPORT_PATH}`);
  console.log(`\nIssue counts by type:`);
  for (const [k, v] of [...typeCounts.entries()].sort((a, b) => b[1] - a[1])) {
    console.log(`  - ${k}: ${v}`);
  }

  if (dirtyResults.length > 0) {
    console.log(`\nDIRTY articles (${dirtyResults.length}):`);
    for (const r of dirtyResults) {
      const summary = r.issues
        .map((iss) => `[${iss.type}@${iss.location}] "${iss.quote.replace(/\s+/g, " ")}"`)
        .join(" ; ");
      console.log(`  • ${r.feedTitle} — "${r.title.slice(0, 55)}" (${r.id})`);
      console.log(`      ${summary}`);
    }
  }

  if (errorResults.length > 0) {
    console.log(`\nERROR articles (${errorResults.length}):`);
    for (const r of errorResults.slice(0, 10)) {
      console.log(`  • ${r.feedTitle} — ${r.error}`);
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
