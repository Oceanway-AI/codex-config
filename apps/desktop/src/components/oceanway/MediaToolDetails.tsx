import { useQuery } from "@tanstack/react-query";
import { oceanwayApi } from "@/lib/api/oceanway";

const labels: Record<string, string> = {
  get_image_models: "查看图片模型",
  generate_images: "生成或编辑图片",
  get_image_job: "查看图片进度与结果",
  cancel_image_job: "取消排队中的图片",
  retry_image_job: "重试未完成的图片",
  get_video_models: "查看视频模型",
  generate_video: "生成视频",
  get_video_job: "获取视频进度与文件",
};

export function MediaToolDetails({
  registered,
  apps,
}: {
  registered: boolean;
  apps: string[];
}) {
  const { data, isError } = useQuery({
    queryKey: ["oceanway", "mcp-details"],
    queryFn: oceanwayApi.mcpDetails,
    staleTime: 0,
    refetchOnMount: "always",
    retry: false,
  });
  if (isError)
    return (
      <p role="status" className="text-caption text-fg-2">
        无法读取本机工具配置
      </p>
    );
  if (!data)
    return (
      <p role="status" className="text-caption text-fg-3">
        正在读取工具…
      </p>
    );
  if (!Array.isArray(data.tools)) return null;
  const usesVideo = data.tools.includes("generate_video");
  return (
    <div className="flex min-w-0 flex-col gap-2 text-caption text-fg-2">
      {registered && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
          <dt>服务地址</dt>
          <dd className="break-all">{data.endpoint ?? "未保存"}</dd>
          <dt>已启用应用</dt>
          <dd>{apps.join("、") || "无"}</dd>
        </dl>
      )}
      <p>
        {registered ? "已注册" : "可配置"} · 图片生成与编辑、任务查询
        {usesVideo ? "、视频生成与下载" : ""}
      </p>
      <details>
        <summary className="w-fit cursor-pointer font-medium text-fg-1">
          工具清单（{data.tools.length}）
        </summary>
        <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
          {data.tools.map((id) => (
            <div key={id} className="contents">
              <dt className="font-mono">{id}</dt>
              <dd>{labels[id] ?? id}</dd>
            </div>
          ))}
        </dl>
      </details>
      {!usesVideo && !registered && (
        <p>官方站点可另行启用视频；其他 New API 站点仅提供图片工具。</p>
      )}
    </div>
  );
}
