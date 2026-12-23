//! Oceanway product layer. Agent configuration is applied by CC Switch's native
//! provider adapters; history remains owned by the upstream session manager.
use crate::{AppState, AppType, Provider, ProviderService};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

mod codex_preferences;

pub const ORIGIN: &str = "https://console.oceanway.tech";
pub const API_BASE: &str = "https://console.oceanway.tech/v1";
const WEBSITE: &str = "https://oceanway.tech";
const PROVIDER_ID: &str = "oceanway";
const APPS: &[(&str, &str)] = &[
    ("codex", "Codex"), ("claude-desktop", "Claude Desktop"), ("claude", "Claude Code"),
    ("dsh", "DeepSeek Harness"), ("hermes", "Hermes"), ("kimi", "Kimi Code Desktop"),
];
static APPLY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSummary {
    video_enabled: bool,
    configured: bool,
    key_preview: Option<String>,
    base_url: String,
    configured_apps: Vec<String>,
    default_image_model: Option<String>,
    allowed_image_models: Vec<String>,
    app_models: serde_json::Map<String, Value>,
    codex_preferences: Option<codex_preferences::Preferences>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    #[serde(default, rename = "supportedProtocols", skip_serializing_if = "Option::is_none")]
    pub supported_protocols: Option<Vec<String>>,
    #[serde(default, rename = "modelType", skip_serializing_if = "Option::is_none")]
    pub model_type: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    video_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    compatibility_warning: Option<String>,
    base_url: String,
    models: Vec<Model>,
    checked_at: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedApp {
    app_id: String,
    name: String,
    installed: bool,
    desktop_installed: bool,
    codex_language_managed: bool,
    config_exists: bool,
    configurable: bool,
    install_available: bool,
    reason: Option<String>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppSelection {
    app_id: String,
    model: String,
    #[serde(default)]
    models: Vec<String>,
}

impl AppSelection {
    fn selected_models(&self) -> Vec<String> {
        let mut selected = vec![self.model.clone()];
        for model in &self.models {
            if !selected.contains(model) { selected.push(model.clone()); }
        }
        selected
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyRequest {
    api_key: String,
    #[serde(default)]
    codex_protocol: Option<CodexProtocol>,
    #[serde(default)]
    codex_preferences: codex_preferences::Changes,
    #[serde(default)]
    codex_chat_bridge: bool,
    #[serde(default)]
    enable_video: bool,
    #[serde(default)]
    close_codex_confirmed: bool,
    #[serde(default)]
    codex_chinese: bool,
    #[serde(default)]
    base_url: Option<String>,
    apps: Vec<AppSelection>,
    // Only an explicit individual selection may resolve an untyped catalog row.
    #[serde(default)]
    confirmed_text_models: HashSet<String>,
    image_model: Option<String>,
    #[serde(default)]
    allowed_image_models: Vec<String>,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
enum CodexProtocol {
    #[serde(rename = "openai-responses")]
    Responses,
    #[serde(rename = "openai-chat")]
    Chat,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppResult {
    app_id: String,
    video_configured: bool,
    ok: bool,
    message: String,
    image_configured: bool,
    image_message: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    codex_language: Option<crate::oceanway_locale::LanguageResult>,
    results: Vec<AppResult>,
    restart_required: bool,
    backup_path: String,
    images_configured: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    launched: bool,
    restart_required: bool,
    message: String,
}

fn validate_key(value: &str) -> Result<&str, String> {
    let key = value.trim();
    if key.is_empty()
        || key.len() > 8192
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("请输入有效的 Oceanway API Key".into());
    }
    Ok(key)
}

pub fn validate_origin(value: &str) -> Result<(), String> {
    crate::oceanway_images::normalize_api_base(value).map(|_| ())
        .map_err(|_| "请输入有效的 HTTP 或 HTTPS 服务地址，不要包含账号、查询参数或片段".into())
}

fn resolve_base(input: Option<&str>) -> Result<String, String> {
    if let Some(value) = input {
        validate_origin(value)?;
        return crate::oceanway_images::normalize_api_base(value);
    }
    let home = crate::config::get_app_config_dir();
    if home.join("image-provider.json").exists() {
        return Ok(crate::oceanway_images::read_provider_summary(&home)?.endpoint);
    }
    Ok(API_BASE.into())
}

fn anthropic_base(base: &str) -> &str { base.strip_suffix("/v1").unwrap_or(base) }

/// Validate configuration created or edited by the Oceanway setup flow.
pub fn validate_provider(provider: &Provider) -> Result<(), String> {
    if provider.id != PROVIDER_ID || provider.category.as_deref() == Some("official") {
        return Err("请通过 Oceanway 配置页接入 API；原有供应商记录仍保留".into());
    }
    let mut endpoints = Vec::new();
    fn collect(value: &Value, endpoints: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    let key = key.to_ascii_lowercase().replace('_', "");
                    if key.contains("baseurl") || key == "endpoint" {
                        if let Some(s) = value.as_str() {
                            endpoints.push(s.to_owned());
                        }
                    }
                    collect(value, endpoints);
                }
            }
            Value::Array(items) => {
                for item in items {
                    collect(item, endpoints);
                }
            }
            _ => {}
        }
    }
    collect(&provider.settings_config, &mut endpoints);
    if let Some(config) = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
    {
        let parsed: toml::Value = toml::from_str(config).map_err(|_| "无效的客户端配置")?;
        collect(
            &serde_json::to_value(parsed).map_err(|_| "配置转换失败")?,
            &mut endpoints,
        );
    }
    if endpoints.is_empty() {
        return Err("Oceanway 供应商缺少 API 地址".into());
    }
    for endpoint in endpoints {
        validate_origin(&endpoint)?;
    }
    Ok(())
}

/// Existing connections may be restored using CC Switch's native adapters.
/// Validate the user-selected endpoint when restoring the managed entry.
pub fn validate_provider_switch(provider: &Provider) -> Result<(), String> {
    if provider.id == PROVIDER_ID {
        validate_provider(provider)?;
    }
    Ok(())
}

fn resolve_key(input: &str, base: &str) -> Result<String, String> {
    if input.trim().is_empty() {
        crate::oceanway_images::read_api_key(&crate::config::get_app_config_dir(), base)
    } else {
        validate_key(input).map(str::to_owned)
    }
}

const MODEL_SUMMARIES_PATH: &str = "/api/platform/v1/public/model-catalog/summaries";

async fn catalog_json(request: reqwest::RequestBuilder, stage: &str, limit: usize) -> Result<Value, String> {
    let describe_network = |e: reqwest::Error| {
        let detail = if e.is_timeout() { "请求超时，请检查网络后重试" }
            else if e.is_connect() { "连接失败，请检查服务地址、网络或代理" }
            else { "响应传输中断，请重试" };
        format!("{stage}：{detail}")
    };
    let mut response = request.send().await.map_err(describe_network)?;
    let status = response.status();
    if !status.is_success() {
        let hint = match status.as_u16() {
            401 | 403 => "请核对该站点的访问权限",
            404 => "站点未提供此接口，请核对服务地址",
            429 => "请求过于频繁，请稍后重试",
            _ => "请检查站点服务后重试",
        };
        return Err(format!("{stage}：HTTP {}，{hint}", status.as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(describe_network)? {
        if chunk.len() > limit - body.len() {
            return Err(format!("{stage}：响应超过 {} MiB", limit / (1024 * 1024)));
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|error| {
        let detail = if body.iter().all(u8::is_ascii_whitespace) { "响应为空" }
            else if body.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'<') { "返回了网页而非 JSON，请检查网关或登录跳转" }
            else if error.is_eof() { "JSON 响应不完整" }
            else { "JSON 格式错误" };
        format!("{stage}：HTTP {}，{detail}", status.as_u16())
    })
}

async fn fetch_models(key: &str, base: &str) -> Result<ModelCatalog, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "读取授权模型列表：无法初始化网络连接")?;
    discover_catalog(&client, key, base, capability_origin(base)).await
}

async fn discover_catalog(client: &reqwest::Client, key: &str, base: &str, origin: Option<&str>) -> Result<ModelCatalog, String> {
    let stage = "读取授权模型列表（GET 服务地址/models）";
    let payload = catalog_json(client.get(format!("{base}/models")).bearer_auth(key), stage, 4 << 20).await?;
    let mut models = parse_models(&payload).map_err(|e| format!("{stage}：{e}"))?;
    let mut warning = None;
    if let Some(origin) = origin {
        let stage = format!("读取模型兼容信息（GET {MODEL_SUMMARIES_PATH}）");
        let summaries = tokio::time::timeout(Duration::from_secs(60), model_summaries(client, origin))
            .await.unwrap_or_else(|_| Err(format!("{stage}：读取完整模型目录超时，请重试")));
        warning = summaries.and_then(|rows| attach_model_protocols(&mut models, &json!({"data":{"models":rows}}))
            .map_err(|e| format!("{stage}：{e}"))).err();
    }
    Ok(ModelCatalog {
        video_available: warning.is_none() && supports_official_video(base, &models),
        compatibility_warning: warning,
        base_url: base.to_owned(),
        models,
        checked_at: chrono::Utc::now().to_rfc3339(),
    })
}

async fn model_summaries(client: &reqwest::Client, origin: &str) -> Result<Vec<Value>, String> {
    let stage = format!("读取模型兼容信息（GET {MODEL_SUMMARIES_PATH}）");
    let mut rows = Vec::new();
    let mut cursor = String::new();
    let mut seen_cursors = HashSet::new();
    let mut revision = None;
    for _ in 0..100 {
        // The public summary describes capabilities, never Key permissions.
        // The server can return fewer than `limit` rows while has_more is true.
        let mut request = client.get(format!("{origin}{MODEL_SUMMARIES_PATH}"))
            .query(&[("limit", "30")]);
        if !cursor.is_empty() {
            request = request.query(&[("cursor", cursor.as_str())]);
        }
        let payload = catalog_json(request, &stage, 4 << 20).await?;
        let data = &payload["data"];
        if payload["success"] != true || data["state"] != "summary" {
            return Err(format!("{stage}：JSON 缺少有效的 data.state=summary"));
        }
        let page_revision = data["catalog_revision"].as_str().filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{stage}：模型目录缺少版本"))?;
        if revision.as_deref().is_some_and(|value| value != page_revision) {
            return Err(format!("{stage}：模型目录已更新，请重新获取模型"));
        }
        revision = Some(page_revision.to_owned());
        let items = data["items"].as_array().ok_or_else(|| format!("{stage}：JSON 缺少 data.items 数组"))?;
        // Keep only the fields used for model selection instead of retaining the
        // request schemas and pricing data returned with each summary.
        rows.extend(items.iter().map(|row| json!({
            "model_name": row["model_name"], "model_type": row["model_type"],
            "supported_protocols": row["supported_protocols"],
            "invocation_status": row["invocation_status"],
        })));
        match data["has_more"].as_bool() {
            Some(false) => return Ok(rows),
            Some(true) => {
                cursor = data["next_cursor"].as_str().filter(|value| !value.is_empty())
                    .ok_or_else(|| format!("{stage}：模型目录缺少下一页游标"))?.to_owned();
                if !seen_cursors.insert(cursor.clone()) {
                    return Err(format!("{stage}：模型目录返回重复的分页游标"));
                }
            }
            None => return Err(format!("{stage}：JSON 缺少 data.has_more")),
        }
    }
    Err(format!("{stage}：模型目录分页过多"))
}

fn capability_origin(base: &str) -> Option<&'static str> {
    match base {
        API_BASE => Some(ORIGIN),
        "https://test.oceanway.tech/v1" => Some("https://test.oceanway.tech"),
        _ => None,
    }
}

fn attach_model_protocols(models: &mut [Model], offering: &Value) -> Result<(), String> {
    let rows = offering.pointer("/data/models").and_then(Value::as_array)
        .ok_or("JSON 缺少 data.models 数组")?;
    if !rows.iter().any(|row| row["model_name"].as_str().is_some_and(|name| !name.is_empty())) {
        return Err("data.models 中没有有效的 model_name".into());
    }
    for model in models {
        // The authenticated catalog determines entitlement. Public metadata only
        // describes how those already-authorized models can be invoked.
        let Some(row) = rows.iter().find(|row| row["model_name"].as_str() == Some(&model.id)) else {
            model.supported_protocols = Some(vec![]);
            continue;
        };
        let caps = catalog_model(&model.id, row);
        // An authenticated media entry must not be promoted to chat by the public listing.
        if caps.model_type.is_some() && matches!(model.model_type.as_deref(), None | Some("text")) {
            model.model_type = caps.model_type;
        }
        model.supported_protocols = Some(if model.model_type.as_deref() == Some("video")
            && row["invocation_status"] != "available" { vec![] } else { caps.supported_protocols.unwrap_or_default() });
    }
    Ok(())
}

fn supports_official_video(base: &str, models: &[Model]) -> bool {
    base == API_BASE && models.iter().any(|m| m.model_type.as_deref() == Some("video")
        && m.supported_protocols.as_ref().is_some_and(|p| p.iter().any(|v| v == "openai-video")))
}

fn selected_codex_chat_models(selection: &AppSelection, models: &[Model]) -> Vec<String> {
    if selection.app_id != "codex" {
        return Vec::new();
    }
    let selected = selection.selected_models();
    models.iter().filter(|model| selected.contains(&model.id)
        // Called after validate_selection has checked individual confirmations.
        && matches!(model.model_type.as_deref(), Some("text") | None)
        && model.supported_protocols.as_ref().is_some_and(|protocols|
            protocols.iter().any(|p| p == "openai-chat")
            && !protocols.iter().any(|p| p == "openai-responses")))
        .map(|model| model.id.clone()).collect()
}

pub(crate) fn is_codex_chat_bridge(provider: &Provider) -> bool {
    provider.id == PROVIDER_ID
        && provider.meta.as_ref().and_then(|m| m.api_format.as_deref()) == Some("openai_chat")
}

fn conversation_protocol(app: &str, default_model: &str) -> &'static str {
    match app {
        "codex" => "openai-responses",
        "claude" | "claude-desktop" => "anthropic-messages",
        "hermes" => {
            let family = default_model.rsplit('/').next().unwrap_or(default_model).to_ascii_lowercase();
            if family.starts_with("gpt-") || family.starts_with("o1") || family.starts_with("o3") || family.starts_with("o4") {
                "openai-responses"
            } else if family.starts_with("claude-") { "anthropic-messages" }
            else { "openai-chat" }
        },
        _ => "openai-chat",
    }
}

fn catalog_model(id: &str, row: &Value) -> Model {
    let caps = row.get("supportedProtocols").or_else(|| row.get("supported_protocols"))
        .and_then(Value::as_array);
    let endpoints = row.get("supported_endpoint_types").and_then(Value::as_array);
    let protocols: Option<Vec<String>> = caps.or(endpoints).map(|values| values.iter().filter_map(Value::as_str)
        .map(|kind| match kind {
            "openai" if caps.is_none() => "openai-chat",
            "/v1/chat/completions" => "openai-chat",
            "openai-response" | "/v1/responses" => "openai-responses",
            "/v1/messages" => "anthropic-messages",
            "anthropic" if caps.is_none() => "anthropic-messages",
            other => other,
        }.to_owned()).collect());
    let kind = crate::oceanway_images::model_output_type(id, row).or_else(|| {
        // New API maps "openai" to Chat Completions. Mixed transports (e.g. Gemini
        // and Chat) can also describe image aliases, so don't auto-select them.
        let protocols = protocols.as_ref()?;
        (!protocols.is_empty() && protocols.iter().all(|p| matches!(p.as_str(),
            "openai-chat" | "openai-responses" | "anthropic-messages"))).then_some("text")
    });
    Model { id: id.into(), supported_protocols: protocols, model_type: kind.map(str::to_owned) }
}

fn parse_models(payload: &Value) -> Result<Vec<Model>, String> {
    let data = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or("模型列表缺少 data")?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in data {
        if let Some(id) = item.get("id").and_then(Value::as_str).filter(|id| {
            !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
        }) {
            if seen.insert(id.to_owned()) {
                models.push(catalog_model(id, item));
            }
        }
    }
    models.sort_by(|a, b| a.id.cmp(&b.id));
    if models.is_empty() {
        return Err("当前 Key 没有可用模型".into());
    }
    Ok(models)
}

#[tauri::command]
pub fn oceanway_mcp_details() -> Result<Value, String> {
    let home = crate::config::get_app_config_dir();
    let saved = if home.join("image-provider.json").try_exists().map_err(|_| "无法读取站点配置")? {
        Some(crate::oceanway_images::read_provider_summary(&home)?)
    } else { None };
    let tools = crate::oceanway_images::mcp_stdio::tools_for_site(saved.as_ref().is_some_and(|s|s.video_enabled));
    Ok(json!({
        "endpoint":saved.map(|s|s.endpoint),
        "tools":tools.iter().map(|t|t.name.as_ref()).collect::<Vec<&str>>()
    }))
}

#[tauri::command]
pub async fn oceanway_get_connection(
    state: tauri::State<'_, AppState>,
) -> Result<ConnectionSummary, String> {
    let home = crate::config::get_app_config_dir();
    let summary = if home.join("image-provider.json").exists() {
        Some(crate::oceanway_images::read_provider_summary(&home)?)
    } else {
        None
    };
    let mut configured_apps = Vec::new();
    let mut app_models = serde_json::Map::new();
    for (id, _) in APPS {
        if let Some(provider) = state
            .db
            .get_provider_by_id(PROVIDER_ID, id)
            .map_err(|e| e.to_string())?
        {
            configured_apps.push((*id).to_owned());
            if let Some(selection) = provider_model_selection(id, &provider) {
                app_models.insert((*id).into(), selection);
            }
        }
    }
    let configured = summary.as_ref().is_some_and(|s| s.key_configured);
    Ok(ConnectionSummary {
        video_enabled: summary.as_ref().is_some_and(|s| s.video_enabled),
        configured,
        key_preview: configured.then(|| "已保存".into()),
        base_url: summary.as_ref().map(|s|s.endpoint.clone()).unwrap_or_else(||API_BASE.into()),
        configured_apps,
        default_image_model: summary.as_ref().and_then(|s| s.default_image_model.clone()),
        allowed_image_models: summary.map(|s| s.allowed_image_models).unwrap_or_default(),
        app_models,
        codex_preferences: codex_preferences::Preferences::summary(),
    })
}

#[tauri::command]
pub async fn oceanway_check_key(api_key: String, base_url: Option<String>) -> Result<ModelCatalog, String> {
    let base = resolve_base(base_url.as_deref()).map_err(|e| format!("检查服务地址：{e}"))?;
    let key = resolve_key(&api_key, &base).map_err(|e| format!("读取 API Key：{e}"))?;
    fetch_models(&key, &base).await
}

#[tauri::command]
pub async fn oceanway_detect_apps() -> Result<Vec<DetectedApp>, String> {
    let raw = crate::commands::get_tool_versions(Some(vec!["claude".into()]), None).await?;
    let versions = serde_json::to_value(raw).map_err(|_| "无法读取应用状态")?;
    let probes = APPS.iter().map(|(id,name)| {
        let id=(*id).to_owned(); let name=(*name).to_owned(); let versions=versions.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let probe = if id=="claude" {
                Ok(versions.as_array().is_some_and(|rows|rows.iter().any(|row|row["name"]==id && row["version"].is_string())))
            } else if id=="codex" { Ok(crate::codex_desktop_detection::is_installed()) }
            else {crate::agent_desktops::find(&id).map(|path|path.is_some())};
            let installed=probe.as_ref().copied().unwrap_or(false);
            let install_available=!(id=="hermes" && cfg!(all(target_os="macos",target_arch="x86_64")));
            DetectedApp {codex_language_managed:id=="codex" && crate::oceanway_locale::managed(),
                install_available,app_id:id.clone(),name,installed,desktop_installed:installed && id!="claude",
                configurable:true,config_exists:config_paths(&id).map(|paths|paths.iter().any(|p|p.is_file())).unwrap_or(false),
                reason:Some(if !install_available {"Hermes 暂未提供 Intel Mac 完整离线包".into()}else{match probe {Ok(true)=>"可以配置".into(),Ok(false)=>"尚未安装，请点击下载安装".into(),Err(e)=>e}})}
        })
    });
    futures::future::join_all(probes).await.into_iter().map(|result|result.map_err(|e|e.to_string())).collect()
}

