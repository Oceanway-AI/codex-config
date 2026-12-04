//! Durable video jobs over the customer's Oceanway API. Discovery and polling
//! never submit a generation request. A lost POST response is never retried.
use super::provider;
use base64::{engine::general_purpose::{STANDARD, STANDARD_NO_PAD}, Engine as _};
use reqwest::blocking::{Client, Response};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const JSON_LIMIT: u64 = 4 * 1024 * 1024;
const VIDEO_LIMIT: u64 = 1024 * 1024 * 1024;
const IMAGE_REFERENCE_LIMIT: usize = 12 * 1024 * 1024;
const IMAGE_REFERENCES_TOTAL: usize = 32 * 1024 * 1024;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerateVideoRequest {
    /// Absolute existing working directory; videos are saved in output/videos.
    pub workspace_directory: String,
    /// Describe the requested video and how each ordered reference should be used.
    pub prompt: String,
    /// Optional permitted model; get_video_models lists actual models and parameter ranges.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub duration: Option<u32>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub generate_audio: Option<bool>,
    /// Ordered original PNG, JPEG or WebP images. Each string may be standard Base64,
    /// a base64 image Data URI, a workspace file path, or an HTTPS image URL.
    #[serde(default)]
    pub reference_images: Vec<String>,
    /// Ordered HTTPS video references. Do not replace a reference with a description.
    #[serde(default)]
    pub reference_videos: Vec<String>,
    /// Ordered HTTPS audio references, alongside at least one image or video.
    #[serde(default)]
    pub reference_audios: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct VideoJob {
    pub id: String,
    pub status: String,
    pub model: String,
    pub task_id: Option<String>,
    pub progress: Option<f64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub reference_counts: [usize; 3],
}

#[derive(Deserialize, Serialize)]
struct Stored {
    job: VideoJob,
    request: SavedRequest,
    credential: String,
    #[serde(default)]
    query_path: Option<String>,
    #[serde(default)]
    next_poll_ms: u64,
    #[serde(default)]
    poll_interval_ms: u64,
}

// Recovery only needs an output location. Older records may contain other request fields.
#[derive(Deserialize, Serialize)]
struct SavedRequest {
    workspace_directory: String,
}

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().try_into().unwrap_or(u64::MAX) }

fn client() -> Result<Client, String> {
    Client::builder().connect_timeout(Duration::from_secs(10))
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(25)).redirect(reqwest::redirect::Policy::none())
        .build().map_err(|_| "Could not initialize the Oceanway video connection.".into())
}

fn json_response(response: Response, key: &str) -> Result<Value, String> {
    let status = response.status();
    let request_id = response.headers().get("x-oneapi-request-id").or_else(||response.headers().get("x-request-id"))
        .and_then(|v|v.to_str().ok()).filter(|v|valid_id(v) && (key.is_empty() || !v.contains(key)))
        .map(|v|format!(" Request ID: {v}.")).unwrap_or_default();
    if !status.is_success() {
        // Preserve a bounded code and request ID without copying raw upstream bodies.
        let mut bytes=Vec::new();
        let _=response.take(16*1024).read_to_end(&mut bytes);
        let body:Value=serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let code=super::image_api::media_error_details(&body,key);
        return Err(format!("Oceanway video API returned HTTP {}.{code}{request_id} Check the model, parameters and account resources.", status.as_u16()));
    }
    let mut data = Vec::new();
    response.take(JSON_LIMIT + 1).read_to_end(&mut data)
        .map_err(|_| "Could not read the Oceanway video response.")?;
    if data.len() as u64 > JSON_LIMIT { return Err("Oceanway video response is too large.".into()); }
    serde_json::from_slice(&data).map_err(|_| "Oceanway did not return a valid video API response.".into())
}

fn catalog_root(base: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(base).map_err(|_| "Invalid Oceanway endpoint.")?;
    url.set_path("/api/platform/v1/public/model-catalog/");
    Ok(url.to_string())
}

fn catalog(base: &str, key: &str) -> Result<Vec<Value>, String> {
    let client = client()?;
    let available = json_response(client.get(format!("{base}/models")).bearer_auth(key)
        .send().map_err(|_| "Could not load the models available to this Key.")?,key)?;
    let ids = available["data"].as_array().ok_or("Invalid Oceanway model list.")?;
    let summaries = super::catalog::summaries_from(&client, &catalog_root(base)?, "video")?;
    Ok(summaries.into_iter().filter(|m| {
        m["model_type"] == "video" && m["invocation_status"] == "available"
            && m["supported_protocols"].as_array().is_some_and(|p| p.iter().any(|v| v == "openai-video"))
            && m["model_name"].as_str().is_some_and(|name| !name.contains(key) && ids.iter().any(|id| id["id"] == name))
    }).collect())
}

pub fn models(home: &Path) -> Result<Value, String> {
    let (base, key) = provider::video_connection(home)?;
    let rows = catalog(&base, &key)?;
    Ok(json!({"models":rows.iter().map(|row| &row["model_name"]).collect::<Vec<_>>(),
        "reference_transport":"base64_data_uri_local_path_or_https", "local_file_upload_available":true,
        "first_last_frame_available":false,
        "instructions":"Pass original image bytes as standard Base64 or an image Data URI in reference_images. A workspace path or HTTPS URL also works. Video/audio references use HTTPS. Preserve reference order."}))
}

fn reference_url(value: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(value).map_err(|_| "Expected an absolute HTTPS URL.")?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty()
        || url.password().is_some() || url.fragment().is_some() {
        return Err("Expected an absolute HTTPS URL without embedded credentials or a fragment.".into());
    }
    Ok(())
}

fn validate_input(request: &GenerateVideoRequest) -> Result<(), String> {
    if request.prompt.trim().chars().count() < 10 || request.prompt.len() > 32_000 {
        return Err("Describe the video in at least 10 characters (maximum 32000 bytes).".into());
    }
    for url in request.reference_videos.iter().chain(&request.reference_audios) {
        reference_url(url)?;
    }
    if !request.reference_audios.is_empty() && request.reference_images.is_empty() && request.reference_videos.is_empty() {
        return Err("An audio reference needs at least one image or video reference.".into());
    }
    Ok(())
}

struct InlineImage {
    bytes: Vec<u8>,
    mime: &'static str,
    width: u32,
    height: u32,
}

// Keep snapshots in memory only. Polling a persisted job never re-reads or re-uploads a file.
type LocalImages = std::collections::BTreeMap<usize, InlineImage>;

