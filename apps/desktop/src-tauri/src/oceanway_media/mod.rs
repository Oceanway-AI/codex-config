//! Optional per-host media connection; the URL, Agent config, and WebView never contain a grant.
pub(crate) mod connections;
pub(crate) mod guidance;
mod storage;
#[cfg(test)]
mod tests;
mod transport;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

const SERVER: &str = "oceanway_media";
const FLAG: &str = "--media-mcp-stdio";
const TTL: Duration = Duration::from_secs(300);
const EVENT: &str = "oceanway-media-connect";

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Host {
    Codex,
    ClaudeCode,
}
impl Host {
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    id: String,
    key_id: i64,
    client: Option<Host>,
    code: Option<String>,
}
struct Attempt {
    client: Host,
    proof: Arc<transport::Proof>,
    last_poll: Option<Instant>,
    in_flight: bool,
}
struct Pending {
    id: String,
    key: i64,
    start: Instant,
    attempt: Option<Attempt>,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
fn slot() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}
impl Pending {
    fn view(&self) -> View {
        View {
            id: self.id.clone(),
            key_id: self.key,
            client: self.attempt.as_ref().map(|a| a.client),
            code: self
                .attempt
                .as_ref()
                .map(|a| a.proof.challenge[..8].to_string()),
        }
    }
}

fn queue_link(url: &str) -> bool {
    let Some(key) = transport::key_from_link(url) else {
        return false;
    };
    let mut state = slot();
    // Cold and warm notifications may duplicate the same link. A click on a
    // different Key must invalidate the earlier verifier, even during exchange.
    if state
        .as_ref()
        .is_none_or(|p| p.key != key || p.start.elapsed() >= TTL)
    {
        *state = Some(Pending {
            id: uuid::Uuid::new_v4().to_string(),
            key,
            start: Instant::now(),
            attempt: None,
        });
    }
    true
}

pub(crate) fn open_link(app: &tauri::AppHandle, url: &str) -> bool {
    if !queue_link(url) {
        return false;
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
    let _ = app.emit(EVENT, ());
    true
}

#[tauri::command]
pub fn oceanway_media_pending() -> Option<View> {
    let mut pending = slot();
    if pending.as_ref().is_some_and(|p| p.start.elapsed() >= TTL) {
        *pending = None;
    }
    pending.as_ref().map(Pending::view)
}

fn current<'a>(value: &'a mut Option<Pending>, id: &str) -> Result<&'a mut Pending, String> {
    value
        .as_mut()
        .filter(|p| p.id == id && p.start.elapsed() < TTL)
        .ok_or_else(|| "Configuration expired. Start again from API Keys.".into())
}

#[tauri::command]
pub fn oceanway_media_begin(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    id: String,
    client: Host,
) -> Result<View, String> {
    let mut pending = slot();
    let p = current(&mut pending, &id)?;
    if p.attempt.as_ref().is_some_and(|a| a.client != client) {
        return Err("Cancel before changing the target agent.".into());
    }
    if p.attempt.is_none() {
        preflight(&state, client, &crate::config::get_app_config_dir())?;
        let proof = Arc::new(transport::Proof::generate()?);
        p.attempt = Some(Attempt {
            client,
            proof,
            last_poll: None,
            in_flight: false,
        });
    }
    let url = p
        .attempt
        .as_ref()
        .unwrap()
        .proof
        .approval_url(p.key, client.name());
    app.opener()
        .open_url(&url, None::<String>)
        .map_err(|_| "Could not open the official authorization page.")?;
    Ok(p.view())
}

#[tauri::command]
pub fn oceanway_media_cancel(id: String) {
    let mut state = slot();
    if state.as_ref().is_some_and(|p| p.id == id) {
        *state = None;
    }
}

