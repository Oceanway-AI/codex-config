//! Prepare the official Desktop-pinned Code runtime without modifying Desktop.
//! This module is shared by the native app and the isolated acceptance harness.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs::{self, File}, io::{BufWriter, Read, Seek, SeekFrom, Write}, path::{Component, Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};

pub const MIRROR: &str = "https://api.ocean-way.top/downloads/agents/claude-runtime/";
const MAX_PAYLOAD: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: String,
    pub downloaded: u64,
    pub total: u64,
    pub message: String,
}
pub fn progress(stage: &str, downloaded: u64, total: u64, message: &str) -> Progress {
    Progress { stage: stage.into(), downloaded, total, message: message.into() }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub version: String,
    pub platform: String,
    pub checksum: String,
    pub size: u64,
    pub bundle: bool,
    pub user_data: PathBuf,
}
impl Plan {
    pub fn directory(&self) -> PathBuf {
        self.user_data.join("claude-code").join(&self.version).join(&self.checksum[..12])
    }
    pub fn binary_relative(&self) -> &str {
        if self.bundle { "claude.app/Contents/MacOS/claude" }
        else if self.platform.starts_with("win32-") { "claude.exe" } else { "claude" }
    }
    pub fn filename(&self) -> &str {
        if self.bundle { "claude.app.tar.zst" }
        else if self.platform.starts_with("win32-") { "claude.exe.zst" } else { "claude.zst" }
    }
    pub fn url(&self, base: &str) -> String {
        format!("{}{}/{}/{}", base, self.version, self.platform, self.filename())
    }
}

fn sha_valid(s: &str) -> bool { s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()) }
pub fn desktop_platform(binary: &Path) -> Result<String, String> {
    let mut f = File::open(binary).map_err(|e| e.to_string())?;
    let mut head = [0u8; 64]; f.read_exact(&mut head).map_err(|e| e.to_string())?;
    if &head[..2] == b"MZ" {
        let offset = u32::from_le_bytes(head[60..64].try_into().unwrap());
        let mut pe = [0; 6]; f.seek(SeekFrom::Start(offset as u64)).map_err(|e| e.to_string())?;
        f.read_exact(&mut pe).map_err(|e| e.to_string())?;
        if &pe[..4] == b"PE\0\0" {
            return match u16::from_le_bytes(pe[4..6].try_into().unwrap()) {
                0x8664 => Ok("win32-x64".into()), 0xaa64 => Ok("win32-arm64".into()), _ => Err("Desktop 的 Windows 架构不受支持".into()),
            };
        }
    }
    let magic = u32::from_be_bytes(head[..4].try_into().unwrap());
    if magic == 0xcffaedfe {
        return match u32::from_le_bytes(head[4..8].try_into().unwrap()) {
            0x01000007 => Ok("darwin-x64".into()), 0x0100000c => Ok("darwin-arm64".into()), _ => Err("Desktop 的 Mac 架构不受支持".into()),
        };
    }
    if magic == 0xcafebabe || magic == 0xcafebabf {
        #[cfg(target_os = "macos")]
        {
            let arm = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.optional.arm64"]).output()
                .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "1").unwrap_or(false);
            return Ok(if arm { "darwin-arm64" } else { "darwin-x64" }.into());
        }
    }
    Err("无法识别 Claude Desktop 架构，请重新检测安装".into())
}
pub fn plan_from_manifest(pin: &Value, platform: &str, user_data: &Path) -> Result<Plan, String> {
    let version = pin["version"].as_str().ok_or("Claude Desktop 组件版本缺失")?;
    if !regex::Regex::new(r"^\d{1,6}\.\d{1,6}\.\d{1,6}$").unwrap().is_match(version)
        || pin["manifest"]["version"].as_str() != Some(version)
        || pin["baseUrl"] != "https://downloads.claude.ai/claude-code-releases"
        || !["win32-x64", "win32-arm64", "darwin-x64", "darwin-arm64"].contains(&platform) {
        return Err("Claude Desktop 组件清单无效，请更新 Desktop 后重试".into());
    }
    let entry = &pin["manifest"]["platforms"][platform];
    let bundle = platform.starts_with("darwin-") && entry["bundle"].is_object();
    let asset = if bundle { &entry["bundle"] } else { entry };
    let checksum = asset["checksum"].as_str().filter(|s| sha_valid(s)).ok_or("组件清单缺少有效校验值")?.to_ascii_lowercase();
    let size = asset["size"].as_u64().filter(|s| *s > 0 && *s <= MAX_PAYLOAD).ok_or("组件清单大小无效")?;
    if !user_data.is_absolute() { return Err("Claude Desktop 数据目录无效".into()); }
    Ok(Plan { version: version.into(), platform: platform.into(), checksum, size, bundle, user_data: user_data.into() })
}

