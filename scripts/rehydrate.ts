#!/usr/bin/env bun
/**
 * Triggers rehydration, cleaning, and syncing of all targeted/enhanced sources
 * via the running Synapse container API.
 */

import { authenticatedFetch, resolveBaseUrl } from "./client";

async function main() {
  const args = process.argv.slice(2);
  const refetch = args.includes("--refetch");
  const noSync = args.includes("--no-sync");
  const sinceIdx = args.indexOf("--since-hours");
  let sinceHours: number | undefined;
  if (sinceIdx !== -1 && args[sinceIdx + 1]) {
    const parsed = parseInt(args[sinceIdx + 1], 10);
    if (Number.isFinite(parsed) && parsed > 0) {
      sinceHours = parsed;
    }
  }

  const baseUrl = resolveBaseUrl();
  console.log(`[Synapse Rehydrate] Triggering targeted rehydration on ${baseUrl}...`);
  if (refetch) console.log(`  Mode: Full network re-fetch enabled (--refetch)`);
  if (sinceHours) console.log(`  Window: Last ${sinceHours} hours (--since-hours ${sinceHours})`);

  const payload: Record<string, unknown> = { refetch, sync: !noSync };
  if (sinceHours !== undefined) payload.sinceHours = sinceHours;

  try {
    const res = await authenticatedFetch(
      "/api/admin/rehydrate",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      },
      "Synapse-Rehydrate/1.0"
    );

    if (!res.ok) {
      const err = await res.text();
      console.error(`[Synapse Rehydrate] ✗ Failed (HTTP ${res.status}):`, err);
      process.exit(1);
    }

    const data = await res.json();
    console.log(`[Synapse Rehydrate] ✓ Success!`);
    if (data.rehydrate) {
      const r = data.rehydrate;
      console.log(`  Scanned: ${r.scanned ?? r.totalTargeted ?? 0}`);
      console.log(`  Cleaned & Updated in DB: ${r.cleaned ?? r.cleanedStoredCount ?? 0}`);
      console.log(`  Re-fetched / Repaired: ${r.refetched ?? r.refetchedCount ?? 0}`);
      if (r.videosTaggedCount !== undefined) {
        console.log(`  Videos Auto-Tagged: ${r.videosTaggedCount}`);
      }
      if (r.entitiesDecodedCount !== undefined) {
        console.log(`  Entities Decoded: ${r.entitiesDecodedCount}`);
      }
      if (r.durationMs !== undefined) {
        console.log(`  Duration: ${r.durationMs}ms`);
      }
    }
    if (data.sync) {
      console.log(
        `[Synapse Sync] ✓ Feeds Synced: ${data.sync.healthyCount} / ${data.sync.totalFeeds} healthy, ${data.sync.newArticlesTotal} new articles.`
      );
    }
  } catch (error: any) {
    console.error(`[Synapse Rehydrate] ✗ Connection error:`, error.message);
    process.exit(1);
  }
}

main();
