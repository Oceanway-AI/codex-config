import { useId } from "react";
import { fieldClass, Input } from "@/components/ui/input";
import {
  CODEX_REASONING_LEVELS,
  type CodexEffort,
} from "@/config/codexReasoning";
import type { CodexPreferences } from "@/lib/api/oceanway";

const effortNames: Record<CodexEffort, string> = {
  none: "关闭",
  minimal: "最低",
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "特高",
  max: "最高",
  ultra: "极致",
};

export interface CodexDraft {
  reasoningEffort?: CodexEffort | null;
  contextWindow?: string;
}

export function codexEdits(
  draft: CodexDraft,
  current?: CodexPreferences | null,
) {
  const changes: Partial<CodexPreferences> = {};
  const effort = draft.reasoningEffort;
  if (effort !== undefined && effort !== (current?.reasoningEffort ?? null)) {
    changes.reasoningEffort = effort;
  }
  const text = draft.contextWindow?.trim();
  if (text !== undefined) {
    if (
      text &&
      (!/^\d+$/.test(text) ||
        Number(text) < 1 ||
        !Number.isSafeInteger(Number(text)))
    ) {
      return {
        error: "请输入有效的正整数，例如 128000，或留空使用模型默认值。",
      };
    }
    const tokens = text ? Number(text) : null;
    if (tokens !== (current?.contextWindow ?? null))
      changes.contextWindow = tokens;
  }
  return { changes: Object.keys(changes).length ? changes : undefined };
}

export function CodexPreferenceFields({
  current,
  draft,
  onChange,
  disabled,
  error,
}: {
  current?: CodexPreferences | null;
  draft: CodexDraft;
  onChange: (next: CodexDraft) => void;
  disabled: boolean;
  error?: string;
}) {
  const listId = useId();
  const hintId = useId();
  const effort =
    draft.reasoningEffort === undefined
      ? current?.reasoningEffort
      : draft.reasoningEffort;
  const tokens =
    draft.contextWindow ?? current?.contextWindow?.toString() ?? "";
  return (
    <div className="space-y-2 border-t border-border px-4 py-3">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,160px),1fr))] gap-3">
        <label className="grid gap-1 text-caption text-fg-2">
          思考强度
          <select
            className={`${fieldClass} h-8`}
            value={effort ?? ""}
            disabled={disabled}
            onChange={(event) => {
              const level = CODEX_REASONING_LEVELS.find(
                (key) => key === event.target.value,
              );
              onChange({ ...draft, reasoningEffort: level ?? null });
            }}
          >
            <option value="">模型默认</option>
            {CODEX_REASONING_LEVELS.map((key) => (
              <option key={key} value={key}>
                {effortNames[key]} · {key}
              </option>
            ))}
          </select>
        </label>
        <label className="grid min-w-0 gap-1 text-caption text-fg-2">
          上下文长度（token）
          <Input
            inputMode="numeric"
            placeholder="留空使用模型默认值"
            value={tokens}
            list={listId}
            disabled={disabled}
            aria-invalid={!!error}
            aria-describedby={hintId}
            onChange={(event) =>
              onChange({ ...draft, contextWindow: event.target.value })
            }
          />
        </label>
        <datalist id={listId}>
          {[128000, 200000, 256000, 400000, 1000000].map((size) => (
            <option key={size} value={size} />
          ))}
        </datalist>
      </div>
      <p
        id={hintId}
        role={error ? "alert" : undefined}
        className={
          error ? "text-caption text-danger" : "text-caption text-fg-3"
        }
      >
        {error ??
          "应用于所选 Codex 模型，请按模型支持的档位和窗口上限填写。清空长度可恢复默认值。"}
      </p>
    </div>
  );
}