enum ImageSource<'a> {
    Https,
    File(&'a Path),
    Base64 { encoded: &'a str, mime: Option<&'a str> },
}

fn image_source(source: &str) -> Result<ImageSource<'_>, String> {
    if let Some(data) = source.strip_prefix("data:") {
        let (header, encoded) = data.split_once(',').ok_or("Malformed image Data URI.")?;
        let mime = header.strip_suffix(";base64").ok_or("Expected a Base64 image Data URI.")?;
        if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
            return Err("Expected a PNG, JPEG or WebP Data URI.".into());
        }
        return Ok(ImageSource::Base64 { encoded, mime: Some(mime) });
    }
    // Every raw JPEG starts with /9j/ in Base64, which also looks like a Unix path.
    if !source.starts_with("/9j/") {
        let path = Path::new(source);
        if source.starts_with("//") || (source.starts_with(r"\\") && !matches!(
            path.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::VerbatimDisk(_))
        )) { return Err("Choose a workspace file instead of a network share.".into()); }
        if path.is_absolute() {
            if source.len() > 8192 { return Err("Image reference path is too long.".into()); }
            return Ok(ImageSource::File(path));
        }
        if source.contains(':') {
            if source.len() > 8192 { return Err("Image reference URL is too long.".into()); }
            reference_url(source)?;
            return Ok(ImageSource::Https);
        }
    }
    Ok(ImageSource::Base64 { encoded: source, mime: None })
}

fn decode_reference(encoded: &str, declared: Option<&str>, limit: usize) -> Result<InlineImage, String> {
    if encoded.len() > limit.div_ceil(3) * 4 {
        return Err("Base64 image exceeds the file or total byte limit.".into());
    }
    let engine = if encoded.ends_with('=') { &STANDARD } else { &STANDARD_NO_PAD };
    let bytes = engine.decode(encoded).map_err(|_| "Invalid Base64 image data.")?;
    if bytes.len() > limit { return Err("Decoded image exceeds the file or total byte limit.".into()); }
    let (mime, width, height) = super::image_api::video_reference_info(&bytes)?;
    if declared.is_some_and(|expected| expected != mime) {
        return Err("Image Data URI MIME type does not match the image content.".into());
    }
    Ok(InlineImage { bytes, mime, width, height })
}

fn snapshot_images(sources: &mut [String], workspace: &Path, home: &Path) -> Result<LocalImages, String> {
    let mut images = LocalImages::new();
    let mut remaining = IMAGE_REFERENCES_TOTAL;
    for (index, source) in sources.iter_mut().enumerate() {
        let kind = image_source(source).map_err(|e| format!("Reference image {}: {e}", index + 1))?;
        let limit = remaining.min(IMAGE_REFERENCE_LIMIT);
        let image = match kind {
            ImageSource::Https => continue,
            _ if images.len() >= 9 => return Err("At most nine inline reference images can be attached.".into()),
            ImageSource::File(path) => super::image_api::read_video_reference(path, workspace, home, limit)
                .map(|(bytes, mime, width, height)| InlineImage { bytes, mime, width, height }),
            ImageSource::Base64 { encoded, mime } => decode_reference(encoded, mime, limit),
        }.map_err(|e| format!("Reference image {}: {e}", index + 1))?;
        remaining -= image.bytes.len();
        images.insert(index, image);
        // The indexed snapshot owns the bytes; release the source string but retain its slot.
        *source = String::new();
    }
    Ok(images)
}

fn image_values(sources: &[String], local: &LocalImages, spec: &Value) -> Option<Value> {
    let mut bare_base64 = false;
    if !local.is_empty() {
        if let Some(formats) = spec.get("source_formats") {
            if !formats.as_array()?.iter().any(|f| matches!(f.as_str(), Some("data-uri" | "data-url"))) {
                if !formats.as_array()?.iter().any(|f| f == "base64") { return None; }
                bare_base64 = true;
            }
        }
        let total: usize = local.values().map(|img| img.bytes.len()).sum();
        if spec["max_total_bytes"].as_u64().is_some_and(|max| total as u64 > max) { return None; }
        for img in local.values() {
            let ratio = f64::from(img.width) / f64::from(img.height);
            if spec["mime_types"].as_array().is_some_and(|m| !m.iter().any(|t| t == img.mime))
                || spec["max_item_bytes"].as_u64().is_some_and(|max| img.bytes.len() as u64 > max)
                || [("width", img.width), ("height", img.height)].iter().any(|(axis, v)| {
                    spec[format!("min_{axis}")].as_u64().is_some_and(|min| u64::from(*v) < min)
                        || spec[format!("max_{axis}")].as_u64().is_some_and(|max| u64::from(*v) > max)
                }) || spec["min_aspect_ratio"].as_f64().is_some_and(|min| ratio < min)
                   || spec["max_aspect_ratio"].as_f64().is_some_and(|max| ratio > max) { return None; }
        }
    }
    sources.iter().enumerate().map(|(i, s)| {
        if let Some(img) = local.get(&i) {
            let mut value = if bare_base64 { String::new() } else { format!("data:{};base64,", img.mime) };
            STANDARD.encode_string(&img.bytes, &mut value);
            Some(Value::String(value))
        } else {
            if spec.get("source_formats").is_some_and(|formats| !formats.as_array()
                .is_some_and(|fs| fs.iter().any(|f| f == "https-url"))) { return None; }
            reference_url(s).ok().map(|_| Value::String(s.clone()))
        }
    }).collect::<Option<Vec<_>>>().map(Value::Array)
}

fn conforms(value: &Value, schema: &Value) -> bool {
    if let Some(values) = schema["enum"].as_array() {
        if !values.contains(value) { return false; }
    }
    match schema["type"].as_str() {
        Some("integer") => value.as_u64().is_some_and(|n| {
            n >= schema["minimum"].as_u64().unwrap_or(0)
                && n <= schema["maximum"].as_u64().unwrap_or(u64::MAX)
        }),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        _ => false,
    }
}

