//! CFG-A20/42/54: image bytes survive delivery limits and process/session restarts.
//! The only provider is a loopback fixture; no real credentials or paid requests.
use base64::{engine::general_purpose::STANDARD, Engine};
use oceanway_image_service_tests::oceanway_images;
use rmcp::{model::CallToolRequestParams, transport::TokioChildProcess, ServiceExt};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc},
    time::Duration,
};

struct Fixture {
    home: PathBuf,
    posts: Arc<AtomicUsize>,
    reads: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    server: Option<std::thread::JoinHandle<()>>,
}

impl Fixture {
    fn new() -> Self {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "Oceanway 图片 recovery {} {}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir(&home).unwrap();
        let home = std::fs::canonicalize(home).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}/custom/v1", listener.local_addr().unwrap());
        oceanway_images::configure_at(&home, &base, "fixture-preview-key", Some("gpt-image-fixture"), &["gpt-image-fixture".into()]).unwrap();
        let posts = Arc::new(AtomicUsize::new(0));
        let reads = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (p, r, s) = (posts.clone(), reads.clone(), stop.clone());
        let server = std::thread::spawn(move || {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(640, 480, |x, y| {
                image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8])
            })).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            let encoded = STANDARD.encode(bytes.into_inner());
            while !s.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    let mut byte = [0]; stream.read_exact(&mut byte).unwrap(); header.push(byte[0]);
                }
                let header = String::from_utf8(header).unwrap().to_lowercase();
                assert!(header.contains("authorization: bearer fixture-preview-key"));
                let response = if header.starts_with("get /custom/v1/models ") {
                    r.fetch_add(1, Ordering::SeqCst);
                    json!({"data":[{"id":"gpt-image-fixture","model_type":"image"}]})
                } else {
                    assert!(header.starts_with("post /custom/v1/images/generations "));
                    let length: usize = header.lines().find_map(|v| v.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                    let mut body = vec![0; length]; stream.read_exact(&mut body).unwrap();
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(body["n"], 1);
                    p.fetch_add(1, Ordering::SeqCst);
                    // Extra outputs are still real saved files, and all must be displayable.
                    let count = if body["prompt"] == "extra output fixture" { 2 } else { 1 };
                    json!({"data": (0..count).map(|_| json!({"b64_json":encoded})).collect::<Vec<_>>()})
                }.to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            }
        });
        Self { home, posts, reads, stop, server: Some(server) }
    }

    fn transport(&self) -> TokioChildProcess {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_oceanway-image-mcp-fixture"));
        command.arg("--image-mcp-stdio").env("OCEANWAY_CONFIG_HOME", &self.home)
            .env_remove("OCEANWAY_MCP_CHECK_ONLY").kill_on_drop(true);
        #[cfg(windows)] command.creation_flags(0x08000000);
        TokioChildProcess::new(command).unwrap()
    }

    async fn wait_saved(&self, id: &str, count: usize) {
        let path = self.home.join("output/images").join(id).join("manifest.json");
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Ok(raw) = std::fs::read(&path) {
                    if serde_json::from_slice::<Value>(&raw).unwrap()["job"]["completed"] == count { break; }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }).await.expect("fixture images must finish without polling");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.server.take().unwrap().join().unwrap();
        std::fs::remove_dir_all(&self.home).unwrap();
    }
}

fn call(name: &str, args: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_owned()).with_arguments(args.as_object().unwrap().clone())
}

fn check_previews(result: &rmcp::model::CallToolResult) -> Vec<String> {
    assert_ne!(result.is_error, Some(true));
    let value = job_value(&result);
    let delivered = value["previewDelivery"]["images"].as_array().expect("explicit preview delivery metadata");
    let wire = serde_json::to_value(&result.content).unwrap();
    let images: Vec<_> = wire.as_array().unwrap().iter().filter(|v| v["type"] == "image").collect();
    assert_eq!(images.len(), delivered.len());
    assert!(images.len() <= 4);
    if !images.is_empty() {
        assert!(result.structured_content.is_none());
        assert_eq!(wire[0]["type"], "image");
    }
    for image in images {
        assert_eq!(image["mimeType"], "image/png");
        let bytes = STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() > 0 && decoded.width() <= 256);
        assert!(decoded.height() > 0 && decoded.height() <= 256);
    }
    assert!(!value.to_string().contains("data:image/"));
    assert!(!serde_json::to_string(result).unwrap().contains("fixture-preview-key"));
    delivered.iter().map(|v| {
        let path = v["path"].as_str().unwrap();
        assert!(std::path::Path::new(path).is_absolute());
        assert!(std::path::Path::new(path).is_file());
        path.to_owned()
    }).collect()
}

