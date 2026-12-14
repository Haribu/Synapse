#!/usr/bin/env bun
/**
 * unpack-colab-results.ts — Extracts fenced Rust source blocks from ColabFactory results.jsonl
 * into projects/synapse-rs/src/<sourceFile> and emits a token/module summary.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const resultsPath = resolve(process.argv[2] || "");
const outSrcDir = resolve(process.argv[3] || "/Users/harrymclaren/Projects/LifeOS/projects/synapse-rs/src");

if (!resultsPath || !existsSync(resultsPath)) {
  console.error(`Results file not found: ${resultsPath}`);
  process.exit(1);
}

mkdirSync(outSrcDir, { recursive: true });

function extractRustCode(raw: string): string {
  const fenced = raw.match(/```(?:rust|rs)?\s*\n([\s\S]*?)```/i);
  if (fenced && fenced[1]) {
    return fenced[1].trim() + "\n";
  }
  return raw.trim() + "\n";
}

const lines = readFileSync(resultsPath, "utf8")
  .split(/\r?\n/)
  .map((l) => l.trim())
  .filter(Boolean);

const summary: Array<{ id: string; sourceFile: string; lines: number; promptTokens: number; completionTokens: number; finishReason?: string }> = [];

for (const line of lines) {
  const rec = JSON.parse(line) as {
    id: string;
    output: string;
    prompt_tokens: number;
    completion_tokens: number;
    finish_reason?: string;
    sourceFile?: string;
  };
  const fileName = rec.sourceFile || `${rec.id}.rs`;
  const code = extractRustCode(rec.output || "");
  const dest = join(outSrcDir, fileName);
  writeFileSync(dest, code, "utf8");
  summary.push({
    id: rec.id,
    sourceFile: fileName,
    lines: code.split("\n").length,
    promptTokens: rec.prompt_tokens,
    completionTokens: rec.completion_tokens,
    finishReason: rec.finish_reason,
  });
}

console.log(JSON.stringify({ unpackedCount: summary.length, modules: summary }, null, 2));
