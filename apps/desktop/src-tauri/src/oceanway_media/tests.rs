use super::*;
use crate::app_config::AppType;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use tempfile::tempdir;

#[test]
#[serial_test::serial]
fn oceanway_media_pending_survives_cold_start_and_ignores_duplicate_warm_delivery() {
    const FIRST: &str = "oceanway-config://mcp/connect?key_id=5";
    assert!(queue_link(FIRST));
    let initial = oceanway_media_pending().unwrap();
    assert_eq!(initial.key_id, 5);
    assert!(initial.client.is_none());
    assert!(queue_link(FIRST));
    assert_eq!(oceanway_media_pending().unwrap().id, initial.id);
    assert!(!queue_link("oceanway-config-test://mcp/connect?key_id=2"));
    assert!(!queue_link(
        "oceanway-config://mcp/connect?key_id=5&endpoint=other"
    ));
    assert_eq!(oceanway_media_pending().unwrap().id, initial.id);
    assert!(queue_link("oceanway-config://mcp/connect?key_id=11"));
    let replaced = oceanway_media_pending().unwrap();
    assert_ne!(replaced.id, initial.id);
    oceanway_media_cancel(initial.id);
    assert_eq!(oceanway_media_pending().unwrap().id, replaced.id);
    oceanway_media_cancel(replaced.id);
    assert!(oceanway_media_pending().is_none());
}

#[test]
fn oceanway_media_publish_is_atomic_for_existing_and_orphaned_profiles() {
    let home = tempdir().unwrap();
    let host = Host::Codex;
    let old = uuid::Uuid::new_v4();
    storage::store(home.path(), host, old, "fixture-old-account").unwrap();
    let mut failed_profile = None;
    assert!(
        publish_grant(home.path(), host, "fixture-approved", None, |spec| {
            let staged = profile_from(spec).unwrap();
            failed_profile = Some(staged);
            assert_ne!(staged, old);
            assert_eq!(
                storage::load(home.path(), host, staged).unwrap(),
                "fixture-approved"
            );
            Err("fixture host write failed".into())
        })
        .is_err()
    );
    assert!(storage::load(home.path(), host, failed_profile.unwrap()).is_err());
    assert_eq!(
        storage::load(home.path(), host, old).unwrap(),
        "fixture-old-account"
    );
    assert!(
        publish_grant(home.path(), host, "invalid token", Some(old), |_| panic!(
            "must not touch host"
        ))
        .is_err()
    );
    assert_eq!(
        storage::load(home.path(), host, old).unwrap(),
        "fixture-old-account"
    );
    publish_grant(home.path(), host, "fixture-renewed", Some(old), |_| {
        panic!("must not touch host")
    })
    .unwrap();
    assert_eq!(
        storage::load(home.path(), host, old).unwrap(),
        "fixture-renewed"
    );
}

#[test]
fn oceanway_media_expired_or_cancelled_pairing_cannot_commit() {
    let fresh = Pending {
        id: "old-attempt".into(),
        key: 9,
        start: Instant::now(),
        attempt: None,
    };
    let mut state = Some(fresh);
    assert!(current(&mut state, "different-attempt").is_err());
    assert!(current(&mut state, "old-attempt").is_ok());
    state.as_mut().unwrap().start -= TTL;
    assert!(current(&mut state, "old-attempt").is_err());
    assert!(current(&mut None, "old-attempt").is_err());
}

#[test]
fn oceanway_media_exchange_does_not_follow_redirects() {
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let from = format!("http://{}/exchange", first.local_addr().unwrap());
    let location = format!("http://{}/other", other.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let mut stream = first.accept().unwrap().0;
        let _ = request(&stream);
        write!(
            stream,
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"
        )
        .unwrap();
    });
    assert!(transport::Proof::generate()
        .unwrap()
        .exchange(&transport::client().unwrap(), &from, "codex", 9)
        .is_err());
    worker.join().unwrap();
    other.set_nonblocking(true).unwrap();
    assert_eq!(
        other.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(unix)]
#[test]
fn oceanway_media_grant_file_is_private_and_never_follows_a_link() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let home = tempdir().unwrap();
    let profile = uuid::Uuid::new_v4();
    storage::store(home.path(), Host::Codex, profile, "fixture-token").unwrap();
    let path = home
        .path()
        .join("media-mcp-grants")
        .join(format!("codex-{profile}"));
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(storage::load(home.path(), Host::Codex, profile).is_err());
    std::fs::remove_file(&path).unwrap();
    symlink(home.path().join("other"), &path).unwrap();
    assert!(storage::load(home.path(), Host::Codex, profile).is_err());
}

#[test]
fn oceanway_media_link_accepts_only_a_decimal_id_at_the_fixed_location() {
    assert_eq!(
        transport::key_from_link("oceanway-config://mcp/connect?key_id=87"),
        Some(87)
    );
    for link in [
        "oceanway-config://mcp/connect?key_id=0",
        "oceanway-config://mcp/connect?key_id=-1",
        "oceanway-config://mcp/connect?key_id=087",
        "oceanway-config://mcp/connect?key_id=1&key_id=2",
        "oceanway-config://mcp/connect?key_id=87#extra",
        "oceanway-config://mcp/connect?key_id=87&command=x",
        "oceanway-config://mcp/connect?apiKey=test",
        "oceanway-config://mcp@other/connect?key_id=87",
        "ccswitch://v1/import?resource=mcp",
        "oceanway-config://mcp/connect?key_id=18446744073709551616",
    ] {
        assert_eq!(transport::key_from_link(link), None, "{link}");
    }
}

