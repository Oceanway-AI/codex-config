use super::{DeepLinkImportRequest, PendingDeepLink};
use std::collections::HashMap;
use url::Url;

// Only site credentials enter the setup wizard, never an executable provider or MCP config.
pub(super) fn provider_request(raw: &str) -> Result<DeepLinkImportRequest, &'static str> {
    const INVALID: &str = "网站导入链接无效，请在密钥页重新导出。";
    if raw.len() > 32768 {
        return Err(INVALID);
    }
    let link = Url::parse(raw).map_err(|_| INVALID)?;
    if link.scheme() != "oceanway" || link.host_str() != Some("v1") || link.path() != "/import" {
        return Err(INVALID);
    }
    if !link.username().is_empty()
        || link.password().is_some()
        || link.port().is_some()
        || link.fragment().is_some()
    {
        return Err(INVALID);
    }
    let mut fields = HashMap::new();
    for (k, v) in link.query_pairs() {
        if !matches!(
            &*k,
            "resource"
                | "app"
                | "name"
                | "endpoint"
                | "apiKey"
                | "homepage"
                | "model"
                | "haikuModel"
                | "sonnetModel"
                | "opusModel"
                | "enabled"
        ) || v
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        {
            return Err(INVALID);
        }
        if fields.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err(INVALID);
        }
    }
    if fields.get("resource").map(String::as_str) != Some("provider") {
        return Err(INVALID);
    }
    let key = fields
        .remove("apiKey")
        .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.chars().any(char::is_whitespace))
        .ok_or(INVALID)?;
    let endpoint = fields
        .remove("endpoint")
        .filter(|s| !s.contains(',') && !s.contains(&key))
        .ok_or(INVALID)?;
    let base = crate::oceanway_images::normalize_api_base(&endpoint).map_err(|_| INVALID)?;
    if !base.starts_with("https://") {
        return Err("从网站导入需要 HTTPS 服务地址。");
    }
    // Older website drafts included app, model and activation hints. None grants consent.
    Ok(DeepLinkImportRequest {
        version: "v1".into(),
        resource: "provider".into(),
        endpoint: Some(base),
        api_key: Some(key),
        ..Default::default()
    })
}

pub(crate) fn new_api_link(raw: &str) -> Option<PendingDeepLink> {
    if !raw
        .get(..11)
        .is_some_and(|s| s.eq_ignore_ascii_case("oceanway://"))
    {
        return None;
    }
    Some(match provider_request(raw) {
        Ok(req) => PendingDeepLink::Import {
            request: Box::new(req),
        },
        Err(msg) => PendingDeepLink::Error {
            url: String::new(),
            error: msg.into(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const LINK: &str = "oceanway://v1/import?resource=provider&endpoint=https%3A%2F%2Fdemo.example&apiKey=fixture%2Bkey";
    #[test]
    fn oceanway_website_import_reads_only_standard_provider_fields() {
        let req = provider_request(LINK).unwrap();
        assert_eq!(req.endpoint.as_deref(), Some("https://demo.example/v1"));
        assert_eq!(req.api_key.as_deref(), Some("fixture+key"));
        let legacy = provider_request(&format!(
            "{}&app=gemini&model=image&enabled=true&opusModel=opus",
            LINK.replace("demo.example", "demo.example%2Fcustom")
        ))
        .unwrap();
        assert_eq!(
            legacy.endpoint.as_deref(),
            Some("https://demo.example/custom")
        );
        assert!(
            legacy.app.is_none()
                && legacy.model.is_none()
                && legacy.enabled.is_none()
                && legacy.opus_model.is_none()
        );
    }
    #[test]
    fn oceanway_website_import_matches_platform_interoperability_fixture() {
        let req = provider_request("oceanway://v1/import?resource=provider&endpoint=https%3A%2F%2Ftest.oceanway.tech%2Fv1&apiKey=fixture-only").unwrap();
        assert_eq!(
            req.endpoint.as_deref(),
            Some("https://test.oceanway.tech/v1")
        );
        assert_eq!(req.api_key.as_deref(), Some("fixture-only"));
        assert!(req.app.is_none() && req.model.is_none() && req.enabled.is_none());
    }
    #[test]
    fn oceanway_website_import_rejects_non_provider_content_without_echoing_secrets() {
        for link in [
            format!("{LINK}&usageScript=script"),
            format!("{LINK}&endpoint=https://second.example"),
            LINK.replace("provider", "mcp"),
            LINK.replace("v1/import", "v2/import"),
            LINK.replace("/import", "/other"),
            LINK.replace("https%3A", "http%3A"),
            LINK.replace("apiKey=fixture%2Bkey", "apiKey="),
        ] {
            let Some(PendingDeepLink::Error { url, error }) = new_api_link(&link) else {
                panic!("expected rejection");
            };
            assert!(url.is_empty() && !error.contains("fixture"));
        }
        assert!(new_api_link("oceanway-config://mcp/connect").is_none());
        assert!(new_api_link(&LINK.replacen("oceanway://", "ccswitch://", 1)).is_none());
    }
}
