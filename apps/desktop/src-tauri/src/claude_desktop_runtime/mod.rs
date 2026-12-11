//! Desktop's embedded CLI has its own pinned version and private cache.
pub(crate) mod core;
use core::{progress, Progress};
use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}};

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static STATUS: OnceLock<Mutex<Progress>> = OnceLock::new();
static CANCEL: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
fn state() -> &'static Mutex<Progress> {
    STATUS.get_or_init(|| Mutex::new(progress("idle", 0, 0, "连接时会自动准备 Claude Desktop 启动组件")))
}
fn report(p: Progress) { if let Ok(mut s) = state().lock() { *s = p; } }

fn plan() -> Result<core::Plan, String> {
    let desktop = crate::agent_desktops::find("claude-desktop")?.ok_or("请先安装 Claude Desktop，再继续配置")?;
    #[cfg(target_os = "windows")]
    let (asar, binary) = (desktop.parent().ok_or("Claude Desktop 路径无效")?.join("resources/app.asar"), desktop.clone());
    #[cfg(target_os = "macos")]
    let (asar, binary) = (desktop.join("Contents/Resources/app.asar"), desktop.join("Contents/MacOS/Claude"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (asar, binary) = (desktop.join("resources/app.asar"), desktop.clone());
    let platform = core::desktop_platform(&binary)?;
    let data = crate::claude_desktop_config::runtime_data_dir()?;
    core::plan_from_asar(&asar, &platform, &data)
}

pub async fn ensure() -> Result<(), String> {
    ensure_with_cancel(Arc::new(AtomicBool::new(false))).await
}

pub async fn ensure_with_cancel(cancel: Arc<AtomicBool>) -> Result<(), String> {
    let _guard = LOCK.lock().await;
    if let Ok(mut slot) = CANCEL.get_or_init(Default::default).lock() { *slot = Some(cancel.clone()); }
    report(progress("checking", 0, 0, "正在检查 Claude Desktop 启动组件…"));
    let result = async {
        let plan = tauri::async_runtime::spawn_blocking(plan).await.map_err(|e| e.to_string())??;
        core::ensure(plan, core::MIRROR, cancel.clone(), report).await.map(|_| ())
    }.await;
    if let Err(e) = &result { report(progress(if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" }, 0, 0, e)); }
    if let Ok(mut slot) = CANCEL.get_or_init(Default::default).lock() { *slot = None; }
    result
}

#[tauri::command]
pub async fn oceanway_prepare_claude_desktop() -> Result<(), String> { ensure().await }
#[tauri::command]
pub fn oceanway_claude_desktop_runtime_status() -> Result<Progress, String> {
    state().lock().map(|s| s.clone()).map_err(|_| "组件状态不可用".into())
}
#[tauri::command]
pub fn oceanway_cancel_claude_desktop_runtime() {
    if let Ok(slot) = CANCEL.get_or_init(Default::default).lock() {
        if let Some(cancel) = slot.as_ref() { cancel.store(true, Ordering::Relaxed); }
    }
}
