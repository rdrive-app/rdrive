use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    io::SeekFrom,
    sync::{Arc, RwLock},
};

use bytes::Bytes;
use chrono::{DateTime, Datelike, Duration, Utc};
use futures_util::{StreamExt, stream};
use rand::{
    RngCore,
    distributions::{Alphanumeric, Distribution},
    rngs::OsRng,
};
use rdrive_domain::{
    AccessLink, AppError, BlobLocator, Collection, Device, Document, MediaAsset, MediaMetadataView,
    MediaSearchFilter, Node, NodeKind, NodeSpace, SyncProfile, UploadConflictPolicy, UploadPart,
    UploadSession, User, clean_name, is_text_mime, media_kind,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::models::{
    ApiTokenRecord, AppConfig, AuthResult, CleanupReport, CollectionInput, CollectionUpdateInput,
    CompletedDerivative, CompletedMediaProcessing, CreateLink, DeviceSession, DocumentInput,
    ImagebedAuthorizationView, ImagebedCompressionUpdate, ImagebedImageView,
    ImagebedSettingsUpdate, ImagebedSettingsView, ImagebedUploadInput, ImagebedUploadView,
    InitializeOwner, IssuedImagebedAuthorization, LoginRequest, MediaCompressionInput,
    MediaDuplicateGroup, MediaMapCluster, MediaMemoryGroup, MediaPage, MediaProcessInput,
    MediaStackGroup, MediaUpdateInput, MotionSourceInput, NewBlob, NewImagePublication, NewUpload,
    OpenedAvatar, OpenedFile, OpenedPublicImage, PairDeviceInput, PublicLinkView, PublicShareItem,
    PublicUploadPolicyView, PublicUploadResult, ResetImagebedAuthorization, S3StorageSettings,
    S3StorageSettingsUpdate, SecurityEventView, SessionView, StorageBackend, StorageSettings,
    StorageSettingsSource, StorageSettingsUpdate, StorageSettingsView, StoredUserAvatar,
    SyncApplyResult, SyncBootstrap, SyncDelta, SyncMutation, SyncProfileInput, UnlockGrant,
    UploadCheck, UploadFinalizeResult, UploadLookupInput, UploadPolicyInput, VaultGrant,
    VaultStatus,
};
use crate::ports::{BlobStore, ChunkStream, Clock, DriveStore, MediaProcessor, PasswordHasher};

const IMAGEBED_PURPOSE: &str = "imagebed";
const IMAGEBED_UPLOAD_SCOPE: &str = "imagebed:upload";

fn split_media_stem(name: &str) -> (&str, String) {
    match name.rsplit_once('.') {
        Some((stem, extension)) => (stem, extension.to_lowercase()),
        None => (name, String::new()),
    }
}

fn is_raw_extension(extension: &str) -> bool {
    matches!(
        extension,
        "3fr"
            | "ari"
            | "arw"
            | "bay"
            | "cr2"
            | "cr3"
            | "crw"
            | "dcr"
            | "dng"
            | "erf"
            | "fff"
            | "iiq"
            | "k25"
            | "kdc"
            | "mef"
            | "mos"
            | "mrw"
            | "nef"
            | "nrw"
            | "orf"
            | "pef"
            | "raf"
            | "raw"
            | "rw2"
            | "rwl"
            | "sr2"
            | "srf"
            | "srw"
            | "x3f"
    )
}

fn is_standard_photo_extension(extension: &str) -> bool {
    matches!(
        extension,
        "jpg" | "jpeg" | "png" | "heic" | "heif" | "webp" | "tif" | "tiff"
    )
}

fn detect_avatar_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("image/png", "png"));
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

mod admin;
mod auth;
mod collections;
mod documents;
mod files;
mod imagebed;
mod media;
mod operations;
mod settings;
mod sharing;
mod sync;
mod uploads;
mod vault;

