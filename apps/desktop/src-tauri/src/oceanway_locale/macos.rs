use std::{
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Session(Child);

fn codex() -> Option<Command> {
    let bundle = crate::oceanway_desktop::previous_host()
        .or_else(crate::codex_desktop_detection::macos_installed_bundle)?;
    let plist = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok()?;
    let app = plist.as_dictionary()?;
    if app.get("CFBundleIdentifier")?.as_string()? != "com.openai.codex" {
        return None;
    }
    let name = app.get("CFBundleExecutable")?.as_string()?;
    if std::path::Path::new(name).file_name()? != name {
        return None;
    }
    Some(Command::new(bundle.join("Contents/MacOS").join(name)))
}

impl Session {
    pub fn start(port: u16) -> Result<Self, &'static str> {
        let mut cmd = codex().ok_or("未找到兼容的 Codex 桌面版。")?;
        cmd.env_remove("CODEX_ELECTRON_USER_DATA_PATH")
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .env("CODEX_HOME", crate::codex_config::get_codex_config_dir());
        Self::spawn(cmd, port)
    }

    fn spawn(mut cmd: Command, port: u16) -> Result<Self, &'static str> {
        cmd.arg("--remote-debugging-address=127.0.0.1")
            .arg(format!("--remote-debugging-port={port}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Self)
            .map_err(|_| "无法临时启动 Codex。")
    }

    pub fn owns(&mut self, port: u16) -> bool {
        let Ok(owner) = crate::agent_desktops::bounded_output(
            Command::new("/usr/sbin/lsof").args([
                "-nP",
                "-a",
                "-p",
                &self.0.id().to_string(),
                &format!("-iTCP:{port}"),
                "-sTCP:LISTEN",
                "-Fn",
            ]),
            4,
        ) else {
            return false;
        };
        owner.status.success()
            && String::from_utf8_lossy(&owner.stdout)
                .lines()
                .any(|line| line == format!("n127.0.0.1:{port}"))
            && matches!(self.0.try_wait(), Ok(None))
    }

    fn exited(&mut self, seconds: u64) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    // No process discovery or global close in teardown. Only our unreaped child.
    pub fn finish(&mut self) -> bool {
        if self.exited(3) {
            return true;
        }
        if !matches!(self.0.try_wait(), Ok(None)) {
            return false;
        }
        unsafe {
            libc::kill(self.0.id() as i32, libc::SIGTERM);
        }
        self.exited(3) || (self.0.kill().is_ok() && self.exited(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oceanway_locale::bridge;
    use std::fs;

    #[test]
    #[ignore = "launches the installed macOS Codex with an isolated fake API profile"]
    fn isolated_offline_cold_start() {
        let sandbox = tempfile::tempdir().unwrap();
        let root = sandbox.path();
        let home = root.join(".codex");
        let profile = root.join("profile");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&profile).unwrap();
        // Simulate a returning user. A brand-new offline account can stay on
        // a blank onboarding route without rendering the main chat controls.
        let profile_state = serde_json::json!({
            "electron-persisted-atom-state": {
                "electron:onboarding-projectless-completed": true,
                "last_completed_onboarding": std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()
            }
        });
        fs::write(
            home.join(".codex-global-state.json"),
            profile_state.to_string(),
        )
        .unwrap();
        fs::write(
            home.join("auth.json"),
            r#"{"auth_mode":"apikey","OPENAI_API_KEY":"offline-fixture"}"#,
        )
        .unwrap();
        fs::write(
            home.join("config.toml"),
            r#"model_provider = "local"
model = "gpt-5"
[model_providers.local]
name = "Local fixture"
base_url = "http://127.0.0.1:1/v1"
wire_api = "responses"
requires_openai_auth = false
experimental_bearer_token = "fixture"
"#,
        )
        .unwrap();
        let preference =
            crate::oceanway_locale::preference::Preference::new(home.join("config.toml"), root);
        preference.update(false).unwrap();
        for repair in [true, false] {
            let mut cmd = codex().expect("installed Codex");
            cmd.env_clear()
                .current_dir(root)
                .env("HOME", root)
                .env("TMPDIR", root)
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("LANG", "en_US.UTF-8")
                .env("CODEX_HOME", &home)
                .env("CODEX_ELECTRON_USER_DATA_PATH", &profile)
                .env("HTTP_PROXY", "http://127.0.0.1:1")
                .env("HTTPS_PROXY", "http://127.0.0.1:1")
                .env("NO_PROXY", "localhost,127.0.0.1")
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg("--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost")
                .arg("--proxy-server=http://127.0.0.1:1")
                .arg("--disable-background-networking")
                .args([
                    "-SUEnableAutomaticChecks",
                    "NO",
                    "-SUAutomaticallyUpdate",
                    "NO",
                ]);
            let port = bridge::port().unwrap();
            let mut session = Session::spawn(cmd, port).unwrap();
            let status = bridge::inspect(&mut session, port, repair);
            assert!(session.finish());
            assert!(profile.join("Default/Local Storage").is_dir());
            assert_eq!(status, Ok(()), "repair={repair}");
            assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
        }
        preference.update(true).unwrap();
        assert!(!fs::read_to_string(&preference.config)
            .unwrap()
            .contains("localeOverride"));
    }
}
