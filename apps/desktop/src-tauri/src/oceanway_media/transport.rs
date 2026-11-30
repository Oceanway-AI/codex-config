use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Read, Write};
use std::time::Duration;

pub(super) const AUTH_PAGE: &str = "https://console.oceanway.tech/console/keys";
pub(super) const EXCHANGE: &str =
    "https://console.oceanway.tech/api/platform/v1/media-mcp/exchange";
pub(super) const RESOURCE: &str = "https://console.oceanway.tech/mcp/media";
const MAX_BODY: usize = 2 * 1024 * 1024;

pub(super) fn key_from_link(link: &str) -> Option<i64> {
    let raw = link.strip_prefix("oceanway-config://mcp/connect?key_id=")?;
    if raw.is_empty() || raw.starts_with('0') || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

pub(super) struct Proof {
    verifier: String,
    pub challenge: String,
}

const GENERATION_PAIRING_VERSION: &str = "generate-v3";

pub(super) struct Grant {
    pub token: String,
    pub generation: bool,
}

fn generation_scope(scope: Option<&str>, token: &str) -> Result<bool, String> {
    let parts: std::collections::BTreeSet<_> =
        scope.unwrap_or_default().split_ascii_whitespace().collect();
    if parts.is_empty() || parts == ["media.read"].into() {
        if token.starts_with("ow_mcp_read_") {
            return Ok(false);
        }
        return Err("Media scope and credential do not match.".into());
    }
    if parts == ["media.read", "media.generate"].into() && token.starts_with("ow_mcp_gen_") {
        return Ok(true);
    }
    Err("Invalid Oceanway media generation authorization.".into())
}

impl Proof {
    pub fn generate() -> Result<Self, String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "Cannot generate a device proof.")?;
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Ok(Self {
            verifier,
            challenge,
        })
    }

    pub fn approval_url(&self, key_id: i64, host: &str) -> String {
        let mut url = reqwest::Url::parse(AUTH_PAGE).expect("fixed HTTPS URL");
        url.query_pairs_mut()
            .append_pair("mcp_key", &key_id.to_string())
            .append_pair("mcp_challenge", &self.challenge)
            .append_pair("mcp_client", host)
            .append_pair("mcp_capability", GENERATION_PAIRING_VERSION);
        url.into()
    }

    pub fn exchange(
        &self,
        client: &Client,
        endpoint: &str,
        host: &str,
        key_id: i64,
    ) -> Result<Option<Grant>, String> {
        let res = client
            .post(endpoint)
            .json(&json!({"client":host,"key_id":key_id,"verifier":self.verifier,"capability":GENERATION_PAIRING_VERSION}))
            .send()
            .map_err(|_| "Could not contact Oceanway. Reopen configuration to try again.")?;
        if res.status().as_u16() == 404 {
            return Ok(None);
        }
        if res.status().as_u16() != 200 {
            return Err("Oceanway declined the configuration request.".into());
        }
        parse_grant(&read_capped(res, 8192)?).map(Some)
    }
}

fn parse_grant(body: &[u8]) -> Result<Grant, String> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        token_type: String,
        lifetime: String,
        scope: Option<String>,
        #[serde(flatten)]
        extra: serde_json::Map<String, Value>,
    }
    #[derive(Deserialize)]
    struct Reply {
        success: bool,
        data: Token,
    }
    let r: Reply =
        serde_json::from_slice(body).map_err(|_| "Invalid Oceanway authorization response.")?;
    // Old expiry/cap fields, including null or zero, never imply new consent.
    if !r.success
        || r.data.token_type != "Bearer"
        || r.data.lifetime != "until_revoked"
        || r.data.extra.contains_key("expires_in")
        || r.data.extra.contains_key("max_points")
        || !valid_token(&r.data.access_token)
    {
        return Err("Invalid Oceanway media authorization.".into());
    }
    let generation = generation_scope(r.data.scope.as_deref(), &r.data.access_token)?;
    Ok(Grant {
        token: r.data.access_token,
        generation,
    })
}

pub(super) fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 2048
        && token
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"-._~+/=".contains(&v))
}

pub(super) fn client() -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Cannot initialize the Oceanway media client.".into())
}