#[cfg(test)]
fn app_installation_state(id: &str, item: Option<&Value>) -> (bool, bool) {
    let desktop = id != "claude" && item.is_some_and(|v| v["desktop_installed"] == true);
    let cli = id == "claude" && item.is_some_and(|v| v["version"].is_string());
    (desktop || cli, desktop)
}
fn app_type(id: &str) -> Result<AppType, String> {
    match id {
        "codex"=>Ok(AppType::Codex), "claude"=>Ok(AppType::Claude),
        "claude-desktop"=>Ok(AppType::ClaudeDesktop), "dsh"=>Ok(AppType::Dsh),
        "hermes"=>Ok(AppType::Hermes), "kimi"=>Ok(AppType::Kimi),
        _=>Err("未支持的应用".into()),
    }
}

#[cfg(test)]
fn provider_for(selection: &AppSelection, key: &str) -> Result<Provider, String> {
    provider_for_base(selection, key, API_BASE)
}

fn provider_for_base(selection: &AppSelection, key: &str, base: &str) -> Result<Provider, String> {
    let base = crate::oceanway_images::normalize_api_base(base)?;
    let base = base.as_str();
    let anthropic = anthropic_base(base);
    let model = &selection.model;
    let selected = selection.selected_models();
    let settings = match selection.app_id.as_str() {
        "codex" => {
            let mut doc = toml_edit::DocumentMut::new();
            doc["model"] = toml_edit::value(model.as_str());
            doc["model_provider"] = toml_edit::value("custom");
            doc["features"]["image_generation"] = toml_edit::value(false);
            doc["model_providers"]["custom"]["name"] = toml_edit::value("Oceanway");
            doc["model_providers"]["custom"]["base_url"] = toml_edit::value(base);
            doc["model_providers"]["custom"]["wire_api"] = toml_edit::value("responses");
            doc["model_providers"]["custom"]["requires_openai_auth"] = toml_edit::value(false);
            doc["model_providers"]["custom"]["experimental_bearer_token"] = toml_edit::value(key);
            json!({"auth":{"OPENAI_API_KEY":key}, "config":doc.to_string(),
                "modelCatalog":{"models":selected.iter().map(|id|json!({"model":id,"displayName":id})).collect::<Vec<_>>()}})
        }
        "claude" | "claude-desktop" => json!({"env":{"ANTHROPIC_BASE_URL":anthropic,"ANTHROPIC_AUTH_TOKEN":key,
            "ANTHROPIC_MODEL":model,"ANTHROPIC_DEFAULT_OPUS_MODEL":model,"ANTHROPIC_DEFAULT_SONNET_MODEL":model,"ANTHROPIC_DEFAULT_HAIKU_MODEL":model},
            "modelPicker":{"replaceBuiltInOptions":true,"options":selected.iter().map(|id|json!({"model":id,"label":id,"description":"Oceanway"})).collect::<Vec<_>>()}}),
        "dsh" => json!({"name":"Oceanway","api":"openai-completions","defaultModel":model,"options":{"baseURL":base,"apiKey":key},
            "models":selected.iter().map(|id|(id.clone(),json!({"name":id}))).collect::<serde_json::Map<_,_>>()}),
        "hermes" => {
            let (mode, base) = match conversation_protocol("hermes", model) {
                "openai-responses" => ("codex_responses", base),
                "anthropic-messages" => ("anthropic_messages", anthropic),
                _ => ("chat_completions", base),
            };
            json!({"base_url":base,"api_key":key,"api_mode":mode,"models":selected.iter().map(|id|json!({"id":id,"name":id})).collect::<Vec<_>>()})
        },
        "kimi" => json!({"provider":{"type":"openai","base_url":base,"api_key":key},
            "models":selected.iter().enumerate().map(|(index,id)|
                (if index==0 {PROVIDER_ID.into()} else {format!("{PROVIDER_ID}/{id}")},
                json!({"provider":PROVIDER_ID,"model":id,"max_context_size":128000}))).collect::<serde_json::Map<_,_>>()}),
        _ => return Err("未支持的应用".into()),
    };
    let mut provider = Provider::with_id(
        PROVIDER_ID.into(),
        "Oceanway".into(),
        settings,
        Some(WEBSITE.into()),
    );
    if selection.app_id=="claude-desktop" {
        if selected.iter().any(|id| !crate::claude_desktop_config::is_claude_safe_model_id(id)) {return Err("Claude Desktop 请选择 Claude 系列模型".into());}
        let routes=selected.iter().map(|id|(id.clone(),json!({"model":id}))).collect::<serde_json::Map<_,_>>();
        provider.meta=Some(serde_json::from_value(json!({"claudeDesktopModelRoutes":routes})).map_err(|e|e.to_string())?);
    }
    validate_provider(&provider)?;
    Ok(provider)
}

fn provider_model_selection(app: &str, provider: &Provider) -> Option<Value> {
    let settings = &provider.settings_config;
    let models: Vec<String> = match app {
        "codex" => settings.pointer("/modelCatalog/models")?.as_array()?.iter()
            .filter_map(|row| row["model"].as_str().map(str::to_owned)).collect(),
        "claude" | "claude-desktop" => settings.pointer("/modelPicker/options")?.as_array()?.iter()
            .filter_map(|row| row["model"].as_str().map(str::to_owned)).collect(),
        "dsh" => settings["models"].as_object()?.keys().cloned().collect(),
        "hermes" => settings["models"].as_array()?.iter().filter_map(|row|row["id"].as_str().map(str::to_owned)).collect(),
        "kimi" => settings["models"].as_object()?.values().filter_map(|row|row["model"].as_str().map(str::to_owned)).collect(),
        _ => return None,
    };
    let model = if app == "codex" {
        toml::from_str::<toml::Value>(settings["config"].as_str()?).ok()?["model"].as_str()?.to_owned()
    } else if app.starts_with("claude") { settings.pointer("/env/ANTHROPIC_MODEL")?.as_str()?.to_owned() }
    else if app == "kimi" { settings.pointer("/models/oceanway/model")?.as_str()?.to_owned() }
    else if app == "dsh" { settings["defaultModel"].as_str().map(str::to_owned).unwrap_or_else(||models.first().cloned().unwrap_or_default()) }
    else { models.first()?.clone() };
    let mut result = json!({"model":model,"models":models});
    if let Some(meta) = &provider.meta {
        if !meta.oceanway_confirmed_text_models.is_empty() {
            result["confirmedTextModels"] = json!(meta.oceanway_confirmed_text_models);
        }
    }
    if app == "codex" {
        if let Some(protocol) = settings.get("oceanwayCodexProtocol") {
            result["codexProtocol"] = protocol.clone();
        }
    }
    Some(result)
}

fn config_paths(id: &str) -> Result<Vec<PathBuf>, String> {
    let mut paths = match id {
        "codex" => vec![
            crate::codex_config::get_codex_config_path(),
            crate::codex_config::get_codex_auth_path(),
            crate::codex_config::get_codex_model_catalog_path(),
        ],
        "claude" => vec![
            crate::config::get_claude_settings_path(),
            crate::config::get_claude_mcp_path(),
        ],
        "claude-desktop" => crate::claude_desktop_config::oceanway_backup_paths().map_err(|e|e.to_string())?,
        "dsh" => {let mut paths=crate::dsh_config::target_paths();paths.push(crate::dsh_config::credentials_path());paths},
        "hermes" => vec![crate::hermes_config::get_hermes_config_path()],
        "kimi" => vec![crate::kimi_config::config_path(),crate::kimi_config::data_dir().join("mcp.json")],
        _ => return Err("未支持的应用".into()),
    };
    if id != "claude-desktop" {paths.push(crate::prompt_files::prompt_file_path(&app_type(id)?).map_err(|e| e.to_string())?);}
    Ok(paths)
}

const IMAGE_RULE_START: &str = "<!-- OCEANWAY:IMAGES:BEGIN -->";
const IMAGE_RULE_END: &str = "<!-- OCEANWAY:IMAGES:END -->";
pub(crate) fn merge_image_rule(original: &str) -> Result<String, String> {
    let video = crate::oceanway_images::read_provider_summary(&crate::config::get_app_config_dir())
        .is_ok_and(|p| p.video_enabled);
    managed_media_rule(original, video)
}