#[tauri::command]
pub async fn oceanway_media_poll(
    state: tauri::State<'_, crate::AppState>,
    id: String,
) -> Result<bool, String> {
    let (host, key_id, proof) = {
        let mut s = slot();
        let p = current(&mut s, &id)?;
        let a = p.attempt.as_mut().ok_or("Select an agent first.")?;
        if a.in_flight
            || a.last_poll
                .is_some_and(|v| v.elapsed() < Duration::from_secs(2))
        {
            return Ok(false);
        }
        a.in_flight = true;
        a.last_poll = Some(Instant::now());
        (a.client, p.key, Arc::clone(&a.proof))
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        proof.exchange(
            &transport::client()?,
            transport::EXCHANGE,
            host.name(),
            key_id,
        )
    })
    .await
    .map_err(|_| "Media authorization interrupted.".to_owned())
    .and_then(|r| r);
    let mut s = slot();
    let p = current(&mut s, &id)?;
    p.attempt
        .as_mut()
        .ok_or("Configuration cancelled.")?
        .in_flight = false;
    match result {
        Ok(None) => Ok(false),
        Ok(Some(grant)) => {
            // Hold the short local commit under the same lock as cancellation.
            // Recheck the live entry before installing the new host credential.
            *s = None;
            let home = crate::config::get_app_config_dir();
            let existing = preflight(&state, host, &home)?;
            guidance::with_rule(host, grant.generation, || {
                publish_grant(&home, host, &grant.token, existing, |spec| {
                    install(host, spec).map(|_| ())
                })
            })?;
            Ok(true)
        }
        Err(e) => {
            *s = None;
            Err(e)
        }
    }
}

fn bridge_spec(home: &Path, host: Host, profile: uuid::Uuid) -> Result<Value, String> {
    let exe = crate::oceanway_images::installed_mcp_executable()?;
    let home = std::fs::canonicalize(home)
        .map_err(|_| "Oceanway configuration directory is unavailable.")?;
    Ok(
        json!({"command":exe,"args":[FLAG,host.name()],"env":{"OCEANWAY_CONFIG_HOME":home,"OCEANWAY_MEDIA_PROFILE":profile.to_string()}}),
    )
}

fn profile_from(spec: &Value) -> Option<uuid::Uuid> {
    spec.pointer("/env/OCEANWAY_MEDIA_PROFILE")?
        .as_str()?
        .parse()
        .ok()
}

fn publish_grant(
    home: &Path,
    host: Host,
    token: &str,
    existing: Option<uuid::Uuid>,
    publish: impl FnOnce(&Value) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(profile) = existing {
        return storage::store(home, host, profile, token);
    }
    // A newly registered server must never briefly point at any previous account's
    // grant. Stage a fresh private profile before the native config becomes visible.
    let profile = uuid::Uuid::new_v4();
    let spec = bridge_spec(home, host, profile)?;
    storage::store(home, host, profile, token)?;
    if let Err(e) = publish(&spec) {
        // Even if the host write gave an ambiguous result, this slot can only
        // fail closed. Never remove another authorization or MCP configuration.
        storage::remove(home, host, profile)?;
        return Err(e);
    }
    Ok(())
}