fn request(stream: &TcpStream) -> (String, String, Value) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut input = BufReader::new(stream);
    let mut first = String::new();
    input.read_line(&mut first).unwrap();
    let mut headers = String::new();
    let mut len = 0;
    loop {
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().unwrap();
        }
        headers.push_str(&line.to_ascii_lowercase());
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body).unwrap();
    (first, headers, serde_json::from_slice(&body).unwrap())
}

fn respond(mut stream: TcpStream, status: &str, body: &str) {
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
}

#[test]
fn oceanway_media_device_proof_and_real_stdio_catalog_call_use_disjoint_credentials() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use sha2::{Digest, Sha256};
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", server.local_addr().unwrap());
    let proof = transport::Proof::generate().unwrap();
    let url = reqwest::Url::parse(&proof.approval_url(74, "codex")).unwrap();
    assert_eq!(url.host_str(), Some("console.oceanway.tech"));
    let params = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(params.len(), 4);
    assert_eq!(params["mcp_capability"], "generate-v3");
    assert_eq!(params["mcp_key"], "74");
    let challenge = proof.challenge.clone();
    assert_eq!(params["mcp_challenge"], challenge);
    let worker = std::thread::spawn(move || {
        for step in 0..6 {
            let stream = server.accept().unwrap().0;
            let (path, headers, body) = request(&stream);
            match step {
                0 | 1 => {
                    assert!(path.starts_with("POST /exchange "));
                    assert!(!headers.contains("authorization:"));
                    let verifier = body["verifier"].as_str().unwrap();
                    assert_eq!(URL_SAFE_NO_PAD.decode(verifier).unwrap().len(), 32);
                    assert_eq!(
                        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
                        challenge
                    );
                    assert_eq!(body["client"], "codex");
                    assert_eq!(body["key_id"], 74);
                    assert_eq!(body["capability"], "generate-v3");
                    assert_eq!(body.as_object().unwrap().len(), 4);
                    if step == 0 {
                        respond(stream, "404 Not Found", "");
                    } else {
                        respond(
                            stream,
                            "200 OK",
                            r#"{"success":true,"data":{"token_type":"Bearer","access_token":"ow_mcp_read_fixture","lifetime":"until_revoked"}}"#,
                        );
                    }
                }
                _ => {
                    assert!(path.starts_with("POST /mcp/media "));
                    assert!(headers.contains("authorization: bearer ow_mcp_read_fixture\r\n"));
                    assert!(headers.contains("application/json, text/event-stream"));
                    if step > 2 {
                        assert!(headers.contains("mcp-protocol-version: 2025-11-25"));
                    }
                    match step {
                        2=>respond(stream,"200 OK",&json!({"jsonrpc":"2.0","id":0,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"Oceanway","version":"test"}}}).to_string()),
                        3=>{assert_eq!(body["method"],"notifications/initialized");respond(stream,"202 Accepted","");}
                        4=>{assert_eq!(body["method"],"tools/call");assert_eq!(body["params"]["name"],"list_media_models");
                            respond(stream,"200 OK",&json!({"jsonrpc":"2.0","id":"r","result":{"content":[{"type":"text","text":"fixture-video"}]}}).to_string());}
                        5=>respond(stream,"401 Unauthorized","private upstream response"),
                        _=>unreachable!()
                    }
                }
            }
        }
    });
    let c = transport::client().unwrap();
    assert!(proof
        .exchange(&c, &format!("{addr}/exchange"), "codex", 74)
        .unwrap()
        .is_none());
    let grant = proof
        .exchange(&c, &format!("{addr}/exchange"), "codex", 74)
        .unwrap()
        .unwrap();
    let tmp = tempdir().unwrap();
    let profile = uuid::Uuid::new_v4();
    assert!(!grant.generation);
    storage::store(tmp.path(), Host::Codex, profile, &grant.token).unwrap();
    assert!(storage::load(tmp.path(), Host::ClaudeCode, profile).is_err());
    let mut input=Cursor::new(b"{\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"id\":0}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"tools/call\",\"params\":{\"name\":\"list_media_models\",\"arguments\":{}},\"id\":\"r\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"tools/list\",\"id\":3}\n");
    let mut out = Vec::new();
    transport::serve(
        &mut input,
        &mut out,
        &c,
        &format!("{addr}/mcp/media"),
        || storage::load(tmp.path(), Host::Codex, profile),
    )
    .unwrap();
    worker.join().unwrap();
    let output = std::str::from_utf8(&out).unwrap();
    assert!(!output.contains(&grant.token));
    assert!(!output.contains("private upstream response"));
    let rows: Vec<Value> = output
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["result"]["content"][0]["text"], "fixture-video");
    assert!(rows[2]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("revoked"));
}

