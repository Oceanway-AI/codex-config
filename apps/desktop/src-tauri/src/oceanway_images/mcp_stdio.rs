//! Local image-job MCP transport. Discovery never loads a provider or submits images.

use super::image_api::{ImageJob, ImageJobs, ImageTestRequest};
use super::McpCheck;
use super::video_api::{self, GenerateVideoRequest};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use image::{ImageFormat, ImageReader, Limits};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, JsonObject,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::schemars;
use rmcp::service::{QuitReason, RequestContext};
use rmcp::transport::{stdio, TokioChildProcess};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::time::{sleep, timeout, Instant};

const TOOL_NAMES: [&str; 8] = [
    "generate_images",
    "get_image_job",
    "cancel_image_job",
    "retry_image_job",
    "get_video_models",
    "generate_video",
    "get_video_job",
    "get_image_models",
];
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(250);
// The image engine allows 240 seconds per in-flight request; leave time to save.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(255);
const PREVIEW_SOURCE_LIMIT: usize = 512 * 1024;
const PREVIEW_BYTES_LIMIT: usize = 256 * 1024;
const RESPONSE_PREVIEW_LIMIT: usize = 512 * 1024;
const MAX_PREVIEWS: usize = 4;
const CHECK_ONLY_ENV: &str = "OCEANWAY_MCP_CHECK_ONLY";

fn is_video_tool(name: &str) -> bool {
    matches!(name, "get_video_models" | "generate_video" | "get_video_job")
}

fn video_enabled(home: &Path) -> bool {
    super::provider::read_provider_summary(home).is_ok_and(|p| p.video_enabled)
}

fn advertised_tools() -> Vec<Tool> {
    let enabled = super::app_home().is_ok_and(|home| video_enabled(&home));
    tools_for_site(enabled)
}