pub struct DriveService {
    store: Arc<dyn DriveStore>,
    blobs: Arc<dyn BlobStore>,
    hasher: Arc<dyn PasswordHasher>,
    clock: Arc<dyn Clock>,
    media: Arc<dyn MediaProcessor>,
    config: AppConfig,
    applied_storage: RwLock<StorageSettings>,
    fallback_storage: StorageSettings,
    fallback_storage_source: StorageSettingsSource,
    backup_directory: std::path::PathBuf,
    backup_lock: tokio::sync::Mutex<()>,
    migration_lock: tokio::sync::Mutex<()>,
    backup_storage_factory: Option<Arc<dyn crate::BackupStorageFactory>>,
}

impl DriveService {
    pub fn new(
        store: Arc<dyn DriveStore>,
        blobs: Arc<dyn BlobStore>,
        hasher: Arc<dyn PasswordHasher>,
        clock: Arc<dyn Clock>,
        media: Arc<dyn MediaProcessor>,
        config: AppConfig,
    ) -> Self {
        let backup_directory = config.backup_directory.clone();
        Self {
            store,
            blobs,
            hasher,
            clock,
            media,
            config,
            applied_storage: RwLock::new(StorageSettings::default()),
            fallback_storage: StorageSettings::default(),
            fallback_storage_source: StorageSettingsSource::Default,
            backup_directory,
            backup_lock: tokio::sync::Mutex::new(()),
            migration_lock: tokio::sync::Mutex::new(()),
            backup_storage_factory: None,
        }
    }

    pub fn with_backup_storage_factory(
        mut self,
        factory: Arc<dyn crate::BackupStorageFactory>,
    ) -> Self {
        self.backup_storage_factory = Some(factory);
        self
    }
}

fn normalize_checksum(raw: &str) -> Result<String, AppError> {
    let checksum = raw.trim().to_ascii_lowercase();
    if checksum.len() != 64 || !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(AppError::BadRequest("SHA-256 校验值格式无效".to_string()));
    }
    Ok(checksum)
}

fn validate_upload_parts(
    upload: &UploadSession,
    parts: &[UploadPart],
) -> Result<Vec<i64>, AppError> {
    if parts.len() as i64 != upload.part_count {
        return Err(AppError::Conflict("仍有分片未上传".to_string()));
    }
    let mut numbers = parts.iter().map(|part| part.part_no).collect::<Vec<_>>();
    numbers.sort_unstable();
    numbers.dedup();
    if numbers.len() as i64 != upload.part_count
        || numbers.first().copied() != Some(1)
        || numbers.last().copied() != Some(upload.part_count)
    {
        return Err(AppError::Conflict("分片不完整".to_string()));
    }
    if parts.iter().map(|part| part.size_bytes).sum::<i64>() != upload.size_bytes {
        return Err(AppError::BadRequest("分片总大小与声明不一致".to_string()));
    }
    for part in parts {
        let is_last = part.part_no == upload.part_count;
        if !is_last && part.size_bytes != upload.chunk_size {
            return Err(AppError::BadRequest("非末尾分片大小不正确".to_string()));
        }
    }
    Ok(numbers)
}

fn validate_media_size(name: &str, mime: &str, size: i64, max: i64) -> Result<(), AppError> {
    if max > 0
        && size > max
        && (media_kind(&mime.trim().to_ascii_lowercase()).is_some()
            || mime_from_filename(name).and_then(media_kind).is_some())
    {
        return Err(AppError::PayloadTooLarge(format!(
            "媒体文件超过单文件上传上限（{max} 字节）"
        )));
    }
    Ok(())
}

fn normalize_upload_mime(name: &str, supplied: &str) -> String {
    let supplied = supplied.trim().to_lowercase();
    if (supplied.is_empty() || supplied == "application/octet-stream")
        && let Some(inferred) = mime_from_filename(name)
    {
        return inferred.to_string();
    }
    match supplied.as_str() {
        "image/heic-sequence" => "image/heic".to_string(),
        "image/heif-sequence" => "image/heif".to_string(),
        "" | "application/octet-stream" => "application/octet-stream".to_string(),
        _ => supplied,
    }
}

