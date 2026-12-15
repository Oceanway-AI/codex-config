#[cfg(any(target_os = "macos", target_os = "windows"))]
mod bridge;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
mod preference;

use preference::Preference;

#[derive(serde::Serialize)]
pub struct LanguageResult {
    pub ok: bool,
    pub managed: bool,
    pub message: String,
}

pub fn managed() -> bool {
    Preference::current().managed()
}

pub fn apply(restore: bool) -> LanguageResult {
    let pref = Preference::current();
    let outcome = run(&pref, restore);
    LanguageResult {
        ok: outcome.is_ok(),
        managed: pref.managed(),
        message: outcome.unwrap_or_else(|reason| reason),
    }
}

fn run(pref: &Preference, restore: bool) -> Result<String, String> {
    if crate::oceanway_desktop::running()? {
        return Err("Codex 仍在运行，请先保存工作并退出后重试。".into());
    }
    if restore {
        return Ok(pref.update(true)?.into());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Err("此系统暂不支持 Codex 中文界面修复。".into());
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if !crate::codex_desktop_detection::is_installed()
            && crate::oceanway_desktop::previous_host().is_none()
        {
            return Err("请先安装 Codex 桌面版。".into());
        }
        let default = crate::config::get_home_dir().join(".codex");
        let target = std::env::var_os("CODEX_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or(default);
        if pref.config != target.join("config.toml") {
            return Err("Codex 桌面版与配置器的数据目录不一致，请检查配置目录后重试。".into());
        }
        let saved = pref.update(false)?;
        bridge::repair()
            .map_err(|reason| format!("{saved}{reason}尚未验证中文界面，可稍后单独修复。"))?;
        Ok("已验证 Codex 简体中文界面。语言设置无需配置器常驻。".into())
    }
}