pub(crate) fn tools_for_site(video: bool) -> Vec<Tool> {
    tools().into_iter().filter(|t| video || !is_video_tool(&t.name)).collect()
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct GenerateArgs {
    /// Absolute current task working directory. Results are saved under output/images.
    workspace_directory: String,
    /// Shared generation or edit description for all slots. Required unless prompts is supplied.
    #[serde(default)]
    prompt: String,
    /// Ordered per-image descriptions for different subjects or styles; length must equal count.
    #[serde(default)]
    prompts: Vec<String>,
    /// Optional image model. Omit to use the image model saved in Oceanway Config.
    #[serde(default = "default_model")]
    model: String,
    /// Exact total number of images requested by the user, not a per-request limit; default 1.
    #[serde(default = "default_count")]
    #[schemars(range(min = 1))]
    count: usize,
    /// Requested output dimensions, such as 1024x1024, or auto. Default 1024x1024.
    #[serde(default = "default_size")]
    size: String,
    /// Ordered absolute paths to real original attachments or previous output images.
    /// Preserve order and duplicate roles. Never substitute descriptions for unavailable files.
    #[serde(default)]
    reference_paths: Vec<String>,
    /// Ordered real HTTPS URLs of reference images. For local attachments use reference_paths.
    #[serde(default)]
    reference_urls: Vec<String>,
}

impl GenerateArgs {
    fn validate(&self) -> Result<(), String> {
        if !Path::new(&self.workspace_directory).is_absolute() {
            return Err("workspace_directory must be an absolute directory path.".into());
        }
        if self
            .reference_paths
            .iter()
            .any(|path| !Path::new(path).is_absolute())
        {
            return Err("reference_paths must contain absolute paths to real image files.".into());
        }
        if self.count == 0 {
            return Err("count must be the positive total number of requested images.".into());
        }
        if self.prompts.is_empty() {
            if self.prompt.trim().is_empty() {
                return Err(
                    "Supply a generation or edit prompt, or one prompt per image slot.".into(),
                );
            }
        } else if self.prompts.len() != self.count
            || self.prompts.iter().any(|prompt| prompt.trim().is_empty())
        {
            return Err(
                "prompts must contain exactly count nonblank descriptions in output order.".into(),
            );
        }
        Ok(())
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    job_id: String,
    /// Wait for progress or completion: default 20 seconds, maximum 30. Zero returns immediately.
    #[serde(default = "default_wait_seconds")]
    #[schemars(range(min = 0, max = 30))]
    wait_seconds: u64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImageGetArgs {
    job_id: String,
    /// Wait for progress or completion: default 20 seconds, maximum 30. Zero returns immediately.
    #[serde(default = "default_wait_seconds")]
    #[schemars(range(min = 0, max = 30))]
    wait_seconds: u64,
    /// Re-display saved images even if this MCP session already returned their previews.
    /// Use once when reopening a job or when the user cannot see earlier images;
    /// continue pagination with false. Reads saved files only; never regenerates.
    #[serde(default)]
    refresh_previews: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct JobArgs {
    job_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

fn default_model() -> String {
    String::new()
}

fn default_count() -> usize {
    1
}

fn default_size() -> String {
    "1024x1024".into()
}

fn default_wait_seconds() -> u64 {
    20
}

fn tools() -> Vec<Tool> {
    let annotations = |read_only, idempotent, open_world| {
        ToolAnnotations::from_raw(
            None,
            Some(read_only),
            Some(false),
            Some(idempotent),
            Some(open_world),
        )
    };
    vec![
        Tool::new(
            TOOL_NAMES[0],
            "Create actual pictures, posters, visual assets, variations, or image edits when the \
             user asks for images to be made or changed. Uses the configured image provider. \
             Honor the requested model, total count, size, and ordered original reference files; \
             use the saved Oceanway image model, one image, and 1024x1024 when unspecified. For different \
             subjects or styles supply one prompt per output slot. Submit the entire requested \
             batch in one call with count instead of serial count=1 calls; the engine runs up to \
             two requests concurrently and fills free slots automatically. For edits pass uploaded local \
             attachments in reference_paths and real HTTPS image links in reference_urls. The service reads \
             the original files and sends their bytes using the selected model's protocol; never replace \
             them with text descriptions or invented URLs. If that endpoint rejects local files, report \
             the error instead of silently switching models or generating without the references. \
             Do not call for analysis-only or prompt-writing requests, or without a generation \
             or edit prompt. Requests may be charged. Poll get_image_job while running and \
             display each completed image as it becomes available, without waiting for the whole \
             batch; never silently resubmit paid requests. Show saved files inline in your reply \
             using Markdown images with the absolute paths (not only text links).",
            JsonObject::new(),
        )
        .with_input_schema::<GenerateArgs>()
        .with_annotations(annotations(false, false, true)),
        Tool::new(
            TOOL_NAMES[1],
            "Wait for and inspect an image job without submitting new image requests. \
             Waits 20 seconds by default, up to 30, and returns counts, saved output paths, \
             previews, request IDs, errors, and warnings. Progress changes can return early. \
             Display completed images while other images are still running. Poll while running. Paused or \
             interrupted jobs with an accepted remote task resume GET/download only. Saved images \
             restore previews after a restart without provider access. Use refresh_previews=true \
             once to show an earlier job again in the same session. If previewDelivery.remaining \
             is positive, call again with refresh_previews=false even when generation is completed. \
             Render each previewDelivery.images path inline as ![image](<absolute path>). \
             Unsent queued slots need an explicit retry. \
             Cancelling a pending poll also cancels the job's queued work.",
            JsonObject::new(),
        )
        .with_input_schema::<ImageGetArgs>()
        .with_annotations(annotations(true, true, false)),
        Tool::new(
            TOOL_NAMES[2],
            "Cancel queued image work. In-flight requests finish and are saved.",
            JsonObject::new(),
        )
        .with_input_schema::<JobArgs>()
        .with_annotations(annotations(false, true, false)),
        Tool::new(
            TOOL_NAMES[3],
            "Resume paused or interrupted image jobs, or retry unfinished indices, when the user \
             requests retrying. Successful images are retained; unsafe or uncertain outputs may \
             block retry. New attempts may incur charges; never retry automatically.",
            JsonObject::new(),
        )
        .with_input_schema::<JobArgs>()
        .with_annotations(annotations(false, false, true)),
        Tool::new(
            "get_video_models",
            "List video models available to the current Oceanway account. Image references accept standard Base64, image Data URIs, workspace paths or HTTPS URLs. Discovery does not generate or charge.",
            JsonObject::new(),
        ).with_input_schema::<EmptyArgs>().with_annotations(annotations(true, true, true)),
        Tool::new(
            "generate_video",
            "Generate one real video through Oceanway when the user asks for a video. Pass original image bytes directly as a standard Base64 string or an image Data URI in reference_images. For a previous get_image_job result you may pass the original absolute path in its workspace_directory. Image inputs can be mixed with HTTPS links in the requested order. Keep encoded images in tool arguments. Video and audio references use HTTPS URLs. Preserve @image1, @video1, @audio1 roles and honor model limits. Never drop or replace an unavailable reference with a description. Poll get_video_job for the output_path. Requests may be charged. Never repeat a failed or uncertain submission automatically. No cancellation API is available.",
            JsonObject::new(),
        ).with_input_schema::<GenerateVideoRequest>().with_annotations(annotations(false, false, true)),
        Tool::new(
            "get_video_job",
            "Query a saved Oceanway video job and download its completed video to output/videos. Works after Agent restart with the same Oceanway settings. Does not submit or retry generation. Waits up to 20 seconds by default (maximum 30); poll while preparing, submitting, queued, in_progress or downloading. If outcome_unknown or interrupted, check the account task history and ask before starting a new paid request. A download/query error can be retried by polling the same job.",
            JsonObject::new(),
        ).with_input_schema::<GetArgs>().with_annotations(annotations(true, true, true)),
        Tool::new(
            "get_image_models",
            "Query all image models currently available to the user's Oceanway account, plus the saved default model. Use this when the user wants to choose or switch image models. Pass the chosen model ID to generate_images; omit it to use the default. This only reads the model catalog and never generates images or returns credentials.",
            JsonObject::new(),
        ).with_input_schema::<EmptyArgs>().with_annotations(annotations(true, true, true)),
    ]
}

#[derive(Default)]
struct Session {
    discovery_only: bool,
    closing: AtomicBool,
    operations: AtomicUsize,
    // Includes reported preview failures so one unavailable file cannot starve
    // later outputs. Explicit refresh retries delivery, never generation.
    previews_sent: Mutex<HashSet<(String, usize, usize)>>,
}

type CancellationGuard = Arc<dyn Fn() -> bool + Send + Sync>;

fn pending_cancellation(
    cancelled: impl Fn() -> bool + Send + Sync + 'static,
) -> (Arc<AtomicBool>, CancellationGuard) {
    let active = Arc::new(AtomicBool::new(true));
    let pending = active.clone();
    (
        active,
        Arc::new(move || cancelled() && pending.load(Ordering::SeqCst)),
    )
}

struct Operation(Arc<Session>);

impl Operation {
    fn new(session: Arc<Session>) -> Self {
        session.operations.fetch_add(1, Ordering::SeqCst);
        Self(session)
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        self.0.operations.fetch_sub(1, Ordering::SeqCst);
    }
}

struct DisconnectReader<R> {
    inner: R,
    jobs: ImageJobs,
    session: Arc<Session>,
    disconnected: bool,
}

impl<R: AsyncRead + Unpin> AsyncRead for DisconnectReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let remaining = buffer.remaining();
        let filled = buffer.filled().len();
        let result = Pin::new(&mut this.inner).poll_read(context, buffer);
        let disconnected = matches!(&result, Poll::Ready(Err(_)))
            || (remaining > 0
                && matches!(&result, Poll::Ready(Ok(())))
                && buffer.filled().len() == filled);
        if disconnected && !this.disconnected {
            this.disconnected = true;
            this.session.closing.store(true, Ordering::SeqCst);
            if this.session.discovery_only {
                return result;
            }
            let jobs = this.jobs.clone();
            let guard = Operation::new(this.session.clone());
            // Stop queued charges at EOF, before rmcp's response-drain grace.
            let _ = tokio::task::spawn_blocking(move || {
                jobs.cancel_all();
                drop(guard);
            });
        }
        result
    }
}

#[derive(Clone)]
struct ImageMcp {
    jobs: ImageJobs,
    session: Arc<Session>,
}

impl ImageMcp {
    fn new(jobs: ImageJobs) -> Self {
        Self {
            jobs,
            session: Arc::default(),
        }
    }

    async fn video_dispatch(&self, name: &str, arguments: JsonObject, context: RequestContext<RoleServer>) -> Result<CallToolResult,String> {
        let jobs = self.jobs.clone();
        let home = blocking(move || jobs.home()).await?;
        match name {
            "get_image_models" => {
                let _: EmptyArgs = parse(arguments)?;
                let value = blocking(move || super::provider::image_models(&home)).await?;
                Ok(CallToolResult::structured(value))
            }
            "get_video_models" => {
                let _: EmptyArgs = parse(arguments)?;
                let guard = Operation::new(self.session.clone());
                let value = blocking(move || { let result=video_api::models(&home); drop(guard); result }).await?;
                Ok(CallToolResult::structured(value))
            }
            "generate_video" => {
                let request: GenerateVideoRequest = parse(arguments)?;
                if context.ct.is_cancelled() || self.session.closing.load(Ordering::SeqCst) { return Err("Video request was cancelled before submission.".into()); }
                let directory = home.clone();
                let (job,submission) = blocking(move || video_api::prepare(&directory,request)).await?;
                let ct=context.ct.clone();
                let (active,cancelled)=pending_cancellation(move ||ct.is_cancelled());
                let guard=Operation::new(self.session.clone());
                let session=self.session.clone();
                std::thread::spawn(move || {
                    submission.run(&home,||session.closing.load(Ordering::SeqCst)||cancelled());
                    drop(guard);
                });
                let result=CallToolResult::structured(serde_json::to_value(job).map_err(|_|"Could not render video job.")?);
                active.store(false,Ordering::SeqCst);
                Ok(result)
            }
            "get_video_job" => {
                let args: GetArgs=parse(arguments)?;
                if args.wait_seconds>30 {return Err("wait_seconds must be between 0 and 30.".into());}
                let directory=home.clone(); let id=args.job_id.clone();
                let baseline=blocking(move ||video_api::status(&directory,&id)).await?;
                let directory=home.clone(); let id=args.job_id.clone();
                let guard=Operation::new(self.session.clone());
                std::thread::spawn(move || {let _=video_api::refresh(&directory,&id);drop(guard);});
                let started=Instant::now();
                let baseline=serde_json::to_value(baseline).map_err(|_|"Could not render video job.")?;
                loop {
                    let directory=home.clone(); let id=args.job_id.clone();
                    let job=blocking(move ||video_api::status(&directory,&id)).await?;
                    let done=matches!(job.status.as_str(),"completed"|"failed"|"interrupted"|"outcome_unknown"|"cancelled");
                    let value=serde_json::to_value(job).map_err(|_|"Could not render video job.")?;
                    if done || value!=baseline || started.elapsed()>=Duration::from_secs(args.wait_seconds) {return Ok(CallToolResult::structured(value));}
                    tokio::select! {
                        _=context.ct.cancelled()=>return Ok(CallToolResult::structured(value)),
                        _=sleep(Duration::from_millis(250))=>{}
                    }
                }
            }
            _=>Err("Unknown video tool.".into())
        }
    }

    async fn mutate<F>(&self, operation: F) -> Result<ImageJob, String>
    where
        F: FnOnce(ImageJobs) -> Result<ImageJob, String> + Send + 'static,
    {
        let jobs = self.jobs.clone();
        let guard = Operation::new(self.session.clone());
        blocking(move || {
            if guard.0.closing.load(Ordering::SeqCst) {
                return Err("The image server is shutting down.".into());
            }
            let result = operation(jobs);
            drop(guard);
            result
        })
        .await
    }

    async fn cancel_job(&self, id: String) -> Result<ImageJob, String> {
        let jobs = self.jobs.clone();
        blocking(move || jobs.cancel(&id)).await
    }

    async fn generate(
        &self,
        args: GenerateArgs,
        cancelled: CancellationGuard,
    ) -> Result<ImageJob, String> {
        if cancelled() {
            return Err("The image request was cancelled before submission.".into());
        }
        args.validate()?;
        self.mutate(move |jobs| {
            let workspace = absolute_workspace(&args.workspace_directory)?;
            let request = ImageTestRequest {
                model: args.model,
                prompt: args.prompt,
                prompts: args.prompts,
                count: args.count,
                size: args.size,
                reference_paths: args.reference_paths,
                reference_urls: args.reference_urls,
            };
            jobs.start_guarded(request, Some(&workspace), true, cancelled)
        })
        .await
    }

    async fn retry(&self, args: JobArgs, cancelled: CancellationGuard) -> Result<ImageJob, String> {
        if cancelled() {
            return Err("The retry was cancelled before submission.".into());
        }
        self.mutate(move |jobs| jobs.retry_guarded(&args.job_id, cancelled))
            .await
    }

    async fn poll(&self, args: &GetArgs) -> Result<ImageJob, String> {
        let started = Instant::now();
        let status = || {
            let jobs = self.jobs.clone();
            let id = args.job_id.clone();
            blocking(move || jobs.status(&id))
        };
        let mut job = timeout(Duration::from_secs(30), status())
            .await
            .map_err(|_| "The image job status lookup timed out.")??;
        if args.wait_seconds == 0 || terminal(&job) || has_new_outputs(&job, &self.session)? {
            return Ok(job);
        }
        let baseline = progress(&job);
        let deadline = started + Duration::from_secs(args.wait_seconds);
        loop {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline) => return Ok(job),
                _ = sleep(POLL_INTERVAL) => {}
            }
            // Include a potentially contended registry read in the poll deadline.
            job = match tokio::time::timeout_at(deadline, status()).await {
                Ok(result) => result?,
                Err(_) => return Ok(job),
            };
            if terminal(&job) || progress(&job) != baseline {
                return Ok(job);
            }
        }
    }

    async fn get(
        &self,
        args: GetArgs,
        context: RequestContext<RoleServer>,
    ) -> Result<ImageJob, String> {
        if args.wait_seconds > 30 {
            return Err("wait_seconds must be between 0 and 30.".into());
        }
        // Keep this select inside the request. rmcp also cancels context.ct after
        // a normal response, so no watcher may outlive this method.
        tokio::select! {
            biased;
            _ = context.ct.cancelled() => self.cancel_job(args.job_id.clone()).await,
            result = self.poll(&args) => result,
        }
    }

    async fn dispatch(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        if self.session.discovery_only {
            return tool_error(
                "Image calls are disabled during the non-billing MCP discovery check.".into(),
            );
        }
        if is_video_tool(&request.name) && !super::app_home().is_ok_and(|home| video_enabled(&home)) {
            return tool_error("Unknown image tool.".into());
        }
        if matches!(request.name.as_ref(),"get_image_models"|"get_video_models"|"generate_video"|"get_video_job") {
            return self.video_dispatch(request.name.as_ref(),request.arguments.unwrap_or_default(),context)
                .await.unwrap_or_else(tool_error);
        }
        let ct = context.ct.clone();
        let (active, cancelled) = pending_cancellation(move || ct.is_cancelled());
        let arguments = request.arguments.unwrap_or_default();
        let mut refresh_previews = false;
        let result = match request.name.as_ref() {
            "generate_images" => match parse(arguments) {
                Ok(args) => self.generate(args, cancelled.clone()).await,
                Err(message) => Err(message),
            },
            "get_image_job" => match parse::<ImageGetArgs>(arguments) {
                Ok(args) => {
                    refresh_previews = args.refresh_previews;
                    self.get(GetArgs { job_id: args.job_id, wait_seconds: args.wait_seconds }, context).await
                }
                Err(message) => Err(message),
            },
            "cancel_image_job" => match parse::<JobArgs>(arguments) {
                Ok(args) => self.cancel_job(args.job_id).await,
                Err(message) => Err(message),
            },
            "retry_image_job" => match parse(arguments) {
                Ok(args) => self.retry(args, cancelled.clone()).await,
                Err(message) => Err(message),
            },
            _ => Err("Unknown image tool.".into()),
        };
        let job_id = result.as_ref().ok().map(|job| job.id.clone());
        let response = match result {
            Ok(job) => {
                let session = self.session.clone();
                match blocking(move || render_job_with_refresh(job, &session, refresh_previews)).await {
                    Ok(result) => result,
                    Err(message) => tool_error(message),
                }
            }
            Err(message) => tool_error(message),
        };
        if cancelled() {
            if let Some(id) = job_id {
                // Rendering is not acknowledgement. A cancelled response must
                // not suppress its previews on the next successful poll.
                if let Ok(mut sent) = self.session.previews_sent.lock() {
                    sent.retain(|(job_id, _, _)| job_id != &id);
                }
                let _ = self.cancel_job(id).await;
            }
            // Keep the engine predicate armed if cancellation raced with rendering.
            return tool_error("The image tool request was cancelled.".into());
        }
        // rmcp cancels ct on normal completion too. Disarm only after rendering,
        // with no await before returning, so durable queued work survives that event.
        active.store(false, Ordering::SeqCst);
        response
    }
}

impl ServerHandler for ImageMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        advertised_tools().into_iter().find(|tool| tool.name == name)
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.and_then(|params| params.cursor).is_some() {
            return Err(ErrorData::invalid_params("Invalid tools cursor.", None));
        }
        let mut result = ListToolsResult::default();
        result.tools = advertised_tools();
        // Current DeepSeek Harness requires explicit MCP list-cache metadata.
        // Do not let a client keep tool schemas across application updates.
        result.ttl_ms = Some(0);
        result.cache_scope = Some(rmcp::model::CacheScope::Private);
        Ok(result)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(self.dispatch(request, context).await.into())
    }
}