fn mime_from_filename(name: &str) -> Option<&'static str> {
    let base_name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_lowercase();
    match base_name.as_str() {
        "dockerfile" | "makefile" | "gnumakefile" | ".gitignore" | ".dockerignore"
        | ".editorconfig" | ".env" | "license" => return Some("text/plain"),
        "readme" => return Some("text/markdown"),
        _ => {}
    }
    let extension = base_name.rsplit_once('.')?.1.to_lowercase();
    match extension.as_str() {
        "md" | "markdown" | "mdx" => Some("text/markdown"),
        "csv" => Some("text/csv"),
        "tsv" => Some("text/tab-separated-values"),
        "txt" | "log" => Some("text/plain"),
        "json" | "jsonc" => Some("application/json"),
        "yaml" | "yml" => Some("application/yaml"),
        "toml" => Some("application/toml"),
        "xml" => Some("application/xml"),
        "html" | "htm" | "xhtml" => Some("text/html"),
        "css" => Some("text/css"),
        "js" | "jsx" | "mjs" | "cjs" => Some("text/javascript"),
        "ts" | "tsx" | "mts" | "cts" => Some("text/typescript"),
        "rs" => Some("text/x-rust"),
        "py" | "pyw" => Some("text/x-python"),
        "sql" => Some("application/sql"),
        "sh" | "bash" | "zsh" => Some("text/x-shellscript"),
        "go" | "java" | "kt" | "kts" | "swift" | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp"
        | "cs" | "rb" | "php" | "scss" | "less" | "diff" | "patch" => Some("text/plain"),
        "heic" => Some("image/heic"),
        "heif" => Some("image/heif"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "avif" => Some("image/avif"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "tif" | "tiff" => Some("image/tiff"),
        "mov" => Some("video/quicktime"),
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mkv" => Some("video/x-matroska"),
        "avi" => Some("video/x-msvideo"),
        "mp3" => Some("audio/mpeg"),
        "m4a" => Some("audio/mp4"),
        "aac" => Some("audio/aac"),
        "flac" => Some("audio/flac"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "opus" => Some("audio/opus"),
        _ => None,
    }
}

fn media_file_extension(name: &str, mime_type: &str) -> String {
    if let Some((_, extension)) = name.rsplit_once('.') {
        let lowered = extension.to_lowercase();
        if !lowered.is_empty()
            && lowered.len() <= 8
            && lowered
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
        {
            return lowered;
        }
    }
    match mime_type.to_lowercase().as_str() {
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/quicktime" | "video/mov" => "mov",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        _ => "bin",
    }
    .to_string()
}

fn link_view(link: AccessLink, locked: bool) -> PublicLinkView {
    let permissions = link
        .capabilities
        .split(',')
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let kind = link.kind.clone();
    PublicLinkView {
        token: link.token,
        file_name: link.target_name,
        size_bytes: 0,
        mime_type: String::new(),
        locked,
        expires_at: link.expires_at,
        permissions,
        kind,
        items: Vec::new(),
        upload: None,
    }
}

fn normalize_permissions(input: Option<Vec<String>>) -> Vec<String> {
    let mut result = Vec::new();
    for permission in input.unwrap_or_else(|| vec!["preview".to_string(), "download".to_string()]) {
        let value = permission.trim().to_lowercase();
        if (value == "preview" || value == "download") && !result.contains(&value) {
            result.push(value);
        }
    }
    if result.is_empty() {
        result.push("preview".to_string());
    }
    result
}

fn resolve_range(range: Option<(u64, Option<u64>)>, size: u64) -> Result<(u64, u64), AppError> {
    let Some((start, requested_end)) = range else {
        return Ok((0, size));
    };
    if start >= size && size > 0 {
        return Err(AppError::BadRequest("Range 起点超出文件大小".to_string()));
    }
    let end = requested_end
        .map(|value| value.saturating_add(1).min(size))
        .unwrap_or(size);
    if end < start {
        return Err(AppError::BadRequest("Range 无效".to_string()));
    }
    Ok((start, end))
}

fn validate_username(value: &str) -> Result<String, AppError> {
    let value = value.trim();
    let valid = (3..=64).contains(&value.len())
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character));
    if !valid {
        return Err(AppError::BadRequest(
            "用户名需为 3-64 位字母、数字、下划线或连字符".to_string(),
        ));
    }
    Ok(value.to_string())
}