fn read_capped(r: Response, max: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    r.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Unreadable Oceanway response.")?;
    if bytes.len() > max {
        return Err("Oceanway response is too large.".into());
    }
    Ok(bytes)
}

fn rpc_error(id: &Value, code: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":text}})
}

// The trusted resource issues short-lived, user-shareable HTTPS links. Deliver
// these to the host; never fetch a result URL using the media grant.
fn present_outputs(request: &Value, reply: &mut Value) {
    if request["method"] != "tools/call"
        || !matches!(
            request.pointer("/params/name").and_then(Value::as_str),
            Some("get_generation" | "generate_image" | "generate_video")
        )
    {
        return;
    }
    let Some(envelope) = reply.pointer("/result/structuredContent") else {
        return;
    };
    if envelope["ok"] != true {
        return;
    }
    let data = &envelope["data"];
    let title = match data["kind"].as_str() {
        Some("image") => "Image",
        Some("video") => "Video",
        _ => return,
    };
    let Some(outputs) = data["outputs"].as_array() else {
        return;
    };
    let mut links = Vec::new();
    for (i, row) in outputs.iter().take(16).enumerate() {
        let Some(raw) = row["url"].as_str() else {
            continue;
        };
        if raw.len() > 8192 || raw.contains(['<', '>', '\n', '\r']) {
            continue;
        }
        let Ok(url) = reqwest::Url::parse(raw) else {
            continue;
        };
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            continue;
        }
        let number = row["index"]
            .as_u64()
            .and_then(|n| n.checked_add(1))
            .unwrap_or(i as u64 + 1);
        let label = format!("{title} {number}");
        let embed = if title == "Image" { "!" } else { "" };
        links.push(format!("{embed}[{label}](<{}>)", url.as_str()));
    }
    if !links.is_empty() {
        if let Some(content) = reply
            .pointer_mut("/result/content")
            .and_then(Value::as_array_mut)
        {
            content.push(json!({"type":"text","text":links.join("\n")}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negotiation_never_turns_a_legacy_read_grant_into_generation() {
        let read = "ow_mcp_read_fixture";
        let paid = "ow_mcp_gen_fixture";
        assert!(!generation_scope(None, read).unwrap());
        assert!(!generation_scope(Some("media.read"), read).unwrap());
        let response = json!({"success":true,"data":{"access_token":paid,"token_type":"Bearer","lifetime":"until_revoked","scope":"media.read media.generate"}});
        assert!(
            parse_grant(&serde_json::to_vec(&response).unwrap())
                .unwrap()
                .generation
        );
        for cap in [json!("12.5"), json!(""), json!(0), Value::Null] {
            let mut old = response.clone();
            old["data"]["max_points"] = cap;
            assert!(parse_grant(&serde_json::to_vec(&old).unwrap()).is_err());
        }
        for (s, t) in [
            (None, paid),
            (Some("media.read"), paid),
            (Some("media.generate"), paid),
            (Some("media.read media.generate"), read),
            (Some("media.read media.generate"), "sk-long-lived"),
            (Some("media.read"), "sk-long-lived"),
            (Some("media.read unknown"), read),
        ] {
            assert!(generation_scope(s, t).is_err());
        }
    }
    #[test]
    fn oceanway_media_v3_requires_explicit_persistent_consent_for_each_scope() {
        for (scope, token, generate) in [
            ("media.read", "ow_mcp_read_fixture", false),
            ("media.read media.generate", "ow_mcp_gen_fixture", true),
        ] {
            let valid = json!({"success":true,"data":{"token_type":"Bearer","scope":scope,"access_token":token,"lifetime":"until_revoked"}});
            let parse = |body: &Value| parse_grant(&serde_json::to_vec(body).unwrap());
            assert_eq!(parse(&valid).unwrap().generation, generate);
            let mut missing = valid.clone();
            missing["data"].as_object_mut().unwrap().remove("lifetime");
            assert!(parse(&missing).is_err());
            for value in [
                Value::Null,
                json!(0),
                json!(""),
                json!("30d"),
                json!("UNTIL_REVOKED"),
            ] {
                let mut wrong = valid.clone();
                wrong["data"]["lifetime"] = value;
                assert!(parse(&wrong).is_err());
            }
            for expiry in [
                Value::Null,
                json!(0),
                json!(-1),
                json!(""),
                json!(30 * 86400),
            ] {
                let mut mixed = valid.clone();
                mixed["data"]["expires_in"] = expiry;
                assert!(parse(&mixed).is_err());
            }
        }
    }
    #[test]
    fn returns_only_https_output_links_from_successful_generation_results_without_downloading() {
        let mut response = json!({"result":{"content":[],"structuredContent":{"ok":true,"data":{"kind":"video","outputs":[{"url":"https://cdn.example/media.mp4?sig=ephemeral"},{"url":"https://a:b@cdn.example/media.mp4"},{"url":"file:///tmp/local"},{"url":"http://localhost/"},{"url":"javascript:alert(1)"}]}}}});
        present_outputs(
            &json!({"method":"tools/call","params":{"name":"get_generation"}}),
            &mut response,
        );
        let rows = response["result"]["content"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0]["text"],
            "[Video 1](<https://cdn.example/media.mp4?sig=ephemeral>)"
        );
    }
}

// The official resource supports stateless Streamable HTTP with a JSON response.
// This bridge changes only transport and never reads local media or replays a call.
pub(super) fn serve<R: BufRead, W: Write>(
    input: &mut R,
    out: &mut W,
    client: &Client,
    endpoint: &str,
    token: impl Fn() -> Result<String, String>,
) -> Result<(), String> {
    let mut version: Option<String> = None;
    loop {
        let mut line = Vec::new();
        if input
            .take(MAX_BODY as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| "Cannot read MCP request.")?
            == 0
        {
            return Ok(());
        }
        if line.len() > MAX_BODY {
            return Err("MCP request is too large.".into());
        }
        let reply = match serde_json::from_slice::<Value>(&line) {
            Ok(v)
                if v.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
                    && v["method"].is_string() =>
            {
                let notification = v.get("id").is_none();
                let send = || -> Result<Option<Value>, String> {
                    let mut req = client
                        .post(endpoint)
                        .bearer_auth(token()?)
                        .header("Accept", "application/json, text/event-stream")
                        .json(&v);
                    if let Some(ver) = version.as_deref() {
                        req = req.header("MCP-Protocol-Version", ver);
                    }
                    let res = req.send().map_err(|_| "Oceanway media is unreachable.")?;
                    if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
                        return Err("Oceanway media authorization expired or was revoked. Reconnect from API Keys.".into());
                    }
                    if notification && res.status().as_u16() == 202 {
                        return Ok(None);
                    }
                    if res.status().as_u16() != 200 {
                        return Err("Oceanway media returned an unexpected status.".into());
                    }
                    let reply: Value = serde_json::from_slice(&read_capped(res, MAX_BODY)?)
                        .map_err(|_| "Invalid MCP response.")?;
                    if reply["jsonrpc"] != "2.0"
                        || reply.get("id") != v.get("id")
                        || reply.get("result").is_some() == reply.get("error").is_some()
                    {
                        return Err("Mismatched MCP response.".into());
                    }
                    Ok(Some(reply))
                };
                match send() {
                    Ok(Some(mut reply)) if !notification => {
                        if v["method"] == "initialize" {
                            version = reply
                                .pointer("/result/protocolVersion")
                                .and_then(Value::as_str)
                                .filter(|s| {
                                    s.len() == 10
                                        && s.bytes().all(|c| c.is_ascii_digit() || c == b'-')
                                })
                                .map(str::to_owned);
                        }
                        present_outputs(&v, &mut reply);
                        Some(reply)
                    }
                    Err(msg) if !notification => Some(rpc_error(&v["id"], -32000, &msg)),
                    _ => None,
                }
            }
            Ok(_) => Some(rpc_error(&Value::Null, -32600, "Invalid request.")),
            Err(_) => Some(rpc_error(&Value::Null, -32700, "Parse error.")),
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut *out, &reply).map_err(|_| "Cannot write MCP response.")?;
            out.write_all(b"\n")
                .and_then(|_| out.flush())
                .map_err(|_| "Cannot write MCP response.")?;
        }
    }
}