fn parse<T: DeserializeOwned>(arguments: JsonObject) -> Result<T, String> {
    // Serde errors can quote caller-supplied values. Never return them verbatim.
    serde_json::from_value(serde_json::Value::Object(arguments))
        .map_err(|_| "Invalid media tool arguments. Use the advertised input schema.".into())
}

fn tool_error(message: String) -> CallToolResult {
    CallToolResult::structured_error(json!({ "error": message }))
}

async fn blocking<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|_| "The local image operation could not finish.")?
}

fn absolute_workspace(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if !path.is_absolute() {
        return Err("workspace_directory must be an absolute directory path.".into());
    }
    let path = std::fs::canonicalize(path).map_err(|_| "workspace_directory is not accessible.")?;
    if !path.is_dir() {
        return Err("workspace_directory must be a directory.".into());
    }
    Ok(path)
}

fn terminal(job: &ImageJob) -> bool {
    matches!(
        job.status.as_str(),
        "completed"
            | "completed_with_warnings"
            | "partial"
            | "failed"
            | "cancelled"
            | "paused"
            | "interrupted"
    )
}

fn progress(job: &ImageJob) -> (String, usize, usize, usize, usize, bool, bool, bool) {
    // Lease renewal changes lease_remaining_ms on every read; it is not progress.
    (
        job.status.clone(),
        job.completed,
        job.failed,
        job.cancelled,
        job.outcome_unknown,
        job.paused,
        job.recovered,
        job.count_mismatch,
    )
}

