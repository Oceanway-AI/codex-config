import { useEffect, useRef } from "react";
import { Languages, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import type { LanguageResult } from "@/lib/api/oceanway";

export function CodexLanguageControls({
  checked,
  onChange,
  onAction,
  managed,
  disabled,
  running,
  outcome,
  showLaunch,
  onLaunch,
}: {
  checked: boolean;
  onChange?: (checked: boolean) => void;
  onAction: (restore: boolean) => void;
  managed: boolean;
  disabled: boolean;
  running: boolean;
  outcome?: LanguageResult;
  showLaunch: boolean;
  onLaunch: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (running || outcome) {
      panel.current?.scrollIntoView?.({ block: "nearest" });
    }
  }, [running, outcome]);

  return (
    <div ref={panel} className="space-y-1.5 border-t border-border px-4 py-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        {onChange ? (
          <label className="flex cursor-pointer items-center gap-2 text-body">
            <Checkbox
              checked={checked}
              disabled={disabled}
              onCheckedChange={(value) => onChange(value === true)}
            />
            启用中文界面
          </label>
        ) : (
          <span className="flex items-center gap-2 text-body">
            <Languages className="h-4 w-4 text-fg-2" />
            界面语言
          </span>
        )}
        <div className="ms-auto flex flex-wrap gap-1">
          {managed && (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={disabled}
              onClick={() => onAction(true)}
            >
              恢复原语言偏好
            </Button>
          )}
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={disabled}
            onClick={() => onAction(false)}
          >
            修复中文界面
          </Button>
          {showLaunch && outcome && !checked && (
            <Button
              type="button"
              size="compact"
              disabled={disabled}
              onClick={onLaunch}
            >
              打开 Codex
            </Button>
          )}
        </div>
      </div>
      {running ? (
        <p
          role="status"
          className="flex items-center gap-2 text-caption text-fg-2"
        >
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
          正在处理语言设置，请等待临时窗口退出。
        </p>
      ) : (
        <>
          {outcome && !checked && (
            <p
              role="status"
              className={
                outcome.ok
                  ? "text-caption text-success-text"
                  : "text-caption text-warning-text"
              }
            >
              {outcome.message}
            </p>
          )}
          <p className="text-caption leading-relaxed text-fg-3">
            {checked && onChange
              ? "将随一键配置启用简体中文。请先保存工作，配置时会临时打开并退出 Codex。"
              : outcome?.ok
                ? "如果更新或切换账号后变回英文，可在这里单独修复。"
                : "单独修复无需 API Key。请先保存工作，修复时会临时打开并退出 Codex。"}
          </p>
        </>
      )}
    </div>
  );
}
