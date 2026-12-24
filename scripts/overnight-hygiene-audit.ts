/**
 * Synapse Overnight Local-LLM Hygiene Audit (Last 1,000 non-YouTube RSS articles)
 *
 * Uses local Ollama (default: qwen2.5:7b) with structured JSON output and
 * resumable checkpointing to scan head HTML, mid-body ad/chrome markers,
 * tail HTML, and broken/relative images across the latest 1,000 articles.
 *
 * Usage: bun scripts/overnight-hygiene-audit.ts
 * Env:   SYNAPSE_AUDIT_MODEL=qwen2.5:7b
 *        OLLAMA_BASE_URL=http://127.0.0.1:11434
 *        SYNAPSE_OVERNIGHT_LIMIT=1000
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { authenticatedFetch, resolveBaseUrl } from "./client";

type IssueType =
  | "FRONT_MATTER_CHROME"
  | "SPONSOR_AD_BLOCK"
  | "INLINE_AD_OR_CAPTION"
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
  id: string;
  feedId: string;
  feedTitle: string;
  category: string;
  title: string;
  url: string;
  publishedAt: string | null;
  isFullFetched: boolean;
  htmlLen: number;
  plainLen: number;
  badImgs: string[];
  midAdMatches: string[];
  verdict: "CLEAN" | "DIRTY" | "ERROR";
  issues: AuditIssue[];
  durationMs: number;
  auditedAt: string;
  error?: string;
}

interface CheckpointFile {
  model: string;
  baseUrl: string;
  targetCount: number;
  startedAt: string;
  updatedAt: string;
  completed: boolean;
  results: ArticleAuditResult[];
}

const MODEL = process.env.SYNAPSE_AUDIT_MODEL || "qwen2.5:7b";
const OLLAMA_URL = (process.env.OLLAMA_BASE_URL || "http://127.0.0.1:11434").replace(/\/+$/, "");
const TARGET_LIMIT = Number(process.env.SYNAPSE_OVERNIGHT_LIMIT || "1000");
const CHECKPOINT_PATH =
  process.env.SYNAPSE_OVERNIGHT_CHECKPOINT ||
  "/Users/harrymclaren/.gemini/antigravity/brain/de53ca29-7f0f-45bd-b746-ea00ac34ab41/scratch/overnight-1000-audit.json";
const SUMMARY_PATH =
  process.env.SYNAPSE_OVERNIGHT_SUMMARY ||
  "/Users/harrymclaren/.gemini/antigravity/brain/de53ca29-7f0f-45bd-b746-ea00ac34ab41/scratch/overnight-1000-summary.md";
const SAVE_EVERY = 10;
const SUMMARY_EVERY = 25;

const MID_AD_PATTERNS: Array<{ label: string; re: RegExp }> = [
  { label: "REG AD", re: /\bREG\s+AD\b/gi },
  {
    label: "Medium img caption",
    re: /Press\s+enter\s+or\s+click\s+to\s+view\s+image\s+in\s+full\s+size/gi,
  },
  { label: "Sponsored", re: /\(\s*Sponsored\s*\)|\[\s*Sponsored\s*\]|Sponsored\s+by/gi },
  { label: "Advertisement", re: /\bAdvertisement\b/gi },
];

const SYSTEM_PROMPT = `You are a strict RSS article extraction hygiene auditor.
Inspect the provided article's headHtml, midAdMatches, tailHtml, metadata, and badImgs list.
Respond ONLY with valid JSON matching this exact schema:
{
  "verdict": "CLEAN" | "DIRTY",
  "issues": [
    {
      "type": "FRONT_MATTER_CHROME" | "SPONSOR_AD_BLOCK" | "INLINE_AD_OR_CAPTION" | "COMMENTS_OR_JUNK_BODY" | "TAIL_NOISE" | "BROKEN_OR_RELATIVE_IMG" | "TRUNCATED_OR_PAYWALL",
      "location": "head" | "tail" | "body",
      "quote": "exact short offending snippet (<= 100 chars)",
      "reason": "brief 1-sentence explanation"
    }
  ]
}

Flag as DIRTY ONLY for real extraction defects:
- FRONT_MATTER_CHROME: navigation menus, Sign in/Log in/Get a demo, Sitemap/Open in app/Write, cookie/privacy consent banners, duplicate title heading, masthead + topic links above the article, standalone Print/Save/Share/Category tag or /tag/ link, duplicated author byline (e.g. "Jane Doe Jane Doe"), read-time/date glue (e.g. "42 min readNov 22, 2026"), stray "--" separators, "Published ... UTC" bar, "FILTER BY YEAR", or "READ MORE" box before the article prose.
- SPONSOR_AD_BLOCK: newsletter sponsor cards ("(Sponsored)", "[Sponsored]", "Rate Limits and Terms apply", "Brought to you by", giant sponsor promo banner/CTA).
- INLINE_AD_OR_CAPTION: stray "REG AD", "Advertisement", or "Press enter or click to view image in full size" left inside the article.
- COMMENTS_OR_JUNK_BODY: reader comment threads or footer/contact-only extraction.
- TAIL_NOISE: trailing "Comments", "Most Read", "Related Articles", "Sign up for our newsletter", "Ready to see X in action?", "Topics & Regions", author bio cards, or vendor demo CTAs.
- BROKEN_OR_RELATIVE_IMG: any entry in badImgs (missing src, relative src="/...", or data:image/svg+xml placeholder).
- TRUNCATED_OR_PAYWALL: clearly truncated RSS stub (plainLen < 300 on non-logo post, "Continue reading", "appeared first on") or paywall ("paid subscribers", "subscribe to continue reading").

Do NOT flag as DIRTY:
- Normal article subtitles/deks or normal prose paragraphs mentioning the word "sponsored" or "advertisement" editorially.
- Normal hyperlinks inside prose paragraphs.
- Numbered link posts (like Marginal Revolution Assorted Links).
- Legitimate article images with https:// or http:// absolute src URLs.
- Short event notices that are genuinely complete event descriptions.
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

function scanMidAdMatches(html: string): string[] {
  const hits: string[] = [];
  for (const { label, re } of MID_AD_PATTERNS) {
    re.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(html)) !== null) {
      const start = Math.max(0, m.index - 40);
      const end = Math.min(html.length, m.index + m[0].length + 40);
      const snippet = html.slice(start, end).replace(/\s+/g, " ").trim();
      hits.push(`[${label}] ${snippet}`);
      if (hits.length >= 6) return hits;
    }
  }
  return hits;
}

function isYouTubeItem(item: any, feedMap: Map<string, any>): boolean {
  const feed = feedMap.get(item.feedId);
  if (feed && (feed.feedType || "rss") === "youtube") return true;
  if ((item.originType || "").toLowerCase() === "youtube") return true;
  const url = String(item.url || "").toLowerCase();
  return url.includes("youtube.com/watch") || url.includes("youtu.be/");
}

function loadCheckpoint(baseUrl: string): CheckpointFile {
  if (existsSync(CHECKPOINT_PATH)) {
    try {
      const parsed = JSON.parse(readFileSync(CHECKPOINT_PATH, "utf-8")) as CheckpointFile;
      if (Array.isArray(parsed.results)) {
        return parsed;
      }
    } catch {
      // fall through to fresh checkpoint
    }
  }
  const now = new Date().toISOString();
  return {
    model: MODEL,
    baseUrl,
    targetCount: TARGET_LIMIT,
    startedAt: now,
    updatedAt: now,
    completed: false,
    results: [],
  };
}

function saveCheckpoint(cp: CheckpointFile) {
  mkdirSync(dirname(CHECKPOINT_PATH), { recursive: true });
  cp.updatedAt = new Date().toISOString();
  writeFileSync(CHECKPOINT_PATH, JSON.stringify(cp, null, 2));
}

function writeSummary(cp: CheckpointFile) {
  mkdirSync(dirname(SUMMARY_PATH), { recursive: true });
  const total = cp.results.length;
  const clean = cp.results.filter((r) => r.verdict === "CLEAN").length;
  const dirty = cp.results.filter((r) => r.verdict === "DIRTY").length;
  const errors = cp.results.filter((r) => r.verdict === "ERROR").length;
  const avgMs =
    total > 0 ? Math.round(cp.results.reduce((s, r) => s + r.durationMs, 0) / total) : 0;

  const byIssue = new Map<string, number>();
  const byFeed = new Map<string, { dirty: number; total: number; samples: string[] }>();
  const byQuote = new Map<string, number>();

  for (const r of cp.results) {
    const fEntry = byFeed.get(r.feedTitle) || { dirty: 0, total: 0, samples: [] };
    fEntry.total += 1;
    if (r.verdict === "DIRTY") {
      fEntry.dirty += 1;
      for (const iss of r.issues) {
        byIssue.set(iss.type, (byIssue.get(iss.type) || 0) + 1);
        const normQuote = iss.quote.trim().slice(0, 90);
        if (normQuote) {
          byQuote.set(normQuote, (byQuote.get(normQuote) || 0) + 1);
        }
        if (fEntry.samples.length < 3) {
          fEntry.samples.push(`${iss.type} (${iss.location}): \`${normQuote}\``);
        }
      }
    }
    byFeed.set(r.feedTitle, fEntry);
  }

  const issueRows = [...byIssue.entries()]
    .sort((a, b) => b[1] - a[1])
    .map(([t, c]) => `| ${t} | ${c} |`);

  const feedRows = [...byFeed.entries()]
    .filter(([, v]) => v.dirty > 0)
    .sort((a, b) => b[1].dirty - a[1].dirty)
    .slice(0, 30)
    .map(
      ([name, v]) =>
        `| ${name.replace(/\|/g, "\\|")} | ${v.dirty} / ${v.total} | ${v.samples.join("; ").replace(/\|/g, "\\|")} |`
    );

  const quoteRows = [...byQuote.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 25)
    .map(([q, c]) => `- **${c}x**: \`${q.replace(/`/g, "'")}\``);

  const md = [
    `# Overnight Local-LLM Hygiene Audit Summary`,
    ``,
    `- **Status:** ${cp.completed ? "COMPLETED" : "IN PROGRESS"}`,
    `- **Model:** \`${cp.model}\` (${OLLAMA_URL})`,
    `- **Base URL:** \`${cp.baseUrl}\``,
    `- **Started:** ${cp.startedAt}`,
    `- **Updated:** ${cp.updatedAt}`,
    `- **Progress:** ${total} / ${cp.targetCount} articles (avg ${avgMs}ms/article)`,
    `- **Verdicts:** CLEAN=${clean} · DIRTY=${dirty} · ERROR=${errors}`,
    ``,
    `## Issues by Category`,
    ``,
    `| Issue Type | Count |`,
    `| :--- | ---: |`,
    ...(issueRows.length > 0 ? issueRows : ["| (none) | 0 |"]),
    ``,
    `## Top Dirty Feeds (up to 30)`,
    ``,
    `| Feed | Dirty / Total | Sample Findings |`,
    `| :--- | ---: | :--- |`,
    ...(feedRows.length > 0 ? feedRows : ["| (none) | 0 / 0 | — |"]),
    ``,
    `## Top Repeated Leaked Snippets (up to 25)`,
    ``,
    ...(quoteRows.length > 0 ? quoteRows : ["- (none yet)"]),
    ``,
  ].join("\n");

  writeFileSync(SUMMARY_PATH, md);
}

async function judgeWithOllama(payload: {
  feedTitle: string;
  title: string;
  url: string;
  isFullFetched: boolean;
  htmlLen: number;
  plainLen: number;
  badImgs: string[];
  midAdMatches: string[];
  headHtml: string;
  tailHtml: string;
}): Promise<{ verdict: "CLEAN" | "DIRTY"; issues: AuditIssue[] }> {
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
        { role: "user", content: JSON.stringify(payload) },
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

async function fetchTargets(): Promise<Array<{ item: any; feedTitle: string; category: string }>> {
  const feedsRes = await authenticatedFetch("/api/feeds", {}, "Synapse-Overnight-Audit/1.0");
  if (!feedsRes.ok) {
    throw new Error(`Failed to fetch /api/feeds: HTTP ${feedsRes.status}`);
  }
  const feedsJson: any = await feedsRes.json();
  const allFeeds: any[] = Array.isArray(feedsJson) ? feedsJson : feedsJson.feeds || [];
  const feedMap = new Map<string, any>();
  for (const f of allFeeds) {
    feedMap.set(f.id, f);
  }

  const collected: Array<{ item: any; feedTitle: string; category: string }> = [];
  const pageSize = 500;
  for (const offset of [0, 500, 1000]) {
    if (collected.length >= TARGET_LIMIT) break;
    const res = await authenticatedFetch(
      `/api/items?limit=${pageSize}&offset=${offset}&summary=false`,
      {},
      "Synapse-Overnight-Audit/1.0"
    );
    if (!res.ok) {
      throw new Error(`Failed to fetch /api/items offset=${offset}: HTTP ${res.status}`);
    }
    const json: any = await res.json();
    const list: any[] = Array.isArray(json) ? json : json.items || [];
    if (list.length === 0) break;
    for (const item of list) {
      if (isYouTubeItem(item, feedMap)) continue;
      const feed = feedMap.get(item.feedId);
      collected.push({
        item,
        feedTitle: feed?.title || item.feedTitle || "Unknown Feed",
        category: feed?.category || item.category || "",
      });
      if (collected.length >= TARGET_LIMIT) break;
    }
  }
  return collected;
}

async function main() {
  const baseUrl = resolveBaseUrl();
  console.log(
    `[overnight-audit] Starting on ${baseUrl} | model=${MODEL} | ollama=${OLLAMA_URL} | target=${TARGET_LIMIT}`
  );
  const cp = loadCheckpoint(baseUrl);
  const seenIds = new Set(cp.results.map((r) => r.id));
  console.log(`[overnight-audit] Resumed with ${seenIds.size} already-audited articles.`);

  const targets = await fetchTargets();
  cp.targetCount = targets.length;
  console.log(`[overnight-audit] Fetched ${targets.length} non-YouTube articles to audit.`);

  let sinceSave = 0;
  let sinceSummary = 0;

  for (let i = 0; i < targets.length; i++) {
    const { item, feedTitle, category } = targets[i];
    if (seenIds.has(item.id)) continue;

    const html: string = item.fullContentHtml || "";
    const plainLen = stripHtml(html).length;
    const badImgs = scanBadImgs(html);
    const midAdMatches = scanMidAdMatches(html);
    const headHtml = html.slice(0, 1200);
    const tailHtml = html.length > 1200 ? html.slice(-800) : "";

    const t0 = Date.now();
    try {
      const judged = await judgeWithOllama({
        feedTitle,
        title: item.title || "",
        url: item.url || "",
        isFullFetched: Boolean(item.isFullFetched),
        htmlLen: html.length,
        plainLen,
        badImgs,
        midAdMatches,
        headHtml,
        tailHtml,
      });
      const durationMs = Date.now() - t0;
      cp.results.push({
        id: item.id,
        feedId: item.feedId || "",
        feedTitle,
        category,
        title: item.title || "",
        url: item.url || "",
        publishedAt: item.publishedAt || null,
        isFullFetched: Boolean(item.isFullFetched),
        htmlLen: html.length,
        plainLen,
        badImgs,
        midAdMatches,
        verdict: judged.verdict,
        issues: judged.issues,
        durationMs,
        auditedAt: new Date().toISOString(),
      });
      console.log(
        `[${cp.results.length}/${targets.length}] ${judged.verdict} (${durationMs}ms) ${feedTitle} — ${String(item.title || "").slice(0, 60)}`
      );
    } catch (err: any) {
      const durationMs = Date.now() - t0;
      cp.results.push({
        id: item.id,
        feedId: item.feedId || "",
        feedTitle,
        category,
        title: item.title || "",
        url: item.url || "",
        publishedAt: item.publishedAt || null,
        isFullFetched: Boolean(item.isFullFetched),
        htmlLen: html.length,
        plainLen,
        badImgs,
        midAdMatches,
        verdict: "ERROR",
        issues: [],
        durationMs,
        auditedAt: new Date().toISOString(),
        error: String(err?.message || err).slice(0, 240),
      });
      console.error(
        `[${cp.results.length}/${targets.length}] ERROR (${durationMs}ms) ${feedTitle}: ${String(err?.message || err).slice(0, 140)}`
      );
    }

    seenIds.add(item.id);
    sinceSave += 1;
    sinceSummary += 1;

    if (sinceSave >= SAVE_EVERY) {
      saveCheckpoint(cp);
      sinceSave = 0;
    }
    if (sinceSummary >= SUMMARY_EVERY) {
      writeSummary(cp);
      sinceSummary = 0;
    }
  }

  cp.completed = true;
  saveCheckpoint(cp);
  writeSummary(cp);
  console.log(
    `[overnight-audit] COMPLETED: ${cp.results.length}/${targets.length} articles. Summary: ${SUMMARY_PATH}`
  );
}

main().catch((err) => {
  console.error("[overnight-audit] Fatal error:", err);
  process.exit(1);
});
