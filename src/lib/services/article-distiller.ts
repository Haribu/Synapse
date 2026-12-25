/**
 * Local Tier 0 Article Distiller client backed by our QLoRA fine-tuned
 * Ollama specialist (`synapse-distiller-3b`).
 *
 * Fail-soft: returns null if Ollama is unreachable, times out, or emits
 * output outside the strict distillation schema, so Synapse ingestion never blocks.
 */

export const DISTILLER_CATEGORIES = [
  "cybersecurity",
  "ai_engineering",
  "systems_architecture",
  "leadership",
  "devtools",
  "science",
] as const;

export type DistillerCategory = (typeof DISTILLER_CATEGORIES)[number];

export const DISTILLER_NOISE_FLAGS = [
  "hype",
  "vendor_pitch",
  "clickbait",
  "none",
] as const;

export type DistillerNoiseFlag = (typeof DISTILLER_NOISE_FLAGS)[number];

export const DISTILLER_ACTIONS = [
  "deep_read",
  "skim",
  "archive",
  "ignore",
] as const;

export type DistillerAction = (typeof DISTILLER_ACTIONS)[number];

export interface ArticleDistillation {
  title: string;
  summary: string;
  key_insights: string[];
  category: DistillerCategory;
  signal_score: number;
  noise_flags: DistillerNoiseFlag[];
  recommended_action: DistillerAction;
}

export interface ArticleDistillerConfig {
  baseUrl: string;
  model: string;
  timeoutMs: number;
}

const DEFAULT_OLLAMA_BASE_URL = "http://127.0.0.1:11434";
const DEFAULT_DISTILLER_MODEL = "synapse-distiller-3b";
const DEFAULT_TIMEOUT_MS = 15_000;

export function getArticleDistillerConfig(
  env: Record<string, string | undefined> = process.env
): ArticleDistillerConfig | null {
  const flag = (env.SYNAPSE_DISTILLER_ENABLED || "").trim().toLowerCase();
  if (flag === "false" || flag === "0" || flag === "off") {
    return null;
  }

  const baseUrl = (
    env.SYNAPSE_DISTILLER_BASE_URL ||
    env.OLLAMA_HOST ||
    DEFAULT_OLLAMA_BASE_URL
  )
    .trim()
    .replace(/\/+$/, "");

  const model = (env.SYNAPSE_DISTILLER_MODEL || DEFAULT_DISTILLER_MODEL).trim();
  const parsedTimeout = Number.parseInt(env.SYNAPSE_DISTILLER_TIMEOUT_MS || "", 10);
  const timeoutMs =
    Number.isFinite(parsedTimeout) && parsedTimeout > 0
      ? parsedTimeout
      : DEFAULT_TIMEOUT_MS;

  return { baseUrl, model, timeoutMs };
}

export function validateDistillationPayload(raw: unknown): ArticleDistillation | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return null;
  }
  const obj = raw as Record<string, unknown>;

  if (typeof obj.title !== "string" || obj.title.trim().length === 0) return null;
  if (typeof obj.summary !== "string" || obj.summary.trim().length === 0) return null;

  if (
    !Array.isArray(obj.key_insights) ||
    obj.key_insights.length === 0 ||
    !obj.key_insights.every((item) => typeof item === "string" && item.trim().length > 0)
  ) {
    return null;
  }

  if (
    typeof obj.category !== "string" ||
    !(DISTILLER_CATEGORIES as readonly string[]).includes(obj.category)
  ) {
    return null;
  }

  if (
    typeof obj.signal_score !== "number" ||
    !Number.isInteger(obj.signal_score) ||
    obj.signal_score < 1 ||
    obj.signal_score > 10
  ) {
    return null;
  }

  if (
    !Array.isArray(obj.noise_flags) ||
    obj.noise_flags.length === 0 ||
    !obj.noise_flags.every(
      (f) => typeof f === "string" && (DISTILLER_NOISE_FLAGS as readonly string[]).includes(f)
    )
  ) {
    return null;
  }

  if (
    typeof obj.recommended_action !== "string" ||
    !(DISTILLER_ACTIONS as readonly string[]).includes(obj.recommended_action)
  ) {
    return null;
  }

  return {
    title: obj.title.trim(),
    summary: obj.summary.trim(),
    key_insights: obj.key_insights.map((s) => (s as string).trim()),
    category: obj.category as DistillerCategory,
    signal_score: obj.signal_score,
    noise_flags: obj.noise_flags as DistillerNoiseFlag[],
    recommended_action: obj.recommended_action as DistillerAction,
  };
}

export async function distillArticleLocally(
  article: { title?: string; text: string },
  opts?: {
    config?: ArticleDistillerConfig | null;
    fetchImpl?: typeof fetch;
  }
): Promise<ArticleDistillation | null> {
  const config = opts?.config !== undefined ? opts.config : getArticleDistillerConfig();
  if (!config) return null;

  const trimmedText = article.text.trim().slice(0, 6000);
  if (!trimmedText) return null;

  const userPrompt = article.title
    ? `Distill this article:\nTitle: ${article.title.trim()}\n\n${trimmedText}`
    : `Distill this article:\n\n${trimmedText}`;

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  const fetchFn = opts?.fetchImpl ?? fetch;

  try {
    const res = await fetchFn(`${config.baseUrl}/api/generate`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        model: config.model,
        prompt: userPrompt,
        stream: false,
        format: "json",
      }),
      signal: controller.signal,
    });

    if (!res.ok) return null;
    const body = (await res.json()) as { response?: unknown };
    if (typeof body.response !== "string") return null;

    const parsed = JSON.parse(body.response);
    return validateDistillationPayload(parsed);
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}
