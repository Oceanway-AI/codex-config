// macOS: exercise the installed host CLIs, with fresh profiles and loopback-only networking.
// Usage: node scripts/media-mcp-host-smoke.mjs <media_host_fixture> <codex> <claude>
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  mkdtemp,
  mkdir,
  realpath,
  readFile,
  writeFile,
  rm,
} from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import {
  mediaCall,
  mediaTools,
  nextStep,
  prompts,
  renderResponses,
} from "./media-mcp-model-fixture.mjs";

if (process.argv[5] === "--platform-fixture") {
  const { runPlatformHost } = await import("./media-mcp-platform-fixture.mjs");
  await runPlatformHost(...process.argv.slice(2, 5).map((p) => resolve(p)));
  process.exit(0);
}
if (process.platform !== "darwin" || process.argv.length !== 5)
  throw Error(
    "Requires macOS sandbox-exec, the fixture, Codex CLI and Claude Code.",
  );
const [fixture, codex, claude] = process.argv.slice(2).map((p) => resolve(p));
const root = await realpath(
  await mkdtemp(join(tmpdir(), "oceanway-mcp-hosts-")),
);
const home = join(root, ".oceanway-config");
const trace = { codex: [], "claude-code": [] };
let claudeInferredTool = false;
const records = new Map();
const files = {};
const server = createServer(async (req, res) => {
  try {
    if (req.url?.startsWith("/fixture-output/")) {
      assert.equal(req.method, "GET");
      assert.equal(req.headers.authorization, undefined);
      const parts = req.url.split("/");
      const state = [...records.values()].find(
        (s) => s.id === parts[2] && s.link,
      );
      assert.ok(state);
      res.writeHead(200, {
        "Content-Type": state.kind === "image" ? "image/png" : "video/mp4",
      });
      res.end(files[state.kind]);
      return;
    }
    if (req.url?.startsWith("/v1/responses")) {
      let raw = "";
      for await (const c of req) raw += c;
      renderResponses(JSON.parse(raw), res, records);
      return;
    }
    if (req.url?.startsWith("/v1/messages")) {
      // Free deterministic Messages fixture: drive the real Claude tool dispatch
      // without calling a language model or granting access to built-in tools.
      let raw = "";
      for await (const c of req) raw += c;
      const args = JSON.parse(raw);
      const step = nextStep(args, "claude-code", records);
      const tool = args.tools?.find((t) =>
        t.name?.endsWith(
          `__oceanway_media__${step?.tool ?? "list_media_models"}`,
        ),
      );
      const done = step
        ? !!step.text
        : JSON.stringify(args.messages).includes("fixture-visible-model");
      assert.ok(tool || done);
      const content = done
        ? { type: "text", text: step?.text ?? "fixture-read-complete" }
        : {
            type: "tool_use",
            id: `toolu_${randomUUID()}`,
            name: tool.name,
            input: step?.input ?? {},
          };
      if (done) claudeInferredTool = true;
      const msg = {
        id: "msg_fixture",
        type: "message",
        role: "assistant",
        model: args.model,
        content: [content],
        stop_reason: done ? "end_turn" : "tool_use",
        stop_sequence: null,
        usage: { input_tokens: 1, output_tokens: 1 },
      };
      if (!args.stream) {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify(msg));
        return;
      }
      res.writeHead(200, { "Content-Type": "text/event-stream" });
      function send(type, data = {}) {
        res.write(
          `event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`,
        );
      }
      send("message_start", {
        message: { ...msg, content: [], stop_reason: null },
      });
      send("content_block_start", {
        index: 0,
        content_block: done
          ? { type: "text", text: "" }
          : { ...content, input: {} },
      });
      send("content_block_delta", {
        index: 0,
        delta: done
          ? { type: "text_delta", text: content.text }
          : {
              type: "input_json_delta",
              partial_json: JSON.stringify(step?.input ?? {}),
            },
      });
      send("content_block_stop", { index: 0 });
      send("message_delta", {
        delta: { stop_reason: msg.stop_reason, stop_sequence: null },
        usage: { output_tokens: 1 },
      });
      send("message_stop");
      res.end();
      return;
    }
    assert.equal(req.url, "/mcp/media");
    assert.equal(req.method, "POST");
    const hostKey = req.headers.authorization?.replace(
      "Bearer fixture-media-",
      "",
    );
    assert.ok(Object.hasOwn(trace, hostKey));
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const msg = JSON.parse(Buffer.concat(chunks));
    trace[hostKey].push(msg.method);
    if (!Object.hasOwn(msg, "id")) {
      res.writeHead(202);
      res.end();
      return;
    }
    let result;
    switch (msg.method) {
      case "initialize":
        result = {
          protocolVersion: msg.params.protocolVersion,
          capabilities: { tools: {} },
          serverInfo: { name: "Oceanway fixture", version: "1" },
        };
        break;
      case "tools/list":
        result = {
          tools: [
            {
              name: "list_media_models",
              description: "List only the fixture models.",
              inputSchema: {
                type: "object",
                properties: {
                  type: { type: "string", enum: ["image", "video"] },
                },
                additionalProperties: false,
              },
            },
            ...mediaTools(),
          ],
        };
        break;
      case "tools/call":
        if (msg.params.name === "list_media_models") {
          const kind = msg.params.arguments.type;
          result = {
            content: [
              {
                type: "text",
                text: kind
                  ? JSON.stringify({
                      ok: true,
                      data: {
                        items: [
                          { id: `fixture-${kind}-model`, model_type: kind },
                        ],
                      },
                    })
                  : "fixture-visible-model",
              },
            ],
          };
        } else
          result = mediaCall(
            records,
            hostKey,
            msg.params,
            server.address().port,
          );
        break;
      case "resources/list":
        result = { resources: [] };
        break;
      case "resources/templates/list":
        result = { resourceTemplates: [] };
        break;
      case "prompts/list":
        result = { prompts: [] };
        break;
      case "ping":
        result = {};
        break;
      default:
        throw Error("unexpected method");
    }
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ jsonrpc: "2.0", id: msg.id, result }));
  } catch (e) {
    console.error(`fixture ${req.url}: ${e.message}`);
    res.writeHead(400);
    res.end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const env = {
  PATH: "/opt/homebrew/bin:/usr/bin:/bin",
  HOME: root,
  CODEX_HOME: join(root, ".codex"),
  CC_SWITCH_TEST_HOME: root,
  OCEANWAY_CONFIG_HOME: home,
  DISABLE_TELEMETRY: "1",
  DISABLE_ERROR_REPORTING: "1",
  DISABLE_AUTOUPDATER: "1",
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
  ANTHROPIC_API_KEY: "fixture-only",
  OPENAI_API_KEY: "fixture-only",
  ANTHROPIC_BASE_URL: `http://127.0.0.1:${server.address().port}`,
  ENABLE_TOOL_SEARCH: "false",
  MAX_THINKING_TOKENS: "0",
  HTTP_PROXY: "http://127.0.0.1:1",
  HTTPS_PROXY: "http://127.0.0.1:1",
  ALL_PROXY: "http://127.0.0.1:1",
  NO_PROXY: "127.0.0.1,localhost",
};
const profile =
  '(version 1)(allow default)(deny network*)(allow network-outbound (remote ip "localhost:*"))(allow network-inbound (local ip "localhost:*"))(allow network-bind (local ip "localhost:*"))';
const live = new Set();
function start(cmd, args) {
  const p = spawn("/usr/bin/sandbox-exec", ["-p", profile, cmd, ...args], {
    env,
    cwd: root,
    stdio: ["pipe", "pipe", "pipe"],
  });
  live.add(p);
  p.once("close", () => live.delete(p));
  return p;
}
async function cli(cmd, args) {
  const p = start(cmd, args);
  let text = "";
  p.stdin.end();
  p.stdout.on("data", (c) => (text += c));
  p.stderr.on("data", (c) => (text += c));
  const exit = await new Promise((ok, fail) => {
    const timer = setTimeout(() => {
      p.kill();
      fail(
        Error(
          `Host CLI ${args[0]} timed out. Last output: ${text.slice(-900)}. Calls: ${JSON.stringify([...records].map(([k, v]) => [k, v.calls]))}`,
        ),
      );
    }, 30000);
    p.once("close", (code) => {
      clearTimeout(timer);
      ok(code);
    });
  });
  if (exit !== 0)
    throw Error(`Host CLI ${args.join(" ")} failed: ${text.slice(-600)}`);
  return text;
}
try {
  await Promise.all(
    [".codex", ".claude", ".oceanway-config"].map((k) =>
      mkdir(join(root, k), { mode: 0o700 }),
    ),
  );
  await writeFile(join(home, "loopback.port"), String(server.address().port));
  files.image = await readFile(
    new URL("../apps/desktop/src-tauri/icons/32x32.png", import.meta.url),
  );
  const video = join(root, "clip.mp4");
  await cli("/opt/homebrew/bin/ffmpeg", [
    "-loglevel",
    "error",
    "-f",
    "lavfi",
    "-i",
    "color=c=blue:s=16x16:d=0.12",
    "-frames:v",
    "2",
    "-c:v",
    "mpeg4",
    "-an",
    video,
  ]);
  files.video = await readFile(video);
  await writeFile(
    join(root, ".codex/config.toml"),
    `model="gpt-5.2"\nmodel_provider="fixture"\n[model_providers.fixture]\nname="Fixture"\nbase_url="http://127.0.0.1:${server.address().port}/v1"\nwire_api="responses"\nenv_key="OPENAI_API_KEY"\nsupports_websockets=false\n[analytics]\nenabled=false\n[projects.` +
      JSON.stringify(root) +
      ']\ntrust_level="trusted"\n',
  );
  await cli(fixture, ["--seed-host-fixture"]);
  const cv = (await cli(codex, ["--version"])).trim(),
    av = (await cli(claude, ["--version"])).trim();
  const claudeResult = await cli(claude, ["mcp", "list"]);
  if (!trace["claude-code"].includes("initialize"))
    throw Error(`Claude Code did not initialize: ${claudeResult.slice(-600)}`);
  await cli(claude, [
    "-p",
    "List fixture media models.",
    "--model",
    "haiku",
    "--effort",
    "low",
    "--tools",
    "",
    "--allowedTools",
    "mcp__oceanway_media__list_media_models",
    "--permission-mode",
    "dontAsk",
    "--no-session-persistence",
    "--system-prompt",
    "Call the supplied read-only media tool once.",
  ]);
  assert.ok(
    claudeInferredTool && trace["claude-code"].includes("tools/call"),
    "Claude Code did not use the registered media tool.",
  );
  const proc = start(codex, ["app-server", "--listen", "stdio://"]);
  proc.stderr.resume();
  const waiting = new Map();
  const turns = new Map();
  let seq = 0;
  const lines = createInterface({ input: proc.stdout });
  lines.on("line", (line) => {
    let v;
    try {
      v = JSON.parse(line);
    } catch {
      return;
    }
    if (v.method === "mcpServer/elicitation/request" && v.id !== undefined) {
      // Isolated test client answers the *host* permission prompt for this
      // single fixture server. Customer settings and other servers stay intact.
      const accept = v.params.serverName === "oceanway_media";
      proc.stdin.write(
        JSON.stringify({
          id: v.id,
          result: { action: accept ? "accept" : "decline", content: null },
        }) + "\n",
      );
      return;
    }
    if (v.method && v.id !== undefined) {
      proc.stdin.write(
        JSON.stringify({
          id: v.id,
          error: { code: -32601, message: "Unexpected fixture request" },
        }) + "\n",
      );
      return;
    }
    const turn = turns.get(v.params?.threadId);
    if (
      turn &&
      v.method === "item/completed" &&
      v.params.item.type === "agentMessage"
    )
      turn.output += v.params.item.text;
    if (turn && v.method === "turn/completed") turn.finish(v.params.turn);
    waiting.get(v.id)?.(v);
  });
  function call(method, params) {
    const id = ++seq;
    return new Promise((ok, fail) => {
      const timer = setTimeout(() => {
        waiting.delete(id);
        fail(Error(`Codex ${method} timed out.`));
      }, 20000);
      waiting.set(id, (v) => {
        waiting.delete(id);
        clearTimeout(timer);
        if (v.error) fail(Error(`Codex ${method}: ${v.error.message}`));
        else ok(v.result);
      });
      proc.stdin.write(JSON.stringify({ id, method, params }) + "\n");
    });
  }
  await call("initialize", {
    clientInfo: { name: "oceanway_host_smoke", version: "1" },
    capabilities: { experimentalApi: true },
  });
  proc.stdin.write('{"method":"initialized"}\n');
  const { thread } = await call("thread/start", {
    cwd: root,
    ephemeral: true,
    approvalPolicy: "never",
    sandbox: "read-only",
  });
  const listed = await call("mcpServerStatus/list", {
    threadId: thread.id,
    serverName: "oceanway_media",
    detail: "toolsAndAuthOnly",
  });
  assert.ok(
    JSON.stringify(listed).includes("list_media_models"),
    "Codex did not discover the tool",
  );
  const called = await call("mcpServer/tool/call", {
    threadId: thread.id,
    server: "oceanway_media",
    tool: "list_media_models",
    arguments: {},
  });
  assert.ok(
    JSON.stringify(called).includes("fixture-visible-model"),
    "Codex did not receive the fixture result",
  );
  assert.ok(trace.codex.includes("tools/call"));
  async function runCodexNatural(prompt) {
    const { thread } = await call("thread/start", {
      cwd: root,
      ephemeral: true,
      approvalPolicy: "on-request",
      sandbox: "read-only",
    });
    let finish;
    const finished = new Promise((ok, fail) => {
      const timer = setTimeout(
        () =>
          fail(
            Error(
              `Codex natural turn timed out; fixture calls ${JSON.stringify([...records].map(([k, v]) => [k, v.calls]))}`,
            ),
          ),
        25000,
      );
      finish = (v) => {
        clearTimeout(timer);
        v.status === "completed"
          ? ok()
          : fail(
              Error("Codex natural turn failed: " + JSON.stringify(v.error)),
            );
      };
    });
    const state = { output: "", finish };
    turns.set(thread.id, state);
    await call("turn/start", {
      threadId: thread.id,
      input: [{ type: "text", text: prompt, text_elements: [] }],
    });
    await finished;
    turns.delete(thread.id);
    return state.output;
  }
  for (const [kind, prompt] of Object.entries(prompts)) {
    assert.ok(!/oceanway|mcp/i.test(prompt));
    for (const host of ["codex", "claude-code"]) {
      const text =
        host === "codex"
          ? await runCodexNatural(prompt)
          : await cli(claude, [
              "-p",
              prompt,
              "--model",
              "haiku",
              "--effort",
              "low",
              "--tools",
              "",
              "--allowedTools",
              "mcp__oceanway_media__list_media_models,mcp__oceanway_media__generate_image,mcp__oceanway_media__generate_video,mcp__oceanway_media__get_generation",
              "--permission-mode",
              "dontAsk",
              "--no-session-persistence",
            ]);
      const state = records.get(`${host}:${kind}`);
      assert.ok(
        state?.link && text.includes(state.link),
        `${host} did not return the ${kind} output; state=${JSON.stringify(state)}; last=${text.slice(-600)}`,
      );
      assert.ok(
        state.guidance,
        `${host} did not load the installed host instructions`,
      );
      assert.deepEqual(state.calls, [`generate_${kind}`, "get_generation"]);
      const downloaded = await fetch(state.link);
      assert.ok(
        downloaded.ok &&
          files[kind].equals(Buffer.from(await downloaded.arrayBuffer())),
      );
    }
  }
  console.log(
    JSON.stringify({
      codex: cv,
      claudeCode: av,
      trace,
      naturalLanguage: [...records].map(([caseId, state]) => ({
        case: caseId,
        calls: state.calls,
        verifiedBytes: files[state.kind].length,
      })),
      paidRequests: 0,
      scope: "isolated local fixture",
    }),
  );
} finally {
  for (const p of live) p.kill("SIGKILL");
  await new Promise((resolve) => server.close(resolve));
  await rm(root, { recursive: true, force: true });
}
