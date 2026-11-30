//! Local installation state. This does not authenticate against a remote endpoint.
use super::{bridge_spec, guidance, profile_from, read_host, storage, transport, Host, SERVER};
use serde::Serialize;
use std::path::Path;
use tauri_plugin_opener::OpenerExt;

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Status {
    NotConfigured,
    ManagedReadOnly,
    ManagedGeneration,
    ManagedMissingCredential,
    Conflict,
    Unavailable,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Connection {
    status: Status,
    grant_stored: bool,
}
impl Connection {
    fn new(status: Status, grant_stored: bool) -> Self {
        Self {
            status,
            grant_stored,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    codex: Connection,
    claude_code: Connection,
}

fn inspect(home: &Path, host: Host) -> Connection {
    use Status::*;
    let spec = match read_host(host) {
        Ok(Some(v)) => v,
        Ok(None) => return Connection::new(NotConfigured, false),
        Err(_) => return Connection::new(Unavailable, false),
    };
    let Some(profile) = profile_from(&spec) else {
        return Connection::new(Conflict, false);
    };
    match bridge_spec(home, host, profile) {
        Ok(desired) if desired == spec => {}
        Ok(_) => return Connection::new(Conflict, false),
        Err(_) => return Connection::new(Unavailable, false),
    }
    match storage::stored(home, host, profile) {
        Ok(true) => {}
        Ok(false) => return Connection::new(ManagedMissingCredential, false),
        Err(_) => return Connection::new(Unavailable, false),
    }
    Connection::new(
        match guidance::host_rule_installed(host) {
            Ok(true) => ManagedGeneration,
            Ok(false) => ManagedReadOnly,
            Err(_) => Unavailable,
        },
        true,
    )
}

fn connections(home: &Path, state: &crate::AppState) -> Connections {
    // An entry owned by the existing general MCP manager is not ours to adopt.
    let reserved = match state.db.has_mcp_server(SERVER) {
        Ok(true) => Some(Status::Conflict),
        Err(_) => Some(Status::Unavailable),
        Ok(false) => None,
    };
    let status = |h| {
        reserved
            .map(|s| Connection::new(s, false))
            .unwrap_or_else(|| inspect(home, h))
    };
    Connections {
        codex: status(Host::Codex),
        claude_code: status(Host::ClaudeCode),
    }
}

#[tauri::command]
pub fn oceanway_media_connections(state: tauri::State<'_, crate::AppState>) -> Connections {
    connections(&crate::config::get_app_config_dir(), &state)
}

#[tauri::command]
pub fn oceanway_media_open_keys(app: tauri::AppHandle) -> Result<(), String> {
    app.opener()
        .open_url(transport::AUTH_PAGE, None::<String>)
        .map_err(|_| "Could not open the official Oceanway API Keys page.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};
    #[test]
    #[serial_test::serial]
    fn oceanway_local_status_has_no_writes_disclosures_or_network() {
        struct Previous(Option<std::ffi::OsString>);
        impl Drop for Previous {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                };
            }
        }
        let _prev = Previous(std::env::var_os("CC_SWITCH_TEST_HOME"));
        let temp = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
        crate::settings::reload_settings().unwrap();
        let state = crate::AppState::new(std::sync::Arc::new(crate::Database::memory().unwrap()));
        let home = crate::config::get_app_config_dir();
        assert!(home.starts_with(temp.path()));
        let absent = home.join("media-mcp-grants");
        let read = || to_value(connections(&home, &state)).unwrap();
        let disconnected = json!({"status":"notConfigured","grantStored":false});
        assert_eq!(
            read(),
            json!({"codex":disconnected,"claudeCode":disconnected})
        );
        assert!(!absent.exists());
        std::fs::create_dir_all(&home).unwrap();
        let codex = crate::codex_config::get_codex_config_path();
        std::fs::create_dir_all(codex.parent().unwrap()).unwrap();
        let claude = crate::config::get_claude_mcp_path();
        assert!(claude.starts_with(temp.path()));
        std::fs::write(&claude,r#"{"mcpServers":{"oceanway_media":{"command":"independent","env":{"TOKEN":"private-foreign-secret"}}}}"#).unwrap();
        let p = uuid::Uuid::new_v4();
        let spec = bridge_spec(&home, Host::Codex, p).unwrap();
        super::super::install(Host::Codex, &spec).unwrap();
        let before = std::fs::read(&codex).unwrap();
        assert_eq!(
            read(),
            json!({"codex":{"status":"managedMissingCredential","grantStored":false},"claudeCode":{"status":"conflict","grantStored":false}})
        );
        assert!(!absent.exists());
        storage::store(&home, Host::Codex, p, "fixture-local-only").unwrap();
        assert_eq!(
            read()["codex"],
            json!({"status":"managedReadOnly","grantStored":true})
        );
        guidance::with_rule(Host::Codex, true, || Ok(())).unwrap();
        let report = read();
        assert_eq!(
            report["codex"],
            json!({"status":"managedGeneration","grantStored":true})
        );
        for private in [
            "fixture-local-only",
            "private-foreign-secret",
            &p.to_string(),
            temp.path().to_str().unwrap(),
        ] {
            assert!(!report.to_string().contains(private));
        }
        assert_eq!(std::fs::read(&codex).unwrap(), before);
        std::fs::write(&claude, "invalid").unwrap();
        assert_eq!(
            read()["claudeCode"],
            json!({"status":"unavailable","grantStored":false})
        );
        let malformed = [
            (Host::Codex, &codex, "mcp_servers = 'preserve me'\n"),
            (
                Host::ClaudeCode,
                &claude,
                r#"{"mcpServers":["preserve me"]}"#,
            ),
        ];
        for (h, path, text) in malformed {
            std::fs::write(path, text).unwrap();
            assert_eq!(inspect(&home, h).status, Status::Unavailable);
            assert!(super::super::preflight(&state, h, &home).is_err());
            assert!(super::super::install(h, &bridge_spec(&home, h, p).unwrap()).is_err());
            assert_eq!(std::fs::read_to_string(path).unwrap(), text);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = temp.path().join("foreign.toml");
            std::fs::write(&target, "# protected foreign fixture\n").unwrap();
            std::fs::remove_file(&codex).unwrap();
            symlink(&target, &codex).unwrap();
            assert_eq!(inspect(&home, Host::Codex).status, Status::Unavailable);
            assert!(super::super::install(Host::Codex, &spec).is_err());
            assert!(std::fs::symlink_metadata(&codex).unwrap().is_symlink());
            assert_eq!(
                std::fs::read_to_string(target).unwrap(),
                "# protected foreign fixture\n"
            );
        }
        let managed = crate::app_config::McpServer {
            id: SERVER.into(),
            name: "other".into(),
            server: json!({"command":"other"}),
            apps: Default::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: vec![],
        };
        state.db.save_mcp_server(&managed).unwrap();
        assert_eq!(
            read()["codex"],
            json!({"status":"conflict","grantStored":false})
        );
    }
}