fn validate_password(value: &str) -> Result<(), AppError> {
    if value.chars().count() < 8 || value.len() > 256 {
        return Err(AppError::BadRequest(
            "密码长度需为 8-256 个字符".to_string(),
        ));
    }
    Ok(())
}

fn validate_vault_password(value: &str) -> Result<(), AppError> {
    if value.chars().count() < 6 || value.len() > 256 {
        return Err(AppError::BadRequest(
            "私密空间密码长度需为 6-256 个字符".to_string(),
        ));
    }
    Ok(())
}

fn clean_collection_name(value: &str) -> Result<String, AppError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 {
        return Err(AppError::BadRequest("名称需为 1-100 个字符".to_string()));
    }
    Ok(value.to_string())
}

fn document_metadata(name: &str, language: Option<&str>) -> (String, String, String) {
    let lower = name.to_lowercase();
    let (extension, mime, inferred) = if lower.ends_with(".md") || lower.ends_with(".markdown") {
        ("md", "text/markdown", "markdown")
    } else if lower.ends_with(".json") {
        ("json", "application/json", "json")
    } else if lower.ends_with(".csv") {
        ("csv", "text/csv", "csv")
    } else if lower.ends_with(".tsv") {
        ("tsv", "text/tab-separated-values", "csv")
    } else if lower.ends_with(".toml") {
        ("toml", "text/plain", "toml")
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        ("yaml", "text/plain", "yaml")
    } else if lower.ends_with(".rs") {
        ("rs", "text/plain", "rust")
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        ("ts", "text/plain", "typescript")
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
        ("js", "text/plain", "javascript")
    } else if lower.ends_with(".py") {
        ("py", "text/plain", "python")
    } else {
        match language
            .unwrap_or("markdown")
            .trim()
            .to_lowercase()
            .as_str()
        {
            "rust" | "rs" => ("rs", "text/plain", "rust"),
            "typescript" | "ts" => ("ts", "text/plain", "typescript"),
            "javascript" | "js" => ("js", "text/plain", "javascript"),
            "python" | "py" => ("py", "text/plain", "python"),
            "json" => ("json", "application/json", "json"),
            "csv" => ("csv", "text/csv", "csv"),
            "tsv" => ("tsv", "text/tab-separated-values", "csv"),
            "toml" => ("toml", "text/plain", "toml"),
            "yaml" | "yml" => ("yaml", "text/plain", "yaml"),
            "text" | "plaintext" => ("txt", "text/plain", "text"),
            _ => ("md", "text/markdown", "markdown"),
        }
    };
    let name = if name.to_lowercase().ends_with(&format!(".{extension}")) {
        name.to_string()
    } else {
        format!("{name}.{extension}")
    };
    let language = language
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(inferred)
        .to_lowercase();
    (name, mime.to_string(), language)
}

