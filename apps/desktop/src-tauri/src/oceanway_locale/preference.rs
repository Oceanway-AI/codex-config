use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item};

const KEY: &str = "localeOverride";
const CHINESE: &str = "zh-CN";

// Store only the previous language, never a second copy of credentials or the profile.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Previous {
    NoDesktop,
    Default,
    Language(String),
}

pub(super) struct Preference {
    pub config: PathBuf,
    backup: PathBuf,
}

fn read(path: &Path) -> Result<Option<String>, &'static str> {
    match path.symlink_metadata() {
        Ok(meta) if !meta.file_type().is_file() => Err("语言配置路径不是普通文件，已停止操作。"),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法检查语言配置的文件权限。"),
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|_| "无法读取语言配置，请检查文件和权限。"),
    }
}

fn language(value: &str) -> Result<Previous, &'static str> {
    if value.len() > 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("原语言偏好格式异常，已保留原文件。");
    }
    Ok(Previous::Language(value.into()))
}

impl Preference {
    pub fn current() -> Self {
        Self::new(
            crate::codex_config::get_codex_config_path(),
            &crate::config::get_app_config_dir(),
        )
    }

    pub(super) fn new(config: PathBuf, home: &Path) -> Self {
        let id = Sha256::digest(config.as_os_str().as_encoded_bytes());
        Self {
            config,
            backup: home.join(format!("codex-locale-{id:x}.json")),
        }
    }

    pub fn managed(&self) -> bool {
        self.backup.is_file()
    }