fn managed_media_rule(original: &str, video: bool) -> Result<String, String> {
    let rule = format!("{IMAGE_RULE_START}\nWhen the user requests image generation or image editing, use the oceanway_images MCP tools: generate_images, then get_image_job until completion. Omit the model to use the configured Oceanway image model. When the user wants to choose an image model, call get_image_models and pass any returned model ID. For multiple images, submit one generate_images call with count equal to the total requested and prompts for distinct images; the service handles concurrency. Display each completed image inline using Markdown ![image](<absolute path>) with its saved output path, including paths containing spaces. Keep polling the same job until completion and previewDelivery.remaining is zero. When reopening or re-displaying an existing job, call get_image_job with refresh_previews=true once, then omit it for remaining preview pages. Recover existing saved outputs instead of submitting a new generation request. For image edits, pass uploaded local attachments in ordered reference_paths and real HTTPS image links in reference_urls. The MCP reads the original files and sends their bytes using the selected model's protocol. Never replace references with descriptions or invented URLs. If the endpoint rejects local files, report the error without silently changing models or generating without the reference. Do not use built-in imagegen or an image CLI as a fallback. Do not automatically retry failed paid requests.\n{IMAGE_RULE_END}");
    let rule = if video {
        rule.replace(IMAGE_RULE_END, &format!("For a requested video use oceanway_images: list get_video_models, submit generate_video once, then poll get_video_job for the saved output_path. Pass original reference image bytes as Base64 or an image Data URI in reference_images. For a generated picture you may also use its get_image_job item path with its workspace_directory. Never resubmit automatically or invent reference URLs.\n{IMAGE_RULE_END}"))
    } else { rule };
    match (
        original.find(IMAGE_RULE_START),
        original.find(IMAGE_RULE_END),
    ) {
        (Some(start), Some(end)) if end >= start => Ok(format!(
            "{}{}{}",
            &original[..start],
            rule,
            &original[end + IMAGE_RULE_END.len()..]
        )),
        (None, None) => Ok(format!(
            "{original}{}\n{rule}\n",
            if original.is_empty() || original.ends_with('\n') {
                ""
            } else {
                "\n"
            }
        )),
        _ => Err("现有图片规则标记不完整；保留原提示词，请检查后重试".into()),
    }
}
fn install_image_rule(state: &AppState, app: &AppType) -> Result<(), String> {
    if *app==AppType::ClaudeDesktop {return crate::claude_desktop_config::install_oceanway_media_rule();}
    let path = crate::prompt_files::prompt_file_path(app).map_err(|e| e.to_string())?;
    let old = if path.exists() {
        std::fs::read_to_string(&path).map_err(|e| e.to_string())?
    } else {
        String::new()
    };
    let merged = merge_image_rule(&old)?;
    crate::config::write_text_file(&path, &merged).map_err(|e| e.to_string())?;
    // Reflect the live edit through the existing upstream prompt management,
    // retaining the active entry and all inactive prompt templates.
    let _ = crate::PromptService::get_prompts(state, app.clone()).map_err(|e| e.to_string())?;
    Ok(())
}

/// Managed image routing remains active when a customer changes prompt templates.
pub(crate) fn prompt_with_image_rule(
    state: &AppState,
    app: &AppType,
    content: &str,
) -> Result<String, crate::error::AppError> {
    if !matches!(
        app,
        AppType::Codex | AppType::Claude | AppType::Hermes | AppType::Dsh | AppType::Kimi
            | AppType::Gemini | AppType::OpenCode
    ) {
        return Ok(content.into());
    }
    let servers = state.db.get_all_mcp_servers()?;
    let managed = servers.get("oceanway_images").is_some_and(|server| {
        server.apps.is_enabled_for(app)
            && server.homepage.as_deref() == Some(ORIGIN)
            && server.tags.iter().any(|tag| tag == "oceanway-managed")
            && server.server["args"] == json!(["--image-mcp-stdio"])
    });
    if managed {
        merge_image_rule(content).map_err(crate::error::AppError::Message)
    } else {
        Ok(content.into())
    }
}

fn read_live_image_server(app: &AppType) -> Result<Option<Value>, String> {
    let value = match app {
        AppType::Codex => {
            let content = crate::codex_config::read_and_validate_codex_config_text()
                .map_err(|e| e.to_string())?;
            let parsed: toml::Value = toml::from_str(&content).map_err(|e| e.to_string())?;
            serde_json::to_value(parsed)
                .map_err(|e| e.to_string())?
                .pointer("/mcp_servers/oceanway_images")
                .cloned()
                .unwrap_or(Value::Null)
        }
        AppType::Claude => crate::claude_mcp::read_mcp_servers_map()
            .map_err(|e| e.to_string())?
            .remove("oceanway_images")
            .unwrap_or(Value::Null),
        AppType::ClaudeDesktop => crate::claude_desktop_config::read_managed_mcp("oceanway_images").map_err(|e|e.to_string())?.unwrap_or(Value::Null),
        AppType::Gemini => crate::gemini_mcp::read_mcp_servers_map().map_err(|e|e.to_string())?.remove("oceanway_images").unwrap_or(Value::Null),
        AppType::OpenCode => crate::opencode_config::get_mcp_servers().map_err(|e|e.to_string())?.remove("oceanway_images").unwrap_or(Value::Null),
        AppType::Hermes => crate::hermes_config::yaml_to_json(&serde_yaml::Value::Mapping(crate::hermes_config::get_mcp_servers_yaml().map_err(|e|e.to_string())?)).map_err(|e|e.to_string())?.get("oceanway_images").cloned().unwrap_or(Value::Null),
        AppType::Kimi => {
            let path=crate::kimi_config::data_dir().join("mcp.json");
            if path.exists(){crate::config::read_json_file::<Value>(&path).map_err(|e|e.to_string())?.pointer("/mcpServers/oceanway_images").cloned().unwrap_or(Value::Null)}else{Value::Null}
        },
        AppType::Dsh => {
            crate::dsh_config::mcp_entries().map_err(|e|e.to_string())?.into_iter()
                .find(|entry|entry["config"]["serverName"].as_str()==Some("oceanway_images"))
                .map(|entry|serde_json::to_value(&entry["config"])).transpose().map_err(|e|e.to_string())?.unwrap_or(Value::Null)
        },
        _ => return Err("此应用的图片 MCP 尚未适配".into()),
    };
    Ok((!value.is_null()).then_some(value))
}

fn expected_live_image_server(app: &AppType, spec: &Value) -> Value {
    if *app==AppType::ClaudeDesktop {return crate::claude_desktop_config::managed_mcp_spec("oceanway_images",spec).unwrap_or(Value::Null);}
    if *app == AppType::OpenCode {
        let mut command = vec![spec["command"].clone()];
        command.extend(spec["args"].as_array().cloned().unwrap_or_default());
        return json!({"type":"local", "command":command,
            "environment":spec["env"], "enabled":true});
    }
    if *app==AppType::Hermes {
        return json!({"command":spec["command"],"args":spec["args"],"env":spec["env"],"enabled":true});
    }
    if *app==AppType::Dsh {
        let mut native=spec.clone(); native.as_object_mut().unwrap().remove("type"); native["serverName"]=json!("oceanway_images"); native["transport"]=json!("stdio");return native;
    }
    let mut expected = spec.clone();
    if matches!(app, AppType::Codex | AppType::Kimi) {
        if let Some(object) = expected.as_object_mut() {
            object.remove("type");
        }
    }
    if *app == AppType::Kimi {expected["enabled"]=json!(true);}
    if *app == AppType::Gemini {
        if let Some(object) = expected.as_object_mut() {
            let timeout_ms = |object: &mut serde_json::Map<String, Value>,
                              seconds: &str,
                              millis: &str,
                              default: u64| {
                object
                    .remove(seconds)
                    .and_then(|value| value.as_f64().map(|n| (n * 1000.0) as u64))
                    .or_else(|| object.remove(millis).and_then(|value| value.as_u64()))
                    .unwrap_or(default)
            };
            let startup = timeout_ms(object, "startup_timeout_sec", "startup_timeout_ms", 10_000);
            let tool = timeout_ms(object, "tool_timeout_sec", "tool_timeout_ms", 60_000);
            object.insert("type".into(), json!("stdio"));
            object.insert("timeout".into(), json!(startup.max(tool)));
        }
    }
    expected
}

fn verify_live_image_server(app: &AppType, expected: &Value) -> Result<(), String> {
    if read_live_image_server(app)?.as_ref() != Some(&expected_live_image_server(app, expected)) {
        return Err("图片 MCP 未完整写入客户端配置，请重试".into());
    }
    Ok(())
}

fn ensure_image_server_ownership(
    previous: Option<&crate::McpServer>,
    apps: &crate::McpApps,
    spec: &Value,
) -> Result<(), String> {
    if let Some(previous) = previous {
        let owned = previous.homepage.as_deref() == Some(ORIGIN)
            && previous.tags.iter().any(|tag| tag == "oceanway-managed")
            && previous.server["args"] == json!(["--image-mcp-stdio"])
            && previous.server.pointer("/env/OCEANWAY_CONFIG_HOME")
                == spec.pointer("/env/OCEANWAY_CONFIG_HOME");
        if !owned {
            return Err(
                "已有同名 oceanway_images 工具，已保留原设置；请先在 MCP 管理中为原工具改名".into(),
            );
        }
    }
    for app in apps.enabled_apps() {
        let Some(live) = read_live_image_server(&app)? else {
            continue;
        };
        let is_current = live == expected_live_image_server(&app, spec);
        let is_previous =
            previous.is_some_and(|saved| live == expected_live_image_server(&app, &saved.server));
        if !is_current && !is_previous {
            return Err(format!(
                "{} 已有同名或被手动修改的 oceanway_images 工具，已保留原设置",
                app.as_str()
            ));
        }
    }
    Ok(())
}

fn check_image_runtime(spec: &Value, home: &Path) -> Result<(), String> {
    let executable = spec["command"]
        .as_str()
        .ok_or("图片工具缺少可执行文件路径")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法创建图片工具检查任务")?;
    let checked = runtime.block_on(crate::oceanway_images::mcp_stdio::check(
        Path::new(executable),
        home,
    ));
    runtime.shutdown_timeout(Duration::from_secs(5));
    let checked = checked.map_err(|error| format!("图片工具启动检查未通过：{error}"))?;
    if !checked.tools_available {
        return Err("图片工具未返回完整工具列表，请重新安装 Oceanway Config".into());
    }
    Ok(())
}

/// Immutable, verified preimages of configuration only. Session files are never
/// consumed by this writer; upstream history operations have their own backups.
fn backup_configs(root: &Path, selections: &[AppSelection]) -> Result<PathBuf, String> {
    let destination = root
        .join("backups")
        .join("oceanway-config")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&destination).map_err(|e| e.to_string())?;
    let mut manifest = Vec::new();
    let mut paths = selections
        .iter()
        .map(|selection| {
            config_paths(&selection.app_id).map(|paths| (selection.app_id.as_str(), paths))
        })
        .collect::<Result<Vec<_>, _>>()?;
    paths.push(("oceanway", vec![root.join("image-provider.json")]));
    for (app_id, paths) in paths {
        for (index, source) in paths.into_iter().enumerate() {
            if !source.exists() {
                manifest.push(json!({"source":source,"existed":false}));
                continue;
            }
            let bytes = std::fs::read(&source).map_err(|e| format!("配置备份失败：{e}"))?;
            let target = destination.join(format!("{app_id}-{index}.backup"));
            crate::config::atomic_write_private(&target, &bytes).map_err(|e| e.to_string())?;
            if std::fs::read(&target).map_err(|e| e.to_string())? != bytes {
                return Err("配置备份校验失败，已停止配置".into());
            }
            manifest.push(json!({"source":source,"backup":target,"existed":true,"sha256":format!("{:x}",Sha256::digest(&bytes))}));
        }
    }
    crate::config::write_json_file_private(&destination.join("manifest.json"), &manifest)
        .map_err(|e| e.to_string())?;
    Ok(destination)
}

fn validate_selection(request: &ApplyRequest, models: &[Model]) -> Result<(), String> {
    if request.apps.is_empty() {
        return Err("请至少选择一个应用".into());
    }
    let allowed: HashSet<&str> = models.iter().map(|m| m.id.as_str()).collect();
    let mut apps = HashSet::new();
    for selection in &request.apps {
        app_type(&selection.app_id)?;
        if !apps.insert(&selection.app_id) {
            return Err("应用重复".into());
        }
        if !selection.models.is_empty() && !selection.models.contains(&selection.model) {
            return Err("默认模型必须在已选模型中".into());
        }
        for model in selection.selected_models() {
            let row = models.iter().find(|row| row.id == model)
                .ok_or_else(|| format!("当前 Key 无权使用模型 {model}"))?;
            let confirmed = row.model_type.is_none() && request.confirmed_text_models.contains(&model);
            if row.model_type.as_deref() != Some("text") && !confirmed {
                return Err(format!("{model} 不是已确认的文本模型，不能设为对话模型。图片和视频请通过 MCP 使用。"));
            }
            let protocol = conversation_protocol(&selection.app_id, &selection.model);
            if selection.app_id == "codex" && request.codex_protocol.is_some() {
                continue;
            }
            if row.supported_protocols.as_ref().is_some_and(|protocols| !protocols.iter().any(|value|
                value == protocol || (selection.app_id == "codex" && value == "openai-chat"))) {
                return Err(format!("模型 {model} 不支持此应用的当前连接方式，请重新选择兼容模型"));
            }
        }
    }
    for model in request
        .allowed_image_models
        .iter()
        .chain(request.image_model.iter())
        .filter(|s| !s.is_empty())
    {
        if !allowed.contains(model.as_str()) {
            return Err(format!("当前 Key 无权使用图片模型 {model}"));
        }
    }
    Ok(())
}

fn retained_image_settings(
    selected: Option<&str>,
    allowed: &[String],
    previous: Option<&crate::oceanway_images::ProviderSummary>,
    available: &[Model],
) -> (Option<String>, Vec<String>, Option<String>) {
    if let Some(model) = selected {
        let mut models = allowed.to_vec();
        if !models.iter().any(|item| item == model) {
            models.push(model.to_owned());
        }
        return (Some(model.to_owned()), models, None);
    }
    let default_model = previous.and_then(|value| value.default_image_model.clone());
    let models = previous
        .map(|value| value.allowed_image_models.clone())
        .unwrap_or_default();
    let warning = default_model
        .as_ref()
        .filter(|model| !available.iter().any(|item| &item.id == *model))
        .map(|model| {
            format!("已保留原图片设置；当前 Key 无权使用图片模型 {model}，请重新选择图片模型")
        });
    (default_model, models, warning)
}

