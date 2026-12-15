// Reasoning effort levels Codex understands, in ascending depth order. The
// backend drops unknown values, so the UI only offers canonical ones.
export const CODEX_REASONING_LEVELS = [
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
  "ultra",
] as const;

export type CodexEffort = (typeof CODEX_REASONING_LEVELS)[number];
