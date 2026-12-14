/**
 * Builds Synapse's statically exported React SPA into ./out for synapse-rs ServeDir.
 * Temporarily moves Next.js server-only route handlers (src/app/api & src/middleware.ts)
 * aside during `next build` with SYNAPSE_STATIC_EXPORT=true, and always restores them
 * in a `finally` block so the Node fallback stays intact.
 */
import fs from "fs";
import path from "path";
import { spawnSync } from "child_process";

const ROOT = process.cwd();
const API_DIR = path.join(ROOT, "src/app/api");
const API_STASH = path.join(ROOT, ".static-export-api-stash");
const MW_FILE = path.join(ROOT, "src/middleware.ts");
const MW_STASH = path.join(ROOT, ".static-export-middleware-stash.ts");

function restore() {
  if (fs.existsSync(API_STASH) && !fs.existsSync(API_DIR)) {
    fs.renameSync(API_STASH, API_DIR);
  }
  if (fs.existsSync(MW_STASH) && !fs.existsSync(MW_FILE)) {
    fs.renameSync(MW_STASH, MW_FILE);
  }
}

process.on("SIGINT", () => {
  restore();
  process.exit(130);
});
process.on("SIGTERM", () => {
  restore();
  process.exit(143);
});

try {
  if (fs.existsSync(API_DIR)) {
    fs.renameSync(API_DIR, API_STASH);
  }
  if (fs.existsSync(MW_FILE)) {
    fs.renameSync(MW_FILE, MW_STASH);
  }

  const res = spawnSync("bunx", ["next", "build"], {
    cwd: ROOT,
    stdio: "inherit",
    env: {
      ...process.env,
      SYNAPSE_STATIC_EXPORT: "true",
      NEXT_TELEMETRY_DISABLED: "1",
    },
  });

  if (res.status !== 0) {
    process.exitCode = res.status ?? 1;
  } else {
    console.log("\n✅ Static UI export ready in ./out");
  }
} finally {
  restore();
}
