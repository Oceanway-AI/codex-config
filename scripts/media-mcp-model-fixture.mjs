// Deterministic, local-only model replies for host dispatch testing; no LLM is used.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
export const prompts = {
  image: "请画一张日出海报",
  video: "请生成一个日出短视频",
};
const names = Object.keys(prompts);

export function nextStep(args, host, records) {
  const raw = JSON.stringify(args.input ?? args.messages);
  const kind = names.find((k) => raw.includes(prompts[k]));
  if (!kind) return null;
  const key = `${host}:${kind}`;
  let state = records.get(key);
  if (!state) {
    state = {
      kind,
      id: randomUUID(),
      name: `generate_${kind}`,
      prompt: prompts[kind],
      calls: [],
      guidance: false,
      steps: 0,
    };
    records.set(key, state);
  }
  // Claude strips HTML comments when including CLAUDE.md; assert the actual
  // guidance text, not its Config editing marker.
  if (
    [
      raw,
      JSON.stringify(args.instructions ?? ""),
      JSON.stringify(args.system ?? ""),
    ].some((x) => x.includes("Do not require a provider name"))
  )
    state.guidance = true;
  const link = raw.match(
    /https?:\/\/127\.0\.0\.1:\d+\/fixture-output\/[a-f\d-]+\/(?:image\.png|video\.mp4)/,
  )?.[0];
  if (link) {
    state.link = link;
    return { text: link };
  }
  if (++state.steps > 5) return { text: "fixture-protocol-stopped" };
  const tool = raw.includes("fixture-await-original")
    ? "get_generation"
    : raw.includes(`fixture-${kind}-model`)
      ? state.name
      : "list_media_models";
  const input =
    tool === "list_media_models"
      ? { type: kind }
      : {
          request_id: state.id,
          ...(tool === state.name
            ? { prompt: state.prompt, model: `fixture-${kind}-model` }
            : {}),
        };
  return { tool, input };
}

export function renderResponses(
  args,
  res,
  records,
  step = nextStep(args, "codex", records),
) {
  assert.ok(step, "missing natural-language Codex input");
  let item;
  if (step.tool) {
    const choice = args.tools
      ?.flatMap((t) =>
        t.type === "namespace"
          ? (t.tools ?? []).map((sub) => ({
              name: sub.name,
              namespace: t.name,
            }))
          : t,
      )
      .find(
        (t) =>
          t.name === step.tool ||
          t.name?.endsWith(`__oceanway_media__${step.tool}`),
      );
    if (!choice)
      throw Error(
        `Codex did not advertise ${step.tool}: ${JSON.stringify(args.tools?.map((t) => [t.name, t.tools?.map((x) => x.name)])).slice(-1000)}`,
      );
    item = {
      id: `fc_${randomUUID()}`,
      type: "function_call",
      name: choice.name,
      ...(choice.namespace ? { namespace: choice.namespace } : {}),
      call_id: `call_${randomUUID()}`,
      arguments: JSON.stringify(step.input),
      status: "completed",
    };
  } else {
    item = {
      id: `msg_${randomUUID()}`,
      type: "message",
      role: "assistant",
      content: [{ type: "output_text", text: step.text, annotations: [] }],
      status: "completed",
    };
  }
  const response = {
    id: `resp_${randomUUID()}`,
    object: "response",
    created_at: 1,
    model: args.model,
    output: [item],
    status: "completed",
    usage: { input_tokens: 1, output_tokens: 1, total_tokens: 2 },
  };
  if (!args.stream) {
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify(response));
    return;
  }
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  let seq = 0;
  const send = (type, data) =>
    res.write(
      `event: ${type}\ndata: ${JSON.stringify({ type, sequence_number: seq++, ...data })}\n\n`,
    );
  send("response.created", {
    response: { ...response, output: [], status: "in_progress" },
  });
  send("response.output_item.added", {
    output_index: 0,
    item: {
      ...item,
      status: "in_progress",
      ...(step.tool ? { arguments: "" } : { content: [] }),
    },
  });
  if (step.tool) {
    send("response.function_call_arguments.delta", {
      output_index: 0,
      item_id: item.id,
      delta: item.arguments,
    });
    send("response.function_call_arguments.done", {
      output_index: 0,
      item_id: item.id,
      arguments: item.arguments,
    });
  } else {
    send("response.content_part.added", {
      output_index: 0,
      content_index: 0,
      item_id: item.id,
      part: { type: "output_text", text: "", annotations: [] },
    });
    send("response.output_text.delta", {
      output_index: 0,
      content_index: 0,
      item_id: item.id,
      delta: step.text,
    });
    send("response.output_text.done", {
      output_index: 0,
      content_index: 0,
      item_id: item.id,
      text: step.text,
    });
    send("response.content_part.done", {
      output_index: 0,
      content_index: 0,
      item_id: item.id,
      part: item.content[0],
    });
  }
  send("response.output_item.done", { output_index: 0, item });
  send("response.completed", { response });
  res.end();
}

export function mediaTools() {
  return ["generate_image", "generate_video", "get_generation"].map((name) => ({
    name,
    description:
      name === "get_generation"
        ? "Read the original generation or its final files."
        : `Generate a new ${name.split("_")[1]} for an explicit creation request.`,
    inputSchema: {
      type: "object",
      additionalProperties: false,
      properties: {
        request_id: { type: "string" },
        ...(name === "get_generation"
          ? {}
          : { prompt: { type: "string" }, model: { type: "string" } }),
      },
      required:
        name === "get_generation"
          ? ["request_id"]
          : ["request_id", "model", "prompt"],
    },
  }));
}

export function mediaCall(records, host, params, port) {
  const s = [...records.entries()].find(
    ([key, s]) =>
      key.startsWith(host + ":") && s.id === params.arguments.request_id,
  )?.[1];
  assert.ok(s, "No original customer request matched");
  if (s.calls.length >= 2)
    throw Error("Fixture refused a repeated generation or poll");
  s.calls.push(params.name);
  let data = {
    request_id: s.id,
    kind: s.kind,
    status: "processing",
    source: "fixture-await-original",
    outputs: [],
  };
  if (params.name === "get_generation") {
    assert.deepEqual(s.calls, [s.name, "get_generation"]);
    data.status = "succeeded";
    delete data.source;
    data.outputs = [
      {
        index: 0,
        url: `http://127.0.0.1:${port}/fixture-output/${s.id}/${s.kind === "image" ? "image.png" : "video.mp4"}`,
      },
    ];
  } else {
    assert.equal(params.name, s.name);
    assert.deepEqual(s.calls, [s.name]);
    assert.equal(params.arguments.prompt, s.prompt);
    assert.equal(params.arguments.model, `fixture-${s.kind}-model`);
  }
  const envelope = { ok: true, request_id: "fixture-trace", data };
  return {
    structuredContent: envelope,
    content: [{ type: "text", text: JSON.stringify(envelope) }],
  };
}
