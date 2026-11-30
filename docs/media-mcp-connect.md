# Config media MCP connection (local candidate)

This candidate integrates media into the complete desktop app based on 0.1.1.
It does not replace the public installers. For the exact build and environment,
see the [full desktop verification receipt](verification/full-desktop-media-preview.md).
It requires the matching
Platform personal API Keys approval UI, exchange endpoint and media MCP resource.
It does not change a text provider, reveal the selected API key, or replace the
existing `oceanway_images` service. Claude Code and Codex are separate hosts;
Claude Desktop and third-party endpoints are not supported by this shortcut.

1. In Config, go to **连接 → 图片与视频** and choose **打开 API 密钥页**, or go
   directly to the official Console. The two host rows show local installation
   state only; they don't verify a remote grant or a wallet. In Console,
   select **Configure** for a personal key. The link contains only
   its numeric ID: `oceanway-config://mcp/connect?key_id=123`.
2. Select the initialized host in Config. Compare its eight-character code with
   the one on `https://console.oceanway.tech/console/keys`. Choose read access,
   or explicitly authorize paid image and video generation. Charges use the
   existing key, wallet and billing rules. Cancel
   from Config or let the five-minute local pairing expire to stop waiting.
3. The host entry `oceanway_media` launches the packaged bridge. Reload the host
   if it has cached its MCP configuration. `list_media_models` is a free first
   business call. Registration alone does not prove a deployed service is
   reachable or authorized. With generation enabled, start a fresh host session
   and ask directly for an image or a video, for example `请画一张日出海报` or
   `请生成一个日出短视频`. A provider name and another visit to the website are
   not required on each generation. Host-native
   tool-use permission prompts are not disabled or preapproved.

The bridge uses HTTPS `https://console.oceanway.tech/mcp/media`, independent of
the text/image provider and any editable Base URL. There are no credentials in
the host configuration, command arguments, or deep link. The host records a
directory path and a non-secret profile UUID. On first registration the grant
is staged in a fresh profile *before* the native MCP entry is made visible.
Reconnecting an existing, matching entry atomically replaces its private grant,
leaving other hosts unchanged. The desktop uses a random 32-byte PKCE
verifier; only the S256 challenge goes to the browser. The one-time exchange
matches the original key ID, challenge and host. The client advertises
`mcp_capability=generate-v3` on the browser URL and `capability:"generate-v3"` in the
exchange POST; these are version signals, not consent. Fresh read and generation
grants must explicitly say `lifetime:"until_revoked"` and omit `expires_in`
entirely; even zero or null is not persistent consent. The five-minute device
pairing window remains unchanged. Previously installed credentials keep their
original server-side expiry, with no local migration or silent extension. Revoke
new grants in the platform account to stop future calls. Missing scope is treated as
read-only for a read credential. Only explicit `media.read media.generate`
with a matching `ow_mcp_gen_` credential installs the host's managed generation
guidance. Responses carrying the previous protocol's `max_points` field are
rejected. Existing authorizations are not silently upgraded; select Configure
again to consent to new generation. The original Key and wallet limits still apply.
The resulting scoped bearer
is stored separately per host in a 0600 file inside a 0700 directory on Unix;
Windows uses current-user DPAPI. If the authorization has expired or was
revoked, reconnect from the key page. New sessions never adopt a different
host's grant. Pairing alone never dispatches a paid request. The host performs
typed catalog discovery, submits the exact model ID once, and follows the
original `request_id` via `get_generation`. Return signed result URLs directly:
there is no proxy that forwards private credentials to a CDN. A downgrade to
read-only removes only the generation rule from the selected host; existing
local image editing, unrelated prompt text and MCP entries are retained.

## Live renderer preview

From `apps/desktop`, run `corepack pnpm preview:desktop`, then open
`http://127.0.0.1:3012/fixture.html` for the full app or append `?media=1` for
the host selection dialog. Both use the same React components as the native app.
The fixture models a single example key: the keys button starts its pairing.
The fieldset labelled **官网授权预览 · 不扣费** stands in for the external website.
Cancel, choose read-only, or opt into generation to exercise the local state
transition. Reload to reset it. No credentials are requested or stored, no grant
is issued, and nothing is installed or charged. The fixture and its approval
controls are not part of the production build.