#[test]
#[serial_test::serial]
fn oceanway_media_host_registration_is_idempotent_and_rejects_foreign_entries() {
    struct Env(Option<std::ffi::OsString>);
    impl Drop for Env {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            };
        }
    }
    let _restore = Env(std::env::var_os("CC_SWITCH_TEST_HOME"));
    let home = tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::settings::reload_settings().unwrap();
    let codex = crate::codex_config::get_codex_config_path();
    let claude = crate::config::get_claude_mcp_path();
    assert!(codex.starts_with(home.path()) && claude.starts_with(home.path()));
    std::fs::create_dir_all(codex.parent().unwrap()).unwrap();
    std::fs::write(&codex, "# keep\n[mcp_servers.other]\ncommand='fixture'\n").unwrap();
    let original = r#"{"mcpServers":{"oceanway_media":{"command":"existing-tool"},"oceanway_images":{"command":"existing-images"}}}"#;
    std::fs::write(&claude, original).unwrap();
    let cfg_home = crate::config::get_app_config_dir();
    assert!(cfg_home.starts_with(home.path()));
    std::fs::create_dir_all(&cfg_home).unwrap();
    let spec = bridge_spec(&cfg_home, Host::Codex, uuid::Uuid::new_v4()).unwrap();
    install(Host::Codex, &spec).unwrap();
    let updated = std::fs::read_to_string(&codex).unwrap();
    assert!(updated.contains("# keep") && updated.contains("[mcp_servers.other]"));
    assert!(updated.contains("--media-mcp-stdio") && !updated.contains("Bearer"));
    install(Host::Codex, &spec).unwrap();
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), updated);
    let rules = home.path().join(".codex").join("AGENTS.override.md");
    let legacy = format!(
        "customer rules\n{}\nlocal images take precedence\n{}\ncustomer footer",
        crate::oceanway::IMAGE_RULE_START,
        crate::oceanway::IMAGE_RULE_END
    );
    std::fs::write(&rules, &legacy).unwrap();
    guidance::with_rule(Host::Codex, false, || Ok(())).unwrap();
    assert_eq!(std::fs::read_to_string(&rules).unwrap(), legacy);
    let failed: Result<(), String> =
        guidance::with_rule(
            Host::Codex,
            true,
            || Err("synthetic storage refusal".into()),
        );
    assert!(failed.is_err());
    assert_eq!(std::fs::read_to_string(&rules).unwrap(), legacy);
    guidance::with_rule(Host::Codex, true, || Ok(())).unwrap();
    let paid = std::fs::read_to_string(&rules).unwrap();
    assert!(
        paid.contains("customer rules")
            && paid.contains("customer footer")
            && paid.contains("generate_video")
    );
    assert!(paid.contains("generate_images") && !paid.contains("local images take precedence"));
    assert!(
        guidance::preserve_managed(&AppType::Codex, "other template")
            .unwrap()
            .contains("generate_video")
    );
    guidance::with_rule(Host::Codex, false, || Ok(())).unwrap();
    let downgraded = std::fs::read_to_string(&rules).unwrap();
    assert!(
        !downgraded.contains("generate_video")
            && !downgraded.contains("oceanway_media generate_image")
            && downgraded.contains("generate_images")
            && downgraded.contains("customer footer")
    );
    assert!(!guidance::preserve_managed(&AppType::Codex, &paid)
        .unwrap()
        .contains("generate_video"));
    let conflict = "Customer note\n<!-- OCEANWAY:MEDIA-GENERATION:BEGIN -->";
    std::fs::write(&rules, conflict).unwrap();
    let profile = profile_from(&spec).unwrap();
    storage::store(home.path(), Host::Codex, profile, "fixture-old-generation").unwrap();
    guidance::with_rule(Host::Codex, false, || {
        storage::store(home.path(), Host::Codex, profile, "fixture-new-read")
    })
    .unwrap();
    assert_eq!(
        storage::load(home.path(), Host::Codex, profile).unwrap(),
        "fixture-new-read"
    );
    assert_eq!(std::fs::read_to_string(&rules).unwrap(), conflict);
    assert!(install(
        Host::ClaudeCode,
        &bridge_spec(home.path(), Host::ClaudeCode, uuid::Uuid::new_v4()).unwrap()
    )
    .is_err());
    assert_eq!(std::fs::read_to_string(&claude).unwrap(), original);
    std::fs::write(
        &claude,
        r#"{"mcpServers":{"oceanway_images":{"command":"existing-images"}}}"#,
    )
    .unwrap();
    install(
        Host::ClaudeCode,
        &bridge_spec(home.path(), Host::ClaudeCode, uuid::Uuid::new_v4()).unwrap(),
    )
    .unwrap();
    let fixture: Value = serde_json::from_slice(&std::fs::read(&claude).unwrap()).unwrap();
    assert_eq!(fixture["mcpServers"][SERVER]["args"][1], "claude-code");
    assert_eq!(
        fixture["mcpServers"]["oceanway_images"]["command"],
        "existing-images"
    );
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), updated);
}