fn save_and_switch_provider(
    state: &AppState,
    app: &AppType,
    mut provider: Provider,
    preferences: &codex_preferences::Changes,
) -> Result<(), crate::AppError> {
    let mut reset_window = None;
    if *app == AppType::Codex {
        crate::mode::operation::settle(&state.db, "codex")?;
        crate::codex_history_migration::recover_oceanway_codex_history()?;
        reset_window = preferences.apply(&mut provider)?;
        let mut settings = crate::settings::get_settings();
        settings.preserve_codex_official_auth_on_switch = true;
        crate::settings::update_settings(settings)?;
    }
    let apply = || {
        let existing = state.db.get_provider_by_id(PROVIDER_ID, app.as_str())?;
        let bridge = *app == AppType::Codex && is_codex_chat_bridge(&provider);
        let previous_bridge = *app == AppType::Codex && existing.as_ref().is_some_and(is_codex_chat_bridge)
            && crate::mode::current::mode_state(app).proxy_route.as_deref() == Some(PROVIDER_ID)
            && crate::mode::current::is_proxy(app);
        if let Some(existing) = &existing {
            validate_provider(existing).map_err(|_| {
                crate::AppError::Message("已有同名供应商，请先检查；不会覆盖其他服务的配置".into())
            })?;
        }
        if bridge {
            ensure_local_codex_bridge(state)?;
        }
        if existing.is_some() {
            ProviderService::update(state, app.clone(), None, provider)?;
        } else {
            ProviderService::add_without_switching(state, app.clone(), provider)?;
        }
        if bridge {
            tauri::async_runtime::block_on(crate::mode::controller::enter_with_route(
                state, app, false, Some(PROVIDER_ID),
            )).map_err(crate::AppError::Message)?;
        } else {
            if previous_bridge {
                tauri::async_runtime::block_on(crate::mode::controller::exit(state, app))
                    .map_err(crate::AppError::Message)?;
            }
            ProviderService::switch(state, app.clone(), PROVIDER_ID)?;
        }
        if *app == AppType::Codex {
            if let Some(window) = reset_window {
                codex_preferences::finish_reset(&state.db, window)?;
            }
            // Enable the upstream shared history bucket only after the config
            // and history have been applied. A failed preflight must not alter
            // the route used by a later switch back to the official connection.
            let mut settings = crate::settings::get_settings();
            settings.unify_codex_session_history = true;
            crate::settings::update_settings(settings)?;
        }
        Ok(())
    };
    if *app == AppType::Codex {
        crate::codex_history_migration::with_oceanway_codex_history(|| {
            let result = apply();
            if result.is_err() {
                if let Err(recovery) = crate::mode::operation::settle(&state.db, "codex") {
                    return Err(crate::AppError::Message(format!(
                        "{}；原生配置恢复待重试：{recovery}",
                        result.unwrap_err()
                    )));
                }
            }
            result
        })
    } else {
        apply()
    }
}