fn read_host(host: Host) -> Result<Option<Value>, String> {
    // The generic adapters intentionally normalize malformed tables on write.
    // Pairing must instead preserve foreign settings, including links or
    // unsupported shapes, and never block on a FIFO while displaying status.
    let path = match host {
        Host::Codex => crate::codex_config::get_codex_config_path(),
        Host::ClaudeCode => crate::config::get_claude_mcp_path(),
    };
    let m = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot inspect host settings.".into()),
    };
    if !m.is_file() || m.len() > 16 * 1024 * 1024 {
        return Err("Unsupported host settings file.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "Cannot read host settings.")?;
    match host {
        Host::Codex => {
            let doc: toml::Value = toml::from_str(&text).map_err(|_| "Invalid Codex settings.")?;
            if doc.get("mcp").and_then(|m| m.get("servers")).is_some() {
                return Err("Resolve the legacy Codex MCP settings before connecting.".into());
            }
            let Some(all) = doc.get("mcp_servers") else {
                return Ok(None);
            };
            all.as_table()
                .ok_or("Invalid Codex MCP settings.")?
                .get(SERVER)
                .map(serde_json::to_value)
                .transpose()
                .map_err(|_| "Invalid Codex MCP settings.".into())
        }
        Host::ClaudeCode => {
            let doc: Value =
                serde_json::from_str(&text).map_err(|_| "Invalid Claude Code settings.")?;
            let Some(all) = doc
                .as_object()
                .ok_or("Invalid Claude Code settings.")?
                .get("mcpServers")
            else {
                return Ok(None);
            };
            Ok(all
                .as_object()
                .ok_or("Invalid Claude Code MCP settings.")?
                .get(SERVER)
                .cloned())
        }
    }
}

fn preflight(
    state: &crate::AppState,
    host: Host,
    home: &Path,
) -> Result<Option<uuid::Uuid>, String> {
    if state
        .db
        .has_mcp_server(SERVER)
        .map_err(|_| "Cannot check managed MCP entries.")?
    {
        return Err("An existing MCP manager owns oceanway_media. It was not changed.".into());
    }
    if !match host {
        Host::Codex => crate::codex_config::get_codex_config_dir().is_dir(),
        Host::ClaudeCode => {
            crate::config::get_claude_config_dir().is_dir()
                || crate::config::get_claude_mcp_path().is_file()
        }
    } {
        return Err("Start the selected agent once, then reconnect from API Keys.".into());
    }
    if let Some(existing) = read_host(host)? {
        let conflict =
            "An independently managed oceanway_media entry already exists. It was not changed.";
        let profile = profile_from(&existing).ok_or(conflict)?;
        if existing != bridge_spec(home, host, profile)? {
            return Err(conflict.into());
        }
        return Ok(Some(profile));
    }
    Ok(None)
}

fn install(host: Host, spec: &Value) -> Result<bool, String> {
    if let Some(existing) = read_host(host)? {
        if &existing == spec {
            return Ok(false);
        }
        return Err(
            "An independently managed oceanway_media entry already exists. It was not changed."
                .into(),
        );
    }
    let write = match host {
        Host::Codex => crate::mcp::sync_single_server_to_codex(&Default::default(), SERVER, spec),
        Host::ClaudeCode => {
            crate::mcp::sync_single_server_to_claude(&Default::default(), SERVER, spec)
        }
    };
    write.map_err(|_| "Could not register the selected agent.")?;
    if read_host(host)?.as_ref() != Some(spec) {
        return Err("Start the selected agent once, then reconnect from API Keys.".into());
    }
    Ok(true)
}

pub fn run_stdio_if_requested() -> Option<Result<(), String>> {
    run_stdio_at(transport::RESOURCE)
}

fn run_stdio_at(endpoint: &str) -> Option<Result<(), String>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return None;
    }
    Some((|| {
        let host = match args.next().as_deref().and_then(|s| s.to_str()) {
            Some("codex") => Host::Codex,
            Some("claude-code") => Host::ClaudeCode,
            _ => return Err("Unknown Oceanway media host.".into()),
        };
        if args.next().is_some() {
            return Err("Unexpected Oceanway media arguments.".into());
        }
        let home = std::env::var_os("OCEANWAY_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .ok_or("Invalid Oceanway media authorization directory.")?;
        let profile: uuid::Uuid = std::env::var("OCEANWAY_MEDIA_PROFILE")
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or("Invalid Oceanway media authorization profile.")?;
        let client = transport::client()?;
        transport::serve(
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
            &client,
            endpoint,
            || storage::load(&home, host, profile),
        )
    })())
}

#[cfg(feature = "test-hooks")]
pub fn local_host_fixture() -> Result<(), String> {
    let home = std::env::var_os("OCEANWAY_CONFIG_HOME")
        .map(PathBuf::from)
        .and_then(|p| p.canonicalize().ok())
        .ok_or("Missing fixture directory.")?;
    let root = home.parent().ok_or("Invalid fixture directory.")?;
    if home.file_name().and_then(|s| s.to_str()) != Some(".oceanway-config")
        || !root
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with("oceanway-mcp-hosts-"))
    {
        return Err("A fresh isolated fixture HOME is required.".into());
    }
    let port: u16 = std::fs::read_to_string(home.join("loopback.port"))
        .map_err(|_| "Missing fixture port.")?
        .trim()
        .parse()
        .map_err(|_| "Invalid fixture port.")?;
    if port == 0 {
        return Err("Invalid fixture port.".into());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--seed-host-fixture")) {
        let codex = crate::codex_config::get_codex_config_path();
        let claude = crate::config::get_claude_mcp_path();
        if std::env::var_os("HOME")
            .and_then(|p| PathBuf::from(p).canonicalize().ok())
            .as_deref()
            != Some(root)
            || codex != root.join(".codex/config.toml")
            || claude != root.join(".claude.json")
        {
            return Err("Host fixture cannot touch live settings.".into());
        }
        for h in [Host::Codex, Host::ClaudeCode] {
            guidance::with_rule(h, true, || {
                publish_grant(
                    &home,
                    h,
                    &format!("fixture-media-{}", h.name()),
                    None,
                    |s| install(h, s).map(|_| ()),
                )
            })?;
        }
        return Ok(());
    }
    run_stdio_at(&format!("http://127.0.0.1:{port}/mcp/media")).ok_or("Unknown fixture command.")?
}