The complete native candidate uses the normal `oceanway-config://` scheme and
official Console, **not** the staging site. Staging uses `oceanway-config-test://`
and a separate test client. Do not change the text Base URL to redirect a
media grant or use a production key in the browser preview.

## Verification

Run in the isolated source checkout, not a user's live agent profile:

```sh
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --lib oceanway_media -- --test-threads=1
```

```sh
cd apps/desktop
corepack pnpm typecheck
corepack pnpm exec vitest run tests/components/MediaConnectDialog.test.tsx tests/components/OceanwayConfigPanel.test.tsx tests/integration/OceanwayApp.test.tsx
```

The Rust checks cover exact link parsing, stale/cancelled intent, redirect
refusal, the proof exchange, stdio JSON-RPC / loopback HTTP initialization,
an actual `tools/call` on a fixture server, revocation, and isolated host files.
On macOS, the installed CLI smoke also runs without access to production:

```sh
cargo build --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --features test-hooks --example media_host_fixture
node scripts/media-mcp-host-smoke.mjs "${CARGO_TARGET_DIR:-apps/desktop/src-tauri/target}/debug/examples/media_host_fixture" "$(command -v codex)" "$(command -v claude)"
```

The macOS host smoke also requires `ffmpeg` to create a free MP4 fixture.
In the original 2026-11-30 candidate run, Codex CLI `0.171.0-alpha.13.2` and Claude Code `2.1.79`
discovered `list_media_models` and each completed separate plain-language
image and video requests (`请画一张日出海报` / `请生成一个日出短视频`).
The harness observed the installed guidance, exact typed model selection, one
generation tool call per request, recovery using the same ID and the final chat
link. Downloaded fixture files matched the original PNG (1121 bytes) and MP4
(932 bytes). This
uses the same bridge transport, profile store and host registration, with a
developer-only loopback resource, temporary profiles and a loopback-only host
network sandbox. Codex Responses and Claude Messages tool-use messages are
generated by local deterministic protocol fixtures; this tests real host tool
dispatch, not the natural-language accuracy of a live commercial model. Host
permission prompts are answered only by the isolated test client. No paid calls
are made.

The data is synthetic, not a deployed Platform. Unix permission checks do not
replace Windows DPAPI or OS installer acceptance. Test each packaged OS and
architecture, both cold and warm desktop launches, and actual hosts against the
matching Platform test deployment before shipping.

For a Platform-owned PG + worker integration run, add `--platform-fixture` to
the Node command above. The Go parent starts its own loopback Platform server
and sends its port, disposable host-scoped `token`, `client`, `kind`, `model`,
`request_id`, and fixture `prompt` as one NDJSON line on stdin. No credentials
are passed in command arguments or process environment. Config and the real
host run in a fresh temporary HOME. On the `submitted` stdout record the parent
drives the real worker and archive, then sends `{"event":"ready"}` as a second
line. The final `result` record returns the original IDs and output metadata;
only the parent trusts the fixture object-store CA and checks returned bytes.
Do not log the raw record or its signed URL. The normal packaged bridge never
honors a loopback endpoint override; this mode is restricted to the developer
fixture executable.

The earlier `media-mcp-host-e2e-03` batch used this cross-repository route with
real isolated PostgreSQL, the Platform worker and original file verification.
It exercised Claude Code image and Codex video using the *previous* pairing
contract; it is not proof of the `generate-v2` provider rollout.
The `20261130T101715Z-media-mcp-hosts-no-limit-02-kuxblc74` Platform batch
verified the previous `generate-v2` contract using Claude Code for an image and Codex for a video:
real host and Platform routes, isolated PG/Redis, original worker, and signed
file bytes; model/provider responses were free fixtures. The batch recorded
three passing checks, zero failures/skips and cleanup of both stores. Neither
local batch installs a client or deploys a service.
