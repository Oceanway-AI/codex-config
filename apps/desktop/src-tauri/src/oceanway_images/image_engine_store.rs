//! Owned index/readback only. No directory discovery, provider loading, or HTTP.
use super::*;

pub(super) const ENGINE_ID: &str = "oceanway-desktop-image-engine/v1";
const STORE_DIRECTORY: &str = "oceanway-image-jobs";

// File locking requires Rust 1.89+. Lock files are permanent rendezvous points:
// unlinking/replacing one would let different processes lock different inodes.
fn open_lock_file(directory: &Path, name: &str) -> Result<File, String> {
    verify_directory(directory)?;
    let path = directory.join(name);
    let validate = || -> Result<(), String> {
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "Image lock file is unavailable.".to_string())?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || fs::canonicalize(&path).ok().as_deref() != Some(path.as_path())
        {
            return Err("Image lock path must be a regular contained file.".into());
        }
        Ok(())
    };
    match fs::symlink_metadata(&path) {
        Ok(_) => validate()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("Image lock file is unavailable.".into()),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow other lock handles, but not deletion/replacement while open.
        options.share_mode(0x0000_0001 | 0x0000_0002);
    }
    let file = options
        .open(&path)
        .map_err(|_| "Could not open the image coordination lock.".to_string())?;
    validate()?;
    Ok(file)
}

fn lock_index(directory: &Path) -> Result<File, String> {
    let file = open_lock_file(directory, ".index.lock")?;
    file.lock()
        .map_err(|_| "Could not acquire the cross-process image index lock.".to_string())?;
    Ok(file)
}

fn valid_job_id(id: &str) -> bool {
    id.starts_with("image-")
        && id.len() > 6
        && id.len() <= 160
        && id[6..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

pub(super) fn try_job_ownership(home: &Path, id: &str) -> Result<Option<File>, String> {
    if !valid_job_id(id) {
        return Err("Invalid owned image job identity.".into());
    }
    let directory =
        index_directory(home, true)?.ok_or_else(|| "Missing image index directory.".to_string())?;
    let file = open_lock_file(&directory, &format!("{id}.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(_)) => {
            Err("Could not acquire the image job ownership lock.".into())
        }
    }
}

pub(super) fn ensure_job_ownership(job: &StoredJob) -> Result<(), String> {
    let mut ownership = job
        .ownership
        .lock()
        .map_err(|_| "Image job ownership is unavailable.".to_string())?;
    if ownership.is_none() {
        *ownership = Some(
            try_job_ownership(&job.input.provider.home, &job.id)?.ok_or_else(|| {
                "Image job belongs to another live service; no progress was changed.".to_string()
            })?,
        );
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnedManifest {
    directory: PathBuf,
    ownership_token: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EngineIndex {
    schema_version: u32,
    engine: String,
    app_home: PathBuf,
    // Keep malformed historical entries intact when appending a new job. Each
    // entry is validated separately during recovery, not as an all-or-nothing index.
    jobs: BTreeMap<String, Value>,
}

fn index_directory(home: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    verify_directory(home)?;
    let directory = home.join(STORE_DIRECTORY);
    if create {
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("Could not create the owned image index directory.".into()),
        }
    }
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Image index directory is unavailable.".into()),
        Ok(_) => {}
    }
    verify_directory(&directory)?;
    Ok(Some(directory))
}

fn read_regular(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| "Owned image record/file is missing.".to_string())?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || fs::canonicalize(path).ok().as_deref() != Some(path)
        || metadata.len() > limit as u64
    {
        return Err(
            "Owned image record/file is not a regular contained file within its size limit.".into(),
        );
    }
    bounded_read(
        File::open(path).map_err(|_| "Could not open owned image record/file.".to_string())?,
        limit,
    )
}

fn read_index(home: &Path, directory: &Path) -> Result<EngineIndex, String> {
    let path = directory.join("index.json");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(EngineIndex {
                schema_version: 1,
                engine: ENGINE_ID.into(),
                app_home: home.into(),
                jobs: BTreeMap::new(),
            })
        }
        Err(_) => return Err("Owned image index is unavailable.".into()),
        Ok(_) => {}
    }
    let index: EngineIndex = serde_json::from_slice(&read_regular(&path, JSON_BYTES)?)
        .map_err(|_| "Owned image index is invalid JSON.".to_string())?;
    if index.schema_version != 1 || index.engine != ENGINE_ID || index.app_home != home {
        return Err(
            "Image index ownership/schema does not match the explicit OCEANWAY_CONFIG_HOME.".into(),
        );
    }
    Ok(index)
}