fn thumbnail(data_url: &str) -> Option<String> {
    if data_url.len() > PREVIEW_SOURCE_LIMIT {
        return None;
    }
    let encoded = data_url.strip_prefix("data:image/png;base64,")?;
    let bytes = STANDARD.decode(encoded).ok()?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?.thumbnail(256, 256);
    let mut output = Cursor::new(Vec::new());
    decoded.write_to(&mut output, ImageFormat::Png).ok()?;
    if output.get_ref().len() > PREVIEW_BYTES_LIMIT {
        return None;
    }
    Some(STANDARD.encode(output.into_inner()))
}

#[cfg(test)]
fn render_job(job: ImageJob, session: &Session) -> Result<CallToolResult, String> {
    render_job_with_refresh(job, session, false)
}

fn render_job_with_refresh(mut job: ImageJob, session: &Session, refresh: bool) -> Result<CallToolResult, String> {
    let mut images = Vec::new();
    let mut delivered = Vec::new();
    let mut errors = Vec::new();
    let mut handled = Vec::new();
    let mut bytes = 0;
    let mut sent = session
        .previews_sent
        .lock()
        .map_err(|_| "Could not prepare image previews.")?;
    if refresh {
        sent.retain(|(job_id, _, _)| job_id != &job.id);
    }
    for item in &mut job.items {
        let preview = item.preview_data_url.take();
        if item.status != "succeeded" { continue; }
        for (position, output) in item.outputs.iter().enumerate() {
            let identity = (job.id.clone(), item.index, position);
            if sent.contains(&identity) || handled.len() >= MAX_PREVIEWS { continue; }
            // The bounded in-memory cache is only an optimization. Old outputs,
            // extra outputs and recovered manifests rebuild from verified files.
            let cached = if position == 0 { preview.as_deref().and_then(thumbnail) } else { None };
            let data = cached.map(Ok).unwrap_or_else(|| {
                super::image_api::restore_output_preview(Path::new(&job.output_directory), item, position)
                    .and_then(|preview| thumbnail(&preview).ok_or_else(|| "Could not encode the saved image preview.".into()))
            });
            match data {
                Ok(data) if bytes + data.len() <= RESPONSE_PREVIEW_LIMIT => {
                    bytes += data.len();
                    images.push(ContentBlock::image(data, "image/png"));
                    delivered.push(json!({"index":item.index,"outputIndex":position,"path":output.path}));
                }
                Ok(_) => continue,
                Err(message) => errors.push(json!({"index":item.index,"outputIndex":position,"message":message})),
            }
            handled.push(identity);
        }
    }
    let remaining = job.items.iter().filter(|item| item.status == "succeeded")
        .flat_map(|item| (0..item.outputs.len()).map(move |position| (item.index, position)))
        .filter(|(index, position)| {
            let key = (job.id.clone(), *index, *position);
            !sent.contains(&key) && !handled.contains(&key)
        }).count();
    // The engine owns credential redaction. Preserve its diagnostic evidence;
    // only remove duplicated preview data URLs from the structured job.
    let mut value = serde_json::to_value(job).map_err(|_| "Could not serialize the image job.")?;
    value["previewDelivery"] = json!({"images":delivered,"remaining":remaining,"errors":errors});
    value["displayInstructions"] = json!("Show each saved image inline using its absolute path: ![image](<absolute path>). Do not return only a text link or Base64 text. Keep polling this job while running or previewDelivery.remaining > 0. Use refresh_previews=true once when reopening or re-displaying; then false for further pages. A preview error never requires a new generation request.");
    let mut result = CallToolResult::structured(value);
    if !images.is_empty() {
        // Codex prioritizes structuredContent over content[] and can discard
        // images when both are present (openai/codex#10334). Keep the complete
        // job JSON in its text block, with standard PNG blocks first for hosts
        // that only display a leading image. Text-only replies keep both forms.
        result.structured_content = None;
        images.extend(result.content);
        result.content = images;
    }
    sent.extend(handled);
    Ok(result)
}

