use serde_json::Value;

/// Shared by the model picker and the image MCP. A conversation transport on
/// its own must never override a media endpoint or a non-text output type.
pub(crate) fn model_output_type<'a>(id: &str, row: &'a Value) -> Option<&'a str> {
    let declared = row
        .get("modelType")
        .or_else(|| row.get("model_type"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "unknown");
    if declared.is_some_and(|t| t != "text") {
        return declared;
    }

    // Input modalities describe what a model reads, not what it generates.
    let outputs = row
        .get("output_modalities")
        .or_else(|| row.get("outputModalities"))
        .or_else(|| row.pointer("/architecture/output_modalities"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let endpoints = [
        "supported_endpoint_types",
        "supportedProtocols",
        "supported_protocols",
    ]
    .into_iter()
    .filter_map(|field| row[field].as_array())
    .flatten()
    .filter_map(Value::as_str);
    let name = id.to_ascii_lowercase();
    let family = name.rsplit('/').next().unwrap_or(&name);

    if outputs.iter().any(|v| v == "video")
        || endpoints.clone().any(|p| p.contains("video"))
        || name.contains("video")
        || [
            "seedance",
            "veo",
            "kling",
            "sora",
            "wan-",
            "minimax-h3",
            "gemini-omni-",
        ]
        .iter()
        .any(|s| family.starts_with(s))
    {
        return Some("video");
    }
    if outputs.iter().any(|v| v == "image")
        || endpoints
            .clone()
            .any(|p| matches!(p, "openai-images" | "image-generation") || p.contains("/images/"))
        || [
            "gpt-image",
            "dall-e",
            "imagen",
            "flux",
            "stable-diffusion",
            "nano-banana",
        ]
        .iter()
        .any(|part| name.contains(part))
        || name
            .split(['-', '_', '/'])
            .any(|s| matches!(s, "image" | "drawing"))
    {
        return Some("image");
    }
    if outputs.iter().any(|v| v != "text")
        || [
            "embedding",
            "rerank",
            "whisper",
            "tts",
            "transcri",
            "moderation",
            "audio",
            "realtime",
            "speech",
        ]
        .iter()
        .any(|s| name.contains(s) || endpoints.clone().any(|p| p.contains(s)))
    {
        return Some("other");
    }
    (declared == Some("text") || outputs.iter().any(|v| v == "text")).then_some("text")
}