fn payload(request: &GenerateVideoRequest, models: &[Value], local: &LocalImages) -> Result<Value, String> {
    validate_input(request)?;
    let model = if request.model.is_empty() {
        models.iter().find(|m| m["model"] == "seedance-2.0").or_else(|| models.first())
    } else { models.iter().find(|m| m["model"] == request.model) }
        .ok_or("This Key has no matching video model. Use get_video_models to see available models.")?;
    let profile = &model["profile"];
    let variants = profile["variants"].as_array().ok_or("Video capability variants are missing.")?;
    let mut ordered: Vec<_> = variants.iter().collect();
    ordered.sort_by_key(|variant| variant["id"] != profile["default_variant"]);
    for variant in ordered {
        if let Some(native) = variant.get("native_request_variant") {
            if let Some(body) = native_payload(request, &model["model"], native, local) { return Ok(body); }
            continue;
        }
        if variant["method"] != "POST" || variant["path"] != "/videos" || variant["protocol"] != "openai-video" { continue; }
        let mut specs = variant["defaults"].as_object().cloned().unwrap_or_default();
        if let Some(n) = request.duration { specs.insert("duration".into(), json!(n)); }
        if let Some(v) = &request.resolution { specs.insert("resolution".into(), json!(v)); }
        if let Some(v) = &request.aspect_ratio { specs.insert("aspect_ratio".into(), json!(v)); }
        if let Some(v) = request.generate_audio { specs.insert("audio".into(), json!(v)); }
        let properties = &variant["specifications_schema"]["properties"];
        if specs.iter().any(|(key,v)| !conforms(v, &properties[key])) { continue; }
        let mut body = json!({"model":model["model"], "prompt":request.prompt});
        let mut compatible = true;
        for (name,value) in specs {
            if let Some(binding) = variant["parameter_bindings"][&name].as_str() {
                body[binding] = value;
            } else { compatible = false; }
        }
        let refs = [(&request.reference_images, "reference_image"),
            (&request.reference_videos, "reference_video"), (&request.reference_audios, "reference_audio")];
        let count = refs.iter().map(|(refs,_)| refs.len()).sum::<usize>();
        if count as u64 > variant["max_reference_items"].as_u64()
            .or_else(|| profile["max_reference_items"].as_u64()).unwrap_or(0) { continue; }
        for (urls, role) in refs {
            if urls.is_empty() { continue; }
            let input = variant["native_reference_inputs"].as_array().and_then(|inputs| inputs.iter().find(|input|
                input["transport"] == "url-array" && input["roles"].as_array().is_some_and(|roles|roles.iter().any(|r|r==role))));
            if let Some(input) = input.filter(|i| urls.len() as u64 <= i["max_items"].as_u64().unwrap_or(0)) {
                let values = if role == "reference_image" { image_values(urls, local, input) } else { Some(json!(urls)) };
                if let (Some(field), Some(values)) = (input["field"].as_str(), values) { body[field] = values; }
                else { compatible = false; }
            } else { compatible = false; }
        }
        if compatible { return Ok(body); }
    }
    if !local.is_empty() {
        return Err("No compatible video variant accepts these original images with the requested options. Check the image role, count, format, dimensions and size. No generation request was sent.".into());
    }
    Err("The requested duration, resolution or references do not match this model's current capabilities. Call get_video_models; do not silently change the user's request.".into())
}

fn native_payload(request: &GenerateVideoRequest, model: &Value, native: &Value, local: &LocalImages) -> Option<Value> {
    if native["protocol"] != "sora.video" || native["method"] != "POST" ||
        native["operation"] != "create" || native["path"] != "/v1/videos" ||
        !native["content_types"].as_array()?.iter().any(|t| t == "application/json") { return None; }
    let schema = &native["request_schema"];
    let properties = schema["properties"].as_object()?;
    let mut body = Value::Object(native["defaults"].as_object().cloned().unwrap_or_default());
    if !properties.contains_key("prompt") { return None; }
    body["model"] = model.clone();
    body["prompt"] = json!(request.prompt);
    if let Some(n) = request.duration {
        if !conforms(&json!(n), properties.get("duration")?) { return None; }
        body["duration"] = json!(n);
    }
    for (field, value) in [("resolution", request.resolution.as_ref().map(|v|json!(v))),
        ("aspect_ratio", request.aspect_ratio.as_ref().map(|v|json!(v))),
        ("generate_audio", request.generate_audio.map(|v|json!(v)))] {
        if let Some(value) = value {
            if let Some(prop) = properties.get(field) {
                if !conforms(&value, prop) { return None; }
                body[field] = value;
            } else {
                let prop = properties.get("metadata")?.get("properties")?.get(field)?;
                if !conforms(&value, prop) { return None; }
                body["metadata"][field] = value;
            }
        }
    }
    for (role, urls) in [("reference_image",&request.reference_images), ("reference_video",&request.reference_videos),
        ("reference_audio",&request.reference_audios)] {
        if urls.is_empty() { continue; }
        let spec = native["native_reference_inputs"].as_array()?.iter().find(|r|
            r["role"] == role && r["transport"] == "url-array")?;
        if urls.len() as u64 > spec["max_items"].as_u64()? { return None; }
        let values = if role == "reference_image" { image_values(urls, local, spec)? } else { json!(urls) };
        let pointer = spec["pointer"].as_str()?.strip_prefix('/')?;
        if let Some(field) = pointer.strip_prefix("metadata/") {
            properties.get("metadata")?.get("properties")?.get(field)?;
            body["metadata"][field] = values;
        } else {
            properties.get(pointer)?;
            body[pointer] = values;
        }
    }
    fn required_present(body: &Value, schema: &Value) -> bool {
        schema["required"].as_array().into_iter().flatten().all(|key|
            key.as_str().is_some_and(|k|body.get(k).is_some())) &&
            body.as_object().into_iter().flatten().all(|(k,v)| !v.is_object() ||
                required_present(v, &schema["properties"][k]))
    }
    required_present(&body,schema).then_some(body)
}

fn receipt_path(base: &str, id: &str, location: Option<&str>) -> Result<String, String> {
    let base = reqwest::Url::parse(base).map_err(|_| "Invalid video endpoint.")?;
    let fallback = format!("{}/videos/{id}", base.path().trim_end_matches('/'));
    let url = base.join(location.unwrap_or(&fallback)).map_err(|_| "Invalid video receipt.")?;
    if !valid_id(id) || url.origin()!=base.origin() || !url.username().is_empty() || url.password().is_some() ||
        url.query().is_some() || url.fragment().is_some() ||
        !(url.path()==fallback || url.path()==format!("{}/tasks/{id}",base.path().trim_end_matches('/'))) {
        return Err("Invalid video receipt location.".into());
    }
    Ok(url.path().to_owned())
}

fn private_file(path: &Path, new: bool) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if new { options.create_new(true); } else { options.create(true); }
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    options.open(path).map_err(|_| "Could not open the local video job record.".into())
}

