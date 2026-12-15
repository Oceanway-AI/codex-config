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
            include_str!("windows.ps1"),
            "\ntry { Invoke-CodexLanguageSession } catch { exit 1 }"
        );
        let mut guard = crate::agent_desktops::windows_powershell(script)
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
            .stderr(Stdio::null())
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
