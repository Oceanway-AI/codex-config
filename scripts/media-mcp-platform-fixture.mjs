// Parent supplies one disposable PG/HTTP fixture bearer on stdin (never argv or
// environment). Only the production bridge reads it from its private profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import {
  mkdtemp,
  mkdir,
  readFile,
  realpath,
  rm,
  writeFile,
} from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { prompts, renderResponses } from "./media-mcp-model-fixture.mjs";

function envelopes(value, out = [], depth = 0) {
  if (depth > 8 || !value) return out;
  if (typeof value === "string") {
    if (value.length < 2 << 20) {
      const trim = value.trim();
      if (trim.startsWith('"')) {
        try {
          return envelopes(JSON.parse(trim), out, depth + 1);
        } catch {}
      }
      // Codex may wrap tool JSON in a "Wall time / Output:" text envelope.
      for (const match of [...trim.matchAll(/[\[{]/g)].slice(0, 24)) {
        try {
          envelopes(JSON.parse(trim.slice(match.index)), out, depth + 1);
          break;
        } catch {}
      }
    }
  } else if (Array.isArray(value)) {
    for (const v of value) envelopes(v, out, depth + 1);
  } else if (typeof value === "object") {
    if (
      Object.hasOwn(value, "ok") &&
      (Object.hasOwn(value, "data") || Object.hasOwn(value, "error"))
    )
      out.push(value);
    else for (const v of Object.values(value)) envelopes(v, out, depth + 1);
  }
  return out;
}
function renderMessages(args, res, step) {
  const tool =
    step.tool &&
    args.tools?.find((t) => t.name?.endsWith("__oceanway_media__" + step.tool));
  if (!step.text && !tool)
    throw Error("Claude did not discover required Platform tool");
  const done = !!step.text;
  const block = done
    ? { type: "text", text: step.text }
    : {
        type: "tool_use",
        id: "toolu_fixture_" + step.seq,
        name: tool.name,
        input: step.input,
      };
  const msg = {
    id: "msg_fixture_" + step.seq,
    type: "message",
    role: "assistant",
    model: args.model,
    content: [block],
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
  function frame(type, data = {}) {
    res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
  }
  frame("message_start", {
    message: { ...msg, content: [], stop_reason: null },
  });
  frame("content_block_start", {
    index: 0,
    content_block: done ? { type: "text", text: "" } : { ...block, input: {} },
  });
  frame("content_block_delta", {
    index: 0,
    delta: done
      ? { type: "text_delta", text: step.text }
      : { type: "input_json_delta", partial_json: JSON.stringify(step.input) },
  });
  frame("content_block_stop", { index: 0 });
  frame("message_delta", {
    delta: { stop_reason: msg.stop_reason, stop_sequence: null },
    usage: { output_tokens: 1 },
  });
  frame("message_stop");
  res.end();
}

export async function runPlatformHost(binary, codex, claude) {
  assert.equal(
    process.platform,
    "darwin",
    "isolated host smoke uses macOS sandbox-exec",
  );
  const stdin = createInterface({ input: process.stdin })[
    Symbol.asyncIterator
  ]();
  const cfg = JSON.parse((await stdin.next()).value);
  assert.ok(
    Number.isInteger(cfg.port) && cfg.port > 0 && cfg.port <= 65535,
    "invalid loopback port",
  );
  assert.ok(
    ["codex", "claude-code"].includes(cfg.client) &&
      Object.hasOwn(prompts, cfg.kind),
    "invalid fixture host",
  );
  assert.ok(
    /^ow_mcp_gen_[A-Za-z0-9_-]{43}$/.test(cfg.token),
    "expected a disposable generation proof",
  );
  assert.ok(
    /^[A-Za-z0-9_-]{1,128}$/.test(cfg.request_id) &&
      /^fixture-[a-z0-9_-]+$/.test(cfg.model),
    "invalid fixture request",
  );
  assert.ok(
    typeof cfg.prompt === "string" && cfg.prompt.length <= 1024,
    "invalid prompt",
  );
  const root = await realpath(
    await mkdtemp(join(tmpdir(), "oceanway-mcp-hosts-")),
  );
  const home = join(root, ".oceanway-config"),
    userInput = prompts[cfg.kind];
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
    ENABLE_TOOL_SEARCH: "false",
    MAX_THINKING_TOKENS: "0",
    HTTP_PROXY: "http://127.0.0.1:1",
    HTTPS_PROXY: "http://127.0.0.1:1",
    ALL_PROXY: "http://127.0.0.1:1",
    NO_PROXY: "127.0.0.1,localhost",
  };
  const profile =
    '(version 1)(allow default)(deny network*)(allow network-outbound (remote ip "localhost:*"))(allow network-inbound (local ip "localhost:*"))(allow network-bind (local ip "localhost:*"))';
  let submitted = false,
    requested = false,
    listed = false,
    output,
    task,
    steps = 0,
    unexpected,
    approvedReady = false;
  const record = (v) => process.stdout.write(JSON.stringify(v) + "\n");
  async function step(args) {
    const input = args.input ?? args.messages;
    assert.ok(
      JSON.stringify(input).includes(userInput),
      "model did not receive ordinary user input",
    );
    assert.ok(++steps <= 10, "no blind generation retries");
    const previous = envelopes(input);
    const bad = previous.find((r) => r.ok === false);
    if (bad)
      throw Error(
        "real Platform rejected tool call: " + String(bad.error).slice(0, 70),
      );
    if (!listed) {
      listed = true;
      return { tool: "list_media_models", input: { type: cfg.kind } };
    }
    if (!requested) {
      assert.ok(
        previous.some((r) => r.data?.items?.some((m) => m.id === cfg.model)),
        "real Platform catalog did not expose chosen model",
      );
      requested = true;
      return {
        tool: `generate_${cfg.kind}`,
        input: {
          request_id: cfg.request_id,
          model: cfg.model,
          prompt: cfg.prompt,
        },
      };
    }
    const generation = previous
      .filter((r) => r.data?.request_id === cfg.request_id)
      .at(-1)?.data;
    if (!generation)
      throw Error("host did not receive original generation receipt");
    assert.ok(generation.task_id, "missing original task");
    if (!submitted) {
      task = generation.task_id;
      submitted = true;
      record({ event: "submitted", request_id: cfg.request_id, task_id: task });
      const ready = JSON.parse((await stdin.next()).value);
      assert.equal(ready.event, "ready");
      approvedReady = true;
    } else {
      assert.equal(task, generation.task_id);
    }
    const artifact = generation.outputs?.find((o) => o.url);
    if (approvedReady && artifact) {
      const u = new URL(artifact.url);
      assert.ok(
        u.protocol === "https:" &&
          ["127.0.0.1", "localhost", "[::1]"].includes(u.hostname) &&
          !u.username &&
          !u.password,
        "only fixture short links are accepted",
      );
      output = artifact;
      return { text: artifact.url };
    }
    return { tool: "get_generation", input: { request_id: cfg.request_id } };
  }
  const server = createServer(async (req, res) => {
    try {
      let raw = "";
      for await (const chunk of req) raw += chunk;
      const args = JSON.parse(raw);
      const plan = await step(args);
      if (req.url?.startsWith("/v1/messages"))
        renderMessages(args, res, { ...plan, seq: steps });
      else if (req.url?.startsWith("/v1/responses"))
        renderResponses(args, res, null, plan);
      else throw Error("unexpected local model route");
    } catch (e) {
      unexpected = e.message.slice(0, 140);
      res.writeHead(400);
      res.end();
    }
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  env.ANTHROPIC_BASE_URL = `http://127.0.0.1:${server.address().port}`;
  const children = new Set();
  function child(cmd, args) {
    const p = spawn("/usr/bin/sandbox-exec", ["-p", profile, cmd, ...args], {
      env,
      cwd: root,
      stdio: ["pipe", "pipe", "pipe"],
    });
    children.add(p);
    p.once("close", () => children.delete(p));
    return p;
  }
  async function run(cmd, args) {
    const p = child(cmd, args);
    let text = "";
    p.stdin.end();
    p.stdout.on("data", (c) => (text += c));
    p.stderr.resume();
    const code = await new Promise((ok, fail) => {
      const t = setTimeout(() => {
        p.kill("SIGKILL");
        fail(Error("fixture host timed out"));
      }, 90000);
      p.once("close", (c) => {
        clearTimeout(t);
        ok(c);
      });
    });
    if (code !== 0)
      throw Error(
        "fixture host exited unsuccessfully: " + (unexpected ?? args[0]),
      );
    return text;
  }
  try {
    for (const dir of [home, join(root, ".codex"), join(root, ".claude")])
      await mkdir(dir, { mode: 0o700 });
    await writeFile(join(home, "loopback.port"), String(cfg.port));
    await writeFile(
      join(root, ".codex", "config.toml"),
      `model="gpt-5.2"\nmodel_provider="fixture"\n[model_providers.fixture]\nname="Fixture"\nbase_url="${env.ANTHROPIC_BASE_URL}/v1"\nwire_api="responses"\nenv_key="OPENAI_API_KEY"\nsupports_websockets=false\n[analytics]\nenabled=false\n[projects.${JSON.stringify(root)}]\ntrust_level="trusted"\n`,
    );
    await run(binary, ["--seed-host-fixture"]);
    const userEntry = JSON.parse(
      await readFile(join(root, ".claude.json"), "utf8"),
    ).mcpServers.oceanway_media;
    let id = userEntry.env.OCEANWAY_MEDIA_PROFILE;
    if (cfg.client === "codex") {
      const config = await readFile(join(root, ".codex/config.toml"), "utf8");
      id = config.match(/OCEANWAY_MEDIA_PROFILE\s*=\s*"([0-9a-f-]{36})"/)?.[1];
    }
    assert.ok(/^[\da-f-]{36}$/.test(id), "no private host profile");
    await writeFile(
      join(home, "media-mcp-grants", `${cfg.client}-${id}`),
      cfg.token,
      { mode: 0o600 },
    );
    delete cfg.token;
    let text;
    if (cfg.client === "claude-code") {
      text = await run(claude, [
        "-p",
        userInput,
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
    } else {
      const p = child(codex, ["app-server", "--listen", "stdio://"]);
      p.stderr.resume();
      let n = 0;
      const waiting = new Map();
      let finish;
      let out = "";
      const done = new Promise((ok) => {
        finish = ok;
      });
      createInterface({ input: p.stdout }).on("line", (line) => {
        let v;
        try {
          v = JSON.parse(line);
        } catch {
          return;
        }
        if (v.method && v.id !== undefined) {
          const allowed =
            v.method === "mcpServer/elicitation/request" &&
            v.params?.serverName === "oceanway_media";
          p.stdin.write(
            JSON.stringify({
              id: v.id,
              result: { action: allowed ? "accept" : "decline", content: null },
            }) + "\n",
          );
          return;
        }
        if (
          v.method === "item/completed" &&
          v.params?.item?.type === "agentMessage"
        )
          out += v.params.item.text;
        if (v.method === "turn/completed") finish();
        waiting.get(v.id)?.(v);
      });
      function call(method, params) {
        const id = ++n;
        return new Promise((ok, fail) => {
          const timer = setTimeout(
            () => fail(Error("app-server timeout")),
            30000,
          );
          waiting.set(id, (v) => {
            clearTimeout(timer);
            waiting.delete(id);
            v.error ? fail(Error("app-server request rejected")) : ok(v.result);
          });
          p.stdin.write(JSON.stringify({ id, method, params }) + "\n");
        });
      }
      await call("initialize", {
        clientInfo: { name: "media_pg_fixture", version: "1" },
        capabilities: { experimentalApi: true },
      });
      p.stdin.write('{"method":"initialized"}\n');
      const { thread } = await call("thread/start", {
        cwd: root,
        ephemeral: true,
        approvalPolicy: "on-request",
        sandbox: "read-only",
      });
      await call("turn/start", {
        threadId: thread.id,
        input: [{ type: "text", text: userInput, text_elements: [] }],
      });
      let timeout;
      try {
        await Promise.race([
          done,
          new Promise((_, fail) => {
            timeout = setTimeout(
              () => fail(Error("host turn timed out")),
              90000,
            );
          }),
        ]);
      } finally {
        clearTimeout(timeout);
      }
      text = out;
    }
    if (unexpected) throw Error(unexpected);
    if (!output || !text.includes(output.url))
      throw Error("real host did not return Platform output");
    record({
      event: "result",
      client: cfg.client,
      kind: cfg.kind,
      request_id: cfg.request_id,
      task_id: task,
      output,
    });
  } finally {
    for (const p of children) p.kill("SIGKILL");
    server.closeAllConnections();
    await new Promise((ok) => server.close(ok));
    await rm(root, { recursive: true, force: true });
  }
}
