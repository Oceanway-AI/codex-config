import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { previewPairing } from "./media-pairing";

export default function MediaConsentPreview({
  id,
  code,
}: {
  id: string;
  code: string;
}) {
  const [matched, setMatched] = useState(false);
  const [paid, setPaid] = useState(false);
  const [submitted, setSubmitted] = useState(false);
  return (
    <fieldset
      disabled={submitted}
      className="mx-6 flex flex-col gap-3 border-y border-border py-3 text-body text-fg-1"
    >
      <legend className="px-1 text-caption font-medium text-fg-2">
        官网授权预览 · 不扣费
      </legend>
      <label className="flex items-start gap-2">
        <Checkbox
          checked={matched}
          onCheckedChange={(v) => setMatched(v === true)}
        />
        <span>
          确认校验码与 <code className="font-mono">{code}</code> 一致
        </span>
      </label>
      <label className="flex items-start gap-2">
        <Checkbox checked={paid} onCheckedChange={(v) => setPaid(v === true)} />
        允许生成图片和视频并扣费
      </label>
      <Button
        type="button"
        size="compact"
        className="self-end"
        disabled={!matched || submitted}
        onClick={() => {
          previewPairing.confirm(id, code, paid);
          setSubmitted(true);
        }}
      >
        {submitted ? "等待回读…" : paid ? "模拟授权生成" : "模拟只读授权"}
      </Button>
    </fieldset>
  );
}