fn write_index(directory: &Path, index: &EngineIndex) -> Result<(), String> {
    verify_directory(directory)?;
    let temporary = directory.join(format!(
        ".index-{}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed),
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|_| "Could not create the owned image index record.".to_string())?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, index)
            .map_err(|_| "Could not write the owned image index.".to_string())?;
        file.write_all(b"\n")
            .and_then(|_| file.sync_all())
            .map_err(|_| "Could not flush the owned image index.".to_string())?;
        drop(file);
        fs::rename(&temporary, directory.join("index.json"))
            .map_err(|_| "Could not replace the owned image index.".to_string())?;
        #[cfg(unix)]
        File::open(directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| "Could not flush the owned image index directory.".to_string())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(super) fn register_manifest(job: &StoredJob) -> Result<(), String> {
    ensure_job_ownership(job)?;
    let home = &job.input.provider.home;
    let directory =
        index_directory(home, true)?.ok_or_else(|| "Missing image index directory.".to_string())?;
    // Read-modify-replace is one short cross-process transaction. This lock is
    // never held while waiting for a job lock or doing recovery/image readback.
    let _guard = lock_index(&directory)?;
    let mut index = read_index(home, &directory)?;
    if index.jobs.contains_key(&job.id) {
        return Err("An owned image index entry already exists for this job.".into());
    }
    let entry = serde_json::to_value(OwnedManifest {
        directory: job.input.directory.clone(),
        ownership_token: job.ownership_token.clone(),
    })
    .map_err(|_| "Could not serialize the owned image index entry.".to_string())?;
    index.jobs.insert(job.id.clone(), entry);
    write_index(&directory, &index)
}

fn validate_owned_directory(home: &Path, id: &str, entry: &OwnedManifest) -> Result<(), String> {
    if !valid_job_id(id)
        || entry.directory.file_name().and_then(|name| name.to_str()) != Some(id)
        || entry.ownership_token.len() != 64
    {
        return Err("Invalid owned image job identity.".into());
    }
    verify_directory(&entry.directory)?;
    let root = entry
        .directory
        .parent()
        .ok_or_else(|| "Missing output root.".to_string())?;
    let test_root = root == home.join("oceanway-image-tests");
    let task_root = root.file_name().and_then(|name| name.to_str()) == Some("images")
        && root
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            == Some("output");
    if !test_root && !task_root {
        return Err("Owned image output location is not an engine output directory.".into());
    }
    Ok(())
}

pub(super) fn recover_jobs(home: &Path) -> Result<BTreeMap<String, StoredJob>, String> {
    let Some(directory) = index_directory(home, false)? else {
        return Ok(BTreeMap::new());
    };
    let index = {
        let _guard = lock_index(&directory)?;
        read_index(home, &directory)?
    };
    let mut jobs = BTreeMap::new();
    let mut skipped = 0usize;
    for (id, entry) in index.jobs {
        match recover_owned_job(home, id, entry) {
            Ok(Some(job)) => {
                jobs.insert(job.id.clone(), job);
            }
            Ok(None) => {}
            Err(_) => {
                skipped += 1;
            }
        }
    }
    if skipped > 0 {
        // Stderr is safe for MCP framing. Never echo paths, prompts, credentials,
        // malformed record content, or untrusted error details.
        eprintln!(
            "Image recovery skipped {skipped} invalid historical record(s). \
            Their index entries and manifests were preserved; no requests were resumed."
        );
    }
    Ok(jobs)
}

fn recover_owned_job(home: &Path, id: String, entry: Value) -> Result<Option<StoredJob>, String> {
    // Never even read a live owner's manifest. A process exit releases the
    // kernel lock; the next recovery can then own and classify that record.
    let Some(ownership) = try_job_ownership(home, &id)? else {
        return Ok(None);
    };
    let entry: OwnedManifest = serde_json::from_value(entry)
        .map_err(|_| "Invalid historical image index entry.".to_string())?;
    validate_owned_directory(home, &id, &entry)?;
    let manifest: JobManifest = serde_json::from_slice(&read_regular(
        &entry.directory.join("manifest.json"),
        JSON_BYTES,
    )?)
    .map_err(|_| "Referenced image manifest is invalid; no jobs were resumed.".to_string())?;
    if manifest.schema_version != 2
        || manifest.engine != ENGINE_ID
        || manifest.app_home != home
        || manifest.ownership_token != entry.ownership_token
        || manifest.job.id != id
        || Path::new(&manifest.output_directory) != entry.directory
        || manifest.job.output_directory != manifest.output_directory
        || manifest.job.total != manifest.count
        || manifest.job.model != manifest.model
        || manifest.job.reference_paths != manifest.reference_paths
        || manifest.job.reference_urls != manifest.reference_urls
        || manifest.job.reference_hashes.len() != manifest.reference_paths.len()
    {
        return Err(
            "Referenced image manifest ownership/content mismatch; no jobs were resumed.".into(),
        );
    }
    let request = validate_request(ImageTestRequest {
        model: manifest.model,
        prompt: manifest.prompt,
        prompts: manifest.prompts,
        count: manifest.count,
        reference_paths: manifest.reference_paths,
        reference_urls: manifest.reference_urls,
        size: manifest.size,
    })?;
    validate_model(&request.model)?;
    let input = Input {
        request,
        provider: SavedProvider {
            home: home.into(),
            config: String::new(),
            api_base: String::new(),
            key: String::new(),
            default_model: None,
            allowed_models: Vec::new(),
            #[cfg(test)]
            local_mock: false,
        },
        references: Vec::new(),
        directory: entry.directory,
        // Recovered receipts are GET-only. Explicit retries discover the current protocol.
        protocol: image_protocol::ImageProtocol::OpenAi,
    };
    let mut job = StoredJob::new(id, input);
    job.ownership = Mutex::new(Some(ownership));
    job.reference_hashes = manifest.job.reference_hashes;
    job.ownership_token = manifest.ownership_token;
    job.leased = manifest.leased;
    job.persistence_error = manifest.job.persistence_error;
    for mut item in manifest.job.items {
        if item.index == 0
            || item.index > manifest.count
            || job.items.contains_key(&item.index)
            || !matches!(
                item.status.as_str(),
                "queued"
                    | "paused"
                    | "running"
                    | "cancelled"
                    | "failed"
                    | "succeeded"
                    | "uncertain"
                    | "integrity_failed"
                    | "remote_pending"
            )
        {
            return Err("Invalid image slot in referenced manifest; no jobs were resumed.".into());
        }
        item.preview_data_url = None;
        if let Some(task) = &item.remote_task {
            async_images::validate_receipt(task)?;
            item.retry_blocked = true;
        }
        if item.status == "running" && item.remote_task.is_some() {
            item.status = "remote_pending".into();
        } else if item.status == "running" {
            item.status = "uncertain".into();
            item.error = Some(
                "Process ended before this request's outcome was recorded. It may have \
                been billed. No automatic POST; explicit retry may incur another charge."
                    .into(),
            );
            preserve_unrecorded_output(&job.input.directory, &mut item);
        } else if item.status == "queued" {
            item.status = "paused".into();
        }
        if item.status == "succeeded" {
            job.completed += 1;
        } else if matches!(
            item.status.as_str(),
            "failed" | "uncertain" | "integrity_failed"
        ) {
            job.failed += 1;
        }
        if item.status == "integrity_failed" {
            item.retry_blocked = true;
        }
        job.items.insert(item.index, item);
    }
    verify_saved_items(&mut job);
    job.skip_successes();
    job.recovered = job.completed != job.input.request.count;
    job.paused = job.recovered;
    // Rewrite the recovery outcome, but never start workers or load a provider.
    if let Err(error) = persist_manifest(&job) {
        job.persistence_error = Some(format!("Recovery progress could not be persisted: {error}"));
    }
    Ok(Some(job))
}

fn valid_output_name(path: &Path, index: usize, primary: bool) -> bool {
    let extension = path
        .extension()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if !matches!(extension, "png" | "jpeg" | "webp") {
        return false;
    }
    let stem = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if primary {
        stem == index.to_string()
    } else {
        stem.strip_prefix(&format!("{index}-extra-"))
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix.split('-').all(|part| {
                        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                    })
            })
    }
}