fn language_for(name: &str, mime: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        "markdown".to_string()
    } else if lower.ends_with(".json") || mime == "application/json" {
        "json".to_string()
    } else if lower.ends_with(".csv")
        || lower.ends_with(".tsv")
        || mime == "text/csv"
        || mime == "text/tab-separated-values"
    {
        "csv".to_string()
    } else if lower.ends_with(".rs") {
        "rust".to_string()
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        "typescript".to_string()
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
        "javascript".to_string()
    } else if lower.ends_with(".py") {
        "python".to_string()
    } else if lower.ends_with(".toml") {
        "toml".to_string()
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "yaml".to_string()
    } else {
        "text".to_string()
    }
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn build_storage_settings(
    existing: &StorageSettings,
    input: StorageSettingsUpdate,
) -> Result<StorageSettings, AppError> {
    match input.backend {
        StorageBackend::Local => Ok(StorageSettings {
            backend: StorageBackend::Local,
            s3: existing.s3.clone(),
        }),
        StorageBackend::S3 => {
            let update = input.s3.ok_or_else(|| {
                AppError::BadRequest("选择 S3 存储时必须填写 S3 配置".to_string())
            })?;
            let previous_secret = existing
                .s3
                .as_ref()
                .map(|s3| s3.secret_key.as_str())
                .unwrap_or_default();
            let s3 = normalized_s3_settings(&update, previous_secret)?;
            Ok(StorageSettings {
                backend: StorageBackend::S3,
                s3: Some(s3),
            })
        }
    }
}

fn normalized_s3_settings(
    update: &S3StorageSettingsUpdate,
    previous_secret: &str,
) -> Result<S3StorageSettings, AppError> {
    let endpoint = update.endpoint.trim().trim_end_matches('/').to_string();
    if endpoint.is_empty() {
        return Err(AppError::BadRequest("S3 Endpoint 不能为空".to_string()));
    }
    if !endpoint.starts_with("http://") && !endpoint.starts_with("https://") {
        return Err(AppError::BadRequest(
            "S3 Endpoint 必须以 http:// 或 https:// 开头".to_string(),
        ));
    }
    let region = update
        .region
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("us-east-1")
        .to_string();
    let bucket = update.bucket.trim().to_string();
    if bucket.is_empty() {
        return Err(AppError::BadRequest("S3 Bucket 不能为空".to_string()));
    }
    let prefix = update
        .prefix
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .trim_matches('/')
        .to_string();
    let access_key = update.access_key.trim().to_string();
    if access_key.is_empty() {
        return Err(AppError::BadRequest("S3 Access Key 不能为空".to_string()));
    }
    let secret_key = update
        .secret_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(previous_secret)
        .to_string();
    if secret_key.is_empty() {
        return Err(AppError::BadRequest("S3 Secret Key 不能为空".to_string()));
    }
    Ok(S3StorageSettings {
        endpoint,
        region,
        bucket,
        prefix,
        access_key,
        secret_key,
    })
}

fn new_id() -> String {
    Uuid::now_v7().to_string()
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0_u8; bytes];
    OsRng.fill_bytes(&mut buffer);
    hex::encode(buffer)
}

fn random_alphanumeric(length: usize) -> String {
    Alphanumeric
        .sample_iter(&mut OsRng)
        .take(length)
        .map(char::from)
        .collect()
}

fn imagebed_authorization_view(record: &ApiTokenRecord) -> ImagebedAuthorizationView {
    ImagebedAuthorizationView {
        configured: true,
        display_prefix: record.display_prefix.clone(),
        display_suffix: record.display_suffix.clone(),
        scopes: record
            .scopes
            .split(',')
            .map(str::trim)
            .filter(|scope| !scope.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        created_at: Some(record.created_at),
        last_used_at: record.last_used_at,
        expires_at: record.expires_at,
    }
}

fn empty_imagebed_authorization_view() -> ImagebedAuthorizationView {
    ImagebedAuthorizationView {
        configured: false,
        display_prefix: String::new(),
        display_suffix: String::new(),
        scopes: vec![IMAGEBED_UPLOAD_SCOPE.to_string()],
        created_at: None,
        last_used_at: None,
        expires_at: None,
    }
}

fn random_code(length: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut result = String::with_capacity(length);
    while result.len() < length {
        let mut byte = [0_u8; 1];
        OsRng.fill_bytes(&mut byte);
        if let Some(character) = ALPHABET.get(byte[0] as usize % ALPHABET.len()) {
            result.push(*character as char);
        }
    }
    result
}
