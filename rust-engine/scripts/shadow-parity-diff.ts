/**
 * Shadow Parity Harness: compares every GET /api/* response between
 * live Node/Next.js (:3005) and shadow Rust synapse-rs (:3006).
 *
 * Usage: bun rust-engine/scripts/shadow-parity-diff.ts [nodeUrl] [rustUrl]
 */

const NODE_URL = process.argv[2] || "http://localhost:3005";
const RUST_URL = process.argv[3] || "http://localhost:3006";

interface EndpointSpec {
  path: string;
  requiredKeys: string[];
  arrayKey?: string;
}

const ENDPOINTS: EndpointSpec[] = [
  { path: "/api/health", requiredKeys: ["status", "version", "hygiene"] },
  { path: "/api/feeds", requiredKeys: ["feeds"], arrayKey: "feeds" },
  { path: "/api/items?limit=10", requiredKeys: ["items"], arrayKey: "items" },
  { path: "/api/items?unreadOnly=true&limit=10", requiredKeys: ["items"], arrayKey: "items" },
  { path: "/api/items?starredOnly=true&limit=10", requiredKeys: ["items"], arrayKey: "items" },
  { path: "/api/items?q=security&limit=10", requiredKeys: ["items"], arrayKey: "items" },
  { path: "/api/reading-list", requiredKeys: ["items"], arrayKey: "items" },
  { path: "/api/stats", requiredKeys: ["stats"] },
  { path: "/api/boards", requiredKeys: ["boards"], arrayKey: "boards" },
  { path: "/api/digest/work", requiredKeys: ["items", "count", "subject", "markdown", "teamsText", "mailtoUrl"], arrayKey: "items" },
  { path: "/api/feedback", requiredKeys: ["feedback"], arrayKey: "feedback" },
  { path: "/api/logs?limit=10", requiredKeys: ["logs"], arrayKey: "logs" },
  { path: "/api/profile", requiredKeys: ["success", "profile"] },
  { path: "/api/system/status", requiredKeys: ["success", "obsidian", "googleDocs", "auth"] },
  { path: "/api/feeds/audit", requiredKeys: ["recommendations", "summary", "mutedFeeds", "whitelistedFeeds"] },
  { path: "/api/feeds/duplicates", requiredKeys: ["totalDuplicates", "duplicates"] },
  { path: "/api/feeds/starter-packs", requiredKeys: ["success", "packs"], arrayKey: "packs" },
  { path: "/api/feeds/batch-hydrate", requiredKeys: ["pendingCount"] },
  { path: "/api/feeds/sync-all", requiredKeys: ["inProgress"] },
  { path: "/api/admin/backup", requiredKeys: ["status", "integrity", "backupCount", "backups"] },
];

async function fetchTimed(url: string) {
  const headers: Record<string, string> = {};
  const apiKey = process.env.SYNAPSE_API_KEY?.trim();
  if (apiKey) {
    headers["Authorization"] = `Bearer ${apiKey}`;
  }
  const t0 = performance.now();
  const res = await fetch(url, { headers });
  const text = await res.text();
  const ms = performance.now() - t0;
  let json: any = null;
  try {
    json = JSON.parse(text);
  } catch {}
  return { status: res.status, ms, json, rawLen: text.length };
}

function keysOf(obj: any): string[] {
  if (!obj || typeof obj !== "object" || Array.isArray(obj)) return [];
  return Object.keys(obj).sort();
}

async function main() {
  console.log(`\n🔍 Shadow Parity Diff: Node (${NODE_URL}) vs Rust (${RUST_URL})\n`);
  let passed = 0;
  let failed = 0;
  let totalNodeMs = 0;
  let totalRustMs = 0;

  for (const ep of ENDPOINTS) {
    const [node, rust] = await Promise.all([
      fetchTimed(`${NODE_URL}${ep.path}`),
      fetchTimed(`${RUST_URL}${ep.path}`),
    ]);

    totalNodeMs += node.ms;
    totalRustMs += rust.ms;

    const issues: string[] = [];
    if (node.status !== rust.status) {
      issues.push(`status node=${node.status} rust=${rust.status}`);
    }
    if (!rust.json) {
      issues.push(`rust returned non-JSON`);
    } else {
      for (const k of ep.requiredKeys) {
        if (!(k in rust.json)) issues.push(`rust missing key '${k}'`);
      }
      if (ep.arrayKey && node.json && Array.isArray(node.json[ep.arrayKey]) && Array.isArray(rust.json[ep.arrayKey])) {
        const nLen = node.json[ep.arrayKey].length;
        const rLen = rust.json[ep.arrayKey].length;
        if (nLen > 0 && rLen > 0) {
          const nItemKeys = keysOf(node.json[ep.arrayKey][0]);
          const rItemKeys = keysOf(rust.json[ep.arrayKey][0]);
          const missingInRust = nItemKeys.filter((k) => !rItemKeys.includes(k));
          if (missingInRust.length > 0) {
            issues.push(`item keys missing in rust: [${missingInRust.join(", ")}]`);
          }
        }
        if (Math.abs(nLen - rLen) > 5 && ep.path !== "/api/logs?limit=10") {
          issues.push(`count drift node=${nLen} rust=${rLen}`);
        }
      }
    }

    const speedup = node.ms / Math.max(rust.ms, 0.05);
    const statusIcon = issues.length === 0 ? "✅" : "⚠️";
    if (issues.length === 0) passed++;
    else failed++;

    console.log(
      `${statusIcon} ${ep.path.padEnd(36)} | Node ${node.ms.toFixed(1).padStart(6)}ms | Rust ${rust.ms.toFixed(1).padStart(5)}ms (${speedup.toFixed(1)}x)` +
        (issues.length ? ` | ${issues.join("; ")}` : "")
    );
  }

  console.log(`\n📊 Summary: ${passed}/${ENDPOINTS.length} clean parity, ${failed} with diffs`);
  console.log(
    `⚡ Aggregate Latency: Node ${totalNodeMs.toFixed(1)}ms vs Rust ${totalRustMs.toFixed(1)}ms (${(totalNodeMs / Math.max(totalRustMs, 0.1)).toFixed(1)}x faster)\n`
  );
  if (failed > 0) process.exitCode = 1;
}

main();