fn has_new_outputs(job: &ImageJob, session: &Session) -> Result<bool, String> {
    let delivered = session
        .previews_sent
        .lock()
        .map_err(|_| "Could not inspect delivered image results.")?;
    Ok(job.items.iter().any(|item| {
        item.status == "succeeded"
            && item.path.is_some()
            && (0..item.outputs.len()).any(|position| !delivered.contains(&(job.id.clone(), item.index, position)))
    }))
}

async fn shutdown(server: &ImageMcp) -> Result<(), String> {
    server.session.closing.store(true, Ordering::SeqCst);
    if server.session.discovery_only {
        return Ok(());
    }
    let drain = async {
        let mut previous_submissions = true;
        loop {
            let submissions = server.session.operations.load(Ordering::SeqCst) != 0;
            let cancel_queued = submissions || previous_submissions;
            let jobs = server.jobs.clone();
            let active = blocking(move || {
                if cancel_queued {
                    jobs.cancel_all();
                }
                Ok(jobs.has_active_requests())
            })
            .await?;
            if !active && server.session.operations.load(Ordering::SeqCst) == 0 {
                return Ok::<(), String>(());
            }
            previous_submissions = submissions;
            sleep(POLL_INTERVAL).await;
        }
    };
    timeout(SHUTDOWN_TIMEOUT, drain).await.map_err(|_| {
        "Image shutdown timed out while waiting for in-flight requests to save.".to_owned()
    })?
}

pub async fn serve_stdio() -> Result<(), String> {
    let server = if std::env::var_os(CHECK_ONLY_ENV).as_deref() == Some(std::ffi::OsStr::new("1")) {
        // Validate only the explicit directory. A configuration-time discovery
        // check must not recover, claim, rewrite, or cancel existing image jobs.
        let _ = super::app_home()?;
        ImageMcp {
            jobs: ImageJobs::default(),
            session: Arc::new(Session {
                discovery_only: true,
                ..Session::default()
            }),
        }
    } else {
        // Normal Agent use recovers owned manifests without loading credentials
        // or sending HTTP; explicit generate/retry calls start paid work.
        let jobs = blocking(|| ImageJobs::with_home(super::app_home()?)).await?;
        ImageMcp::new(jobs)
    };
    let (input, output) = stdio();
    let input = DisconnectReader {
        inner: input,
        jobs: server.jobs.clone(),
        session: server.session.clone(),
        disconnected: false,
    };
    let result = match server.clone().serve((input, output)).await {
        Ok(service) => match service.waiting().await {
            Ok(QuitReason::Closed | QuitReason::Cancelled) => Ok(()),
            _ => Err("The image MCP service stopped unexpectedly.".to_owned()),
        },
        Err(_) => Err("Could not initialize the image MCP service.".to_owned()),
    };
    // Run this even after failed initialization or transport failure.
    let drained = shutdown(&server).await;
    result.and(drained)
}

fn all_tools_available(tools: &[Tool], video: bool) -> bool {
    tools.len() == (if video { 8 } else { 5 }) && TOOL_NAMES
        .iter().filter(|name| video || !is_video_tool(name))
        .all(|name| tools.iter().any(|tool| tool.name.as_ref() == *name))
}