fn read_output(
    directory: &Path,
    path: &Path,
    index: usize,
    primary: bool,
) -> Result<ImageOutput, String> {
    read_output_image(directory, path, index, primary).map(|(output, _)| output)
}

fn read_output_image(
    directory: &Path,
    path: &Path,
    index: usize,
    primary: bool,
) -> Result<(ImageOutput, DynamicImage), String> {
    verify_directory(directory)?;
    if path.parent() != Some(directory) || !valid_output_name(path, index, primary) {
        return Err("Recorded output is not a contained image for this slot.".into());
    }
    let bytes = read_regular(path, IMAGE_BYTES)?;
    let (decoded, format) = decode_image(&bytes)?;
    if path.extension().and_then(|name| name.to_str()) != Some(format_info(format).1) {
        return Err("Recorded output extension does not match its decoded format.".into());
    }
    Ok((ImageOutput {
        path: path.to_string_lossy().into_owned(),
        width: decoded.width(),
        height: decoded.height(),
        sha256: hash(&bytes),
        bytes: bytes.len() as u64,
    }, decoded))
}

fn verify_item_layout(directory: &Path, item: &ImageItem) -> Result<(), String> {
    let path = recorded_path(directory, item)?;
    if item.outputs.len() != item.additional_paths.len() + 1
        || item.outputs.first().is_none_or(|output| {
            Path::new(&output.path) != path
                || item.sha256.as_ref() != Some(&output.sha256)
                || item.width != Some(output.width)
                || item.height != Some(output.height)
        })
    {
        return Err("Recorded image has incomplete hash/dimension evidence.".into());
    }
    for (position, output) in item.outputs.iter().enumerate() {
        if position > 0 && item.additional_paths[position - 1] != output.path {
            return Err("Recorded additional image paths do not match their evidence.".into());
        }
    }
    Ok(())
}