// Read ASAR metadata and JS as data. Never load/evaluate vendor code.
pub fn plan_from_asar(path: &Path, platform: &str, user_data: &Path) -> Result<Plan, String> {
    let mut file = File::open(path).map_err(|e| format!("无法读取 Claude Desktop：{e}"))?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let mut lead = [0u8; 16]; file.read_exact(&mut lead).map_err(|e| e.to_string())?;
    let offset = 8 + u32::from_le_bytes(lead[4..8].try_into().unwrap()) as u64;
    let header_len = u32::from_le_bytes(lead[12..16].try_into().unwrap()) as usize;
    if header_len > 16 * 1024 * 1024 || offset < 16 + header_len as u64 || offset > length { return Err("Claude Desktop ASAR 头部无效".into()); }
    let mut header = vec![0; header_len]; file.read_exact(&mut header).map_err(|e| e.to_string())?;
    let header: Value = serde_json::from_slice(&header).map_err(|e| e.to_string())?;
    fn entries(value: &Value, name: &str, out: &mut Vec<(String, Value)>) {
        if let Some(files) = value["files"].as_object() {
            for (key, child) in files { entries(child, &format!("{name}/{key}"), out); }
        } else if name.starts_with("/.vite/build/") && name.ends_with(".js") && value["unpacked"] != true {
            out.push((name.into(), value.clone()));
        }
    }
    let mut files = Vec::new(); entries(&header, "", &mut files);
    let re = regex::Regex::new(r"JSON\.parse\('([^']*)'\)").unwrap();
    for (_, entry) in files {
        let start = entry["offset"].as_str().and_then(|v| v.parse::<u64>().ok()).and_then(|v| v.checked_add(offset)).ok_or("组件元数据无效")?;
        let size = entry["size"].as_u64().filter(|s| *s <= 32 * 1024 * 1024).ok_or("组件元数据大小无效")?;
        if start.checked_add(size).is_none_or(|end| end > length) { return Err("Claude Desktop 文件不完整".into()); }
        file.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        let mut bytes = vec![0; size as usize]; file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&bytes);
        if !text.contains("https://downloads.claude.ai/claude-code-releases") { continue; }
        // Both supported Desktop generations use version/checksum-prefix storage.
        if !text.contains("installDirFor(") || !text.contains(".slice(0,12).toLowerCase()") {
            return Err("此 Claude Desktop 的组件格式需要适配，请更新 Oceanway Config 后重试".into());
        }
        for capture in re.captures_iter(&text) {
            if capture[1].len() > 65536 { continue; }
            if let Ok(pin) = serde_json::from_str::<Value>(&capture[1]) {
                if pin["baseUrl"] == "https://downloads.claude.ai/claude-code-releases" {
                    return plan_from_manifest(&pin, platform, user_data);
                }
            }
        }
    }
    Err("未找到 Claude Desktop 所需组件清单，请更新 Desktop 后重试".into())
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) { Err("组件下载已取消，重新配置即可继续".into()) } else { Ok(()) }
}
async fn cancellable<T>(cancel: &AtomicBool, operation: impl std::future::Future<Output = T>) -> Result<T, String> {
    tokio::select! {
        result = operation => Ok(result),
        _ = async {
            while !cancel.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(100)).await; }
        } => Err("组件下载已取消，重新配置即可继续".into()),
    }
}
fn hash_file(path: &Path) -> Result<(String, u64), String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new(); let mut count = 0; let mut buffer = [0u8; 65536];
    loop { let n = f.read(&mut buffer).map_err(|e| e.to_string())?; if n == 0 { break; } count += n as u64; hash.update(&buffer[..n]); }
    Ok((format!("{:x}", hash.finalize()), count))
}
fn binary_valid(path: &Path, platform: &str) -> bool {
    let mut f = match File::open(path) { Ok(f) => f, Err(_) => return false };
    let mut head = [0u8; 64]; if f.read_exact(&mut head).is_err() { return false; }
    if platform.starts_with("win32-") {
        if &head[..2] != b"MZ" { return false; }
        let offset = u32::from_le_bytes(head[60..64].try_into().unwrap());
        let mut pe = [0; 6]; if f.seek(SeekFrom::Start(offset as u64)).is_err() || f.read_exact(&mut pe).is_err() { return false; }
        let machine = u16::from_le_bytes(pe[4..6].try_into().unwrap());
        &pe[..4] == b"PE\0\0" && machine == if platform == "win32-arm64" { 0xaa64 } else { 0x8664 }
    } else {
        let magic = u32::from_be_bytes(head[..4].try_into().unwrap());
        let cpu = u32::from_le_bytes(head[4..8].try_into().unwrap());
        magic == 0xcafebabe || magic == 0xcafebabf || (magic == 0xcffaedfe && cpu == if platform == "darwin-arm64" { 0x0100000c } else { 0x01000007 })
    }
}
pub fn ready(plan: &Plan) -> bool {
    let dir = plan.directory(); let bin = dir.join(plan.binary_relative());
    if fs::read_to_string(dir.join(".verified")).ok().as_deref().map(str::trim) != Some(plan.checksum.as_str()) || !binary_valid(&bin, &plan.platform) { return false; }
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; if fs::metadata(&bin).map(|m| m.permissions().mode() & 0o111 == 0).unwrap_or(true) { return false; } }
    // Our installs include a payload digest; official Mac bundle installs may not.
    if let Ok(bytes) = fs::read(dir.join(".payload")) {
        let payload: Value = match serde_json::from_slice(&bytes) { Ok(p) => p, Err(_) => return false };
        let Ok((sha, size)) = hash_file(&bin) else { return false; };
        if payload["sha256"] != sha || payload["size"] != size { return false; }
    }
    true
}