fn ensure_local_codex_bridge(state: &AppState) -> Result<(), crate::AppError> {
    fn local(host: &str) -> bool {
        host.eq_ignore_ascii_case("localhost") || host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
    let config = tauri::async_runtime::block_on(state.db.get_proxy_config())?;
    let status = tauri::async_runtime::block_on(state.proxy_service.get_status())
        .map_err(crate::AppError::Message)?;
    if !local(&config.listen_address) || (status.running && !local(&status.address))
        || crate::settings::get_proxy_client_host().as_deref().is_some_and(|host| !local(host)) {
        return Err(crate::AppError::Message("Codex 协议转换需要本机路由，请将监听地址和客户端地址设为 127.0.0.1 后重试".into()));
    }
    Ok(())
}

fn prepare_codex(confirmed: bool) -> Result<(), String> {
    if confirmed {
        crate::oceanway_desktop::close()?;
    } else if crate::oceanway_desktop::running()? {
        return Err("OCEANWAY_CODEX_CLOSE_REQUIRED".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn oceanway_codex_language(
    restore: bool,
    close_codex_confirmed: bool,
) -> Result<crate::oceanway_locale::LanguageResult, String> {
    let _guard = APPLY_LOCK.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        prepare_codex(close_codex_confirmed)?;
        Ok(crate::oceanway_locale::apply(restore))
    })
    .await
    .map_err(|_| "语言操作异常，请退出 Codex 后重试".to_owned())?
}

#[tauri::command]
pub async fn oceanway_apply_config(
    state: tauri::State<'_, AppState>,
    request: ApplyRequest,
) -> Result<ApplyResult, String> {
    let _guard = APPLY_LOCK.lock().await;
    request.codex_preferences.validate(request.apps.iter().any(|app| app.app_id == "codex"))?;
    let base = resolve_base(request.base_url.as_deref()).map_err(|e| format!("检查服务地址：{e}"))?;
    let key = resolve_key(&request.api_key, &base).map_err(|e| format!("读取 API Key：{e}"))?;
    let catalog = fetch_models(&key, &base).await?;
    let models = catalog.models;
    validate_selection(&request, &models).map_err(|e| format!("保存前校验模型：{e}"))?;
    if request.apps.iter().any(|app| app.app_id == "claude-desktop") {
        crate::claude_desktop_runtime::ensure().await?;
    }
    let chat_models = request.apps.iter().find(|app| app.app_id == "codex")
        .map(|app| match request.codex_protocol {
            Some(CodexProtocol::Chat) => app.selected_models(),
            Some(CodexProtocol::Responses) => Vec::new(),
            None => selected_codex_chat_models(app, &models),
        }).unwrap_or_default();
    if request.codex_chat_bridge != !chat_models.is_empty() {
        return Err(format!("保存前校验 Codex 协议：{}。请重新读取目录，或在「选择模型」中指定连接协议",
            catalog.compatibility_warning.as_deref().unwrap_or("模型目录已变化")));
    }
    let video = request.enable_video;
    if video && !catalog.video_available {
        return Err(format!("校验视频 MCP：{}。请重试或取消视频生成后保存",
            catalog.compatibility_warning.as_deref().unwrap_or("当前站点或 Key 没有可用视频型号")));
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if request.apps.iter().any(|app| app.app_id == "codex") {
            prepare_codex(request.close_codex_confirmed)?;
        }
        let images_requested = request.image_model.as_deref().is_some_and(|model| !model.is_empty());
        let home = crate::config::get_app_config_dir();
        let previous_mcp = state.db.get_all_mcp_servers().map_err(|e| e.to_string())?
            .get("oceanway_images").cloned();
        let mut backup_apps = request.apps.clone();
        let media_requested = images_requested || video;
        if media_requested {
            if let Some(previous) = &previous_mcp {
                for app in previous.apps.enabled_apps() {
                    if APPS.iter().any(|(id, _)| *id == app.as_str())
                        && !backup_apps.iter().any(|selection| selection.app_id == app.as_str()) {
                        backup_apps.push(AppSelection { app_id:app.as_str().into(), model:String::new(), models:vec![] });
                    }
                }
            }
        }
        let backup = backup_configs(&home, &backup_apps).map_err(|e| format!("备份应用配置：{e}"))?;
        // Upstream supports preserving the original ChatGPT login alongside the
        // custom provider. Oceanway makes this invariant, not a user toggle.
        let mut settings = crate::settings::get_settings();
        settings.preserve_codex_official_auth_on_switch = true;
        crate::settings::update_settings(settings).map_err(|e| e.to_string())?;
        let image_model = request.image_model.as_deref().filter(|s| !s.is_empty());
        let previous_images = if home.join("image-provider.json").exists() {
            Some(crate::oceanway_images::read_provider_summary(&home)?)
        } else { None };
        let (effective_image_model, image_models, preserved_image_warning) = retained_image_settings(
            image_model, &request.allowed_image_models, previous_images.as_ref().filter(|p|p.endpoint == base), &models);
        let mut results = Vec::new();
        let mut mcp_apps = crate::McpApps::default();
        for selection in request.apps {
            let outcome = (|| -> Result<(), String> {
                let app = app_type(&selection.app_id)?;
                let mut provider = provider_for_base(&selection, &key, &base)?;
                let confirmed: Vec<_> = selection.selected_models().into_iter()
                    .filter(|id| request.confirmed_text_models.contains(id)
                        && models.iter().any(|row| row.id == *id && row.model_type.is_none()))
                    .collect();
                if !confirmed.is_empty() {
                    provider.meta.get_or_insert_with(Default::default).oceanway_confirmed_text_models = confirmed;
                }
                if app == AppType::Codex {
                    if let Some(protocol) = request.codex_protocol {
                        provider.settings_config["oceanwayCodexProtocol"] = json!(protocol);
                    }
                }
                if app == AppType::Codex && !chat_models.is_empty() {
                    let meta = provider.meta.get_or_insert_with(Default::default);
                    meta.api_format = Some("openai_chat".into());
                    meta.oceanway_codex_chat_models = chat_models.clone();
                }
                save_and_switch_provider(&state, &app, provider, &request.codex_preferences)
                    .map_err(|e| format!("写入并启用 {} 配置：{e}", app.as_str()))?;
                if app == AppType::OpenCode {
                    crate::opencode_config::set_default_model(&format!(
                        "{PROVIDER_ID}/{}",
                        selection.model
                    ))
                    .map_err(|e| e.to_string())?;
                }
                if app == AppType::OpenClaw {
                    crate::openclaw_config::set_default_model(
                        &crate::openclaw_config::OpenClawDefaultModel {
                            primary: format!("{PROVIDER_ID}/{}", selection.model),
                            fallbacks: vec![],
                            extra: Default::default(),
                        },
                    )
                    .map_err(|e| e.to_string())?;
                }
                mcp_apps.set_enabled_for(&app, media_requested);
                Ok(())
            })();
            results.push(AppResult {
                video_configured: false,
                app_id: selection.app_id,
                ok: outcome.is_ok(),
                image_configured: false,
                image_message: None,
                message: match outcome {
                    Ok(()) => "配置已保存，请重开应用加载新配置".into(),
                    Err(e) => crate::redact_known_secrets_strict(&e, &[key.clone()]),
                },
            });
        }
        let mut images_configured = false;
        let image_outcome = (|| -> Result<(), String> {
            if !results.iter().any(|r| r.ok) {
                return Ok(());
            }
            crate::oceanway_images::configure_media_at(&home, &base, &key, effective_image_model.as_deref(), &image_models, video)?;
            if media_requested && !mcp_apps.is_empty() {
                let spec = crate::oceanway_images::mcp_server_spec(&home)?;
                if let Some(previous) = &previous_mcp {
                    for app in previous.apps.enabled_apps() {
                        mcp_apps.set_enabled_for(&app, true);
                    }
                }
                ensure_image_server_ownership(previous_mcp.as_ref(), &mcp_apps, &spec)?;
                let rule_apps = mcp_apps.enabled_apps().into_iter().filter(|app|
                    results.iter().any(|r|r.ok && r.app_id == app.as_str())).collect::<Vec<_>>();
                let sync_error=crate::McpService::upsert_server(
                    &state,
                    crate::McpServer {
                        id: "oceanway_images".into(),
                        name: "Oceanway MCP".into(),
                        server: spec.clone(),
                        apps: mcp_apps,
                        description: Some(
                            (if video {"通过 Oceanway 生成图片和视频，查询任务并保存结果"} else {"通过已配置的站点生成图片、查询任务并保存结果"}).into(),
                        ),
                        homepage: Some(ORIGIN.into()),
                        docs: None,
                        tags: vec!["image".into(), "oceanway-managed".into()],
                    },
                ).err().map(|e|e.to_string());
                let runtime_check = check_image_runtime(&spec, &home);
                for app in rule_apps {
                    let outcome=verify_live_image_server(&app,&spec)
                        .and_then(|_|runtime_check.clone())
                        .and_then(|_|install_image_rule(&state,&app));
                    if let Some(result)=results.iter_mut().find(|r|r.app_id==app.as_str()) {
                        result.image_configured=outcome.is_ok() && effective_image_model.is_some();
                        result.video_configured=outcome.is_ok() && video;
                        result.image_message=Some(match outcome {
                            Ok(())=>"Oceanway MCP 已写入，并通过本机启动和工具检查；首次使用按 Agent 提示授权".into(),
                            Err(e)=>crate::redact_known_secrets_strict(&format!("{e}{}",sync_error.as_ref().map(|s|format!("：{s}")).unwrap_or_default()),&[key.clone()]),
                        });
                        if effective_image_model.is_some() && !result.image_configured {result.message.push_str("；图片工具配置未完成，请查看配置详情");}
                    }
                }
                images_configured=results.iter().filter(|r|r.ok).all(|r|r.image_configured);
            } else if image_model.is_none() && previous_images.is_some() {
                for result in results.iter_mut().filter(|result| result.ok) {
                    result.image_message=Some(preserved_image_warning.clone()
                        .unwrap_or_else(|| "本次未修改已有图片设置".into()));
                    if let Some(warning) = &preserved_image_warning {
                        result.message.push_str(&format!("；{warning}"));
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = image_outcome {
            images_configured = false;
            let safe = crate::redact_known_secrets_strict(&error, &[key.clone()]);
            for result in results.iter_mut().filter(|r| r.ok) {
                result.message = format!(
                    "文本配置已保存；图片工具配置未完成：{safe}。原配置备份：{}",
                    backup.display()
                );
                result.image_message=Some(safe.clone());
            }
        }
        if image_model.is_some() {
            for result in results
                .iter_mut()
                .filter(|r| r.ok && r.app_id == "openclaw")
            {
                result
                    .message
                    .push_str("。OpenClaw 的图片工具尚需单独适配，本次仅保存文本模型");
                result.image_message=Some("OpenClaw 的图片 MCP 尚未适配".into());
            }
        }
        let restart_required = results.iter().any(|r| r.ok);
        let codex_language = (request.codex_chinese && results.iter().any(|r| r.app_id == "codex" && r.ok))
            .then(|| crate::oceanway_locale::apply(false));
        Ok(ApplyResult {
            codex_language,
            results,
            restart_required,
            backup_path: backup.display().to_string(),
            images_configured,
        })
    })
    .await
    .map_err(|_| "配置任务异常，请查看备份和应用日志".to_owned())?
}

#[tauri::command]
pub async fn oceanway_start_image_job(
    jobs: tauri::State<'_, crate::oceanway_images::ImageJobs>,
    request: crate::oceanway_images::ImageTestRequest,
) -> Result<crate::oceanway_images::ImageJob, String> {
    let jobs = jobs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || jobs.start(request, None, false))
        .await
        .map_err(|_| "图片任务启动异常".to_owned())?
}
#[tauri::command]
pub async fn oceanway_get_image_job(
    jobs: tauri::State<'_, crate::oceanway_images::ImageJobs>,
    job_id: String,
) -> Result<crate::oceanway_images::ImageJob, String> {
    let jobs = jobs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || jobs.status(&job_id))
        .await
        .map_err(|_| "图片任务读取异常".to_owned())?
}
#[tauri::command]
pub async fn oceanway_cancel_image_job(
    jobs: tauri::State<'_, crate::oceanway_images::ImageJobs>,
    job_id: String,
) -> Result<crate::oceanway_images::ImageJob, String> {
    let jobs = jobs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || jobs.cancel(&job_id))
        .await
        .map_err(|_| "图片任务取消异常".to_owned())?
}
#[tauri::command]
pub async fn oceanway_retry_image_job(
    jobs: tauri::State<'_, crate::oceanway_images::ImageJobs>,
    job_id: String,
) -> Result<crate::oceanway_images::ImageJob, String> {
    let jobs = jobs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || jobs.retry(&job_id))
        .await
        .map_err(|_| "图片任务重试异常".to_owned())?
}
#[tauri::command]
pub async fn oceanway_open_image(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, crate::oceanway_images::ImageJobs>,
    job_id: String,
    index: usize,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = jobs.result_path(&job_id, index)?;
    app.opener()
        .open_path(path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn oceanway_launch_app(app_id: String, restart: bool) -> Result<LaunchResult, String> {
    app_type(&app_id)?;
    if app_id == "claude-desktop" { crate::claude_desktop_runtime::ensure().await?; }
    let _guard = if app_id == "codex" {
        Some(APPLY_LOCK.lock().await)
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        if app_id != "claude" {
            let message = if app_id == "codex" {
                crate::oceanway_desktop::launch_codex(restart)?
                    .ok_or("尚未找到 Codex 桌面版，请下载安装后重新检测")?
            } else {
                crate::agent_desktops::launch(&app_id, restart)?
            };
            return Ok(LaunchResult {launched:true,restart_required:false,message});
        }
        crate::commands::misc::launch_oceanway_terminal(&app_id)?;
        Ok(LaunchResult {
            launched: true,
            restart_required: false,
            message: "已打开新终端加载配置；已有终端会话继续保留".into(),
        })
    })
    .await
    .map_err(|_| "启动任务失败".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_and_switch_provider(
        state: &AppState,
        app: &AppType,
        provider: Provider,
    ) -> Result<(), crate::AppError> {
        super::save_and_switch_provider(state, app, provider, &Default::default())
    }

    #[test]
    fn codex_desktop_language_is_opt_in_for_existing_clients() {
        let mut input = serde_json::json!({
            "apiKey": "test", "apps": [{"appId": "codex", "model": "gpt-5"}]
        });
        let original: ApplyRequest = serde_json::from_value(input.clone()).unwrap();
        assert!(!original.codex_chinese);
        input["codexChinese"] = serde_json::json!(true);
        let opted_in: ApplyRequest = serde_json::from_value(input).unwrap();
        assert!(opted_in.codex_chinese);
        assert!(!opted_in.close_codex_confirmed);
    }

    #[test]
    fn oceanway_codex_desktop_is_configurable_without_cli_and_cli_does_not_imply_desktop() {
        let desktop_only = json!({"name":"codex", "version":null, "desktop_installed":true});
        assert_eq!(
            app_installation_state("codex", Some(&desktop_only)),
            (true, true)
        );
        let cli_only = json!({"name":"codex", "version":"1.0.0", "desktop_installed":false});
        assert_eq!(
            app_installation_state("codex", Some(&cli_only)),
            (false, false)
        );
        assert_eq!(
            app_installation_state("claude", Some(&desktop_only)),
            (false, false)
        );
        assert_eq!(app_installation_state("codex", None), (false, false));
    }
    #[test]
    fn service_addresses_accept_custom_hosts_and_reject_malformed_urls() {
        for url in [
            "https://console.oceanway.tech@evil.test/v1",
            "https://console.oceanway.tech/v1?token=x",
            "https://example.com/v1#fragment",
            "https://example.com/a b",
            "file:///tmp/api", "",
        ] {
            assert!(validate_origin(url).is_err(), "{url}");
        }
        for url in [API_BASE,"https://example.com:8443/custom/v1", "http://localhost:8080/v1"] {
            assert!(validate_origin(url).is_ok());
        }
        assert_eq!(resolve_base(Some(" https://example.com/ ")).unwrap(), "https://example.com/v1");
    }
    #[test]
    fn setup_manages_its_own_provider_entry() {
        for (id, _) in APPS {
            let selection = AppSelection {
                app_id: (*id).into(),
                model: if *id=="claude-desktop" {"claude-sonnet-fixture"}else{"fixture-model"}.into(),
                models: vec![],
            };
            let mut provider = provider_for(&selection, "fixture-key").unwrap();
            assert!(validate_provider(&provider).is_ok());
            provider.id = "imported-third-party".into();
            assert!(validate_provider(&provider).is_err());
        }
    }
    #[test]
    fn existing_connections_can_be_restored_with_their_own_endpoint() {
        let selection = AppSelection {
            app_id: "codex".into(),
            model: "gpt-fixture".into(),
            models: vec![],
        };
        let mut provider = provider_for(&selection, "fixture-key").unwrap();
        assert!(validate_provider_switch(&provider).is_ok());
        provider.settings_config = json!({"auth": {}, "config": ""});
        assert!(validate_provider_switch(&provider).is_err());
        provider.id = "saved-official".into();
        provider.category = Some("official".into());
        assert!(validate_provider_switch(&provider).is_ok());
        assert!(validate_provider(&provider).is_err());
        provider.id = "saved-other-provider".into();
        provider.category = Some("custom".into());
        assert!(validate_provider_switch(&provider).is_ok());
        assert!(validate_provider(&provider).is_err());
    }

    #[tokio::test]
    #[ignore = "Read-only Console smoke test; pipe a site-specific test key on stdin"]
    async fn live_console_model_picker_catalog() {
        let mut key = String::new();
        std::io::stdin().read_line(&mut key).unwrap();
        assert!(!key.trim().is_empty());
        let catalog = oceanway_check_key(key, Some(format!("{ORIGIN}/"))).await.unwrap();
        assert_eq!(catalog.base_url, API_BASE);
        println!("PICKER_CATALOG={}", serde_json::to_string(&catalog).unwrap());
    }

    #[tokio::test]
    #[ignore = "Read-only custom catalog check. Set OCEANWAY_TEST_BASE_URL and OCEANWAY_TEST_MODEL, pipe the Key on stdin"]
    async fn live_custom_model_picker_catalog() {
        let base = std::env::var("OCEANWAY_TEST_BASE_URL").unwrap();
        let id = std::env::var("OCEANWAY_TEST_MODEL").unwrap();
        let normalized = resolve_base(Some(&base)).unwrap();
        assert!(normalized.starts_with("https://") && capability_origin(&normalized).is_none());
        let mut key = String::new();
        std::io::stdin().read_line(&mut key).unwrap();
        assert!(!key.trim().is_empty());
        let catalog = oceanway_check_key(key, Some(base)).await.unwrap();
        assert_eq!(catalog.base_url, normalized);
        let request: ApplyRequest = serde_json::from_value(json!({
            "apiKey": "", "apps": [{"appId": "codex", "model": id}]
        })).unwrap();
        validate_selection(&request, &catalog.models).unwrap();
        let chat = selected_codex_chat_models(&request.apps[0], &catalog.models);
        println!("CHAT_BRIDGE={}", !chat.is_empty());
        println!("PICKER_CATALOG={}", serde_json::to_string(&catalog).unwrap());
    }

    #[tokio::test]
    async fn oceanway_catalog_discovers_new_models_across_all_summary_pages() {
        use axum::{extract::Query, http::HeaderMap, routing::get, Json, Router};
        use std::{collections::HashMap, sync::{Arc, atomic::{AtomicUsize, Ordering}}};
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let server = Router::new()
            .route("/v1/models", get(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer fixture-key");
                Json(json!({"data":[
                    {"id":"gpt-6.3-astra"}, {"id":"minimax-m4"}, {"id":"gpt-image-2"},
                    {"id":"media-alias","model_type":"image"}, {"id":"private-alias"}
                ]}))
            }))
            .route(MODEL_SUMMARIES_PATH, get(move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| {
                let counter = counter.clone();
                async move {
                    assert!(headers.get("authorization").is_none());
                    assert_eq!(query.get("limit").map(String::as_str), Some("30"));
                    assert!(query.get("model_type").is_none());
                    let page = counter.fetch_add(1, Ordering::SeqCst);
                    let items = match page {
                        0 => {
                            assert!(query.get("cursor").is_none());
                            json!([{"model_name":"gpt-6.3-astra","model_type":"text","supported_protocols":["openai-responses","openai-chat"]}])
                        }
                        1 => {
                            assert_eq!(query.get("cursor").map(String::as_str), Some("page/+2="));
                            json!([{"model_name":"minimax-m4","model_type":"text","supported_protocols":["openai-chat","openai-responses","anthropic-messages"]}])
                        }
                        2 => {
                            assert_eq!(query.get("cursor").map(String::as_str), Some("page/3"));
                            json!([
                                {"model_name":"gpt-image-2","model_type":"image","supported_protocols":["openai-images"]},
                                {"model_name":"media-alias","model_type":"text","supported_protocols":["openai-chat"]},
                                {"model_name":"not-entitled","model_type":"text","supported_protocols":["openai-chat"]}
                            ])
                        }
                        _ => panic!("Summary discovery continued past the final page"),
                    };
                    Json(json!({"success":true,"data":{
                        "state":"summary","catalog_revision":"catalog-1","items":items,
                        "has_more":page<2,"next_cursor":if page==0 {"page/+2="} else {"page/3"}
                    }}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let result = discover_catalog(&reqwest::Client::new(), "fixture-key", &format!("{root}/v1"), Some(&root)).await.unwrap();
        assert!(result.compatibility_warning.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(result.models.len(), 5);
        let text: Vec<_> = result.models.iter().filter(|m| m.model_type.as_deref() == Some("text")).map(|m| m.id.as_str()).collect();
        assert_eq!(text, ["gpt-6.3-astra", "minimax-m4"]);
        assert!(result.models.iter().find(|m| m.id == "minimax-m4").unwrap().supported_protocols.as_ref().unwrap().contains(&"anthropic-messages".into()));
        assert_eq!(result.models.iter().find(|m| m.id == "media-alias").unwrap().model_type.as_deref(), Some("image"));
        assert_eq!(result.models.iter().find(|m| m.id == "private-alias").unwrap().supported_protocols, Some(vec![]));
        task.abort();
    }

    #[tokio::test]
    async fn oceanway_catalog_rejects_incomplete_or_changed_summary_pages() {
        use axum::{extract::Query, http::HeaderMap, routing::get, Json, Router};
        use std::collections::HashMap;
        for (mode, cause) in [
            ("repeated", "重复"), ("missing-cursor", "下一页游标"),
            ("revision", "已更新"), ("missing-items", "data.items"),
            ("missing-more", "data.has_more"), ("missing-revision", "缺少版本"),
        ] {
            let server = Router::new()
                .route("/v1/models", get(|| async { Json(json!({"data":[{"id":"gpt-6.3-astra"}]})) }))
                .route(MODEL_SUMMARIES_PATH, get(move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
                    assert!(headers.get("authorization").is_none());
                    let mut data = json!({"state":"summary","catalog_revision":"r1",
                        "items":[{"model_name":"gpt-6.3-astra","model_type":"text","supported_protocols":["openai-responses"]}],
                        "has_more":true,"next_cursor":"next"});
                    match mode {
                        "missing-cursor" => data["next_cursor"] = json!(""),
                        "revision" if query.contains_key("cursor") => data["catalog_revision"] = json!("r2"),
                        "missing-items" => data["items"] = Value::Null,
                        "missing-more" => data["has_more"] = Value::Null,
                        "missing-revision" => data["catalog_revision"] = Value::Null,
                        _ => (),
                    }
                    Json(json!({"success":true,"data":data}))
                }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let root = format!("http://{}", listener.local_addr().unwrap());
            let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
            let result = discover_catalog(&reqwest::Client::new(), "fixture-key", &format!("{root}/v1"), Some(&root)).await.unwrap();
            assert!(result.compatibility_warning.as_deref().unwrap().contains(cause), "{mode}");
            assert_eq!(result.models.len(), 1);
            // A partial public listing must not be treated as a complete catalog.
            assert_eq!(result.models[0].model_type, None);
            task.abort();
        }
    }

    #[tokio::test]
    async fn oceanway_catalog_keeps_authorized_models_when_public_metadata_fails() {
        use axum::{http::{HeaderMap, StatusCode}, routing::get, Json, Router};
        let server = Router::new()
            .route("/v1/models", get(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer fixture-key");
                Json(json!({"data":[{"id":"gpt-6.2-sol"},{"id":"gpt-image-2"}]}))
            }))
            .route("/denied/models", get(|| async { StatusCode::UNAUTHORIZED }))
            .route("/bad-json/models", get(|| async { "{invalid" }))
            .route("/bad-schema/models", get(|| async { Json(json!({"data":{}})) }))
            .route("/html/api/platform/v1/public/model-catalog/summaries", get(|headers: HeaderMap| async move {
                assert!(headers.get("authorization").is_none());
                "<html>upstream private body</html>"
            }))
            .route("/schema/api/platform/v1/public/model-catalog/summaries", get(|| async { Json(json!({"data":{}})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let client = reqwest::Client::new();
        for (prefix, cause) in [("html","网页"), ("schema","data.state"), ("missing","HTTP 404")] {
            let result = discover_catalog(&client, "fixture-key", &format!("{root}/v1"), Some(&format!("{root}/{prefix}"))).await.unwrap();
            let warning = result.compatibility_warning.unwrap();
            assert!(warning.contains(MODEL_SUMMARIES_PATH) && warning.contains(cause), "{warning}");
            assert!(!warning.contains("private body"));
            assert_eq!(result.models.len(), 2);
            assert!(!result.video_available);
        }
        for (prefix, cause) in [("denied","HTTP 401"), ("bad-json","JSON 格式错误"), ("bad-schema","缺少 data")] {
            let error = discover_catalog(&client, "fixture-key", &format!("{root}/{prefix}"), None).await.err().unwrap();
            assert!(error.contains("授权模型列表") && error.contains(cause), "{error}");
        }
        task.abort();
    }

    #[test]
    fn oceanway_manual_protocol_only_overrides_codex_transport_for_entitled_text() {
        let models = parse_models(&json!({"data":[
            {"id":"gpt-6.2-sol","model_type":"text","supported_protocols":[]}, {"id":"gpt-image-2"},
            {"id":"wan-3.0"}, {"id":"custom-alias"}
        ]})).unwrap();
        let mut req: ApplyRequest = serde_json::from_value(json!({"apiKey":"fixture",
            "apps":[{"appId":"codex","model":"gpt-6.2-sol"}]})).unwrap();
        assert!(validate_selection(&req,&models).is_err());
        req.codex_protocol = Some(CodexProtocol::Chat);
        validate_selection(&req,&models).unwrap();
        for id in ["gpt-image-2", "wan-3.0", "custom-alias", "not-entitled"] {
            req.apps[0].model = id.into();
            assert!(validate_selection(&req,&models).is_err(), "{id}");
        }
        req.apps[0].app_id = "claude".into();
        req.apps[0].model = "gpt-6.2-sol".into();
        assert!(validate_selection(&req,&models).is_err());
    }

    #[tokio::test]
    async fn custom_model_discovery_uses_the_selected_path_and_keeps_model_metadata() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/custom/api/v1/", server.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                let mut byte = [0]; stream.read_exact(&mut byte).unwrap(); header.push(byte[0]);
            }
            let header = String::from_utf8(header).unwrap().to_lowercase();
            assert!(header.starts_with("get /custom/api/v1/models "));
            assert!(header.contains("authorization: bearer custom-model-test-key"));
            let body = json!({"data":[
                {"id":"gpt-custom","model_type":"text","supported_protocols":["openai-responses"]},
                {"id":"my-picture","modelType":"image"},
                {"id":"z-drawing-alias","supported_endpoint_types":["openai","image-generation"]},
                {"id":"gpt-custom"}]}).to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let result = oceanway_check_key("custom-model-test-key".into(), Some(base.clone())).await.unwrap();
        worker.join().unwrap();
        assert_eq!(result.base_url, base.trim_end_matches('/'));
        assert_eq!(result.models.len(), 3);
        assert_eq!(result.models[0].supported_protocols.as_ref().unwrap(), &["openai-responses"]);
        assert_eq!(result.models[1].model_type.as_deref(), Some("image"));
        assert_eq!(result.models[2].model_type.as_deref(), Some("image"));
    }

    #[test]
    fn oceanway_custom_chat_only_catalog_prefers_responses_and_keeps_media_out() {
        let mut models = parse_models(&json!({"data":[
            {"id":"gpt-6.2-sol","supported_endpoint_types":["openai"]},
            {"id":"gemini-3-pro-image-preview","supported_endpoint_types":["gemini","openai"]},
            {"id":"gpt-image-2","supported_endpoint_types":["image-generation","openai"]},
            {"id":"wan-3.0","supported_endpoint_types":["openai-response"]},
            {"id":"untyped"}
        ]})).unwrap();
        let mut request: ApplyRequest = serde_json::from_value(json!({
            "apiKey":"fixture", "apps":[{"appId":"codex","model":"gpt-6.2-sol"}]
        })).unwrap();
        validate_selection(&request, &models).unwrap();
        assert_eq!(selected_codex_chat_models(&request.apps[0], &models), ["gpt-6.2-sol"]);
        for model in models.iter().filter(|row| row.id != "gpt-6.2-sol") {
            request.apps[0].models = vec!["gpt-6.2-sol".into(),model.id.clone()];
            assert!(validate_selection(&request, &models).is_err());
        }
        models.push(catalog_model("gpt-6-sol", &json!({"supported_endpoint_types":["/v1/chat/completions","/v1/responses"]})));
        request.apps[0].models = vec!["gpt-6-sol".into(), "gpt-6.2-sol".into()];
        validate_selection(&request, &models).unwrap();
        assert_eq!(selected_codex_chat_models(&request.apps[0], &models), ["gpt-6.2-sol"]);
        request.apps[0].model = "gpt-6-sol".into();
        request.apps[0].models.clear();
        assert!(selected_codex_chat_models(&request.apps[0], &models).is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_codex_chat_bridge_forwards_responses_to_the_selected_chat_endpoint() {
        use axum::{http::HeaderMap, routing::post, Json, Router};
        let fixture = FixtureHome::new();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let (base, upstream_task) = tauri::async_runtime::block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}/customer/v1", listener.local_addr().unwrap());
            let upstream = Router::new().route("/customer/v1/chat/completions", post(
                |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer fixture-key");
                    assert_eq!(body["model"], "gpt-6.2-sol");
                    assert!(body["messages"].as_array().unwrap().iter().any(|m| m["role"] == "user"));
                    Json(json!({"id":"chatcmpl-fixture","object":"chat.completion","created":1,
                        "model":"gpt-6.2-sol","choices":[{"index":0,"finish_reason":"stop",
                        "message":{"role":"assistant","content":"fixture-reply"}}],
                        "usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}))
                }
            )).route("/customer/v1/responses", post(|Json(body): Json<Value>| async move {
                assert_eq!(body["model"], "kimi-k3-1");
                assert_eq!(body["input"], "fixture");
                assert!(body.get("messages").is_none());
                Json(json!({"id":"resp-fixture","object":"response","model":"kimi-k3-1",
                    "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"native-reply"}]}]}))
            }));
            let task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
            let mut config = state.db.get_proxy_config().await.unwrap();
            config.listen_port = 0;
            state.db.update_proxy_config(config).await.unwrap();
            (base, task)
        });
        let selection = AppSelection { app_id:"codex".into(), model:"gpt-6.2-sol".into(), models:vec!["gpt-6.2-sol".into(), "kimi-k3-1".into()] };
        let direct = provider_for_base(&selection, "fixture-key", &base).unwrap();
        let mut bridged = direct.clone();
        bridged.meta = Some(crate::ProviderMeta { api_format:Some("openai_chat".into()),
            oceanway_codex_chat_models: vec!["gpt-6.2-sol".into()], ..Default::default() });
        let prefs = serde_json::from_value(json!({"reasoningEffort":"high","contextWindow":262144})).unwrap();
        super::save_and_switch_provider(&state, &AppType::Codex, bridged, &prefs).unwrap();
        let path = fixture.directory.path().join(".codex/config.toml");
        let read_config = || toml::from_str::<toml::Value>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let config = read_config();
        assert_eq!(config["model_reasoning_effort"].as_str(), Some("high"));
        assert_eq!(config["model_context_window"].as_integer(), Some(262144));
        let provider = &config["model_providers"][config["model_provider"].as_str().unwrap()];
        let local = provider["base_url"].as_str().unwrap();
        assert_ne!(local, base);
        let auth: Value = crate::config::read_json_file(&fixture.directory.path().join(".codex/auth.json")).unwrap();
        assert_eq!(auth["auth_mode"], "apikey");
        assert_eq!(auth["OPENAI_API_KEY"].as_str(), provider["experimental_bearer_token"].as_str());
        assert_ne!(auth["OPENAI_API_KEY"], "fixture-key");
        assert_eq!(config["model"].as_str(), Some("gpt-6.2-sol"));
        tauri::async_runtime::block_on(async {
            for (model, expected) in [("gpt-6.2-sol","fixture-reply"), ("kimi-k3-1","native-reply")] {
                let response = reqwest::Client::new().post(format!("{local}/responses"))
                .timeout(Duration::from_secs(10))
                .json(&json!({"model":model,"input":"fixture","stream":false}))
                .send().await.unwrap().error_for_status().unwrap().json::<Value>().await.unwrap();
                assert_eq!(response["output"][0]["content"][0]["text"], expected);
            }
        });
        save_and_switch_provider(&state, &AppType::Codex, direct).unwrap();
        assert_eq!(read_config()["model_providers"]["custom"]["base_url"].as_str(), Some(base.as_str()));
        assert_eq!(read_config()["model_context_window"].as_integer(), Some(262144));
        assert_eq!(read_config()["model_reasoning_effort"].as_str(), Some("high"));
        upstream_task.abort();
    }

    #[test]
    fn custom_address_reaches_every_agent_adapter() {
        let base = "https://example.com:8443/custom/v1";
        let anthropic = "https://example.com:8443/custom";
        for (id, _) in APPS {
            let selection = AppSelection { app_id:(*id).into(), model:if id.starts_with("claude") {
                "claude-sonnet-fixture".into() } else {"gpt-fixture".into()}, models:vec![] };
            let provider = provider_for_base(&selection,"custom-test-key",base).unwrap();
            assert!(validate_provider(&provider).is_ok());
            let value = &provider.settings_config;
            let actual = match *id {
                "codex" => {
                    let config: toml::Value = toml::from_str(value["config"].as_str().unwrap()).unwrap();
                    config["model_providers"]["custom"]["base_url"].as_str().unwrap().to_owned()
                },
                "claude" | "claude-desktop" => value["env"]["ANTHROPIC_BASE_URL"].as_str().unwrap().into(),
                "dsh" => value["options"]["baseURL"].as_str().unwrap().into(),
                "hermes" => value["base_url"].as_str().unwrap().into(),
                "kimi" => value["provider"]["base_url"].as_str().unwrap().into(),
                _ => unreachable!(),
            };
            assert_eq!(actual, if id.starts_with("claude") {anthropic} else {base}, "{id}");
        }
        let claude = AppSelection {app_id:"hermes".into(), model:"claude-sonnet-fixture".into(), models:vec![]};
        assert_eq!(provider_for_base(&claude,"custom-test-key",base).unwrap().settings_config["base_url"],anthropic);
    }
    #[test]
    fn permissions_are_checked_before_writing() {
        let models =
            parse_models(&json!({"data":[{"id":"gpt-fixture"},{"id":"gpt-fixture"}]})).unwrap();
        assert_eq!(models.len(), 1);
        let request = ApplyRequest {
            confirmed_text_models: HashSet::new(),
            codex_protocol: None,
            codex_preferences: Default::default(),
            codex_chat_bridge: false,
            enable_video: false,
            api_key: "fixture".into(),
            close_codex_confirmed: false,
            codex_chinese: false,
            base_url: None,
            apps: vec![AppSelection {
                app_id: "codex".into(),
                model: "not-authorized".into(),
                models: vec![],
            }],
            image_model: None,
            allowed_image_models: vec![],
        };
        assert!(validate_selection(&request, &models).is_err());
    }

    #[test]
    fn oceanway_protocol_metadata_rejects_unusable_selections_before_writing() {
        let mut models = parse_models(&json!({"data":[{"id":"gpt-6.1-sol"},{"id":"kimi-k3-1"},{"id":"claude-sonnet-5-5"},{"id":"unlisted"}]})).unwrap();
        attach_model_protocols(&mut models,&json!({"data":{"models":[
            {"model_name":"gpt-6.1-sol","supported_protocols":["openai-responses"]},
            {"model_name":"kimi-k3-1","supported_protocols":["openai-chat","openai-responses"]},
            {"model_name":"claude-sonnet-5-5","supported_protocols":["anthropic-messages"]},
            {"model_name":"not-entitled","supported_protocols":["openai-responses"]}
        ]}})).unwrap();
        assert_eq!(models.len(),4);
        let mut request:ApplyRequest=serde_json::from_value(json!({"apiKey":"fixture","apps":[{"appId":"codex","model":"gpt-6.1-sol","models":["gpt-6.1-sol","kimi-k3-1"]}]})).unwrap();
        assert!(validate_selection(&request,&models).is_ok());
        request.apps[0].models.push("claude-sonnet-5-5".into());
        assert!(validate_selection(&request,&models).unwrap_err().contains("不支持"));
        request.apps[0]=AppSelection{app_id:"kimi".into(),model:"gpt-6.1-sol".into(),models:vec![]};
        assert!(validate_selection(&request,&models).is_err());
        request.apps[0]=AppSelection{app_id:"hermes".into(),model:"gpt-6.1-sol".into(),models:vec!["gpt-6.1-sol".into(),"claude-sonnet-5-5".into()]};
        assert!(validate_selection(&request,&models).is_err());
        request.apps[0]=AppSelection{app_id:"codex".into(),model:"unlisted".into(),models:vec![]};
        assert!(validate_selection(&request,&models).is_err());
    }

    #[test]
    fn oceanway_hermes_uses_the_selected_models_protocol() {
        for (model, mode, base) in [
            ("gpt-6.1-sol", "codex_responses", API_BASE),
            ("claude-sonnet-5-5", "anthropic_messages", ORIGIN),
            ("kimi-k3-1", "chat_completions", API_BASE),
        ] {
            let provider = provider_for(&AppSelection { app_id:"hermes".into(), model:model.into(), models:vec![] }, "fixture-key").unwrap();
            assert_eq!(provider.settings_config["api_mode"], mode);
            assert_eq!(provider.settings_config["base_url"], base);
        }
    }

    #[test]
    fn oceanway_only_identified_text_can_be_saved_as_a_default_or_a_secondary_model() {
        let models = parse_models(&json!({"data":[
            {"id":"writer","model_type":"text","supported_endpoint_types":["openai","openai-response","anthropic","gemini"]},
            {"id":"wan-3.0-ch03","supported_endpoint_types":["openai"]},
            {"id":"untyped"},{"id":"gemini-alias","supported_endpoint_types":["gemini","openai"]},
            {"id":"image-alias","supported_endpoint_types":["openai","image-generation"]},
            {"id":"video-alias","model_type":"video","supported_protocols":["openai-chat"]},
            {"id":"unmarked-clip","supported_endpoint_types":["openai","openai-video"]},
            {"id":"gpt-image-2","model_type":"text"},
            {"id":"ranker","supported_endpoint_types":["openai","jina-rerank"]}
        ]})).unwrap();
        assert_eq!(models.iter().filter(|r| r.model_type.as_deref() == Some("text")).count(), 1);
        for app in APPS.iter().map(|(id,_)| *id) {
            let mut req: ApplyRequest = serde_json::from_value(json!({"apiKey":"test","apps":[{"appId":app,"model":"writer"}]})).unwrap();
            assert!(validate_selection(&req, &models).is_ok());
            for row in models.iter().filter(|r| r.id != "writer") {
                for (default, selected) in [(row.id.as_str(), vec![]), ("writer", vec!["writer".into(),row.id.clone()])] {
                    req.apps[0].model = default.into();
                    req.apps[0].models = selected;
                    assert!(validate_selection(&req,&models).unwrap_err().contains("文本模型"), "{app} {}", row.id);
                }
            }
        }
    }

    #[test]
    fn oceanway_test_catalog_enriches_only_key_entitled_models_and_not_video_consent() {
        let test = "https://test.oceanway.tech/v1";
        assert_eq!(capability_origin(test), Some("https://test.oceanway.tech"));
        for base in ["https://test.oceanway.tech.example/v1", "https://example.com/v1", "https://test.oceanway.tech/custom/v1"] {
            assert_eq!(capability_origin(base), None);
        }
        let mut models = parse_models(&json!({"data":[{"id":"writer"},{"id":"clip"},{"id":"photo"},{"id":"unknown"}]})).unwrap();
        attach_model_protocols(&mut models, &json!({"data":{"models":[
            {"model_name":"writer","model_type":"text","supported_protocols":["openai-chat"]},
            {"model_name":"clip","model_type":"video","invocation_status":"available","supported_protocols":["openai-video"]},
            {"model_name":"photo","model_type":"image","supported_protocols":["gemini"]},
            {"model_name":"not-entitled","model_type":"text","supported_protocols":["openai-chat"]}
        ]}})).unwrap();
        let text: Vec<_> = models.iter().filter(|r| r.model_type.as_deref()==Some("text")).map(|r|r.id.as_str()).collect();
        assert_eq!(text, ["writer"]);
        assert_eq!(models.len(),4);
        assert!(!supports_official_video(test, &models));
    }

    #[test]
    fn oceanway_saved_confirmation_stays_in_provider_metadata() {
        let selection = AppSelection { app_id: "codex".into(), model: "alias".into(), models: vec![] };
        let mut provider = provider_for(&selection, "fixture-key").unwrap();
        let original = provider.settings_config.clone();
        assert!(provider_model_selection("codex", &provider).unwrap().get("confirmedTextModels").is_none());
        provider.meta.get_or_insert_with(Default::default).oceanway_confirmed_text_models = vec!["alias".into()];
        let restored = serde_json::from_value(serde_json::to_value(&provider).unwrap()).unwrap();
        assert_eq!(provider_model_selection("codex", &restored).unwrap()["confirmedTextModels"], json!(["alias"]));
        assert_eq!(restored.settings_config, original);
    }

    #[test]
    fn oceanway_manual_confirmation_is_per_id_and_never_overrides_permissions_media_or_protocol() {
        let models = parse_models(&json!({"data":[
            {"id":"manual"}, {"id":"other"},
            {"id":"mixed","supported_endpoint_types":["openai","gemini"]},
            {"id":"film","model_type":"video","supported_endpoint_types":["openai"]},
            {"id":"photo","supported_endpoint_types":["openai","image-generation"]},
            {"id":"voice","output_modalities":["audio"]},
            {"id":"rank","modelType":"rerank"}
        ]})).unwrap();
        let mut req: ApplyRequest = serde_json::from_value(json!({
            "apiKey":"test", "apps":[{"appId":"codex","model":"manual"}],
            "confirmedTextModels":["manual","mixed","revoked","photo","film","voice","rank"]
        })).unwrap();
        validate_selection(&req, &models).unwrap();
        req.apps[0].models = vec!["manual".into(), "mixed".into()];
        validate_selection(&req, &models).unwrap();
        assert_eq!(selected_codex_chat_models(&req.apps[0], &models), ["mixed"]);
        req.apps[0].app_id = "claude".into();
        assert!(validate_selection(&req, &models).unwrap_err().contains("不支持"));
        req.apps[0].app_id = "codex".into();
        req.codex_protocol = Some(CodexProtocol::Chat);
        for id in ["other", "revoked", "film", "photo", "voice", "rank"] {
            req.apps[0].models = vec!["manual".into(), id.into()];
            assert!(validate_selection(&req, &models).is_err(), "{id}");
        }
        req.apps[0].models.clear();
        for updated in [json!({"id":"changed"}), json!({"id":"manual","modelType":"image"})] {
            let refreshed = parse_models(&json!({"data":[updated]})).unwrap();
            assert!(validate_selection(&req, &refreshed).is_err());
        }
    }

    #[test]
    fn oceanway_custom_catalog_uses_live_types_and_endpoints_without_a_text_id_list() {
        for (row, expected) in [
            (json!({"id":"gpt-5"}), None),
            (json!({"id":"gpt-6.3-astra","supported_endpoint_types":["openai"]}), Some("text")),
            (json!({"id":"any-vendor/new","supported_endpoint_types":["openai-response"]}), Some("text")),
            (json!({"id":"custom","supportedProtocols":["anthropic-messages"]}), Some("text")),
            (json!({"id":"text-alias","architecture":{"output_modalities":["text"]}}), Some("text")),
            (json!({"id":"gpt-5-drawing-alias","supported_endpoint_types":["openai"]}), Some("image")),
            (json!({"id":"photo","output_modalities":["image"],"supported_endpoint_types":["openai"]}), Some("image")),
            (json!({"id":"clip","outputModalities":["video"],"supportedProtocols":["openai-chat"]}), Some("video")),
            (json!({"id":"voice","output_modalities":["audio"],"supported_endpoint_types":["openai"]}), Some("other")),
            (json!({"id":"vector","supported_endpoint_types":["openai","/v1/embeddings"]}), Some("other")),
            (json!({"id":"alias","supported_endpoint_types":["gemini","openai"]}), None),
            (json!({"id":"alias","supported_endpoint_types":["/v1/images/generations","openai"]}), Some("image")),
            (json!({"id":"gpt-5","supported_endpoint_types":["image-generation","openai"]}), Some("image")),
            (json!({"id":"qwen3.8-max","model_type":"video"}), Some("video")),
        ] {
            assert_eq!(catalog_model(row["id"].as_str().unwrap(), &row).model_type.as_deref(), expected, "{row}");
        }
    }

    #[test]
    fn oceanway_model_selection_roundtrips_every_agent_and_checks_every_model() {
        for (id, _) in APPS {
            let selection = AppSelection { app_id:(*id).into(),model:"claude-sonnet-fixture-b".into(),
                models:vec!["claude-sonnet-fixture-a".into(),"claude-sonnet-fixture-b".into()] };
            let provider = provider_for(&selection, "fixture-key").unwrap();
            let saved = provider_model_selection(id, &provider).unwrap();
            assert_eq!(saved["model"], "claude-sonnet-fixture-b", "{id}");
            let models = saved["models"].as_array().unwrap();
            assert_eq!(models.len(), 2, "{id}");
            assert!(models.contains(&json!("claude-sonnet-fixture-a")), "{id}");
            assert!(models.contains(&json!("claude-sonnet-fixture-b")), "{id}");
        }
        let mut request: ApplyRequest = serde_json::from_value(json!({"apiKey":"fixture", "apps":[{
            "appId":"codex","model":"gpt-a","models":["gpt-a","not-permitted"]}]})).unwrap();
        let allowed = vec![Model{id:"gpt-a".into(),supported_protocols:None,model_type:Some("text".into())}];
        assert!(validate_selection(&request,&allowed).unwrap_err().contains("not-permitted"));
        request.apps[0].models=vec!["gpt-a".into()];
        assert!(validate_selection(&request,&allowed).is_ok());
        request.apps[0].model="gpt-b".into();
        assert!(validate_selection(&request,&allowed).unwrap_err().contains("默认模型"));
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_multiple_models_reach_codex_and_claude_native_pickers() {
        let _fixture = FixtureHome::new();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        for (id, names) in [("codex", ["gpt-fixture-a", "gpt-fixture-b"]), ("claude", ["claude-fixture-a", "claude-fixture-b"])] {
            let selection=AppSelection{app_id:id.into(),model:names[1].into(),models:names.iter().map(|v|v.to_string()).collect()};
            let provider=provider_for(&selection,"fixture-key").unwrap();
            save_and_switch_provider(&state,&app_type(id).unwrap(),provider).unwrap();
            if id=="codex" {
                let config:toml::Value=toml::from_str(&std::fs::read_to_string(crate::codex_config::get_codex_config_path()).unwrap()).unwrap();
                assert_eq!(config["model"].as_str(),Some(names[1]));
                assert!(config["model_catalog_json"].as_str().is_some());
                let catalog:Value=serde_json::from_slice(&std::fs::read(crate::codex_config::get_codex_model_catalog_path()).unwrap()).unwrap();
                let rows=catalog["models"].as_array().unwrap();
                assert_eq!(rows.len(),2);
                for name in names { assert!(rows.iter().any(|row|row["slug"]==name)); }
            } else {
                let config:Value=serde_json::from_slice(&std::fs::read(crate::config::get_claude_settings_path()).unwrap()).unwrap();
                assert_eq!(config["env"]["ANTHROPIC_MODEL"],names[1]);
                assert_eq!(config["modelPicker"]["replaceBuiltInOptions"],true);
                let rows=config["modelPicker"]["options"].as_array().unwrap();
                assert_eq!(rows.len(),2);
                for name in names {assert!(rows.iter().any(|row|row["model"]==name));}
            }
        }
    }
    #[test]
    fn image_rule_preserves_original_instructions_and_is_idempotent() {
        let original = "# Existing user instructions\nDo not delete files.\n";
        let once = merge_image_rule(original).unwrap();
        assert!(once.starts_with(original));
        assert_eq!(merge_image_rule(&once).unwrap(), once);
        assert!(merge_image_rule(IMAGE_RULE_START).is_err());
        let legacy = format!("{original}{IMAGE_RULE_START}\nFor video generation, use generate_video and get_video_job.\n{IMAGE_RULE_END}\nUser footer.");
        let updated = merge_image_rule(&legacy).unwrap();
        assert!(updated.starts_with(original));
        assert!(updated.ends_with("\nUser footer."));
        assert!(updated.contains("get_image_models"));
        assert!(updated.contains("![image](<absolute path>)"));
        assert!(updated.contains("refresh_previews=true once"));
        assert!(updated.contains("previewDelivery.remaining is zero"));
        assert!(!updated.contains("video"));
    }

    #[test]
    fn skipping_image_configuration_retains_previous_model_and_reports_lost_permission() {
        let previous = crate::oceanway_images::ProviderSummary {
            video_enabled: false,
            endpoint: API_BASE.into(),
            key_configured: true,
            default_image_model: Some("image-fixture".into()),
            allowed_image_models: vec!["image-fixture".into()],
        };
        let (model, allowed, warning) = retained_image_settings(None, &[], Some(&previous), &[]);
        assert_eq!(model.as_deref(), Some("image-fixture"));
        assert_eq!(allowed, previous.allowed_image_models);
        assert!(warning.unwrap().contains("当前 Key 无权使用"));
        let available = vec![Model {
            id: "image-fixture".into(),
            supported_protocols: None,
            model_type: None,
        }];
        assert!(
            retained_image_settings(None, &[], Some(&previous), &available)
                .2
                .is_none()
        );
        let (model, allowed, warning) =
            retained_image_settings(Some("new-image"), &[], Some(&previous), &[]);
        assert_eq!(model.as_deref(), Some("new-image"));
        assert_eq!(allowed, vec!["new-image".to_owned()]);
        assert!(warning.is_none());
    }

    #[test]
    fn oceanway_codex_preferences_validate_before_writing() {
        let valid = |prefs: Value, codex| {
            let Ok(changes) = serde_json::from_value::<codex_preferences::Changes>(prefs) else {
                return false;
            };
            changes.validate(codex).is_ok()
        };
        for level in ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] {
            assert!(valid(json!({"reasoningEffort":level}), true));
        }
        for invalid in [json!(0), json!(-1), json!(0.5), json!("128k"), json!(1u64 << 53)] {
            assert!(!valid(json!({"contextWindow":invalid}), true));
        }
        assert!(!valid(json!({"reasoningEffort":"turbo"}), true));
        assert!(!valid(json!({"contextWindow":128000}), false));
        assert!(!valid(json!({"reasoningEffort":null}), false));
        assert!(!valid(json!({"unknownKey":true}), true));
        assert!(valid(json!({}), false));
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_codex_preferences_round_trip_and_reset_independently() {
        let _fixture = FixtureHome::new();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let path = crate::codex_config::get_codex_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let selection = AppSelection {
            app_id: "codex".into(), model: "gpt-5.5".into(), models: vec!["custom-text".into()],
        };
        let save = |changes: Value| {
            let provider = provider_for(&selection, "fixture-secret").unwrap();
            let prefs = serde_json::from_value(changes).unwrap();
            super::save_and_switch_provider(&state, &AppType::Codex, provider, &prefs).unwrap();
            let saved = state.db.get_provider_by_id(PROVIDER_ID, "codex").unwrap().unwrap();
            let row: toml::Value = toml::from_str(saved.settings_config["config"].as_str().unwrap()).unwrap();
            let live: toml::Value = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            for key in ["model_context_window", "model_reasoning_effort"] {
                assert_eq!(row.get(key), live.get(key), "{key}");
            }
            assert_eq!(live["features"]["custom_option"].as_bool(), Some(true));
            serde_json::to_value(codex_preferences::Preferences::summary()).unwrap()
        };
        std::fs::write(&path, "model_context_window = 300000\nmodel_reasoning_effort = \"low\"\n[features]\ncustom_option = true\n").unwrap();
        assert_eq!(save(json!({"contextWindow":null})), json!({"contextWindow":null,"reasoningEffort":"low"}));
        let chosen = json!({"contextWindow":512000,"reasoningEffort":"xhigh"});
        assert_eq!(save(chosen.clone()), chosen);
        assert_eq!(save(json!({})), chosen);
        let catalog = || crate::config::read_json_file::<Value>(&crate::codex_config::get_codex_model_catalog_path()).unwrap();
        assert_eq!(catalog()["models"].as_array().unwrap().len(), 2);
        for model in catalog()["models"].as_array().unwrap() {
            assert_eq!(model["context_window"], 512000);
            assert_eq!(model["max_context_window"], 512000);
            assert_eq!(model["auto_compact_token_limit"], 460800);
        }
        let live = std::fs::read_to_string(&path).unwrap().replace("512000", "250000");
        std::fs::write(&path, live).unwrap();
        assert_eq!(save(json!({"reasoningEffort":null})), json!({"contextWindow":250000,"reasoningEffort":null}));
        assert_eq!(save(json!({"contextWindow":null})), json!({"contextWindow":null,"reasoningEffort":null}));
        assert!(catalog()["models"].as_array().unwrap().iter().all(|m| m["context_window"] != 250000));
    }

    struct FixtureHome {
        previous: Option<std::ffi::OsString>,
        directory: tempfile::TempDir,
    }
    impl FixtureHome {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", directory.path());
            crate::settings::reload_settings().unwrap();
            Self {
                previous,
                directory,
            }
        }
    }
    impl Drop for FixtureHome {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn codex_override_rule_and_backup_preserve_original_files_fixture() {
        let fixture = FixtureHome::new();
        let codex = fixture.directory.path().join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        let standard = "Keep standard instructions byte-for-byte.\n";
        let original = "# Existing override\nNever remove the customer's files.\n";
        std::fs::write(codex.join("AGENTS.md"), standard).unwrap();
        std::fs::write(codex.join("AGENTS.override.md"), original).unwrap();
        let backup = backup_configs(
            &crate::config::get_app_config_dir(),
            &[AppSelection {
                app_id: "codex".into(),
                model: "fixture".into(),
                models: vec![],
            }],
        )
        .unwrap();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        install_image_rule(&state, &AppType::Codex).unwrap();
        let effective = std::fs::read_to_string(codex.join("AGENTS.override.md")).unwrap();
        assert!(effective.starts_with(original));
        assert!(effective.contains(IMAGE_RULE_START));
        assert_eq!(
            std::fs::read_to_string(codex.join("AGENTS.md")).unwrap(),
            standard
        );
        let manifest: Value = crate::config::read_json_file(&backup.join("manifest.json")).unwrap();
        let entry = manifest
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| {
                entry["source"]
                    .as_str()
                    .is_some_and(|source| source.ends_with("AGENTS.override.md"))
            })
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(entry["backup"].as_str().unwrap()).unwrap(),
            original
        );
    }

    #[test]
    #[serial_test::serial]
    fn image_registration_preserves_other_tools_and_refuses_same_name_conflicts_fixture() {
        let _fixture = FixtureHome::new();
        let codex = crate::codex_config::get_codex_config_dir();
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(
            codex.join("config.toml"),
            "[mcp_servers.customer_tool]\ncommand = \"keep-me\"\n",
        )
        .unwrap();
        let claude = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
        crate::claude_mcp::set_mcp_servers_map(&std::collections::HashMap::from([(
            "customer_tool".into(),
            json!({"command":"keep-me"}),
        )]))
        .unwrap();
        crate::gemini_mcp::set_mcp_servers_map(&std::collections::HashMap::from([(
            "customer_tool".into(),
            json!({"command":"keep-me"}),
        )]))
        .unwrap();
        crate::opencode_config::set_mcp_server(
            "customer_tool",
            json!({"type":"local", "command":["keep-me"], "enabled":true}),
        )
        .unwrap();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let apps = crate::McpApps {
            codex: true,
            claude: true,
            gemini: true,
            opencode: true,
            ..Default::default()
        };
        let spec = json!({"command":"fixture-oceanway", "args":["--image-mcp-stdio"],
            "env":{"OCEANWAY_CONFIG_HOME":crate::config::get_app_config_dir()},
            "startup_timeout_sec":30, "tool_timeout_sec":60});
        ensure_image_server_ownership(None, &apps, &spec).unwrap();
        let server = crate::McpServer {
            id: "oceanway_images".into(),
            name: "Oceanway 图片".into(),
            server: spec.clone(),
            apps: apps.clone(),
            description: None,
            homepage: Some(ORIGIN.into()),
            docs: None,
            tags: vec!["oceanway-managed".into()],
        };
        crate::McpService::upsert_server(&state, server.clone()).unwrap();
        for app in [
            AppType::Codex,
            AppType::Claude,
            AppType::Gemini,
            AppType::OpenCode,
        ] {
            verify_live_image_server(&app, &spec)
                .unwrap_or_else(|error| panic!("{}: {error}", app.as_str()));
            let prompt_path = crate::prompt_files::prompt_file_path(&app).unwrap();
            let original = format!(
                "# Original {} rules\nKeep customer instructions.\n",
                app.as_str()
            );
            crate::config::write_text_file(&prompt_path, &original).unwrap();
            install_image_rule(&state, &app).unwrap();
            let once = std::fs::read_to_string(&prompt_path).unwrap();
            assert!(once.starts_with(&original));
            assert!(once.contains("oceanway_images MCP tools: generate_images"));
            assert!(once.contains("count equal to the total requested"));
            install_image_rule(&state, &app).unwrap();
            assert_eq!(std::fs::read_to_string(prompt_path).unwrap(), once);
        }
        ensure_image_server_ownership(Some(&server), &apps, &spec).unwrap();
        assert!(std::fs::read_to_string(codex.join("config.toml"))
            .unwrap()
            .contains("customer_tool"));
        let mut claude_servers = crate::claude_mcp::read_mcp_servers_map().unwrap();
        assert_eq!(claude_servers["customer_tool"]["command"], "keep-me");
        assert_eq!(
            crate::gemini_mcp::read_mcp_servers_map().unwrap()["customer_tool"]["command"],
            "keep-me"
        );
        assert_eq!(
            crate::opencode_config::get_mcp_servers().unwrap()["customer_tool"]["command"],
            json!(["keep-me"])
        );
        claude_servers.insert(
            "oceanway_images".into(),
            json!({"command":"customer-owned"}),
        );
        crate::claude_mcp::set_mcp_servers_map(&claude_servers).unwrap();
        let before = std::fs::read(crate::config::get_claude_mcp_path()).unwrap();
        assert!(ensure_image_server_ownership(Some(&server), &apps, &spec).is_err());
        assert_eq!(
            std::fs::read(crate::config::get_claude_mcp_path()).unwrap(),
            before
        );
        let mut unrelated = server;
        unrelated.tags.clear();
        assert!(
            ensure_image_server_ownership(Some(&unrelated), &crate::McpApps::default(), &spec)
                .is_err()
        );
    }

    #[test]
    #[serial_test::serial]
    fn managed_image_rule_survives_prompt_changes_and_mcp_resync_fixture() {
        let _fixture = FixtureHome::new();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let spec = json!({"command":"fixture-oceanway", "args":["--image-mcp-stdio"],
            "env":{"OCEANWAY_CONFIG_HOME":crate::config::get_app_config_dir()},
            "startup_timeout_sec":30, "tool_timeout_sec":60});
        let server = crate::McpServer {
            id: "oceanway_images".into(),
            name: "Oceanway 图片".into(),
            server: spec,
            apps: crate::McpApps {
                codex: true,
                claude: true,
                gemini: true,
                opencode: true,
                ..Default::default()
            },
            description: None,
            homepage: Some(ORIGIN.into()),
            docs: None,
            tags: vec!["oceanway-managed".into()],
        };
        state.db.save_mcp_server(&server).unwrap();
        for app in [
            AppType::Codex,
            AppType::Claude,
            AppType::Gemini,
            AppType::OpenCode,
        ] {
            let path = crate::prompt_files::prompt_file_path(&app).unwrap();
            let mut prompt = crate::prompt::Prompt {
                id: "customer-template".into(),
                name: "Customer template".into(),
                content: "# Customer template\nUse concise replies.\n".into(),
                description: None,
                enabled: false,
                created_at: None,
                updated_at: None,
            };
            crate::PromptService::upsert_prompt(&state, app.clone(), &prompt.id, prompt.clone())
                .unwrap();
            crate::PromptService::enable_prompt(&state, app.clone(), &prompt.id).unwrap();
            let content = std::fs::read_to_string(&path).unwrap();
            assert!(content.starts_with(&prompt.content));
            assert_eq!(content.matches(IMAGE_RULE_START).count(), 1);
            assert!(crate::PromptService::delete_prompt(&state, app.clone(), &prompt.id).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);

            prompt.enabled = true;
            prompt.content = "# Edited customer template\n".into();
            crate::PromptService::upsert_prompt(&state, app.clone(), &prompt.id, prompt.clone())
                .unwrap();
            let content = std::fs::read_to_string(&path).unwrap();
            assert!(content.starts_with(&prompt.content));
            assert_eq!(content.matches(IMAGE_RULE_START).count(), 1);

            state.db.save_prompt(app.as_str(), &prompt).unwrap();
            crate::PromptService::sync_to_live(&state, app.clone()).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
            crate::McpService::upsert_server(&state, server.clone()).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);

            prompt.enabled = false;
            crate::PromptService::upsert_prompt(&state, app.clone(), &prompt.id, prompt.clone())
                .unwrap();
            let rule_only = std::fs::read_to_string(&path).unwrap();
            assert!(rule_only.contains(IMAGE_RULE_START));
            assert!(!rule_only.contains("Edited customer template"));
            crate::PromptService::sync_to_live(&state, app.clone()).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), rule_only);
            crate::PromptService::delete_prompt(&state, app.clone(), &prompt.id).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), rule_only);

            state
                .db
                .update_mcp_server_app_enabled("oceanway_images", &app, false)
                .unwrap();
            prompt.enabled = true;
            crate::PromptService::upsert_prompt(&state, app.clone(), &prompt.id, prompt.clone())
                .unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), prompt.content);
        }
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_codex_fresh_desktop_has_api_identity_and_keeps_it_on_reconfigure() {
        for base in [API_BASE, "https://example.com:8443/custom/v1"] {
        let fixture = FixtureHome::new();
        let codex = fixture.directory.path().join(".codex");
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let selection = AppSelection {
            app_id: "codex".into(), model: "gpt-fixture".into(), models: vec![],
        };
        for key in ["fixture-key", "fixture-key", "rotated-fixture-key"] {
            save_and_switch_provider(
                &state, &AppType::Codex, provider_for_base(&selection, key, base).unwrap(),
            ).unwrap();
            let auth: Value = crate::config::read_json_file(&codex.join("auth.json")).unwrap();
            assert_eq!(auth["auth_mode"], "apikey");
            assert_eq!(auth["OPENAI_API_KEY"], key);
            let config: toml::Value = toml::from_str(
                &std::fs::read_to_string(codex.join("config.toml")).unwrap(),
            ).unwrap();
            assert_eq!(config["model_providers"]["custom"]["base_url"].as_str(), Some(base));
            assert_eq!(config["model_providers"]["custom"]["experimental_bearer_token"].as_str(), Some(key));
        }
        }
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_codex_keeps_explicit_non_file_auth_storage() {
        let fixture = FixtureHome::new();
        let codex = fixture.directory.path().join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(codex.join("config.toml"), "cli_auth_credentials_store = \"ephemeral\"\n").unwrap();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let selection = AppSelection {
            app_id: "codex".into(), model: "gpt-fixture".into(), models: vec![],
        };
        save_and_switch_provider(
            &state, &AppType::Codex, provider_for(&selection, "fixture-key").unwrap(),
        ).unwrap();
        assert!(!codex.join("auth.json").exists());
    }

    #[test]
    #[serial_test::serial]
    fn codex_claude_configuration_preserves_history_and_old_login_fixture() {
        let fixture = FixtureHome::new();
        let root = fixture.directory.path();
        let codex = root.join(".codex");
        let claude = root.join(".claude");
        std::fs::create_dir_all(codex.join("sessions")).unwrap();
        std::fs::create_dir_all(claude.join("projects/fixture")).unwrap();
        let history=b"{\"type\":\"fixture\",\"message\":\"original conversation and attachment reference\"}\n";
        let codex_history = codex.join("sessions/fixture.jsonl");
        let claude_history = claude.join("projects/fixture/session.jsonl");
        let codex_original = format!(
            "{}\n{}",
            json!({"type":"session_meta","payload":{
            "id":"fixture-session","model_provider":"openai","cwd":"/fixture/project"}}),
            String::from_utf8_lossy(history)
        );
        std::fs::write(&codex_history, &codex_original).unwrap();
        std::fs::write(&claude_history, history).unwrap();
        std::fs::write(
            codex.join("config.toml"),
            "# Customer setting\n[projects.fixture]\ntrust_level = \"trusted\"\n[features]\nimage_generation = true\nshell_tool = true\n",
        )
        .unwrap();
        let original_auth = json!({"auth_mode":"chatgpt","OPENAI_API_KEY":null,"tokens":{
            "id_token":crate::codex_config::test_codex_id_token("fixture-user"),
            "access_token":"fixture-access","refresh_token":"fixture-refresh","account_id":"fixture-account"}});
        crate::config::write_json_file_private(&codex.join("auth.json"), &original_auth).unwrap();
        crate::config::write_json_file(
            &claude.join("settings.json"),
            &json!({"permissions":{"allow":["Read"]},"env":{"CUSTOM_KEEP":"yes"}}),
        )
        .unwrap();
        let selections = vec![
            AppSelection {
                app_id: "codex".into(),
                model: "gpt-fixture".into(),
                models: vec![],
            },
            AppSelection {
                app_id: "claude".into(),
                model: "claude-fixture".into(),
                models: vec![],
            },
        ];
        let backup = backup_configs(&crate::config::get_app_config_dir(), &selections).unwrap();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        for selection in &selections {
            let app = app_type(&selection.app_id).unwrap();
            save_and_switch_provider(
                &state,
                &app,
                provider_for(selection, "fixture-key").unwrap(),
            )
            .unwrap();
        }
        let codex_updated = std::fs::read_to_string(&codex_history).unwrap();
        assert_eq!(
            codex_updated.split_once('\n').unwrap().1.as_bytes(),
            history
        );
        let meta: Value = serde_json::from_str(codex_updated.lines().next().unwrap()).unwrap();
        assert_eq!(meta["payload"]["id"], "fixture-session");
        assert_eq!(meta["payload"]["model_provider"], "custom");
        assert_eq!(std::fs::read(&claude_history).unwrap(), history);
        let auth: Value = crate::config::read_json_file(&codex.join("auth.json")).unwrap();
        assert_eq!(auth["tokens"], original_auth["tokens"]);
        let config = std::fs::read_to_string(codex.join("config.toml")).unwrap();
        assert!(config.contains("trust_level"));
        assert!(config.contains(API_BASE));
        let parsed: toml::Value = toml::from_str(&config).unwrap();
        assert_eq!(
            parsed["features"]["image_generation"].as_bool(),
            Some(false)
        );
        assert_eq!(parsed["features"]["shell_tool"].as_bool(), Some(true));
        let settings: Value = crate::config::read_json_file(&claude.join("settings.json")).unwrap();
        assert_eq!(settings["env"]["CUSTOM_KEEP"], "yes");
        assert_eq!(settings["permissions"]["allow"], json!(["Read"]));
        assert!(backup.join("manifest.json").is_file());
        assert!(!root.join(".cc-switch").exists());
    }

    #[test]
    #[serial_test::serial]
    fn oceanway_history_preflight_failure_does_not_update_active_provider_or_config() {
        let fixture = FixtureHome::new();
        let codex = fixture.directory.path().join(".codex");
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let selection = AppSelection {
            app_id: "codex".into(),
            model: "gpt-original".into(),
                models: vec![],
        };
        save_and_switch_provider(
            &state,
            &AppType::Codex,
            provider_for(&selection, "fixture-key").unwrap(),
        )
        .unwrap();
        let before = std::fs::read(codex.join("config.toml")).unwrap();
        let provider_before = state
            .db
            .get_provider_by_id(PROVIDER_ID, "codex")
            .unwrap()
            .unwrap();
        std::fs::write(codex.join("state_5.sqlite"), b"fixture unreadable DB").unwrap();
        let changed = AppSelection {
            app_id: "codex".into(),
            model: "gpt-changed".into(),
                models: vec![],
        };
        assert!(save_and_switch_provider(
            &state,
            &AppType::Codex,
            provider_for(&changed, "fixture-key").unwrap()
        )
        .is_err());
        assert_eq!(std::fs::read(codex.join("config.toml")).unwrap(), before);
        assert_eq!(
            state
                .db
                .get_provider_by_id(PROVIDER_ID, "codex")
                .unwrap()
                .unwrap()
                .settings_config,
            provider_before.settings_config
        );
    }

    #[test]
    #[serial_test::serial]
    fn invalid_client_config_is_not_replaced_fixture() {
        let fixture = FixtureHome::new();
        let codex = fixture.directory.path().join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        let malformed = "model = [ incomplete";
        std::fs::write(codex.join("config.toml"), malformed).unwrap();
        let mut settings = crate::settings::get_settings();
        settings.unify_codex_session_history = false;
        crate::settings::update_settings(settings).unwrap();
        let state = AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let selection = AppSelection {
            app_id: "codex".into(),
            model: "gpt-fixture".into(),
                models: vec![],
        };
        let configured = save_and_switch_provider(
            &state,
            &AppType::Codex,
            provider_for(&selection, "fixture-key").unwrap(),
        );
        assert!(configured.is_err());
        assert!(!crate::settings::unify_codex_session_history());
        assert_eq!(
            std::fs::read_to_string(codex.join("config.toml")).unwrap(),
            malformed
        );
    }
}
