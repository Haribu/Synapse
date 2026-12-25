import { describe, expect, test } from "bun:test";
import {
  distillArticleLocally,
  getArticleDistillerConfig,
  validateDistillationPayload,
} from "./article-distiller";

describe("article-distiller (synapse-distiller-3b)", () => {
  test("resolves defaults pointing to local synapse-distiller-3b", () => {
    const cfg = getArticleDistillerConfig({});
    expect(cfg).toEqual({
      baseUrl: "http://127.0.0.1:11434",
      model: "synapse-distiller-3b",
      timeoutMs: 15_000,
    });
  });

  test("returns null when explicitly disabled", () => {
    expect(getArticleDistillerConfig({ SYNAPSE_DISTILLER_ENABLED: "false" })).toBeNull();
  });

  test("validates strict schema and rejects pipe-delimited categories", () => {
    const valid = validateDistillationPayload({
      title: "Rust Wasm Workers",
      summary: "Sub-millisecond cold starts.",
      key_insights: ["Fast cold starts", "Zero-copy KV"],
      category: "systems_architecture",
      signal_score: 8,
      noise_flags: ["none"],
      recommended_action: "deep_read",
    });
    expect(valid?.category).toBe("systems_architecture");

    const invalidCategory = validateDistillationPayload({
      title: "Rust Wasm Workers",
      summary: "Sub-millisecond cold starts.",
      key_insights: ["Fast cold starts"],
      category: "systems_architecture | devtools",
      signal_score: 8,
      noise_flags: ["none"],
      recommended_action: "deep_read",
    });
    expect(invalidCategory).toBeNull();
  });

  test("distills via mocked Ollama endpoint and fails soft on HTTP error", async () => {
    const mockFetch = (async () =>
      new Response(
        JSON.stringify({
          response: JSON.stringify({
            title: "eBPF Runtime Detection",
            summary: "Kernel-level detection cuts overhead by 40%.",
            key_insights: ["eBPF ring buffer", "40% lower CPU"],
            category: "cybersecurity",
            signal_score: 9,
            noise_flags: ["none"],
            recommended_action: "deep_read",
          }),
        }),
        { status: 200 }
      )) as unknown as typeof fetch;

    const result = await distillArticleLocally(
      { title: "eBPF", text: "Kernel-level eBPF detection." },
      { fetchImpl: mockFetch }
    );
    expect(result?.signal_score).toBe(9);
    expect(result?.category).toBe("cybersecurity");

    const failingFetch = (async () => new Response("error", { status: 503 })) as unknown as typeof fetch;
    const failed = await distillArticleLocally(
      { text: "Some article" },
      { fetchImpl: failingFetch }
    );
    expect(failed).toBeNull();
  });
});