fn safe_directory(path: &Path, data_root: &Path) -> Result<(), String> {
    // Refuse links inside the data tree, so installing a component cannot write elsewhere.
    // OS-level aliases above it (such as macOS /var -> /private/var) are valid.
    if !path.starts_with(data_root) { return Err("组件目录超出数据目录".into()); }
    for p in path.ancestors().take_while(|p| p.starts_with(data_root)) {
        if let Ok(meta) = fs::symlink_metadata(p) {
            #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return Err("组件目录包含链接，请恢复默认数据目录后重试".into()); } }
            if meta.file_type().is_symlink() { return Err("组件目录包含链接，请恢复默认数据目录后重试".into()); }
        }
    }
    fs::create_dir_all(path).map_err(|e| format!("无法创建组件目录：{e}"))
}

pub fn install_archive(plan: &Plan, archive: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let (sha, size) = hash_file(archive)?;
    if sha != plan.checksum || size != plan.size { return Err("Claude Code 组件校验失败，请重试".into()); }
    cancelled(cancel)?;
    let dest = plan.directory(); let parent = dest.parent().ok_or("组件目录无效")?;
    safe_directory(parent, &plan.user_data)?;
    if ready(plan) { return Ok(dest.join(plan.binary_relative())); }
    let stage = tempfile::Builder::new().prefix(".oceanway-runtime-").tempdir_in(parent).map_err(|e| e.to_string())?;
    let decoder = zstd::stream::read::Decoder::new(File::open(archive).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if plan.bundle {
        let mut tar = tar::Archive::new(decoder.take(MAX_PAYLOAD));
        for entry in tar.entries().map_err(|e| e.to_string())? {
            cancelled(cancel)?;
            let mut entry = entry.map_err(|e| e.to_string())?;
            let name = entry.path().map_err(|e| e.to_string())?;
            if name.is_absolute() || name.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_))) { return Err("组件压缩包路径无效".into()); }
            if !entry.unpack_in(stage.path()).map_err(|e| e.to_string())? { return Err("组件解压失败".into()); }
        }
    } else {
        let mut f = File::create(stage.path().join(plan.binary_relative())).map_err(|e| e.to_string())?;
        let count = std::io::copy(&mut decoder.take(MAX_PAYLOAD + 1), &mut f).map_err(|e| format!("组件解压失败：{e}"))?;
        if count > MAX_PAYLOAD { return Err("组件解压大小异常".into()); }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let bin = stage.path().join(plan.binary_relative());
    if !binary_valid(&bin, &plan.platform) { return Err("组件与当前系统不匹配，请重试".into()); }
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?; }
    let (sha, size) = hash_file(&bin)?;
    fs::write(stage.path().join(".payload"), serde_json::to_vec(&serde_json::json!({"sha256": sha, "size": size})).unwrap()).map_err(|e| e.to_string())?;
    fs::write(stage.path().join(".verified"), &plan.checksum).map_err(|e| e.to_string())?;
    cancelled(cancel)?;
    // Keep every previous version and every history/configuration file. Replace only
    // this exact incomplete cache entry; a running/locked binary fails with a retry.
    let previous = parent.join(format!(".oceanway-old-{}", uuid::Uuid::new_v4()));
    let existed = dest.exists();
    if existed { safe_directory(&dest, &plan.user_data)?; fs::rename(&dest, &previous).map_err(|_| "组件正在使用，请退出 Claude Desktop 后重试")?; }
    if let Err(e) = fs::rename(stage.path(), &dest) {
        if existed { let _ = fs::rename(&previous, &dest); }
        return Err(format!("无法安装组件：{e}"));
    }
    if existed { let _ = fs::remove_dir_all(&previous); }
    Ok(dest.join(plan.binary_relative()))
}