fn root(home: &Path) -> Result<PathBuf, String> {
    let home = fs::canonicalize(home).map_err(|_| "Oceanway application data is unavailable.")?;
    let root = home.join("video-jobs");
    fs::create_dir_all(&root).map_err(|_| "Could not create the video job directory.")?;
    if fs::symlink_metadata(&root).map_err(|_| "Video job directory is unavailable.")?.file_type().is_symlink()
        || fs::canonicalize(&root).ok().as_ref() != Some(&root) {
        return Err("Video job directory must be inside Oceanway application data.".into());
    }
    Ok(root)
}

fn job_path(home: &Path, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) || !id.starts_with("video-") { return Err("Invalid video job ID.".into()); }
    let path = root(home)?.join(id);
    if fs::canonicalize(&path).ok().as_ref() != Some(&path) { return Err("Video job was not found.".into()); }
    Ok(path)
}

fn valid_id(id: &str) -> bool { !id.is_empty() && id.len() <= 180 && id.bytes().all(|b|b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }

fn load(path: &Path) -> Result<Stored, String> {
    let record = path.join("job.json");
    if fs::canonicalize(&record).ok().as_ref()!=Some(&record) || !record.is_file() {
        return Err("Invalid video job record.".into());
    }
    let mut bytes = Vec::new();
    File::open(&record).and_then(|f| f.take(JSON_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "Could not read the saved video job.")?;
    if bytes.len() as u64 > JSON_LIMIT { return Err("Video job record is too large.".into()); }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid saved video job.".into())
}

fn save(path: &Path, stored: &Stored) -> Result<(), String> {
    let temporary = path.join(format!("state-{}-{}.tmp", std::process::id(), SEQUENCE.fetch_add(1,Ordering::Relaxed)));
    let result = (|| {
        let mut file = private_file(&temporary,true)?;
        serde_json::to_writer(&mut file,stored).map_err(|_| "Could not write the video job.")?;
        file.sync_all().map_err(|_| "Could not persist the video job.")?;
        drop(file);
        fs::rename(&temporary,path.join("job.json")).map_err(|_| "Could not save the video job.")?;
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(temporary); }
    result
}

/// The lock is held through capability checks and the POST receipt. OS file
/// locking also prevents two Agent processes from polling/saving the same job.
pub struct Submission { path: PathBuf, stored: Stored, request: GenerateVideoRequest, local: LocalImages, _lock: File }

pub fn prepare(home: &Path, mut request: GenerateVideoRequest) -> Result<(VideoJob, Submission), String> {
    validate_input(&request)?;
    let workspace = Path::new(&request.workspace_directory);
    if !workspace.is_absolute() || !workspace.is_dir() { return Err("workspace_directory must be an existing absolute directory.".into()); }
    let workspace = fs::canonicalize(workspace).map_err(|_| "Video workspace is unavailable.")?;
    request.workspace_directory = workspace.to_string_lossy().into_owned();
    let (_, key) = provider::video_connection(home)?;
    if [&request.workspace_directory, &request.prompt, &request.model].into_iter()
        .chain(request.resolution.iter()).chain(request.aspect_ratio.iter())
        .chain(&request.reference_images).chain(&request.reference_videos).chain(&request.reference_audios)
        .any(|value| value.contains(&key)) {
        return Err("Do not include provider credentials in video requests.".into());
    }
    let home_abs = fs::canonicalize(home).map_err(|_| "Oceanway data directory is unavailable.")?;
    let local = snapshot_images(&mut request.reference_images, &workspace, &home_abs)?;
    let id = format!("video-{}-{}-{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(), std::process::id(), SEQUENCE.fetch_add(1,Ordering::Relaxed));
    let path = root(home)?.join(&id);
    fs::create_dir(&path).map_err(|_| "Could not create a video job.")?;
    let lock = private_file(&path.join("lock"),true)?;
    lock.try_lock().map_err(|_| "Video job is busy.")?;
    let job = VideoJob { id, status:"preparing".into(), model:request.model.clone(), task_id:None, progress:None, output_path:None, error:None,
        reference_counts:[request.reference_images.len(),request.reference_videos.len(),request.reference_audios.len()] };
    let saved_request = SavedRequest { workspace_directory: request.workspace_directory.clone() };
    let stored = Stored {job:job.clone(), request: saved_request, credential:format!("{:x}",Sha256::digest(key.as_bytes())), query_path:None, next_poll_ms:0,poll_interval_ms:3000};
    save(&path,&stored)?;
    Ok((job,Submission {path,stored,request,local,_lock:lock}))
}

impl Submission {
    pub fn run(mut self, home: &Path, cancelled: impl Fn() -> bool) {
        let outcome = (|| {
            let (base, key) = provider::video_connection(home)?;
            if self.stored.credential != format!("{:x}",Sha256::digest(key.as_bytes())) { return Err("Oceanway Key changed before video submission.".into()); }
            let entries = catalog(&base, &key)?;
            let model = if self.request.model.is_empty() { entries.first() } else {
                entries.iter().find(|m| m["model_name"] == self.request.model)
            }.ok_or("No matching authorized video model.")?;
            let profile = super::catalog::detail_from(&client()?, &catalog_root(&base)?, model)?;
            let body = payload(&self.request, &[json!({"model":model["model_name"], "profile":profile})], &self.local)?;
            if cancelled() { return Err("Video request was stopped before submission.".into()); }
            self.stored.job.model = body["model"].as_str().unwrap_or("").into();
            self.stored.job.status = "submitting".into();
            save(&self.path,&self.stored)?;
            if provider::video_connection(home)? != (base.clone(), key.clone()) || cancelled() {
                self.stored.job.status = "failed".into();
                return Err("Video configuration changed or the request was cancelled before submission.".into());
            }
            let response = client()?.post(format!("{base}/videos")).bearer_auth(&key)
                .json(&body).send().map_err(|_| "Video submission result is unknown. Do not resubmit automatically; check the account task history.")?;
            if response.status().is_client_error() { self.stored.job.status = "failed".into(); }
            let location = response.headers().get("location").and_then(|v|v.to_str().ok()).map(str::to_owned);
            let header_id = response.headers().get("x-task-id").and_then(|v|v.to_str().ok()).map(str::to_owned);
            let accepted_timeout = matches!(response.status().as_u16(), 503|504) && location.is_some() && header_id.is_some();
            let value = if accepted_timeout { Value::Null } else { json_response(response,&key)? };
            let id = value["id"].as_str().or_else(||value["task_id"].as_str()).or(header_id.as_deref()).filter(|s|valid_id(s) && !s.contains(&key))
                .ok_or("Video submission returned no valid task ID. Do not resubmit automatically.")?;
            self.stored.query_path = Some(receipt_path(&base, id, location.as_deref())?);
            self.stored.job.task_id = Some(id.into());
            self.stored.job.status = "queued".into();
            save(&self.path,&self.stored)
        })();
        if let Err(error) = outcome {
            self.stored.job.status = if self.stored.job.status == "submitting" {"outcome_unknown"} else {"failed"}.into();
            self.stored.job.error = Some(error);
            let _ = save(&self.path,&self.stored);
        }
    }
}

pub fn status(home: &Path, id: &str) -> Result<VideoJob, String> { Ok(load(&job_path(home,id)?)?.job) }

fn remote_status(value: &Value) -> Result<&str,String> {
    match value["status"].as_str() {
        Some("queued" | "pending") => Ok("queued"),
        Some("in_progress" | "running" | "processing") => Ok("in_progress"),
        Some("completed" | "succeeded") => Ok("completed"),
        Some("failed" | "error") => Ok("failed"),
        Some("cancelled" | "canceled") => Ok("cancelled"),
        _ => Err("Oceanway returned an unrecognized video task status.".into()),
    }
}

/// Refresh and download run in a worker; get_video_job can return the durable
/// state immediately even when downloading a large completed video.
pub fn refresh(home: &Path, id: &str) -> Result<(), String> {
    let path = job_path(home,id)?;
    let lock = private_file(&path.join("lock"),false)?;
    if lock.try_lock().is_err() { return Ok(()); }
    let mut stored = load(&path)?;
    if now_ms()<stored.next_poll_ms {return Ok(());}
    if stored.job.output_path.is_some() || matches!(stored.job.status.as_str(),"failed"|"outcome_unknown"|"interrupted"|"cancelled") { return Ok(()); }
    let task = match &stored.job.task_id {
        Some(task) if valid_id(task) => task.clone(),
        _ => {
            stored.job.status = if stored.job.status == "submitting" {"outcome_unknown"} else {"interrupted"}.into();
            stored.job.error = Some("The Agent stopped before a task receipt was saved. Polling will not create a new paid request.".into());
            return save(&path,&stored);
        }
    };
    let result = (|| {
        let (base, key) = provider::video_connection(home)?;
        if stored.credential != format!("{:x}",Sha256::digest(key.as_bytes())) { return Err("Restore the original Oceanway Key to query this video job.".into()); }
        let query = receipt_path(&base,&task,stored.query_path.as_deref())?;
        let url = reqwest::Url::parse(&base).and_then(|u|u.join(&query)).map_err(|_|"Invalid video receipt.")?;
        stored.poll_interval_ms=stored.poll_interval_ms.max(3000).min(15000);
        stored.next_poll_ms=now_ms().saturating_add(stored.poll_interval_ms);
        stored.poll_interval_ms=(stored.poll_interval_ms*2).min(15000);
        let response=client()?.get(url.clone()).bearer_auth(&key)
            .send().map_err(|_| "Could not query the video task. Call get_video_job again; no generation request will be repeated.")?;
        if let Some(seconds)=response.headers().get("retry-after").and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<u64>().ok()) {
            stored.next_poll_ms=stored.next_poll_ms.max(now_ms().saturating_add(seconds.saturating_mul(1000)));
        }
        let value = json_response(response,&key)?;
        stored.job.status = remote_status(&value)?.into();
        stored.job.progress = value["progress"].as_f64();
        stored.job.error = None;
        if stored.job.status == "failed" { stored.job.error = Some("Oceanway reports that video generation failed. Check this task in the account console.".into()); }
        if stored.job.status == "completed" {
            stored.job.status = "downloading".into();
            save(&path,&stored)?;
            let output = download(&format!("{base}/videos/{task}"), &key,&stored.request.workspace_directory,id)?;
            stored.job.output_path = Some(output.to_string_lossy().into_owned());
            stored.job.status = "completed".into();
        }
        Ok::<_,String>(())
    })();
    if let Err(error) = result { stored.job.error = Some(error); }
    save(&path,&stored)
}

fn download(task_url: &str,key:&str,workspace:&str,id:&str) -> Result<PathBuf,String> {
    let client = client()?;
    let mut response = client.get(format!("{task_url}/content")).bearer_auth(key)
        .timeout(Duration::from_secs(240)).send().map_err(|_| "Could not download the completed video. Query this job again to retry the download.")?;
    // Signed CDN redirects receive no customer authorization header.
    for _ in 0..3 {
        if !response.status().is_redirection() { break; }
        let url = response.headers().get(reqwest::header::LOCATION).and_then(|v|v.to_str().ok()).ok_or("Video download redirect has no URL.")?.to_owned();
        reference_url(&url)?;
        response = client.get(url).timeout(Duration::from_secs(240)).send().map_err(|_| "Could not download the video asset.")?;
    }
    if !response.status().is_success() {return Err(format!("Video content returned HTTP {}. Query this job to retry the download.",response.status().as_u16()));}
    if response.content_length().is_some_and(|n|n>VIDEO_LIMIT) { return Err("The video exceeds the 1 GB local download limit.".into()); }
    let expected_length = response.content_length();
    let workspace = fs::canonicalize(workspace).map_err(|_| "The video output workspace is unavailable.")?;
    let output = workspace.join("output").join("videos");
    fs::create_dir_all(&output).map_err(|_| "Could not create the video output directory.")?;
    if fs::canonicalize(&output).ok().as_ref()!=Some(&output) {return Err("Video output must remain inside the workspace.".into());}
    let final_path = output.join(format!("{id}.mp4"));
    if final_path.exists() { return Err("Video output already exists; it will not be overwritten.".into()); }
    let temporary = output.join(format!("{id}-{}.part",SEQUENCE.fetch_add(1,Ordering::Relaxed)));
    let result = (|| {
        let mut file = private_file(&temporary,true)?;
        let mut first = [0;12];
        response.read_exact(&mut first).map_err(|_| "Video content was incomplete.")?;
        if &first[4..8] != b"ftyp" {return Err("The content endpoint did not return an MP4 video.".into());}
        file.write_all(&first).map_err(|_| "Could not save video bytes.")?;
        let length = std::io::copy(&mut response.take(VIDEO_LIMIT), &mut file).map_err(|_| "Video download was interrupted; query this job to retry the download.")?+12;
        if length>VIDEO_LIMIT || length<128 {return Err("Video content has an invalid size.".into());}
        if expected_length.is_some_and(|n| n != length) { return Err("Video download was incomplete; query this job to retry the download.".into()); }
        file.sync_all().map_err(|_| "Could not persist the downloaded video.")?;
        drop(file);
        fs::rename(&temporary,&final_path).map_err(|_| "Could not finish saving the video.")?;
        Ok(final_path)
    })();
    if result.is_err() {let _=fs::remove_file(temporary);}
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc,Mutex};

    fn profile() -> Value {
        json!({"default_variant":"default","max_reference_items":12,"variants":[{
            "id":"default","method":"POST","path":"/videos","protocol":"openai-video",
            "defaults":{"duration":5,"resolution":"720p","aspect_ratio":"16:9"},
            "specifications_schema":{"properties":{"duration":{"type":"integer","minimum":4,"maximum":15},
                "resolution":{"type":"string","enum":["480p","720p"]},"aspect_ratio":{"type":"string","enum":["16:9","9:16"]},"audio":{"type":"boolean"}}},
            "parameter_bindings":{"duration":"duration","resolution":"resolution","aspect_ratio":"aspect_ratio","audio":"generate_audio"},
            "native_reference_inputs":[
                {"field":"images","transport":"url-array","roles":["reference_image"],"max_items":9},
                {"field":"reference_videos","transport":"url-array","roles":["reference_video"],"max_items":3},
                {"field":"reference_audios","transport":"url-array","roles":["reference_audio"],"max_items":3}]
        }]})
    }
    fn request() -> GenerateVideoRequest {
        serde_json::from_value(json!({"workspace_directory":"/unused","prompt":"A blue sphere moves slowly across a plain white surface."})).unwrap()
    }
    fn models_fixture() -> Vec<Value> {vec![json!({"model":"seedance-2.0","profile":profile()})]}

    #[test]
    fn current_sora_contract_keeps_nested_options_and_rejects_incompatible_variants() {
        let mut request=request();
        request.duration=Some(5);request.resolution=Some("720p".into());
        request.reference_images=vec!["https://assets.example/reference.png".into()];
        let native=json!({"protocol":"sora.video","method":"POST","operation":"create","path":"/v1/videos",
            "content_types":["application/json"],"defaults":{"duration":4,"metadata":{"aspect_ratio":"16:9"}},
            "request_schema":{"required":["model","prompt","duration","metadata"],"properties":{
                "model":{},"prompt":{},"duration":{"type":"integer","enum":[4,5]},
                "metadata":{"properties":{"resolution":{"type":"string","enum":["720p"]},"image_urls":{"type":"array"}}}}},
            "native_reference_inputs":[{"pointer":"/metadata/image_urls","role":"reference_image","transport":"url-array","max_items":1}]});
        let model=json!("doubao-seedance-official");
        let body=native_payload(&request,&model,&native,&LocalImages::new()).unwrap();
        assert_eq!(body["metadata"],json!({"aspect_ratio":"16:9","image_urls":request.reference_images,"resolution":"720p"}));
        assert_eq!(body["duration"],5);
        request.duration=Some(30);
        assert!(native_payload(&request,&model,&native,&LocalImages::new()).is_none());
    }

    #[test]
    fn receipt_is_bound_to_the_official_service_and_original_id() {
        let base=provider::API_BASE;
        assert_eq!(receipt_path(base,"job1",None).unwrap(),"/v1/videos/job1");
        assert_eq!(receipt_path(base,"job1",Some("/v1/tasks/job1")).unwrap(),"/v1/tasks/job1");
        for location in ["https://other.example/v1/videos/job1","/v1/videos/job2","/v1/tasks/job1?key=bad"] {
            assert!(receipt_path(base,"job1",Some(location)).is_err());
        }
    }

    #[test]
    fn multimodal_references_and_audio_keep_real_wire_names_and_order() {
        let mut req=request();
        req.reference_images=vec!["https://assets.example/second.png".into(),"https://assets.example/first.png".into()];
        req.reference_videos=vec!["https://assets.example/movement.mp4".into()];
        req.reference_audios=vec!["https://assets.example/rhythm.wav".into()];
        req.generate_audio=Some(true);
        let body=payload(&req,&models_fixture(),&LocalImages::new()).unwrap();
        assert_eq!(body["images"],json!(req.reference_images));
        assert_eq!(body["reference_videos"],json!(req.reference_videos));
        assert_eq!(body["reference_audios"],json!(req.reference_audios));
        assert_eq!(body["generate_audio"],true);
        assert!(body.get("audio").is_none());
        req.resolution=Some("1080p".into());assert!(payload(&req,&models_fixture(),&LocalImages::new()).is_err());
        req.resolution=None;req.duration=Some(30);assert!(payload(&req,&models_fixture(),&LocalImages::new()).is_err());
        req.duration=None;req.reference_images=vec!["https://assets.example/image.png".into();10];assert!(payload(&req,&models_fixture(),&LocalImages::new()).is_err());
    }
    #[test]
    fn local_attachments_and_unpublished_roles_are_not_silently_dropped() {
        let mut req=request();
        for path in ["C:\\images\\reference.png","/tmp/reference.mp4","data:image/png;base64,AAA","file:///tmp/audio.wav"] {
            req.reference_videos=vec![path.into()];
            assert!(validate_input(&req).is_err());
        }
        assert!(serde_json::from_value::<GenerateVideoRequest>(json!({"workspace_directory":"/tmp","prompt":"video prompt","first_image_url":"https://example.com/a.png"})).is_err());
    }

    struct Fixture {home:PathBuf,base:String,seen:Arc<Mutex<Vec<String>>>,stop:Arc<std::sync::atomic::AtomicBool>}
    impl Fixture {
        fn new(post_status:&'static str,post_body:&'static str) -> Self {
            Self::with_images(post_status, post_body, None)
        }
        fn with_images(post_status:&'static str,post_body:&'static str, expected_images: Option<Vec<String>>) -> Self {
            let home=std::env::temp_dir().join(format!("oceanway-video-test-{}-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),SEQUENCE.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&home).unwrap();
            let home=fs::canonicalize(home).unwrap();
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();
            let base=format!("http://{}/v1",listener.local_addr().unwrap());
            provider::video_fixture(&home,&base,"fixture-video-key");
            let seen=Arc::new(Mutex::new(Vec::new()));let requests=seen.clone();
            let stop=Arc::new(std::sync::atomic::AtomicBool::new(false));let stopped=stop.clone();
            std::thread::spawn(move || while !stopped.load(Ordering::SeqCst) {
                let Ok((mut socket,_))=listener.accept() else {std::thread::sleep(Duration::from_millis(5));continue;};
                // Windows accepted sockets inherit the listener's nonblocking mode.
                // Keep accept cancellable, but read each HTTP request in blocking mode.
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut bytes=Vec::new();let mut buffer=[0;4096];
                let header_end=loop {let n=socket.read(&mut buffer).unwrap();if n==0 {break 0;} bytes.extend_from_slice(&buffer[..n]);if let Some(p)=bytes.windows(4).position(|p|p==b"\r\n\r\n") {break p+4;}};
                if header_end==0 {continue;}
                let headers=String::from_utf8_lossy(&bytes[..header_end]).into_owned();
                let length=headers.lines().find_map(|line|line.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|n|n.parse::<usize>().ok())).unwrap_or(0);
                while bytes.len()<header_end+length {let n=socket.read(&mut buffer).unwrap();if n==0 {break;}bytes.extend_from_slice(&buffer[..n]);}
                let line=headers.lines().next().unwrap().to_owned();requests.lock().unwrap().push(line.clone());
                assert_eq!(headers.to_lowercase().contains("authorization: bearer fixture-video-key"),
                    !line.contains("/public/model-catalog/"));
                let (status,content,body)=if line.starts_with("GET /v1/models ") {("200 OK","application/json",json!({"data":[{"id":"seedance-2.0"}]}).to_string().into_bytes())}
                    else if line.contains("/model-catalog/summaries?") {("200 OK","application/json",json!({"success":true,"data":{"state":"summary","has_more":false,"items":[{"model_name":"seedance-2.0","model_type":"video","invocation_status":"available","supported_protocols":["openai-video"],"price_version":"p","capability_revision":"c","connection_revision":1}]}}).to_string().into_bytes())}
                    else if line.contains("/model-catalog/detail?") {("200 OK","application/json",json!({"success":true,"data":{"state":"detail","model_name":"seedance-2.0","price_version":"p","capability_revision":"c","connection_revision":1,"model":{"media_generation_profile":{"variants":[{"native_request_variant":{
                        "protocol":"sora.video","method":"POST","operation":"create","path":"/v1/videos",
                        "content_types":["application/json"],"defaults":{"duration":5,"metadata":{"aspect_ratio":"16:9"}},
                        "request_schema":{"required":["model","prompt","duration","metadata"],"properties":{"model":{},"prompt":{},"metadata":{"properties":{"image_urls":{"type":"array"}}},"duration":{}}},
                        "native_reference_inputs":[{"pointer":"/metadata/image_urls","role":"reference_image","transport":"url-array","max_items":3,"mime_types":["image/png","image/jpeg","image/webp"],"min_width":2,"max_width":256}]
                    }}]}}}}).to_string().into_bytes())}
                    else if line.starts_with("POST /v1/videos ") {
                        let mut metadata = json!({"aspect_ratio":"16:9"});
                        if let Some(expected) = &expected_images {
                            metadata["image_urls"] = json!(expected);
                        }
                        assert_eq!(serde_json::from_slice::<Value>(&bytes[header_end..header_end+length]).unwrap(),
                            json!({"prompt":request().prompt,"model":"seedance-2.0","duration":5,"metadata":metadata}));
                        (post_status,"application/json",post_body.as_bytes().to_vec())}
                    else if line.contains("/content ") {let mut mp4=vec![0;256];mp4[4..8].copy_from_slice(b"ftyp");("200 OK","video/mp4",mp4)}
                    else {("200 OK","application/json",br#"{"id":"task_fixture","status":"completed","progress":100}"#.to_vec())};
                let receipt = if line.starts_with("POST ") && status=="200 OK" {"Location: /v1/tasks/task_fixture\r\n"} else {""};
                write!(socket,"HTTP/1.1 {status}\r\n{receipt}Content-Type: {content}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();socket.write_all(&body).unwrap();
            });
            Self {home,base,seen,stop}
        }
        fn request(&self)->GenerateVideoRequest {let mut req=request();req.workspace_directory=self.home.to_string_lossy().into_owned();req}
    }
    impl Drop for Fixture {fn drop(&mut self){self.stop.store(true,Ordering::SeqCst);let _=fs::remove_dir_all(&self.home);}}

    #[test]
    fn previous_image_original_is_sent_once_in_order_without_a_hosted_upload() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 8).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let data = format!("data:{};base64,{}", "image/png", STANDARD.encode(&png));
        let expected = vec![data.clone(), "https://assets.example/existing.png".into(), data];
        let fixture = Fixture::with_images("200 OK", r#"{"id":"task_fixture","status":"queued"}"#, Some(expected));
        let home = fixture.home.join("app");
        fs::create_dir(&home).unwrap();
        provider::video_fixture(&home, &fixture.base, "fixture-video-key");
        let workspace = fixture.home.join("workspace");
        let dir = workspace.join("output/images/previous-job");
        fs::create_dir_all(&dir).unwrap();
        let image = dir.join("1.png");
        fs::write(&image, &png).unwrap();
        let mut req = request();
        req.workspace_directory = workspace.to_string_lossy().into_owned();
        let path = image.to_string_lossy().into_owned();
        req.reference_images = vec![path.clone(), "https://assets.example/existing.png".into(), path];
        let (job, submission) = prepare(&home, req.clone()).unwrap();
        let saved = fs::read_to_string(job_path(&home, &job.id).unwrap().join("job.json")).unwrap();
        assert!(!saved.contains(&STANDARD.encode(&png)));
        assert_eq!(job.reference_counts, [3,0,0]);
        for rule in [json!({"mime_types":["image/jpeg"]}), json!({"max_item_bytes":1}), json!({"max_total_bytes":1}), json!({"min_height":9}),
            json!({"max_aspect_ratio":0.5}), json!({"source_formats":["https-url"]})] {
            assert!(image_values(&req.reference_images, &submission.local, &rule).is_none());
        }
        fs::write(&image, b"not original").unwrap(); // do not reopen after prepare
        submission.run(&home, || false);
        assert_eq!(status(&home, &job.id).unwrap().task_id.as_deref(), Some("task_fixture"));
        assert!(prepare(&home, req.clone()).is_err());
        req.reference_images = vec![home.join("image-provider.json").to_string_lossy().into_owned()];
        assert!(prepare(&home, req).is_err());
        assert_eq!(fixture.seen.lock().unwrap().iter().filter(|s| s.starts_with("POST ")).count(), 1);
    }

    #[test]
    fn raw_and_data_uri_images_submit_in_order_without_a_url_or_local_file() {
        let mut state = 1u32;
        let image = image::RgbImage::from_fn(96, 96, |_, _| {
            image::Rgb(std::array::from_fn(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            }))
        });
        let image = image::DynamicImage::ImageRgb8(image);
        let mut inputs = Vec::new();
        let mut expected = Vec::new();
        for (format, mime) in [(image::ImageFormat::Png, "image/png"),
            (image::ImageFormat::Jpeg, "image/jpeg"), (image::ImageFormat::WebP, "image/webp")] {
            let mut raw = std::io::Cursor::new(Vec::new());
            image.write_to(&mut raw, format).unwrap();
            let encoded = STANDARD.encode(raw.get_ref());
            let uri = format!("data:{mime};base64,{encoded}");
            match format {
                image::ImageFormat::Png => {
                    assert!(encoded.len() > 8192);
                    inputs.push(encoded.trim_end_matches('=').to_owned());
                }
                image::ImageFormat::Jpeg => {
                    assert!(encoded.starts_with("/9j/"));
                    inputs.push(encoded);
                }
                _ => inputs.push(uri.clone()),
            }
            expected.push(uri);
        }
        let fixture = Fixture::with_images("200 OK", r#"{"id":"task_fixture","status":"queued"}"#, Some(expected));
        let mut req = fixture.request();
        req.reference_images = inputs.clone();
        let (job, submission) = prepare(&fixture.home, req).unwrap();
        assert_eq!(job.reference_counts, [3,0,0]);
        let record = job_path(&fixture.home, &job.id).unwrap().join("job.json");
        let saved = fs::read_to_string(&record).unwrap();
        assert!(inputs.iter().all(|encoded| !saved.contains(encoded)));
        submission.run(&fixture.home, || false);
        assert_eq!(status(&fixture.home, &job.id).unwrap().task_id.as_deref(), Some("task_fixture"));
        let saved = fs::read_to_string(record).unwrap();
        assert!(inputs.iter().all(|encoded| !saved.contains(encoded)));
        assert_eq!(fixture.seen.lock().unwrap().iter().filter(|s| s.starts_with("POST ")).count(), 1);
    }

    #[test]
    fn invalid_inline_images_fail_before_requests_and_respect_wire_formats() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 8).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let encoded = STANDARD.encode(png.get_ref());
        let fixture = Fixture::new("200 OK", "{}");
        for source in [format!("data:{};base64,{encoded}", "image/jpeg"),
            format!("data:{};base64,?", "image/png"), "YWJjZA==".into(), String::new(),
            "file:///tmp/x.png".into()] {
            let mut req = fixture.request();
            req.reference_images = vec![source];
            assert!(prepare(&fixture.home, req).is_err());
        }
        assert!(fixture.seen.lock().unwrap().is_empty());
        assert!(!fixture.home.join("video-jobs").exists());
        assert!(decode_reference(&encoded, None, png.get_ref().len()-1).is_err());
        let bytes = decode_reference(&encoded, None, png.get_ref().len()).unwrap();
        let images = LocalImages::from([(0, bytes)]);
        let slots = [String::new()];
        assert_eq!(image_values(&slots, &images, &json!({"source_formats":["base64"]})),
            Some(json!([encoded])));
        assert!(image_values(&slots, &images, &json!({"source_formats":["https-url"]})).is_none());
    }

    #[test]
    fn saved_task_resumes_download_without_another_paid_post_or_saved_key() {
        let fixture=Fixture::new("200 OK",r#"{"id":"task_fixture","status":"queued"}"#);
        let (job,submission)=prepare(&fixture.home,fixture.request()).unwrap();
        submission.run(&fixture.home,||false);
        assert_eq!(status(&fixture.home,&job.id).unwrap().task_id.as_deref(),Some("task_fixture"));
        refresh(&fixture.home,&job.id).unwrap();
        let done=status(&fixture.home,&job.id).unwrap();assert_eq!(done.status,"completed");
        assert_eq!(fs::metadata(done.output_path.unwrap()).unwrap().len(),256);
        refresh(&fixture.home,&job.id).unwrap();
        assert_eq!(fixture.seen.lock().unwrap().iter().filter(|s|s.starts_with("POST ")).count(),1);
        assert!(fixture.seen.lock().unwrap().iter().any(|s|s.starts_with("GET /v1/tasks/task_fixture ")));
        assert!(fixture.seen.lock().unwrap().iter().any(|s|s.starts_with("GET /v1/videos/task_fixture/content ")));
        let saved=fs::read_to_string(job_path(&fixture.home,&job.id).unwrap().join("job.json")).unwrap();assert!(!saved.contains("fixture-video-key"));
    }
    #[test]
    fn uncertain_receipt_is_never_reposted_and_changed_credentials_block_submission() {
        let fixture=Fixture::new("502 Bad Gateway",r#"{"error":"unavailable"}"#);
        let (job,submission)=prepare(&fixture.home,fixture.request()).unwrap();submission.run(&fixture.home,||false);
        assert_eq!(status(&fixture.home,&job.id).unwrap().status,"outcome_unknown");
        refresh(&fixture.home,&job.id).unwrap();
        let (second,submission)=prepare(&fixture.home,fixture.request()).unwrap();
        provider::fixture(&fixture.home,&fixture.base,"changed-key","fixture-image");submission.run(&fixture.home,||false);
        assert_eq!(status(&fixture.home,&second.id).unwrap().status,"failed");
        assert_eq!(fixture.seen.lock().unwrap().iter().filter(|s|s.starts_with("POST ")).count(),1);
    }
    #[test]
    fn recovery_never_submits_work_whose_agent_was_interrupted() {
        let fixture=Fixture::new("200 OK",r#"{"id":"unused"}"#);
        let (job,submission)=prepare(&fixture.home,fixture.request()).unwrap();
        drop(submission);refresh(&fixture.home,&job.id).unwrap();
        assert_eq!(status(&fixture.home,&job.id).unwrap().status,"interrupted");assert!(fixture.seen.lock().unwrap().is_empty());
    }
}