    fn previous(&self) -> Result<Option<Previous>, &'static str> {
        read(&self.backup)?
            .map(|text| {
                match serde_json::from_str(&text).map_err(|_| "原语言记录已损坏，已停止操作。")?
                {
                    Previous::Language(code) => language(&code),
                    original => Ok(original),
                }
            })
            .transpose()
    }

    pub fn update(&self, restore: bool) -> Result<&'static str, &'static str> {
        let before = read(&self.config)?;
        let mut doc = before
            .as_deref()
            .unwrap_or_default()
            .parse::<DocumentMut>()
            .map_err(|_| "config.toml 格式异常，请先修正后再试。")?;
        let desktop = doc
            .get("desktop")
            .map(|item| {
                item.as_table_like()
                    .ok_or("无法识别 desktop 配置，已保留原文件。")
            })
            .transpose()?;
        let current = desktop
            .and_then(|t| t.get(KEY))
            .map(|v| v.as_str().ok_or("无法识别原语言偏好，已保留原文件。"))
            .transpose()?;
        let previous = self.previous()?;
        let target = if restore {
            let original = previous.ok_or("没有可恢复的语言记录。")?;
            if current != Some(CHINESE) {
                self.forget()?;
                return Ok("检测到语言偏好已更改，已保留当前设置。");
            }
            original
        } else {
            if current == Some(CHINESE) {
                return Ok("已使用简体中文偏好。");
            }
            // A manual change since the last repair is the new restore point.
            let original = current
                .map(language)
                .transpose()?
                .unwrap_or(if desktop.is_none() {
                    Previous::NoDesktop
                } else {
                    Previous::Default
                });
            crate::config::write_json_file_private(&self.backup, &original)
                .map_err(|_| "无法备份原语言偏好，已停止操作。")?;
            Previous::Language(CHINESE.into())
        };
        let desktop = doc
            .entry("desktop")
            .or_insert(toml_edit::table())
            .as_table_like_mut()
            .ok_or("无法写入 desktop 配置。")?;
        match target {
            Previous::NoDesktop | Previous::Default => {
                desktop.remove(KEY);
                if matches!(target, Previous::NoDesktop) && desktop.is_empty() {
                    doc.remove("desktop");
                }
            }
            Previous::Language(code) => {
                let mut value = toml_edit::Value::from(code);
                if let Some(old) = desktop.get(KEY).and_then(Item::as_value) {
                    *value.decor_mut() = old.decor().clone();
                }
                desktop.insert(KEY, Item::Value(value));
            }
        }
        if read(&self.config)? != before {
            return Err("Codex 配置刚刚发生变化，请退出后重试。");
        }
        crate::config::write_text_file_private(&self.config, &doc.to_string())
            .map_err(|_| "语言偏好保存失败，请检查文件权限后重试。")?;
        if restore {
            self.forget()?;
            Ok("已恢复原语言偏好，下次打开 Codex 时生效。")
        } else {
            Ok("已保存简体中文偏好。")
        }
    }

    fn forget(&self) -> Result<(), &'static str> {
        fs::remove_file(&self.backup).map_err(|_| "无法清理原语言记录，请检查文件权限。")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_only_language_even_after_repeated_repair() {
        let home = tempfile::tempdir().unwrap();
        let pref = Preference::new(home.path().join("config.toml"), home.path());
        let original = "model = \"gpt\"\n[desktop]\nlocaleOverride = \"ja-JP\" # keep\ncolor = 5\n";
        fs::write(&pref.config, original).unwrap();
        pref.update(false).unwrap();
        pref.update(false).unwrap();
        assert_eq!(
            read(&pref.config).unwrap().unwrap(),
            original.replace("ja-JP", "zh-CN")
        );
        assert!(!read(&pref.backup).unwrap().unwrap().contains("model"));
        pref.update(true).unwrap();
        assert_eq!(read(&pref.config).unwrap().unwrap(), original);
        assert!(!pref.managed());
    }

    #[test]
    fn respects_default_manual_changes_and_other_profiles() {
        let home = tempfile::tempdir().unwrap();
        let pref = Preference::new(home.path().join("config.toml"), home.path());
        pref.update(false).unwrap();
        assert!(!Preference::new(home.path().join("other.toml"), home.path()).managed());
        pref.update(true).unwrap();
        assert!(read(&pref.config).unwrap().unwrap().trim().is_empty());
        pref.update(false).unwrap();
        let later = "desktop = { localeOverride = \"de\", theme = \"light\" }\n";
        fs::write(&pref.config, later).unwrap();
        pref.update(true).unwrap();
        assert_eq!(read(&pref.config).unwrap().unwrap(), later);
        pref.update(false).unwrap();
        pref.update(true).unwrap();
        assert_eq!(read(&pref.config).unwrap().unwrap(), later);
    }

    #[test]
    fn preserves_an_empty_desktop_table_and_a_preexisting_chinese_preference() {
        let home = tempfile::tempdir().unwrap();
        let pref = Preference::new(home.path().join("config.toml"), home.path());
        let table = "# desktop preferences\n[desktop]\n";
        fs::write(&pref.config, table).unwrap();
        pref.update(false).unwrap();
        pref.update(true).unwrap();
        assert_eq!(read(&pref.config).unwrap().unwrap(), table);
        let chosen = "desktop.localeOverride = 'zh-CN'\n";
        fs::write(&pref.config, chosen).unwrap();
        pref.update(false).unwrap();
        assert!(!pref.managed());
        assert_eq!(read(&pref.config).unwrap().unwrap(), chosen);
    }

    #[test]
    fn invalid_files_are_never_replaced() {
        let home = tempfile::tempdir().unwrap();
        let pref = Preference::new(home.path().join("config.toml"), home.path());
        for invalid in [
            "[broken",
            "desktop = false",
            "[desktop]\nlocaleOverride = 7",
        ] {
            fs::write(&pref.config, invalid).unwrap();
            assert!(pref.update(false).is_err());
            assert_eq!(read(&pref.config).unwrap().unwrap(), invalid);
            assert!(!pref.managed());
        }
        fs::write(&pref.config, "").unwrap();
        fs::write(&pref.backup, "{}").unwrap();
        assert!(pref.update(false).is_err());
        assert_eq!(read(&pref.config).unwrap().unwrap(), "");
        #[cfg(unix)]
        {
            fs::remove_file(&pref.backup).unwrap();
            std::os::unix::fs::symlink(&pref.config, &pref.backup).unwrap();
            assert!(pref.update(false).is_err());
        }
    }
}