pub async fn ensure(plan: Plan, base: &str, cancel: Arc<AtomicBool>, report: impl Fn(Progress) + Send + Sync) -> Result<PathBuf, String> {
    cancelled(&cancel)?;
    let root = plan.user_data.join("claude-code"); safe_directory(&root, &plan.user_data)?;
    let check = plan.clone();
    if tokio::task::spawn_blocking(move || ready(&check)).await.map_err(|e| e.to_string())? {
        report(progress("ready", plan.size, plan.size, "Claude Desktop 启动组件已就绪"));
        return Ok(plan.directory().join(plan.binary_relative()));
    }
    let client = reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900)).redirect(reqwest::redirect::Policy::none()).build().map_err(|e| e.to_string())?;
    let mut last_error = String::new();
    for attempt in 1..=3 {
        cancelled(&cancel)?;
        let mut file = tempfile::NamedTempFile::new_in(&root).map_err(|e| e.to_string())?;
        report(progress("downloading", 0, plan.size, &format!("正在从 Oceanway 下载启动组件（第 {attempt} 次）…")));
        let result: Result<(), String> = async {
            let mut response = cancellable(&cancel, tokio::time::timeout(Duration::from_secs(30), client.get(plan.url(base)).send())).await?
                .map_err(|_| "组件下载连接超时")?.map_err(|e| format!("无法连接 Oceanway 下载服务：{e}"))?
                .error_for_status().map_err(|e| format!("组件下载失败：{e}"))?;
            let mut count = 0u64; let mut digest = Sha256::new();
            let mut writer = BufWriter::with_capacity(1024 * 1024, &mut file);
            loop {
                cancelled(&cancel)?;
                let chunk = cancellable(&cancel, tokio::time::timeout(Duration::from_secs(30), response.chunk())).await?.map_err(|_| "组件下载已停止响应，请重试")?.map_err(|e| e.to_string())?;
                let Some(chunk) = chunk else { break; };
                count += chunk.len() as u64; if count > plan.size { return Err("组件下载大小异常".into()); }
                writer.write_all(&chunk).map_err(|e| format!("无法保存组件，请检查磁盘空间：{e}"))?;
                digest.update(&chunk);
                report(progress("downloading", count, plan.size, "正在下载 Claude Desktop 启动组件…"));
            }
            if count != plan.size || format!("{:x}", digest.finalize()) != plan.checksum { return Err("组件校验失败，请重试".into()); }
            writer.flush().map_err(|e| format!("无法保存组件，请检查磁盘空间：{e}"))?;
            drop(writer);
            file.as_file().sync_all().map_err(|e| e.to_string())?;
            Ok(())
        }.await;
        match result {
            Ok(()) => {
                report(progress("installing", plan.size, plan.size, "正在安装并检查启动组件…"));
                let cancel_copy = cancel.clone(); let install_plan = plan.clone();
                let path = tokio::task::spawn_blocking(move || install_archive(&install_plan, file.path(), &cancel_copy)).await.map_err(|e| e.to_string())??;
                report(progress("ready", plan.size, plan.size, "Claude Desktop 启动组件已就绪"));
                return Ok(path);
            }
            Err(e) => last_error = e,
        }
    }
    Err(last_error)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
