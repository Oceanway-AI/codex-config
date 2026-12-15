//! Codex defaults are local. Never return the full TOML or cache the
//! renderer snapshot as the source of truth for the next provider switch.
use crate::codex_config::{
    codex_reasoning_level_description, get_codex_config_path, read_codex_config_text,
};
use crate::live::engine::LiveFile;
use crate::live::patch::{toml::TomlPatch, KeyPath};
use crate::mode::operation::{AppWrite, FileChange};
use crate::mode::state::{op, PendingTarget};
use crate::{AppError, AppType, Database, Provider};
use serde::{Deserialize, Serialize};
use toml_edit::{value, DocumentMut};

const EFFORT: &str = "model_reasoning_effort";
const WINDOW: &str = "model_context_window";
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preferences {
    reasoning_effort: Option<String>,
    context_window: Option<i64>,
}

impl Preferences {
    fn read() -> Result<Self, AppError> {
        let doc = read_codex_config_text()?
            .parse::<DocumentMut>()
            .map_err(|_| {
                AppError::Message("无法解析 Codex 的 config.toml，请检查文件格式".into())
            })?;
        Ok(Self {
            reasoning_effort: doc.get(EFFORT).and_then(|v| v.as_str()).map(str::to_owned),
            context_window: doc.get(WINDOW).and_then(|v| v.as_integer()),
        })
    }

    pub(super) fn summary() -> Option<Self> {
        let mut prefs = Self::read().ok()?;
        // An unknown value from a newer client can stay on disk, but shouldn't
        // become arbitrary text from a config file in the connection summary.
        prefs.reasoning_effort = prefs
            .reasoning_effort
            .filter(|s| codex_reasoning_level_description(s).is_some());
        prefs.context_window = prefs
            .context_window
            .filter(|n| (1..=MAX_SAFE_INTEGER).contains(n));
        Some(prefs)
    }
}

// Missing means keep the live value, null explicitly removes a local override.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum Edit<T> {
    #[default]
    #[serde(skip)]
    Keep,
    Set(T),
    Reset,
}

impl<T: Clone> Edit<T> {
    fn resolve(&self, current: Option<T>) -> Option<T> {
        match self {
            Self::Keep => current,
            Self::Set(v) => Some(v.clone()),
            Self::Reset => None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Changes {
    reasoning_effort: Edit<String>,
    context_window: Edit<i64>,
}

impl Changes {
    pub(super) fn validate(&self, has_codex: bool) -> Result<(), String> {
        if !has_codex
            && !matches!(
                (&self.reasoning_effort, &self.context_window),
                (Edit::Keep, Edit::Keep)
            )
        {
            return Err("请先勾选 Codex 再设置模型偏好".into());
        }
        if let Edit::Set(effort) = &self.reasoning_effort {
            if codex_reasoning_level_description(effort).is_none() {
                return Err("请选择有效的 Codex 思考强度".into());
            }
        }
        if let Edit::Set(tokens) = self.context_window {
            if !(1..=MAX_SAFE_INTEGER).contains(&tokens) {
                return Err("Codex 上下文长度必须是可精确表示的正整数（token）".into());
            }
        }
        Ok(())
    }

    /// Add the two keys to the new provider before the native catalog and
    /// config are projected. Return the previous window only for an explicit reset.
    pub(super) fn apply(&self, provider: &mut Provider) -> Result<Option<i64>, AppError> {
        let current = Preferences::read()?;
        let reset = matches!(self.context_window, Edit::Reset);
        let config = &mut provider.settings_config["config"];
        let mut doc = config
            .as_str()
            .unwrap_or_default()
            .parse::<DocumentMut>()
            .map_err(|_| AppError::Message("无法生成 Codex 模型配置".into()))?;
        if let Some(effort) = self.reasoning_effort.resolve(current.reasoning_effort) {
            doc[EFFORT] = value(effort);
        }
        if let Some(tokens) = self.context_window.resolve(current.context_window) {
            doc[WINDOW] = value(tokens);
        }
        *config = doc.to_string().into();
        Ok(if reset { current.context_window } else { None })
    }
}

/// Native switching clears an outgoing provider's own window. A hand-written
/// override can predate that provider. Clear only the exact value observed
/// before the switch, through the same recoverable file writer.
pub(super) fn finish_reset(db: &Database, previous: i64) -> Result<(), AppError> {
    if Preferences::read()?.context_window == Some(previous) {
        let patch = TomlPatch {
            remove_if: vec![(KeyPath::new(&[WINDOW]), vec![previous.into()])],
            ..TomlPatch::default()
        };
        AppWrite::begin(db, AppType::Codex.as_str())?.run(
            op::APPLY,
            &[FileChange {
                file: LiveFile::private(get_codex_config_path()),
                patch: &patch,
            }],
            PendingTarget::default(),
        )?;
    }
    if Preferences::read()?.context_window.is_some() {
        return Err(AppError::Message(
            "Codex 上下文长度在配置期间发生变化，已保留新值，请刷新后重试".into(),
        ));
    }
    Ok(())
}
