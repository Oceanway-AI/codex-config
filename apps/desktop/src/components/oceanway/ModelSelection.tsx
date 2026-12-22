import { useState } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";

export function ModelSelection({
  label,
  choices,
  manualChoices = [],
  selected,
  defaultModel,
  disabled,
  onChange,
}: {
  label: string;
  choices: string[];
  manualChoices?: string[];
  selected: string[];
  defaultModel: string;
  disabled: boolean;
  onChange: (models: string[], defaultModel: string) => void;
}) {
  const [search, setSearch] = useState("");
  const matches = (id: string) =>
    id.toLowerCase().includes(search.trim().toLowerCase());
  const visible = choices.filter(matches);
  const manual = manualChoices.filter(matches);
  function update(next: string[]) {
    onChange(
      next,
      next.includes(defaultModel) ? defaultModel : (next[0] ?? ""),
    );
  }
  function renderChoice(id: string, requiresConfirmation: boolean) {
    const checked = selected.includes(id);
    return (
      <label
        key={id}
        className="flex cursor-pointer items-center gap-3 rounded-control px-2 py-2 hover:bg-subtle"
      >
        <Checkbox
          aria-label={`接入 ${label} ${id}`}
          checked={checked}
          disabled={
            disabled ||
            (!requiresConfirmation && selected.length === 1 && checked)
          }
          onCheckedChange={(next) =>
            update(
              next
                ? [...selected, id]
                : selected.filter((model) => model !== id),
            )
          }
        />
        <span className="min-w-0 break-all text-body">{id}</span>
        {id === defaultModel && (
          <span className="ml-auto shrink-0 text-caption text-fg-3">默认</span>
        )}
      </label>
    );
  }
  return (
    <div className="space-y-3" role="group" aria-label={`${label}接入模型`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-caption text-fg-2">
          勾选要接入的模型 · 已选 {selected.length} 个
        </span>
        <Button
          variant="quiet"
          size="compact"
          disabled={disabled || !visible.length}
          onClick={() => update([...new Set([...selected, ...visible])])}
        >
          全选当前列表
        </Button>
      </div>
      {choices.length + manualChoices.length > 5 && (
        <Input
          aria-label={`搜索${label}模型`}
          placeholder="搜索模型"
          value={search}
          disabled={disabled}
          onChange={(event) => setSearch(event.target.value)}
        />
      )}
      <div className="max-h-60 space-y-1 overflow-y-auto rounded-control border border-border bg-surface p-2">
        {visible.map((id) => renderChoice(id, false))}
        {manual.length > 0 && (
          <div role="group" aria-label="需要手动确认的模型">
            <p className="border-t border-border px-2 pt-2 text-caption text-warning-text">
              站点未明确以下模型的用途。请确认支持对话后逐个勾选。
            </p>
            {manual.map((id) => renderChoice(id, true))}
          </div>
        )}
        {!visible.length && !manual.length && (
          <p className="p-2 text-caption text-fg-3">没有匹配的模型</p>
        )}
      </div>
      <label className="flex flex-wrap items-center gap-2 text-caption text-fg-2">
        <span className="w-16 shrink-0">默认模型</span>
        <select
          aria-label={`${label}默认模型`}
          value={defaultModel}
          disabled={disabled || !selected.length}
          onChange={(event) => onChange(selected, event.target.value)}
          className="h-9 min-w-0 flex-1 rounded-control border border-input bg-surface px-2 text-body"
        >
          {!selected.length && <option value="">请先选择模型</option>}
          {selected.map((id) => (
            <option key={id} value={id}>
              {id}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