fn verify_output(actual: &ImageOutput, expected: &ImageOutput) -> Result<(), String> {
    if actual.sha256 != expected.sha256
        || actual.bytes != expected.bytes
        || actual.width != expected.width
        || actual.height != expected.height
    {
        return Err("Recorded image failed SHA-256/size/dimension verification.".into());
    }
    Ok(())
}

/// Rebuild only a requested preview from verified original bytes. Never loads a
/// provider, follows a URL, writes a manifest, or starts/retries generation.
pub(super) fn saved_output_preview(directory: &Path, item: &ImageItem, position: usize) -> Result<String, String> {
    if item.status != "succeeded" {
        return Err("Only a completed saved image can be previewed.".into());
    }
    verify_item_layout(directory, item)?;
    let output = item.outputs.get(position).ok_or("No recorded image output at this position.")?;
    let (actual, decoded) = read_output_image(directory, Path::new(&output.path), item.index, position == 0)?;
    verify_output(&actual, output)?;
    image_preview(&decoded).map_err(|error| error.message)
}

pub(super) fn verify_item(directory: &Path, item: &ImageItem) -> Result<(), String> {
    verify_item_layout(directory, item)?;
    for (position, output) in item.outputs.iter().enumerate() {
        let actual = read_output(
            directory,
            Path::new(&output.path),
            item.index,
            position == 0,
        )?;
        verify_output(&actual, output)?;
    }
    Ok(())
}

pub(super) fn verify_saved_items(job: &mut StoredJob) -> bool {
    let mut changed = false;
    for item in job
        .items
        .values_mut()
        .filter(|item| item.status == "succeeded")
    {
        if let Err(error) = verify_item(&job.input.directory, item) {
            item.status = "integrity_failed".into();
            item.retry_blocked = true;
            item.preview_data_url = None;
            item.error = Some(error);
            item.warning = Some(
                "Saved output is missing or changed. This slot will never be re-POSTed \
                by retry; inspect its files or submit a new explicit job."
                    .into(),
            );
            job.completed = job.completed.saturating_sub(1);
            job.failed += 1;
            changed = true;
        }
    }
    if changed {
        job.paused = true;
        job.revision = job.revision.wrapping_add(1);
    }
    changed
}

fn preserve_unrecorded_output(directory: &Path, item: &mut ImageItem) {
    // A crash can happen after create_new/sync_all but before the manifest commit.
    // Only inspect exact names for this already-recorded slot, never scan siblings.
    for extension in ["png", "jpeg", "webp"] {
        let path = directory.join(format!("{}.{extension}", item.index));
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            _ => item.retry_blocked = true,
        }
        if let Ok(output) = read_output(directory, &path, item.index, true) {
            item.path = Some(output.path.clone());
            item.width = Some(output.width);
            item.height = Some(output.height);
            item.sha256 = Some(output.sha256.clone());
            item.outputs.push(output);
        }
        item.warning = Some(
            "An output file exists for an interrupted slot. It is preserved, but its \
            original manifest commit is missing. Retry will not POST this slot again."
                .into(),
        );
        return;
    }
}