pub async fn check(executable: &Path, home: &Path) -> Result<McpCheck, String> {
    let mut command = tokio::process::Command::new(executable);
    command
        .arg("--image-mcp-stdio")
        .env("OCEANWAY_CONFIG_HOME", home)
        .env(CHECK_ONLY_ENV, "1")
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let transport = TokioChildProcess::new(command)
        .map_err(|_| "Could not start the image MCP runtime.".to_owned())?;
    let mut client = timeout(HANDSHAKE_TIMEOUT, ().serve(transport))
        .await
        .map_err(|_| "The image MCP initialization timed out.".to_owned())?
        .map_err(|_| "The image MCP initialization failed.".to_owned())?;
    let listed = timeout(HANDSHAKE_TIMEOUT, client.list_all_tools()).await;
    let closed = client.close_with_timeout(Duration::from_secs(10)).await;
    let tools = listed
        .map_err(|_| "The image MCP tool discovery timed out.".to_owned())?
        .map_err(|_| "The image MCP tool discovery failed.".to_owned())?;
    if !matches!(closed, Ok(Some(_))) {
        return Err("The image MCP check could not close its runtime cleanly.".into());
    }
    let mut status = McpCheck {
        tools_available: all_tools_available(&tools, video_enabled(home)),
        message: String::new(),
    };
    status.message = if status.tools_available {
        "The configured media tools are available. No generation request was sent."
    } else {
        "Image MCP initialized, but one or more required image tools are missing."
    }
    .into();
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::super::image_api::{ImageItem, ImageOutput};
    use super::*;

    fn job_value(result: &CallToolResult) -> serde_json::Value {
        if let Some(value) = &result.structured_content { return value.clone(); }
        result.content.iter().find_map(|block| match block {
            ContentBlock::Text(text) => serde_json::from_str(&text.text).ok(),
            _ => None,
        }).expect("image responses preserve the complete job JSON text")
    }

    fn sample_job() -> ImageJob {
        ImageJob {
            id: "test-job".into(),
            status: "completed".into(),
            model: default_model(),
            mode: "generate".into(),
            total: 1,
            completed: 1,
            failed: 0,
            cancelled: 0,
            items: vec![ImageItem {
                index: 1,
                status: "succeeded".into(),
                path: Some("image.png".into()),
                preview_data_url: None,
                error: None,
                request_id: None,
                elapsed_ms: None,
                warning: None,
                additional_paths: vec![],
                width: Some(1024),
                height: Some(1024),
                sha256: Some("0".repeat(64)),
                outputs: vec![ImageOutput {
                    path: "image.png".into(),
                    width: 1024,
                    height: 1024,
                    sha256: "0".repeat(64),
                    bytes: 128,
                }],
                count_mismatch: false,
                retry_blocked: false,
                post_started: true,
                remote_task: None,
            }],
            message: String::new(),
            output_directory: "output/images/test-job".into(),
            reference_paths: vec![],
            reference_urls: vec![],
            reference_hashes: vec![],
            warnings: vec![],
            count_mismatch: false,
            persistence_error: None,
            paused: false,
            leased: true,
            recovered: false,
            outcome_unknown: 0,
            lease_remaining_ms: Some(120_000),
        }
    }

    #[test]
    fn metadata_has_exact_tools_and_no_credentials() {
        let tools = tools();
        assert_eq!(tools.len(), TOOL_NAMES.len());
        assert!(all_tools_available(&tools, true));
        for count in 0..TOOL_NAMES.len() {
            assert!(!all_tools_available(&tools[..count], true));
        }
        let metadata = serde_json::to_string(&tools).unwrap().to_lowercase();
        for forbidden in [
            "api_key",
            "apikey",
            "authorization",
            "password",
            "bearer",
            "token",
        ] {
            assert!(!metadata.contains(forbidden), "{forbidden}");
        }
        let schema = serde_json::to_value(&tools[0].input_schema).unwrap();
        assert_eq!(schema["required"], json!(["workspace_directory"]));
        assert_eq!(schema["properties"]["model"]["default"], "");
        assert_eq!(schema["properties"]["count"]["default"], 1);
        assert_eq!(schema["properties"]["size"]["default"], "1024x1024");
        assert!(schema["properties"].get("reference_paths").is_some());
        assert!(schema["properties"].get("references").is_none());
        assert!(schema["properties"].get("workspace").is_none());
        assert!(schema["properties"].get("prompts").is_some());
        assert_eq!(schema["additionalProperties"], false);
        let poll = serde_json::to_value(&tools[1].input_schema).unwrap();
        assert_eq!(poll["properties"]["wait_seconds"]["default"], 20);
        assert_eq!(poll["properties"]["wait_seconds"]["maximum"], 30);
        for intent in [
            "pictures",
            "posters",
            "visual assets",
            "variations",
            "image edits",
        ] {
            assert!(tools[0].description.as_deref().unwrap().contains(intent));
        }
    }

    #[test]
    fn defaults_and_parse_failures_do_not_echo_secrets() {
        let args: GenerateArgs =
            serde_json::from_value(json!({"workspace_directory": "/workspace"})).unwrap();
        assert_eq!(args.count, 1);
        assert!(args.reference_paths.is_empty());
        assert!(args.prompt.is_empty());
        assert!(args.prompts.is_empty());
        let arguments = json!({"job_id": "x", "wait_seconds": "sk-do-not-echo"})
            .as_object()
            .unwrap()
            .clone();
        let error = parse::<GetArgs>(arguments).err().unwrap();
        assert!(!error.contains("sk-do-not-echo"));
        let unknown = json!({
            "workspace_directory": "/workspace",
            "api_key": "sk-do-not-echo",
            "unknown-sk-do-not-echo": "hidden"
        })
        .as_object()
        .unwrap()
        .clone();
        let error = parse::<GenerateArgs>(unknown).err().unwrap();
        assert!(!error.contains("sk-do-not-echo"));
        assert!(!error.contains("api_key"));
        let poll: GetArgs = serde_json::from_value(json!({"job_id": "x"})).unwrap();
        assert_eq!(poll.wait_seconds, 20);
        assert!(absolute_workspace("relative/workspace").is_err());
    }

    #[test]
    fn references_require_absolute_paths_and_preserve_order_and_duplicate_roles() {
        let workspace = std::env::temp_dir();
        let first = workspace
            .join("original.png")
            .to_string_lossy()
            .into_owned();
        let second = workspace
            .join("previous-output.png")
            .to_string_lossy()
            .into_owned();
        let paths = vec![first.clone(), second, first];
        let mut args: GenerateArgs = serde_json::from_value(json!({
            "workspace_directory": workspace,
            "prompt": "Create a poster using the ordered references.",
            "reference_paths": paths,
        }))
        .unwrap();
        args.validate().unwrap();
        assert_eq!(args.reference_paths, paths);
        args.reference_paths[0] = "relative.png".into();
        assert!(args.validate().unwrap_err().contains("absolute"));
        args.reference_paths.clear();
        args.prompt.clear();
        assert!(args.validate().unwrap_err().contains("prompt"));
        args.prompts = vec!["First style".into(), "Second style".into()];
        assert!(args.validate().is_err());
        args.count = 2;
        args.validate().unwrap();
    }

    #[test]
    fn previews_are_bounded_deduplicated_and_absent_from_structured_json() {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(512, 512)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let mut job = sample_job();
        job.items[0].preview_data_url = Some(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(png.into_inner())
        ));
        job.items[0].error = Some("Additional output could not be decoded.".into());
        job.items[0].warning = Some("Expected one image; provider returned two.".into());
        job.items[0].request_id = Some("req-sanitized-123".into());
        job.items[0].count_mismatch = true;
        job.count_mismatch = true;
        job.warnings = vec!["Expected one image; provider returned two.".into()];
        job.persistence_error = Some("Could not save updated manifest.".into());
        job.message = "Result count mismatch. Saved images are retained. [REDACTED]".into();
        job.status = "completed_with_warnings".into();
        let mut expected = job.clone();
        expected.items[0].preview_data_url = None;
        let expected = serde_json::to_value(expected).unwrap();
        let session = Session::default();
        let first = render_job(job.clone(), &session).unwrap();
        assert_eq!(first.content.len(), 2);
        let ContentBlock::Image(preview) = &first.content[0] else {
            panic!("missing preview")
        };
        let bytes = STANDARD.decode(&preview.data).unwrap();
        assert!(bytes.len() <= PREVIEW_BYTES_LIMIT);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() <= 256 && decoded.height() <= 256);
        let json = serde_json::to_string(&first).unwrap();
        assert!(!json.contains("previewDataUrl"));
        assert!(first.structured_content.is_none(), "structuredContent shadows images in Codex");
        let mut actual = job_value(&first);
        assert_eq!(actual.as_object_mut().unwrap().remove("previewDelivery").unwrap(),
            json!({"images":[{"index":1,"outputIndex":0,"path":"image.png"}],"remaining":0,"errors":[]}));
        assert!(actual.as_object_mut().unwrap().remove("displayInstructions").unwrap()
            .as_str().unwrap().contains("refresh_previews=true"));
        assert_eq!(actual, expected);
        assert_eq!(render_job(job, &session).unwrap().content.len(), 1);
        assert!(thumbnail(&"x".repeat(PREVIEW_SOURCE_LIMIT + 1)).is_none());
        assert!(thumbnail("data:image/png;base64,invalid").is_none());
    }

    #[test]
    fn terminal_states_and_progress_match_engine_without_counting_lease_renewals() {
        let mut job = sample_job();
        for status in [
            "completed",
            "completed_with_warnings",
            "partial",
            "failed",
            "cancelled",
            "paused",
            "interrupted",
        ] {
            job.status = status.into();
            assert!(terminal(&job), "{status}");
        }
        job.status = "running".into();
        assert!(!terminal(&job));
        let initial = progress(&job);
        job.lease_remaining_ms = Some(119_900);
        assert_eq!(progress(&job), initial);
        job.outcome_unknown = 1;
        assert_ne!(progress(&job), initial);
        assert!(SHUTDOWN_TIMEOUT >= Duration::from_secs(255));
        for status in ["uncertain", "integrity_failed"] {
            job.items[0].status = status.into();
            job.items[0].error = Some("Output integrity prevents retry.".into());
            job.items[0].retry_blocked = true;
            let result = render_job(job.clone(), &Session::default()).unwrap();
            let value = result.structured_content.unwrap();
            assert_eq!(value["items"][0]["status"], status);
            assert_eq!(
                value["items"][0]["error"],
                "Output integrity prevents retry."
            );
            assert_eq!(value["items"][0]["retryBlocked"], true);
        }
    }

    #[tokio::test]
    async fn sanitized_engine_failures_remain_useful_tool_errors() {
        let server = ImageMcp::new(ImageJobs::default());
        let message =
            "Original reference hashes changed; create a new explicit image job.".to_owned();
        let expected = message.clone();
        let error = server.mutate(move |_| Err(message)).await.err().unwrap();
        let result = tool_error(error);
        assert_eq!(result.is_error, Some(true));
        assert_eq!(result.structured_content.unwrap()["error"], expected);
    }

    #[test]
    fn cancellation_guard_remains_active_through_rendering() {
        let ct = Arc::new(AtomicBool::new(false));
        let token = ct.clone();
        let (active, cancelled) = pending_cancellation(move || token.load(Ordering::SeqCst));
        let engine_guard = cancelled.clone();
        assert!(!engine_guard());
        render_job(sample_job(), &Session::default()).unwrap();
        assert!(active.load(Ordering::SeqCst));
        ct.store(true, Ordering::SeqCst);
        assert!(std::thread::spawn(move || engine_guard()).join().unwrap());
        drop(cancelled);
        assert!(active.load(Ordering::SeqCst));
    }

    #[test]
    fn normal_response_disarms_guard_before_sdk_completion_cancellation() {
        let ct = Arc::new(AtomicBool::new(false));
        let token = ct.clone();
        let (active, cancelled) = pending_cancellation(move || token.load(Ordering::SeqCst));
        render_job(sample_job(), &Session::default()).unwrap();
        active.store(false, Ordering::SeqCst);
        ct.store(true, Ordering::SeqCst);
        assert!(!std::thread::spawn(move || cancelled()).join().unwrap());
    }

    #[tokio::test]
    async fn cancelled_generate_and_retry_never_enter_engine_preflight() {
        let server = ImageMcp::new(ImageJobs::default());
        let (_, cancelled) = pending_cancellation(|| true);
        let args: GenerateArgs = serde_json::from_value(json!({
            "workspace_directory": "unavailable-relative-workspace",
            "prompt": "Create an image.",
        }))
        .unwrap();
        let error = server
            .generate(args, cancelled.clone())
            .await
            .err()
            .unwrap();
        assert_eq!(error, "The image request was cancelled before submission.");
        let error = server
            .retry(
                JobArgs {
                    job_id: "unknown-job".into(),
                },
                cancelled,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(error, "The retry was cancelled before submission.");
        assert!(!server.jobs.has_active_requests());
        assert_eq!(server.session.operations.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn each_result_limits_preview_count_and_keeps_remaining_previews() {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1, 1)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let data_url = format!(
            "data:image/png;base64,{}",
            STANDARD.encode(png.into_inner())
        );
        let mut job = sample_job();
        let mut item = job.items[0].clone();
        item.preview_data_url = Some(data_url);
        job.items = (1..=MAX_PREVIEWS * 2)
            .map(|index| {
                let mut item = item.clone();
                item.index = index;
                item
            })
            .collect();
        job.total = job.items.len();
        job.completed = job.total;
        let session = Session::default();
        job.status = "running".into();
        for page in 0..2 {
            assert!(has_new_outputs(&job, &session).unwrap());
            let result = render_job(job.clone(), &session).unwrap();
            assert_eq!(job_value(&result)["previewDelivery"]["remaining"], (1 - page) * MAX_PREVIEWS);
            assert_eq!(result.content.len(), MAX_PREVIEWS + 1);
        }
        assert!(!has_new_outputs(&job, &session).unwrap());
        assert_eq!(render_job(job, &session).unwrap().content.len(), 1);
    }

    #[tokio::test]
    async fn mcp_poll_returns_precompleted_image_without_waiting_and_then_waits_for_new_progress() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let _serial = super::super::image_api::tests::WORKER_TEST.lock().unwrap();
        let home = std::env::temp_dir().join(format!(
            "oceanway-mcp-live-poll-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&home).unwrap();
        let home = std::fs::canonicalize(home).unwrap();
        let fast_ready = Arc::new(AtomicBool::new(false));
        let slow_ready = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let fast_gate = fast_ready.clone();
        let slow_gate = slow_ready.clone();
        let stopping = stop.clone();
        let mock = std::thread::spawn(move || {
            let mut handlers = Vec::new();
            while handlers.len() < 3 && !stopping.load(Ordering::SeqCst) {
                let (mut stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("loopback accept: {error}"),
                };
                let fast = fast_gate.clone();
                let slow = slow_gate.clone();
                handlers.push(std::thread::spawn(move || {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
                    let mut request = Vec::new();
                    let boundary = loop {
                        let mut buffer = [0; 2048];
                        let length = stream.read(&mut buffer).unwrap();
                        assert!(length > 0);
                        request.extend_from_slice(&buffer[..length]);
                        assert!(request.len() < 64 * 1024);
                        if let Some(index) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                            break index + 4;
                        }
                    };
                    let headers = String::from_utf8(request[..boundary].to_vec()).unwrap();
                    if headers.starts_with("GET /v1/models ") {
                        let reply=json!({"data":[{"id":"fixture-image-v1"}]}).to_string();
                        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap();
                        return;
                    }
                    assert!(headers.starts_with("POST /v1/images/generations "));
                    let length: usize = headers.lines().find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().unwrap())
                    }).unwrap();
                    while request.len() < boundary + length {
                        let mut buffer = [0; 2048];
                        let length = stream.read(&mut buffer).unwrap();
                        assert!(length > 0);
                        request.extend_from_slice(&buffer[..length]);
                    }
                    let body: serde_json::Value = serde_json::from_slice(&request[boundary..boundary + length]).unwrap();
                    assert_eq!(body["n"], 1);
                    let gate = if body["prompt"] == "fast-image" { fast } else { slow };
                    let deadline = std::time::Instant::now() + Duration::from_secs(10);
                    while !gate.load(Ordering::SeqCst) {
                        assert!(std::time::Instant::now() < deadline, "test did not release response");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let mut png = Cursor::new(Vec::new());
                    image::DynamicImage::new_rgb8(32, 32).write_to(&mut png, ImageFormat::Png).unwrap();
                    let reply = json!({"data": [{"b64_json": STANDARD.encode(png.into_inner())}]}).to_string();
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.len(), reply).unwrap();
                }));
            }
            for handler in handlers {
                handler.join().unwrap();
            }
        });
        struct FixtureCleanup {
            home: PathBuf,
            fast: Arc<AtomicBool>,
            slow: Arc<AtomicBool>,
            stop: Arc<AtomicBool>,
            thread: Option<std::thread::JoinHandle<()>>,
        }
        impl Drop for FixtureCleanup {
            fn drop(&mut self) {
                self.fast.store(true, Ordering::SeqCst);
                self.slow.store(true, Ordering::SeqCst);
                self.stop.store(true, Ordering::SeqCst);
                if let Some(thread) = self.thread.take() {
                    let result = thread.join();
                    if !std::thread::panicking() {
                        result.unwrap();
                    }
                }
                let _ = std::fs::remove_dir_all(&self.home);
            }
        }
        let _cleanup = FixtureCleanup {
            home: home.clone(),
            fast: fast_ready.clone(),
            slow: slow_ready.clone(),
            stop,
            thread: Some(mock),
        };
        super::super::provider::fixture(
            &home,
            &endpoint,
            "oceanway-local-fixture",
            "fixture-image-v1",
        );
        let jobs = ImageJobs::with_home(home.clone()).unwrap();
        let server = ImageMcp::new(jobs.clone());
        let (server_io, client_io) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(async move {
            let service = server.serve(server_io).await.unwrap();
            service.waiting().await.unwrap();
        });
        let mut client = timeout(Duration::from_secs(5), ().serve(client_io))
            .await
            .unwrap()
            .unwrap();
        let generated = client.call_tool(CallToolRequestParams::new("generate_images").with_arguments(
            json!({"workspace_directory": home, "count": 2, "prompts": ["fast-image", "slow-image"]}).as_object().unwrap().clone()
        )).await.unwrap();
        assert_ne!(generated.is_error, Some(true));
        let initial: ImageJob =
            serde_json::from_value(job_value(&generated)).unwrap();
        assert_eq!(initial.completed, 0);
        fast_ready.store(true, Ordering::SeqCst);
        timeout(Duration::from_secs(5), async {
            loop {
                let owned = jobs.clone();
                let id = initial.id.clone();
                if blocking(move || owned.status(&id)).await.unwrap().completed == 1 {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let poll_args = CallToolRequestParams::new("get_image_job").with_arguments(
            json!({"job_id": initial.id, "wait_seconds": 20})
                .as_object()
                .unwrap()
                .clone(),
        );
        // The first image completed BEFORE the poll. The old implementation
        // waited for the blocked second image or the full twenty-second timer.
        let partial = timeout(Duration::from_secs(1), client.call_tool(poll_args.clone()))
            .await
            .expect("already completed image must return immediately")
            .unwrap();
        assert_ne!(partial.is_error, Some(true));
        let returned: ImageJob =
            serde_json::from_value(job_value(&partial)).unwrap();
        assert_eq!((returned.completed, returned.total), (1, 2));
        assert_eq!(
            partial
                .content
                .iter()
                .filter(|block| matches!(block, ContentBlock::Image(_)))
                .count(),
            1
        );
        assert!(std::path::Path::new(
            returned
                .items
                .iter()
                .find_map(|item| item.path.as_deref())
                .unwrap()
        )
        .is_file());

        {
            let next_poll = client.call_tool(poll_args);
            tokio::pin!(next_poll);
            assert!(
                timeout(Duration::from_millis(350), &mut next_poll)
                    .await
                    .is_err(),
                "an already delivered image must not cause a busy poll loop"
            );
            slow_ready.store(true, Ordering::SeqCst);
            let completed = timeout(Duration::from_secs(2), &mut next_poll)
                .await
                .unwrap()
                .unwrap();
            let returned: ImageJob =
                serde_json::from_value(job_value(&completed)).unwrap();
            assert_eq!((returned.completed, returned.total), (2, 2));
            assert_eq!(
                completed
                    .content
                    .iter()
                    .filter(|block| matches!(block, ContentBlock::Image(_)))
                    .count(),
                1
            );
        }
        client.close().await.unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn initialization_and_listing_do_not_create_jobs() {
        let jobs = ImageJobs::default();
        let server = ImageMcp::new(jobs.clone());
        let (server_io, client_io) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(async move {
            let service = server.serve(server_io).await.unwrap();
            service.waiting().await.unwrap();
        });
        let mut client = timeout(Duration::from_secs(5), ().serve(client_io))
            .await
            .unwrap()
            .unwrap();
        let listed = client.list_all_tools().await.unwrap();
        assert!(all_tools_available(&listed, false));
        assert!(!jobs.has_active_requests());
        client.close().await.unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn stdin_eof_closes_submission_gate_before_service_drain() {
        use tokio::io::AsyncReadExt;
        let jobs = ImageJobs::default();
        let session = Arc::new(Session::default());
        let (input, writer) = tokio::io::duplex(64);
        let mut input = DisconnectReader {
            inner: input,
            jobs: jobs.clone(),
            session: session.clone(),
            disconnected: false,
        };
        let mut byte = [0_u8; 1];
        drop(writer);
        assert_eq!(input.read(&mut byte).await.unwrap(), 0);
        assert!(session.closing.load(Ordering::SeqCst));
        let server = ImageMcp { jobs, session };
        let result = server.mutate(|_| panic!("must not submit after EOF")).await;
        assert!(result.is_err());
        shutdown(&server).await.unwrap();
    }
}
