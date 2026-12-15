use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Child, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Session(Child);

impl Session {
    pub fn start(port: u16) -> Result<Self, &'static str> {
        let script = concat!(
            include_str!("../oceanway_codex_windows.ps1"),
            "\n",
            include_str!("windows.ps1")
        );
        #[cfg(not(test))]
        let script = format!("{script}\ntry {{ Invoke-CodexLanguageSession }} catch {{ exit 1 }}");
        #[cfg(test)]
        let script = format!("{script}\nInvoke-CodexLanguageSession -OfflineTest");
        let mut guard = crate::agent_desktops::windows_powershell(&script)
            .env("OW_CODEX_LANGUAGE_PORT", port.to_string())
            .env(
                "OW_PREVIOUS_HOST",
                crate::oceanway_desktop::previous_host().unwrap_or_default(),
            )
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .env_remove("CODEX_ELECTRON_USER_DATA_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if cfg!(test) {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .creation_flags(0x08000000)
            .spawn()
            .map(Self)
            .map_err(|_| "无法启动 Codex 语言检查。")?;
        let stdout = guard.0.stdout.take().ok_or("无法读取临时启动结果。")?;
        let (send, recv) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = send.send(line);
        });
        if !recv
            .recv_timeout(Duration::from_secs(45))
            .is_ok_and(|s| s.trim() == "ready")
        {
            return Err("无法确认临时 Codex 实例，请退出 Codex 后重试。");
        }
        Ok(guard)
    }

    pub fn owns(&mut self, _: u16) -> bool {
        // Windows only signals ready after confirming the loopback socket owner.
        matches!(self.0.try_wait(), Ok(None))
    }

    pub fn finish(&mut self) -> bool {
        self.0.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.0.try_wait() {
                return status.success();
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::Session;
    use crate::oceanway_locale::{self, bridge, preference::Preference};
    use std::{env, fs, net::TcpStream, thread, time::Duration};

    #[test]
    #[ignore = "requires a disposable GitHub-hosted Windows desktop with registered Codex"]
    fn installed_windows_chinese_cold_start() {
        // AppX activation uses the OS profile, even if the caller overrides HOME.
        // Never seed credentials or close a user's desktop on a developer machine.
        assert_eq!(
            env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        assert_eq!(env::var("OW_DISPOSABLE_CODEX_TEST").as_deref(), Ok("1"));
        let home = dirs::home_dir().unwrap().join(".codex");
        let pref = Preference::current();
        assert_eq!(pref.config, home.join("config.toml"));
        assert!(!pref.managed());
        assert!(!crate::oceanway_desktop::running().unwrap());
        fs::create_dir_all(&home).unwrap();
        let auth = home.join("auth.json");
        assert!(
            !auth.exists() && !pref.config.exists(),
            "Expected a clean runner"
        );
        let fixture = r#"{"auth_mode":"apikey","OPENAI_API_KEY":"offline-fixture"}"#;
        fs::write(&auth, fixture).unwrap();
        let config = r#"model_provider = "local"
model = "gpt-5"
[model_providers.local]
name = "Local fixture"
base_url = "http://127.0.0.1:1/v1"
wire_api = "responses"
requires_openai_auth = false
experimental_bearer_token = "fixture"
[desktop]
localeOverride = "en-US"
"#;
        fs::write(&pref.config, config).unwrap();
        let state = serde_json::json!({
            "electron-persisted-atom-state": {
                "electron:onboarding-projectless-completed": true,
                "last_completed_onboarding": std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()
            }
        });
        fs::write(home.join(".codex-global-state.json"), state.to_string()).unwrap();

        let wait_closed = || {
            for _ in 0..10 {
                if !crate::oceanway_desktop::running().unwrap() {
                    return;
                }
                thread::sleep(Duration::from_millis(500));
            }
            panic!("Codex processes remained after the temporary window closed");
        };
        let result = oceanway_locale::apply(false);
        assert!(result.ok && result.managed, "{}", result.message);
        assert!(fs::read_to_string(&pref.config).unwrap().contains("zh-CN"));
        wait_closed();
        println!("PASS repair: registered desktop, Chinese locale, active i18n and translated control; host exited");

        // A new process may only inspect the loaded UI. It cannot seed or reload it.
        let port = bridge::port().unwrap();
        let mut session = Session::start(port).unwrap();
        let status = bridge::inspect(&mut session, port, false);
        assert!(session.finish());
        assert_eq!(status, Ok(()));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        wait_closed();
        println!(
            "PASS read-only cold start: translated control still present; host and port closed"
        );

        let restored = oceanway_locale::apply(true);
        assert!(restored.ok && !restored.managed, "{}", restored.message);
        let after = fs::read_to_string(&pref.config)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(after["desktop"]["localeOverride"].as_str(), Some("en-US"));
        assert_eq!(
            after["model_providers"]["local"]["base_url"].as_str(),
            Some("http://127.0.0.1:1/v1")
        );
        assert_eq!(fs::read_to_string(&auth).unwrap(), fixture);
        println!("PASS restore: original language, provider and credential fixture intact");
    }
}
