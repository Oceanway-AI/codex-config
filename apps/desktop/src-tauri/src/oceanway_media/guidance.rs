use super::Host;
use crate::app_config::AppType;
use std::io::ErrorKind;
use std::path::Path;

const BEGIN: &str = "<!-- OCEANWAY:MEDIA-GENERATION:BEGIN -->";
const END: &str = "<!-- OCEANWAY:MEDIA-GENERATION:END -->";
const RULE: &str = "When the user explicitly asks to draw or create an image (e.g. “画一张海报”) or make a video (e.g. “生成一个视频”), use the connected oceanway_media MCP generate_image or generate_video tool for that medium if advertised. Do not require a provider name, send them to a website, substitute a script, or spend on brainstorming, an estimate, or a read-only request. Respect an explicit request to use a different provider. Resolve the exact published model ID with list_media_models(type=image or video), honoring any named model; otherwise prefer the configured default or a suitable published model matching the request. Do not infer cost from catalog order. Pass the exact model ID, user's prompt and one unique request_id for each new generation; never let model selection or retries change that ID. If processing, disconnected, or uncertain, call get_generation with the same ID, never submit another generation or switch providers. Follow next_output_index for additional results. Report insufficient funds, authorization, unsupported input or billing errors without dropping inputs or changing accounts. Keep the separate local-image editing workflow for an explicitly supplied local attachment when it is supported; do not submit the same intent to both tools. On success show actual returned image links inline and video links as clickable results. Open signed result URLs without credentials. If a link has expired, look up the same generation to refresh the result; never regenerate just to recover a link.";

fn body(text: &str) -> Result<Option<(usize, usize)>, String> {
    match (text.match_indices(BEGIN).collect::<Vec<_>>().as_slice(),text.match_indices(END).collect::<Vec<_>>().as_slice()){
        ([],[])=>Ok(None),
        ([(a,_)],[(b,_)]) if a<b => Ok(Some((*a,*b+END.len()))),
        _=>Err("The managed media instruction block is incomplete or duplicated. No instructions were changed.".into())
    }
}

fn set(text: &str, enabled: bool) -> Result<String, String> {
    let bounds = body(text)?;
    let full = format!("{BEGIN}\n{RULE}\n{END}");
    Ok(match (bounds, enabled) {
        (None, false) => text.to_owned(),
        (None, true) => format!("{text}\n{full}\n"),
        (Some((a, b)), true) => format!("{}{}{}", &text[..a], full, &text[b..]),
        (Some((a, b)), false) => format!(
            "{}{}",
            text[..a].strip_suffix('\n').unwrap_or(&text[..a]),
            text[b..].strip_prefix('\n').unwrap_or(&text[b..])
        ),
    })
}

pub(crate) fn installed(text: &str) -> bool {
    body(text).is_ok_and(|b| b.is_some())
}

fn read(path: &Path) -> Result<Option<String>, String> {
    let meta = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read the selected agent's instructions.".into()),
        Ok(v) => v,
    };
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return Err("Unsafe or oversized host instructions. No changes were made.".into());
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|_| "Cannot read host instructions.".into())
}

pub(super) fn host_rule_installed(host: Host) -> Result<bool, String> {
    let app = if host == Host::Codex {
        AppType::Codex
    } else {
        AppType::Claude
    };
    let path = crate::prompt_files::prompt_file_path(&app)
        .map_err(|_| "Cannot inspect local instructions.")?;
    let text = read(&path)?.unwrap_or_default();
    Ok(body(&text)?.is_some())
}

pub(crate) fn preserve_managed(
    app: &AppType,
    content: &str,
) -> Result<String, crate::error::AppError> {
    let host = match app {
        AppType::Codex => Host::Codex,
        AppType::Claude => Host::ClaudeCode,
        _ => return Ok(content.into()),
    };
    let owned = super::read_host(host).ok().flatten().is_some_and(|live| {
        super::profile_from(&live)
            .and_then(|profile| {
                super::bridge_spec(&crate::config::get_app_config_dir(), host, profile).ok()
            })
            .is_some_and(|expected| expected == live)
    });
    if !owned {
        return Ok(content.into());
    }
    let path = crate::prompt_files::prompt_file_path(app)?;
    let old = read(&path)
        .map_err(crate::error::AppError::Message)?
        .unwrap_or_default();
    if body(&old)
        .map_err(crate::error::AppError::Message)?
        .is_some()
    {
        set(content, true).map_err(crate::error::AppError::Message)
    } else {
        set(content, false).map_err(crate::error::AppError::Message)
    }
}

pub(super) fn with_rule<T>(
    host: Host,
    enabled: bool,
    commit: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if !enabled {
        // A damaged user file cannot prevent or roll back a scope downgrade.
        // The old conditional rule is inert once the read-only token is active.
        let result = commit()?;
        if edit(host, false, || Ok(())).is_err() {
            log::warn!(
                "Read-only media authorization installed; local instructions were left unchanged."
            );
        }
        return Ok(result);
    }
    edit(host, true, commit)
}

fn edit<T>(
    host: Host,
    enabled: bool,
    commit: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let app = if host == Host::Codex {
        AppType::Codex
    } else {
        AppType::Claude
    };
    let path = crate::prompt_files::prompt_file_path(&app)
        .map_err(|_| "Cannot locate agent instructions.")?;
    let original = read(&path)?;
    let before = original.as_deref().unwrap_or_default();
    let mut after = set(before, enabled)?;
    if (enabled || installed(before))
        && (after.contains(crate::oceanway::IMAGE_RULE_START)
            || after.contains(crate::oceanway::IMAGE_RULE_END))
    {
        after = crate::oceanway::merge_image_rule(&after)?;
    }
    if after == before {
        return commit();
    }
    crate::config::write_text_file(&path, &after)
        .map_err(|_| "Could not save agent media instructions.")?;
    match commit() {
        Ok(v) => Ok(v),
        Err(e) => {
            if read(&path)?.as_deref() == Some(&after) {
                match original {
                    Some(old) => crate::config::write_text_file(&path, &old)
                        .map_err(|_| "Could not restore the previous agent instructions.")?,
                    None => std::fs::remove_file(&path)
                        .map_err(|_| "Could not undo the new agent instructions.")?,
                }
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owned_block_is_idempotent_and_round_trips_customer_text() {
        for orig in ["", "one line", "line\n", "line\n\n"] {
            let once = set(orig, true).unwrap();
            assert_eq!(set(&once, true).unwrap(), once);
            assert_eq!(set(&once, false).unwrap(), orig);
        }
        assert!(set(BEGIN, true).is_err());
        assert!(set(&format!("{END}{BEGIN}"), false).is_err());
        let valid = set("before", true).unwrap();
        assert!(set(&format!("{valid}{valid}"), true).is_err());
    }
}