#[tokio::test]
async fn completed_batch_returns_every_preview_and_reopens_without_provider_access() {
    let fixture = Fixture::new();
    let mut client = ().serve(fixture.transport()).await.unwrap();
    let generated = client.call_tool(call("generate_images", json!({"workspace_directory":fixture.home,"prompt":"preview recovery fixture","count":6}))).await.unwrap();
    let id = job_value(&generated)["id"].as_str().unwrap().to_owned();
    fixture.wait_saved(&id, 6).await;
    let mut paths = HashSet::new();
    for _ in 0..4 {
        let result = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0}))).await.unwrap();
        for path in check_previews(&result) { assert!(paths.insert(path), "ordinary polling must deduplicate"); }
        if job_value(&result)["previewDelivery"]["remaining"] == 0 { break; }
    }
    assert_eq!(paths.len(), 6, "a completed batch must not drop older previews");
    let duplicate = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0}))).await.unwrap();
    assert!(check_previews(&duplicate).is_empty());
    let refreshed = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0,"refresh_previews":true}))).await.unwrap();
    assert_eq!(check_previews(&refreshed).len(), 4, "same-session reopening explicitly restores previews");
    client.close_with_timeout(Duration::from_secs(5)).await.unwrap();

    let read_count = fixture.reads.load(Ordering::SeqCst);
    std::fs::remove_file(fixture.home.join("image-provider.json")).unwrap();
    let mut reopened = ().serve(fixture.transport()).await.unwrap();
    let mut restored = HashSet::new();
    for _ in 0..3 {
        let result = reopened.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0}))).await.unwrap();
        restored.extend(check_previews(&result));
        if job_value(&result)["previewDelivery"]["remaining"] == 0 { break; }
    }
    assert_eq!(restored, paths);
    assert_eq!(fixture.posts.load(Ordering::SeqCst), 6);
    assert_eq!(fixture.reads.load(Ordering::SeqCst), read_count, "restoring saved images needs no network or provider key");
    reopened.close_with_timeout(Duration::from_secs(5)).await.unwrap();
}

#[tokio::test]
async fn extra_outputs_have_previews_and_changed_files_never_repost() {
    let fixture = Fixture::new();
    let mut client = ().serve(fixture.transport()).await.unwrap();
    let generated = client.call_tool(call("generate_images", json!({"workspace_directory":fixture.home,"prompt":"extra output fixture","count":1}))).await.unwrap();
    let id = job_value(&generated)["id"].as_str().unwrap().to_owned();
    fixture.wait_saved(&id, 1).await;
    let result = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0}))).await.unwrap();
    let paths = check_previews(&result);
    assert_eq!(paths.len(), 2, "every original output needs its own preview");
    std::fs::write(&paths[0], b"changed file").unwrap();
    let result = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0,"refresh_previews":true}))).await.unwrap();
    assert!(check_previews(&result).is_empty());
    let value = job_value(&result);
    assert_eq!(value["items"][0]["status"], "integrity_failed");
    assert_eq!(value["items"][0]["retryBlocked"], true);
    assert_eq!(fixture.posts.load(Ordering::SeqCst), 1);
    client.close_with_timeout(Duration::from_secs(5)).await.unwrap();
}

#[tokio::test]
async fn missing_and_linked_originals_do_not_return_stale_previews_or_regenerate() {
    let fixture = Fixture::new();
    let mut client = ().serve(fixture.transport()).await.unwrap();
    let generated = client.call_tool(call("generate_images", json!({"workspace_directory":fixture.home,"prompt":"missing fixture","count":2}))).await.unwrap();
    let id = job_value(&generated)["id"].as_str().unwrap().to_owned();
    fixture.wait_saved(&id, 2).await;
    let result = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0}))).await.unwrap();
    let paths = check_previews(&result);
    assert_eq!(paths.len(), 2);
    let original = std::fs::read(&paths[0]).unwrap();
    for path in &paths { std::fs::remove_file(path).unwrap(); }
    #[cfg(unix)] {
        let outside = fixture.home.join("unrecorded.png");
        std::fs::write(&outside, original).unwrap();
        std::os::unix::fs::symlink(outside, &paths[1]).unwrap();
    }
    #[cfg(not(unix))] let _ = original;
    let result = client.call_tool(call("get_image_job", json!({"job_id":id,"wait_seconds":0,"refresh_previews":true}))).await.unwrap();
    assert!(check_previews(&result).is_empty());
    for item in job_value(&result)["items"].as_array().unwrap() {
        assert_eq!(item["status"], "integrity_failed");
        assert_eq!(item["retryBlocked"], true);
    }
    assert_eq!(fixture.posts.load(Ordering::SeqCst), 2);
    client.close_with_timeout(Duration::from_secs(5)).await.unwrap();
}

fn job_value(result: &rmcp::model::CallToolResult) -> serde_json::Value {
    if let Some(value) = &result.structured_content { return value.clone(); }
    result.content.iter().find_map(|block| match block {
        rmcp::model::ContentBlock::Text(text) => serde_json::from_str(&text.text).ok(),
        _ => None,
    }).expect("image replies preserve job JSON in text content")
}
