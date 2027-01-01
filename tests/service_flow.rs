use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream;
use rdrive_application::{
    AppConfig, ChunkStream, CollectionInput, CollectionUpdateInput, CreateLink, DocumentInput,
    DriveService, DriveStore, ImagebedCompressionUpdate, ImagebedSettingsUpdate,
    ImagebedUploadInput, InitializeOwner, LoginRequest, MediaUpdateInput, NewUpload,
    PairDeviceInput, S3StorageSettingsUpdate, StorageBackend, StorageSettingsUpdate,
    SyncApplyResult, SyncMutation, UploadLookupInput, UploadPolicyInput,
};
use rdrive_domain::{
    AppError, LOCAL_STORAGE_ID, MediaSearchFilter, NodeKind, NodeSpace, UploadConflictPolicy,
};
use rdrive_infra::{
    Argon2PasswordHasher, LocalBlobStore, LocalMediaProcessor, SqliteStore, StorageRouter,
    SystemClock,
};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

async fn test_service(quota_bytes: i64) -> (DriveService, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteStore::connect(directory.path().join("rdrive.db"))
        .await
        .unwrap();
    let blobs = LocalBlobStore::new(directory.path().join("objects"))
        .await
        .unwrap();
    let config = AppConfig {
        default_quota_bytes: quota_bytes,
        ..AppConfig::default()
    };
    let service = DriveService::new(
        Arc::new(store),
        Arc::new(blobs),
        Arc::new(Argon2PasswordHasher),
        Arc::new(SystemClock),
        Arc::new(LocalMediaProcessor::new()),
        config,
    );
    (service, directory)
}

#[tokio::test]
async fn repeated_upload_check_reuses_confirmed_parts_checksum() {
    let (service, directory) = test_service(32 * 1024 * 1024).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "check-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let content = vec![0_u8; 8 * 1024 * 1024];
    let expected = hex::encode(Sha256::digest(&content));
    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "large.bin".to_string(),
                size_bytes: content.len() as i64,
                mime_type: "application/octet-stream".to_string(),
                chunk_size: Some(content.len() as i64),
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Default,
            &session.id,
            1,
            Box::pin(stream::iter(vec![Ok::<Bytes, std::io::Error>(
                Bytes::from(content),
            )])),
        )
        .await
        .unwrap();

    let first = service
        .check_upload(owner, NodeSpace::Default, &session.id)
        .await
        .unwrap();
    assert_eq!(first.checksum_sha256, expected);

    std::fs::remove_dir_all(directory.path().join("objects/staging").join(&session.id)).unwrap();
    let repeated = service
        .check_upload(owner, NodeSpace::Default, &session.id)
        .await
        .unwrap();
    assert_eq!(repeated.checksum_sha256, first.checksum_sha256);
    assert_eq!(repeated.size_bytes, first.size_bytes);
}

#[tokio::test]
async fn folder_multi_collection_and_collect_shares_enforce_live_scope() {
    let (service, _directory) = test_service(100_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "share-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = auth.user.id.as_str();

    let folder = service
        .create_folder(owner, NodeSpace::Default, None, "Shared")
        .await
        .unwrap();
    let inside = upload(
        &service,
        owner,
        Some(&folder.id),
        "inside.txt",
        "text/plain",
        b"inside",
    )
    .await;
    let outside = upload(
        &service,
        owner,
        None,
        "outside.txt",
        "text/plain",
        b"outside",
    )
    .await;

    let folder_link = service
        .create_link(
            owner,
            CreateLink {
                node_id: Some(folder.id.clone()),
                node_ids: None,
                collection_id: None,
                password: None,
                expires_at: None,
                max_views: None,
                max_downloads: None,
                permissions: None,
                upload: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(folder_link.kind, "folder");
    let folder_info = service.public_link_info(&folder_link.token).await.unwrap();
    assert_eq!(folder_info.kind, "folder");
    assert_eq!(folder_info.items.len(), 1);
    assert_eq!(folder_info.items[0].id, inside.id);
    let mut preview = service
        .open_public_node_preview(&folder_link.token, None, &inside.id, None)
        .await
        .unwrap();
    let mut bytes = Vec::new();
    preview.reader.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"inside");
    assert!(!folder_info.items[0].has_motion);
    assert!(matches!(
        service
            .open_public_motion(&folder_link.token, None, &outside.id, None)
            .await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        service
            .open_public_node_preview(&folder_link.token, None, &outside.id, None)
            .await,
        Err(AppError::NotFound(_))
    ));

    service
        .batch_move_nodes(
            owner,
            NodeSpace::Default,
            std::slice::from_ref(&inside.id),
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        service
            .open_public_node_preview(&folder_link.token, None, &inside.id, None)
            .await,
        Err(AppError::NotFound(_))
    ));
    let empty_folder = service
        .public_link_items(&folder_link.token, None, None)
        .await
        .unwrap();
    assert!(empty_folder.is_empty());

    let multi = service
        .create_link(
            owner,
            CreateLink {
                node_id: None,
                node_ids: Some(vec![inside.id.clone(), outside.id.clone()]),
                collection_id: None,
                password: None,
                expires_at: None,
                max_views: None,
                max_downloads: None,
                permissions: None,
                upload: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(multi.kind, "multi");
    assert_eq!(
        service
            .public_link_items(&multi.token, None, None)
            .await
            .unwrap()
            .len(),
        2
    );
    assert!(matches!(
        service
            .open_public_node_preview(&multi.token, None, &folder.id, None)
            .await,
        Err(AppError::NotFound(_))
    ));

    let photo = upload(
        &service,
        owner,
        None,
        "collection.png",
        "image/png",
        b"not-a-real-png",
    )
    .await;
    let collection = service
        .create_collection(
            owner,
            CollectionInput {
                name: "Share album".to_string(),
                description: String::new(),
            },
        )
        .await
        .unwrap();
    service
        .add_collection_item(owner, &collection.id, &photo.id)
        .await
        .unwrap();
    let collection_link = service
        .create_link(
            owner,
            CreateLink {
                node_id: None,
                node_ids: None,
                collection_id: Some(collection.id.clone()),
                password: None,
                expires_at: None,
                max_views: None,
                max_downloads: None,
                permissions: None,
                upload: None,
            },
        )
        .await
        .unwrap();
    let collection_info = service
        .public_link_info(&collection_link.token)
        .await
        .unwrap();
    assert_eq!(collection_info.kind, "collection");
    assert_eq!(collection_info.items.len(), 1);
    assert_eq!(collection_info.items[0].id, photo.id);

    let upload_link = service
        .create_link(
            owner,
            CreateLink {
                node_id: Some(folder.id.clone()),
                node_ids: None,
                collection_id: None,
                password: None,
                expires_at: None,
                max_views: None,
                max_downloads: None,
                permissions: None,
                upload: Some(UploadPolicyInput {
                    allowed_extensions: Some(vec![".TXT".to_string()]),
                    max_files: Some(2),
                    max_file_size: Some(10),
                    max_total_size: Some(30),
                }),
            },
        )
        .await
        .unwrap();
    assert_eq!(upload_link.kind, "upload");
    assert_eq!(upload_link.capabilities, "upload");
    let policy = service
        .public_upload_policy(&upload_link.token, None)
        .await
        .unwrap();
    assert_eq!(policy.allowed_extensions, vec!["txt"]);
    assert_eq!(policy.uploaded_files, 0);

    let bad_extension = service
        .public_upload_file(
            &upload_link.token,
            None,
            "bad.bin",
            "application/octet-stream",
            3,
            chunks(b"bad"),
        )
        .await;
    assert!(matches!(bad_extension, Err(AppError::BadRequest(_))));
    let failed_size = service
        .public_upload_file(
            &upload_link.token,
            None,
            "short.txt",
            "text/plain",
            5,
            chunks(b"abc"),
        )
        .await;
    assert!(matches!(failed_size, Err(AppError::BadRequest(_))));
    assert_eq!(
        service
            .public_upload_policy(&upload_link.token, None)
            .await
            .unwrap()
            .uploaded_files,
        0
    );

    let uploaded = service
        .public_upload_file(
            &upload_link.token,
            None,
            "incoming.txt",
            "text/plain",
            5,
            chunks(b"hello"),
        )
        .await
        .unwrap();
    assert_eq!(uploaded.name, "incoming.txt");
    let policy_after = service
        .public_upload_policy(&upload_link.token, None)
        .await
        .unwrap();
    assert_eq!(policy_after.uploaded_files, 1);
    assert_eq!(policy_after.uploaded_bytes, 5);
    assert!(matches!(
        service
            .public_link_items(&upload_link.token, None, None)
            .await,
        Err(AppError::Forbidden(_))
    ));
    let same_name = service
        .public_upload_file(
            &upload_link.token,
            None,
            "incoming.txt",
            "text/plain",
            5,
            chunks(b"world"),
        )
        .await
        .unwrap();
    assert_eq!(same_name.name, "incoming.txt");
    let folder_nodes = service
        .list_nodes(owner, NodeSpace::Default, Some(&folder.id), None, None)
        .await
        .unwrap();
    assert_eq!(folder_nodes.len(), 2);
    let mut names = folder_nodes
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(names, vec!["incoming (1).txt", "incoming.txt"]);
    assert!(matches!(
        service
            .public_upload_file(
                &upload_link.token,
                None,
                "third.txt",
                "text/plain",
                5,
                chunks(b"third"),
            )
            .await,
        Err(AppError::QuotaExceeded(_))
    ));
}

fn chunks(bytes: &'static [u8]) -> ChunkStream {
    Box::pin(stream::iter(vec![Ok(Bytes::from_static(bytes))]))
}

async fn upload(
    service: &DriveService,
    owner_id: &str,
    parent_id: Option<&str>,
    name: &str,
    mime: &str,
    bytes: &'static [u8],
) -> rdrive_domain::Node {
    let session = service
        .initialize_upload(
            owner_id,
            NodeSpace::Default,
            NewUpload {
                parent_id: parent_id.map(ToOwned::to_owned),
                name: name.to_string(),
                size_bytes: bytes.len() as i64,
                mime_type: mime.to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(owner_id, NodeSpace::Default, &session.id, 1, chunks(bytes))
        .await
        .unwrap();
    service
        .complete_upload(
            owner_id,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap()
        .node
}

async fn upload_owned(
    service: &DriveService,
    owner_id: &str,
    parent_id: Option<&str>,
    name: &str,
    mime: &str,
    bytes: Vec<u8>,
    policy: UploadConflictPolicy,
) -> rdrive_domain::Node {
    let size_bytes = bytes.len() as i64;
    let session = service
        .initialize_upload(
            owner_id,
            NodeSpace::Default,
            NewUpload {
                parent_id: parent_id.map(ToOwned::to_owned),
                name: name.to_string(),
                size_bytes,
                mime_type: mime.to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    let stream: ChunkStream = Box::pin(stream::iter(vec![Ok(Bytes::from(bytes))]));
    service
        .stage_part(owner_id, NodeSpace::Default, &session.id, 1, stream)
        .await
        .unwrap();
    service
        .complete_upload(owner_id, NodeSpace::Default, &session.id, policy)
        .await
        .unwrap()
        .node
}

#[tokio::test]
async fn complete_vertical_flow_preserves_invariants() {
    let (service, _directory) = test_service(10_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    assert!(matches!(
        service
            .initialize_owner(InitializeOwner {
                username: "second".to_string(),
                password: "correct-horse".to_string(),
            })
            .await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        service
            .login(LoginRequest {
                username: "owner".to_string(),
                password: "wrong-password".to_string(),
            })
            .await,
        Err(AppError::Unauthorized)
    ));

    let folder = service
        .create_folder(&auth.user.id, NodeSpace::Default, None, "Projects")
        .await
        .unwrap();
    assert_eq!(folder.kind, NodeKind::Folder);
    assert!(matches!(
        service
            .create_folder(&auth.user.id, NodeSpace::Default, None, "projects")
            .await,
        Err(AppError::Conflict(_))
    ));

    let file = upload(
        &service,
        &auth.user.id,
        Some(&folder.id),
        "hello.txt",
        "text/plain",
        b"hello world",
    )
    .await;
    let session = service
        .initialize_upload(
            &auth.user.id,
            NodeSpace::Default,
            NewUpload {
                parent_id: Some(folder.id.clone()),
                name: "idempotent.bin".to_string(),
                size_bytes: 3,
                mime_type: "application/octet-stream".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            &auth.user.id,
            NodeSpace::Default,
            &session.id,
            1,
            chunks(b"abc"),
        )
        .await
        .unwrap();
    let first = service
        .complete_upload(
            &auth.user.id,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap()
        .node;
    let second = service
        .complete_upload(
            &auth.user.id,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap()
        .node;
    assert_eq!(first.id, second.id);
    assert!(matches!(
        service
            .initialize_upload(
                &auth.user.id,
                NodeSpace::Default,
                NewUpload {
                    parent_id: None,
                    name: "too-large.bin".to_string(),
                    size_bytes: 20_000,
                    mime_type: "application/octet-stream".to_string(),
                    chunk_size: None,
                }
            )
            .await,
        Err(AppError::QuotaExceeded(_))
    ));

    let mut opened = service
        .open_file(
            &auth.user.id,
            NodeSpace::Default,
            &file.id,
            Some((2, Some(4))),
        )
        .await
        .unwrap();
    let mut ranged = Vec::new();
    opened.reader.read_to_end(&mut ranged).await.unwrap();
    assert_eq!(ranged, b"llo");
    assert_eq!(opened.range_len, 3);

    let link = service
        .create_link(
            &auth.user.id,
            CreateLink {
                node_id: Some(file.id.clone()),
                node_ids: None,
                collection_id: None,
                password: Some("share-secret".to_string()),
                expires_at: None,
                max_views: Some(20),
                max_downloads: Some(20),
                permissions: None,
                upload: None,
            },
        )
        .await
        .unwrap();
    let public = service.public_link_info(&link.token).await.unwrap();
    assert!(public.locked);
    assert!(matches!(
        service.unlock_link(&link.token, "bad").await,
        Err(AppError::Forbidden(_))
    ));
    let grant = service
        .unlock_link(&link.token, "share-secret")
        .await
        .unwrap();
    let mut response = service
        .open_public_file(&link.token, Some(&grant.token), None)
        .await
        .unwrap();
    let mut downloaded = Vec::new();
    response.reader.read_to_end(&mut downloaded).await.unwrap();
    assert_eq!(downloaded, b"hello world");

    let document = service
        .create_document(
            &auth.user.id,
            DocumentInput {
                parent_id: None,
                name: "notes".to_string(),
                language: None,
                content: "# first".to_string(),
            },
        )
        .await
        .unwrap();
    assert_eq!(document.node.name, "notes.md");
    assert_eq!(document.node.mime_type, "text/markdown");
    let saved = service
        .save_document(
            &auth.user.id,
            &document.node.id,
            "# second",
            Some(&document.etag),
        )
        .await
        .unwrap();
    assert_ne!(document.etag, saved.etag);
    assert!(matches!(
        service
            .save_document(
                &auth.user.id,
                &document.node.id,
                "stale",
                Some(&document.etag)
            )
            .await,
        Err(AppError::PreconditionFailed(_))
    ));

    let csv = service
        .create_document(
            &auth.user.id,
            DocumentInput {
                parent_id: None,
                name: "metrics".to_string(),
                language: Some("csv".to_string()),
                content: "name,value\napi,42".to_string(),
            },
        )
        .await
        .unwrap();
    assert_eq!(csv.node.name, "metrics.csv");
    assert_eq!(csv.node.mime_type, "text/csv");
    assert_eq!(csv.language, "csv");
    let loaded_csv = service
        .get_document(&auth.user.id, &csv.node.id)
        .await
        .unwrap();
    assert_eq!(loaded_csv.language, "csv");
    assert_eq!(loaded_csv.content, "name,value\napi,42");

    let uploaded_markdown = upload(
        &service,
        &auth.user.id,
        None,
        "uploaded-notes.md",
        "application/octet-stream",
        b"# uploaded",
    )
    .await;
    assert_eq!(uploaded_markdown.mime_type, "text/markdown");

    let photo = upload(
        &service,
        &auth.user.id,
        None,
        "photo.png",
        "image/png",
        b"not-a-real-png",
    )
    .await;
    let media = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(media.len(), 1);
    let collection = service
        .create_collection(
            &auth.user.id,
            CollectionInput {
                name: "Favorites".to_string(),
                description: String::new(),
            },
        )
        .await
        .unwrap();
    service
        .add_collection_item(&auth.user.id, &collection.id, &photo.id)
        .await
        .unwrap();
    assert_eq!(
        service
            .list_collection_items(&auth.user.id, &collection.id)
            .await
            .unwrap()
            .len(),
        1
    );
    service
        .remove_collection_item(&auth.user.id, &collection.id, &photo.id)
        .await
        .unwrap();
    assert!(
        service
            .get_node(&auth.user.id, NodeSpace::Default, &photo.id)
            .await
            .is_ok()
    );

    service
        .trash_nodes(
            &auth.user.id,
            NodeSpace::Default,
            std::slice::from_ref(&file.id),
        )
        .await
        .unwrap();
    assert_eq!(
        service
            .list_trash(&auth.user.id, NodeSpace::Default)
            .await
            .unwrap()
            .len(),
        1
    );
    service
        .restore_nodes(
            &auth.user.id,
            NodeSpace::Default,
            std::slice::from_ref(&file.id),
        )
        .await
        .unwrap();
    assert!(
        service
            .get_node(&auth.user.id, NodeSpace::Default, &file.id)
            .await
            .is_ok()
    );

    let (code, _) = service.create_pairing_code(&auth.user.id).await.unwrap();
    let paired = service
        .pair_device(PairDeviceInput {
            code,
            name: "Test Phone".to_string(),
            platform: "android".to_string(),
            app_version: "0.2.0".to_string(),
        })
        .await
        .unwrap();
    let device = service.authenticate_device(&paired.token).await.unwrap();
    let bootstrap = service.sync_bootstrap(&device).await.unwrap();
    let mutation = SyncMutation {
        mutation_id: "mutation-1".to_string(),
        operation: "create_folder".to_string(),
        node_id: "3d0f2f5c-client-folder".to_string(),
        parent_id: None,
        name: Some("从手机创建".to_string()),
        base_version: None,
    };
    assert!(matches!(
        service
            .apply_sync_mutations(&device, std::slice::from_ref(&mutation))
            .await
            .unwrap()[0],
        SyncApplyResult::Applied { .. }
    ));
    assert!(matches!(
        service
            .apply_sync_mutations(&device, std::slice::from_ref(&mutation))
            .await
            .unwrap()[0],
        SyncApplyResult::Duplicate { .. }
    ));
    let delta = service
        .sync_delta(&device, bootstrap.cursor, 100)
        .await
        .unwrap();
    assert!(
        delta
            .changes
            .iter()
            .any(|change| change.entity_id == mutation.node_id)
    );
    service
        .revoke_device(&auth.user.id, &device.id)
        .await
        .unwrap();
    assert!(matches!(
        service.authenticate_device(&paired.token).await,
        Err(AppError::Unauthorized)
    ));

    service.logout(&auth.token).await.unwrap();
    assert!(matches!(
        service.authenticate_session(&auth.token).await,
        Err(AppError::Unauthorized)
    ));
}

#[tokio::test]
async fn uploading_motion_file_requeues_paired_photo_for_processing() {
    let (service, _directory) = test_service(10_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "pair-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let photo = upload(
        &service,
        &auth.user.id,
        None,
        "IMG_2001.jpg",
        "image/jpeg",
        b"not-a-real-jpeg",
    )
    .await;
    service.process_pending_media(8).await.unwrap();
    let media = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].processing_status, "ready");

    upload(
        &service,
        &auth.user.id,
        None,
        "IMG_2001.MOV",
        "video/quicktime",
        b"not-a-real-mov",
    )
    .await;
    let media = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(media[0].primary_file_id, photo.id);
    assert_eq!(media[0].processing_status, "pending");
}

#[tokio::test]
async fn media_metadata_is_replayed_and_invalidated_on_overwrite() {
    let (service, _directory) = test_service(10_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "meta-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let encoded: String = include_str!("../crates/rdrive-infra/tests/fixtures/exif-meta.jpg.hex")
        .split_whitespace()
        .collect();
    let fixture = hex::decode(encoded).unwrap();
    let node = upload_owned(
        &service,
        &auth.user.id,
        None,
        "meta.jpg",
        "image/jpeg",
        fixture.clone(),
        UploadConflictPolicy::Strict,
    )
    .await;
    let original_version = node.current_version_id.clone().unwrap();

    let pending = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(pending[0].processing_status, "pending");
    assert_eq!(pending[0].metadata_status, "pending");
    assert!(pending[0].metadata.is_none());

    service.process_pending_media(8).await.unwrap();
    let media = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    let asset = &media[0];
    assert_eq!(asset.processing_status, "ready");
    assert_eq!(asset.metadata_status, "ready");
    assert_eq!(
        asset.capture_time.as_ref().map(|value| value.to_rfc3339()),
        Some("2026-03-18T01:42:11+00:00".to_string())
    );
    let summary = asset.metadata.as_ref().expect("metadata summary");
    assert_eq!(summary.make.as_deref(), Some("Apple"));
    assert_eq!(summary.model.as_deref(), Some("iPhone 15 Pro"));
    assert_eq!(summary.creator.as_deref(), Some("Test Creator"));
    assert_eq!(
        summary.captured_at_local.as_deref(),
        Some("2026-03-18 09:42:11")
    );
    assert_eq!(summary.timezone.as_deref(), Some("+08:00"));
    assert!((summary.latitude.unwrap() - 31.236_761).abs() < 0.000_01);

    let clusters = service
        .media_map_clusters(&auth.user.id, 5, None)
        .await
        .unwrap();
    assert_eq!(clusters.len(), 1);
    assert_eq!(clusters[0].count, 1);
    assert_eq!(clusters[0].cover.id, asset.id);
    assert!((clusters[0].latitude - 31.236_761).abs() < 0.000_01);
    let outside = service
        .media_map_clusters(&auth.user.id, 5, Some((0.0, 0.0, 10.0, 10.0)))
        .await
        .unwrap();
    assert!(outside.is_empty());
    let inside = service
        .media_map_clusters(&auth.user.id, 5, Some((120.0, 30.0, 122.0, 32.0)))
        .await
        .unwrap();
    assert_eq!(inside.len(), 1);
    assert_eq!(inside[0].cover.id, asset.id);

    let detail = service
        .get_media_metadata(&auth.user.id, &node.id)
        .await
        .unwrap();
    assert_eq!(detail.status, "ready");
    assert_eq!(detail.node_version_id, original_version);
    let metadata = detail.metadata.expect("full metadata");
    assert_eq!(metadata.model.as_deref(), Some("iPhone 15 Pro"));
    assert_eq!(metadata.exposure_time_text.as_deref(), Some("1/250 s"));
    assert_eq!(metadata.iso, Some(64));

    let mut updated = fixture;
    let from = b"iPhone 15 Pro";
    let to = b"iPhone 15 Max";
    let position = updated
        .windows(from.len())
        .position(|window| window == from)
        .expect("model bytes");
    updated[position..position + from.len()].copy_from_slice(to);

    let replaced = upload_owned(
        &service,
        &auth.user.id,
        None,
        "meta.jpg",
        "image/jpeg",
        updated,
        UploadConflictPolicy::Overwrite,
    )
    .await;
    let current_version = replaced.current_version_id.clone().unwrap();
    assert_ne!(current_version, original_version);
    assert_eq!(replaced.id, node.id);

    let pending = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(pending[0].processing_status, "pending");
    assert_eq!(pending[0].metadata_status, "pending");
    assert!(pending[0].metadata.is_none());
    assert!(pending[0].capture_time.is_none());
    let pending_detail = service
        .get_media_metadata(&auth.user.id, &node.id)
        .await
        .unwrap();
    assert_eq!(pending_detail.status, "pending");
    assert!(pending_detail.metadata.is_none());
    assert_eq!(pending_detail.node_version_id, current_version);

    service.process_pending_media(8).await.unwrap();
    let media = service
        .list_media(&auth.user.id, Some("photo"))
        .await
        .unwrap();
    assert_eq!(media[0].metadata_status, "ready");
    assert_eq!(
        media[0]
            .metadata
            .as_ref()
            .and_then(|summary| summary.model.as_deref()),
        Some("iPhone 15 Max")
    );
    let detail = service
        .get_media_metadata(&auth.user.id, &node.id)
        .await
        .unwrap();
    assert_eq!(detail.node_version_id, current_version);
    assert_eq!(
        detail
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.model.as_deref()),
        Some("iPhone 15 Max")
    );
}

#[tokio::test]
async fn document_versions_respect_quota_without_losing_content() {
    let (service, _directory) = test_service(20).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "quotaowner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let document = service
        .create_document(
            &auth.user.id,
            DocumentInput {
                parent_id: None,
                name: "small".to_string(),
                language: None,
                content: "12345".to_string(),
            },
        )
        .await
        .unwrap();
    let rejected = service
        .save_document(
            &auth.user.id,
            &document.node.id,
            &"x".repeat(30),
            Some(&document.etag),
        )
        .await;
    assert!(matches!(rejected, Err(AppError::QuotaExceeded(_))));
    let current = service
        .get_document(&auth.user.id, &document.node.id)
        .await
        .unwrap();
    assert_eq!(current.content, "12345");
    assert_eq!(current.etag, document.etag);
}

#[tokio::test]
async fn vault_is_isolated_and_music_is_classified() {
    let (service, _directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "vaultowner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;

    let status = service.vault_status(owner, None).await.unwrap();
    assert!(!status.configured);
    assert!(!status.unlocked);

    assert!(matches!(
        service.setup_vault(owner, "12345").await,
        Err(AppError::BadRequest(_))
    ));
    let grant = service.setup_vault(owner, "vault1").await.unwrap();
    service
        .authenticate_vault(owner, &grant.token)
        .await
        .unwrap();
    assert!(matches!(
        service.setup_vault(owner, "another-secret").await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        service.unlock_vault(owner, "wrong-secret").await,
        Err(AppError::Forbidden(_))
    ));

    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Private,
            NewUpload {
                parent_id: None,
                name: "secret.mp3".to_string(),
                size_bytes: 8,
                mime_type: "audio/mpeg".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Private,
            &session.id,
            1,
            chunks(b"secret-a"),
        )
        .await
        .unwrap();
    let private_file = service
        .complete_upload(
            owner,
            NodeSpace::Private,
            &session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap()
        .node;
    assert_eq!(private_file.space, NodeSpace::Private);

    assert!(
        service
            .list_nodes(owner, NodeSpace::Default, None, None, None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        service
            .open_file(owner, NodeSpace::Default, &private_file.id, None)
            .await,
        Err(AppError::NotFound(_))
    ));
    assert_eq!(
        service
            .list_nodes(owner, NodeSpace::Private, None, None, None)
            .await
            .unwrap()
            .len(),
        1
    );
    let mut opened = service
        .open_file(owner, NodeSpace::Private, &private_file.id, None)
        .await
        .unwrap();
    let mut bytes = Vec::new();
    opened.reader.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"secret-a");
    assert!(
        service
            .list_media(owner, Some("music"))
            .await
            .unwrap()
            .is_empty()
    );

    let audio = upload(
        &service,
        owner,
        None,
        "track.mp3",
        "audio/mpeg",
        b"ID3-track",
    )
    .await;
    let music = service.list_media(owner, Some("music")).await.unwrap();
    assert_eq!(music.len(), 1);
    assert_eq!(music[0].primary_file_id, audio.id);
    assert_eq!(music[0].asset_kind, "music");

    let collection = service
        .create_collection(
            owner,
            CollectionInput {
                name: "公共集合".to_string(),
                description: String::new(),
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        service
            .add_collection_item(owner, &collection.id, &private_file.id)
            .await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        service
            .create_link(
                owner,
                CreateLink {
                    node_id: Some(private_file.id.clone()),
                    node_ids: None,
                    collection_id: None,
                    password: None,
                    expires_at: None,
                    max_views: None,
                    max_downloads: None,
                    permissions: None,
                    upload: None,
                }
            )
            .await,
        Err(AppError::NotFound(_))
    ));

    service
        .trash_nodes(
            owner,
            NodeSpace::Private,
            std::slice::from_ref(&private_file.id),
        )
        .await
        .unwrap();
    assert!(
        service
            .list_trash(owner, NodeSpace::Default)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        service
            .list_trash(owner, NodeSpace::Private)
            .await
            .unwrap()
            .len(),
        1
    );

    let (code, _) = service.create_pairing_code(owner).await.unwrap();
    let paired = service
        .pair_device(PairDeviceInput {
            code,
            name: "Vault Test Phone".to_string(),
            platform: "android".to_string(),
            app_version: "0.2.0".to_string(),
        })
        .await
        .unwrap();
    let device = service.authenticate_device(&paired.token).await.unwrap();
    let bootstrap = service.sync_bootstrap(&device).await.unwrap();
    assert!(
        bootstrap
            .nodes
            .iter()
            .all(|node| node.space == NodeSpace::Default && node.id != private_file.id)
    );

    service.lock_vault(owner).await.unwrap();
    assert!(matches!(
        service.authenticate_vault(owner, &grant.token).await,
        Err(AppError::Unauthorized)
    ));
}

#[tokio::test]
async fn storage_settings_block_relocating_existing_s3_objects() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(
        SqliteStore::connect(directory.path().join("rdrive.db"))
            .await
            .unwrap(),
    );
    let local = Arc::new(
        LocalBlobStore::new(directory.path().join("objects"))
            .await
            .unwrap(),
    );
    let blobs = Arc::new(StorageRouter::new(local, LOCAL_STORAGE_ID, Vec::new()).unwrap());
    let service_store: Arc<dyn DriveStore> = store.clone();
    let service = DriveService::new(
        service_store,
        blobs,
        Arc::new(Argon2PasswordHasher),
        Arc::new(SystemClock),
        Arc::new(LocalMediaProcessor::new()),
        AppConfig::default(),
    );
    service
        .initialize_owner(InitializeOwner {
            username: "storage-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let s3_update = |bucket: &str, secret_key: Option<&str>| StorageSettingsUpdate {
        backend: StorageBackend::S3,
        s3: Some(S3StorageSettingsUpdate {
            endpoint: "http://127.0.0.1:1".to_string(),
            region: Some("us-east-1".to_string()),
            bucket: bucket.to_string(),
            prefix: Some("objects".to_string()),
            access_key: "access".to_string(),
            secret_key: secret_key.map(ToOwned::to_owned),
        }),
    };
    service
        .update_storage_settings(s3_update("rdrive", Some("secret")))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO blobs(
             id, storage_id, storage_key, size_bytes, checksum_sha256,
             ref_count, state, created_at
         ) VALUES ('existing-s3', 's3', 'blobs/existing', 0, ?, 0, 'active', ?)",
    )
    .bind("0".repeat(64))
    .bind(chrono::Utc::now())
    .execute(store.pool())
    .await
    .unwrap();

    let blocked = service
        .update_storage_settings(s3_update("other-bucket", Some("secret")))
        .await
        .unwrap_err();
    assert!(matches!(blocked, AppError::BadRequest(_)));
    assert!(blocked.to_string().contains("Endpoint"));

    let rotated = service
        .update_storage_settings(s3_update("rdrive", None))
        .await
        .unwrap();
    assert_eq!(rotated.backend, StorageBackend::S3);
    assert!(
        rotated
            .s3
            .as_ref()
            .is_some_and(|settings| settings.secret_key_configured)
    );
}

fn blob_file_count(directory: &tempfile::TempDir) -> usize {
    std::fs::read_dir(directory.path().join("objects/blobs"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .count()
}

#[tokio::test]
async fn upload_dedup_reuses_blob_and_counts_unique_content_once() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "dedup-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let content = b"same-content";

    let first = upload(&service, owner, None, "first.txt", "text/plain", content).await;
    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "second.txt".to_string(),
                size_bytes: content.len() as i64,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(owner, NodeSpace::Default, &session.id, 1, chunks(content))
        .await
        .unwrap();
    let check = service
        .check_upload(owner, NodeSpace::Default, &session.id)
        .await
        .unwrap();
    assert!(check.name_conflict.is_none());
    assert_eq!(
        check
            .content_duplicate
            .as_ref()
            .map(|node| node.id.as_str()),
        Some(first.id.as_str())
    );
    assert!(check.overwrite_target.is_none());
    assert_eq!(check.checksum_sha256.len(), 64);

    let completed = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap();
    assert!(completed.blob_reused);
    assert!(!completed.overwritten);
    assert!(!completed.renamed);
    assert_eq!(completed.node.name, "second.txt");
    assert_ne!(completed.node.id, first.id);
    assert_eq!(blob_file_count(&directory), 1);
    let user = service.authenticate_session(&auth.token).await.unwrap();
    assert_eq!(user.used_bytes, content.len() as i64);
}

#[tokio::test]
async fn instant_upload_references_existing_content_without_uploading_again() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "instant-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let content = b"shared-instant-content";
    let first = upload(&service, owner, None, "first.txt", "text/plain", content).await;
    let checksum = hex::encode(Sha256::digest(content));
    let input = UploadLookupInput {
        parent_id: None,
        name: "reference.txt".to_string(),
        size_bytes: content.len() as i64,
        mime_type: Some("text/plain".to_string()),
        checksum_sha256: checksum.clone(),
    };
    let preflight = service
        .preflight_upload(owner, NodeSpace::Default, input.clone())
        .await
        .unwrap();
    assert_eq!(
        preflight
            .content_duplicate
            .as_ref()
            .map(|node| node.id.as_str()),
        Some(first.id.as_str())
    );

    let referenced = service
        .instant_upload(
            owner,
            NodeSpace::Default,
            input,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap();
    assert!(referenced.blob_reused);
    assert!(!referenced.overwritten);
    assert_ne!(referenced.node.id, first.id);
    assert_eq!(referenced.node.name, "reference.txt");
    assert_eq!(blob_file_count(&directory), 1);
    let user = service.authenticate_session(&auth.token).await.unwrap();
    assert_eq!(user.used_bytes, content.len() as i64);

    service
        .trash_nodes(owner, NodeSpace::Default, std::slice::from_ref(&first.id))
        .await
        .unwrap();
    service
        .purge_nodes(owner, NodeSpace::Default, std::slice::from_ref(&first.id))
        .await
        .unwrap();
    assert_eq!(blob_file_count(&directory), 1);
    let remaining = service
        .get_node(owner, NodeSpace::Default, &referenced.node.id)
        .await
        .unwrap();
    assert_eq!(remaining.name, "reference.txt");
}

#[tokio::test]
async fn auto_backup_reuse_policy_keeps_single_reference_in_same_directory() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "backup-reuse-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let content = b"backup-photo-content";
    let first = upload(&service, owner, None, "IMG_0001.jpg", "image/jpeg", content).await;
    let checksum = hex::encode(Sha256::digest(content));
    let input = UploadLookupInput {
        parent_id: None,
        name: "IMG_0001.jpg".to_string(),
        size_bytes: content.len() as i64,
        mime_type: Some("image/jpeg".to_string()),
        checksum_sha256: checksum.clone(),
    };
    let reused = service
        .instant_upload(
            owner,
            NodeSpace::Default,
            input,
            UploadConflictPolicy::Reuse,
        )
        .await
        .unwrap();
    assert!(reused.blob_reused);
    assert_eq!(reused.node.id, first.id);
    assert!(!reused.renamed);
    assert_eq!(
        service
            .list_nodes(owner, NodeSpace::Default, None, None, None)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        service
            .list_media(owner, Some("photo"))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(blob_file_count(&directory), 1);

    let folder = service
        .create_folder(owner, NodeSpace::Default, None, "相册")
        .await
        .unwrap();
    let referenced = service
        .instant_upload(
            owner,
            NodeSpace::Default,
            UploadLookupInput {
                parent_id: Some(folder.id.clone()),
                name: "album.jpg".to_string(),
                size_bytes: content.len() as i64,
                mime_type: Some("image/jpeg".to_string()),
                checksum_sha256: checksum.clone(),
            },
            UploadConflictPolicy::Reuse,
        )
        .await
        .unwrap();
    assert_ne!(referenced.node.id, first.id);
    assert_eq!(
        referenced.node.parent_id.as_deref(),
        Some(folder.id.as_str())
    );
    assert_eq!(blob_file_count(&directory), 1);
    assert_eq!(
        service
            .list_media(owner, Some("photo"))
            .await
            .unwrap()
            .len(),
        1
    );

    let changed = b"backup-photo-changed";
    let changed_node = upload_owned(
        &service,
        owner,
        None,
        "IMG_0001.jpg",
        "image/jpeg",
        changed.to_vec(),
        UploadConflictPolicy::KeepBoth,
    )
    .await;
    assert_eq!(changed_node.name, "IMG_0001 (1).jpg");
    let repeated = service
        .instant_upload(
            owner,
            NodeSpace::Default,
            UploadLookupInput {
                parent_id: None,
                name: "IMG_0001.jpg".to_string(),
                size_bytes: changed.len() as i64,
                mime_type: Some("image/jpeg".to_string()),
                checksum_sha256: hex::encode(Sha256::digest(changed)),
            },
            UploadConflictPolicy::Reuse,
        )
        .await
        .unwrap();
    assert_eq!(repeated.node.id, changed_node.id);
    let root_names = service
        .list_nodes(owner, NodeSpace::Default, None, Some(NodeKind::File), None)
        .await
        .unwrap()
        .into_iter()
        .map(|node| node.name)
        .collect::<Vec<_>>();
    assert_eq!(root_names.len(), 2);
    assert!(root_names.contains(&"IMG_0001.jpg".to_string()));
    assert!(root_names.contains(&"IMG_0001 (1).jpg".to_string()));
}

#[tokio::test]
async fn reuse_policy_regular_upload_reuses_existing_node_without_extra_reference() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "regular-reuse-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let content = b"regular-reuse-content";
    let first = upload(&service, owner, None, "same.jpg", "image/jpeg", content).await;
    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "same.jpg".to_string(),
                size_bytes: content.len() as i64,
                mime_type: "image/jpeg".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(owner, NodeSpace::Default, &session.id, 1, chunks(content))
        .await
        .unwrap();
    let completed = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Reuse,
        )
        .await
        .unwrap();
    assert!(completed.blob_reused);
    assert_eq!(completed.node.id, first.id);
    assert_eq!(blob_file_count(&directory), 1);
    assert_eq!(
        service
            .list_nodes(owner, NodeSpace::Default, None, None, None)
            .await
            .unwrap()
            .len(),
        1
    );
    let repeated = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::Reuse,
        )
        .await
        .unwrap();
    assert_eq!(repeated.node.id, first.id);
}

#[tokio::test]
async fn file_versions_preserve_history_and_restore_appends_a_new_version() {
    let (service, _directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "version-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let original = upload(
        &service,
        owner,
        None,
        "notes.txt",
        "text/plain",
        b"version one",
    )
    .await;
    let version_one = original.current_version_id.clone().unwrap();
    let overwritten = upload_owned(
        &service,
        owner,
        None,
        "notes.txt",
        "application/json",
        b"{\"version\":2}".to_vec(),
        UploadConflictPolicy::Overwrite,
    )
    .await;
    assert_eq!(overwritten.version, 2);
    let version_two = overwritten.current_version_id.clone().unwrap();

    let versions = service
        .list_file_versions(owner, NodeSpace::Default, &overwritten.id)
        .await
        .unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].id, version_two);
    assert!(versions[0].current);
    assert_eq!(versions[0].mime_type, "application/json");
    assert_eq!(versions[1].id, version_one);
    assert_eq!(versions[1].size_bytes, b"version one".len() as i64);
    assert_eq!(versions[1].mime_type, "text/plain");

    let mut historical = service
        .open_file_version(
            owner,
            NodeSpace::Default,
            &overwritten.id,
            &version_one,
            None,
        )
        .await
        .unwrap();
    assert_eq!(historical.content_type, "text/plain");
    let mut historical_bytes = Vec::new();
    historical
        .reader
        .read_to_end(&mut historical_bytes)
        .await
        .unwrap();
    assert_eq!(historical_bytes, b"version one");

    assert!(matches!(
        service
            .restore_file_version(owner, NodeSpace::Default, &overwritten.id, &version_two)
            .await,
        Err(AppError::Conflict(_))
    ));
    let restored = service
        .restore_file_version(owner, NodeSpace::Default, &overwritten.id, &version_one)
        .await
        .unwrap();
    assert_eq!(restored.version, 3);
    assert_eq!(restored.mime_type, "text/plain");
    assert_ne!(
        restored.current_version_id.as_deref(),
        Some(version_one.as_str())
    );
    let versions = service
        .list_file_versions(owner, NodeSpace::Default, &overwritten.id)
        .await
        .unwrap();
    assert_eq!(versions.len(), 3);
    assert!(versions.iter().any(|version| version.id == version_one));
    assert!(versions.iter().any(|version| version.id == version_two));

    let mut current = service
        .open_file(owner, NodeSpace::Default, &overwritten.id, None)
        .await
        .unwrap();
    let mut current_bytes = Vec::new();
    current
        .reader
        .read_to_end(&mut current_bytes)
        .await
        .unwrap();
    assert_eq!(current_bytes, b"version one");

    assert!(matches!(
        service
            .delete_file_version(
                owner,
                NodeSpace::Default,
                &overwritten.id,
                restored.current_version_id.as_deref().unwrap(),
            )
            .await,
        Err(AppError::Conflict(_))
    ));
    service
        .delete_file_version(owner, NodeSpace::Default, &overwritten.id, &version_two)
        .await
        .unwrap();
    assert_eq!(
        service
            .list_file_versions(owner, NodeSpace::Default, &overwritten.id)
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn file_version_retention_keeps_seven_recent_history_versions() {
    let (service, _directory) = test_service(10_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "version-retention-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let original = upload(
        &service,
        owner,
        None,
        "retained.txt",
        "text/plain",
        b"version 1",
    )
    .await;
    let mut current = original;
    for version in 2..=10 {
        current = upload_owned(
            &service,
            owner,
            None,
            "retained.txt",
            "text/plain",
            format!("version {version}").into_bytes(),
            UploadConflictPolicy::Overwrite,
        )
        .await;
    }
    assert_eq!(current.version, 10);
    let versions = service
        .list_file_versions(owner, NodeSpace::Default, &current.id)
        .await
        .unwrap();
    assert_eq!(versions.len(), 8);
    assert_eq!(
        versions
            .iter()
            .map(|version| version.version)
            .collect::<Vec<_>>(),
        vec![10, 9, 8, 7, 6, 5, 4, 3]
    );
    assert!(versions[0].current);
    assert!(versions[1..].iter().all(|version| !version.current));
}

#[tokio::test]
async fn cleanup_expires_history_older_than_seven_days() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(
        SqliteStore::connect(directory.path().join("rdrive.db"))
            .await
            .unwrap(),
    );
    let service_store: Arc<dyn DriveStore> = store.clone();
    let service = DriveService::new(
        service_store,
        Arc::new(
            LocalBlobStore::new(directory.path().join("objects"))
                .await
                .unwrap(),
        ),
        Arc::new(Argon2PasswordHasher),
        Arc::new(SystemClock),
        Arc::new(LocalMediaProcessor::new()),
        AppConfig {
            default_quota_bytes: 1_000_000,
            ..AppConfig::default()
        },
    );
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "version-expiry-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let original = upload(
        &service,
        owner,
        None,
        "expiring.txt",
        "text/plain",
        b"old history",
    )
    .await;
    let old_version = original.current_version_id.clone().unwrap();
    let current = upload_owned(
        &service,
        owner,
        None,
        "expiring.txt",
        "text/plain",
        b"current content".to_vec(),
        UploadConflictPolicy::Overwrite,
    )
    .await;
    sqlx::query("UPDATE node_versions SET created_at = ? WHERE id = ?")
        .bind(chrono::Utc::now() - chrono::Duration::days(8))
        .bind(&old_version)
        .execute(store.pool())
        .await
        .unwrap();

    let report = service.cleanup().await.unwrap();
    assert_eq!(report.removed_versions, 1);
    let versions = service
        .list_file_versions(owner, NodeSpace::Default, &current.id)
        .await
        .unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].id, current.current_version_id.clone().unwrap());
    assert!(versions[0].current);
}

#[tokio::test]
async fn restoring_a_large_historical_version_rolls_back_when_quota_is_insufficient() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(
        SqliteStore::connect(directory.path().join("rdrive.db"))
            .await
            .unwrap(),
    );
    let service_store: Arc<dyn DriveStore> = store.clone();
    let service = DriveService::new(
        service_store,
        Arc::new(
            LocalBlobStore::new(directory.path().join("objects"))
                .await
                .unwrap(),
        ),
        Arc::new(Argon2PasswordHasher),
        Arc::new(SystemClock),
        Arc::new(LocalMediaProcessor::new()),
        AppConfig {
            default_quota_bytes: 100,
            ..AppConfig::default()
        },
    );
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "version-quota-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let original = upload(
        &service,
        owner,
        None,
        "quota.txt",
        "text/plain",
        b"0123456789",
    )
    .await;
    let first_version = original.current_version_id.clone().unwrap();
    let current = upload_owned(
        &service,
        owner,
        None,
        "quota.txt",
        "text/plain",
        b"ok".to_vec(),
        UploadConflictPolicy::Overwrite,
    )
    .await;
    sqlx::query("UPDATE users SET quota_bytes = 5 WHERE id = ?")
        .bind(owner)
        .execute(store.pool())
        .await
        .unwrap();

    let rejected = service
        .restore_file_version(owner, NodeSpace::Default, &current.id, &first_version)
        .await;
    assert!(matches!(rejected, Err(AppError::QuotaExceeded(_))));

    let node = service
        .get_node(owner, NodeSpace::Default, &current.id)
        .await
        .unwrap();
    assert_eq!(node.version, 2);
    assert_eq!(
        node.current_version_id.as_deref(),
        current.current_version_id.as_deref()
    );
    assert_eq!(
        service
            .list_file_versions(owner, NodeSpace::Default, &current.id)
            .await
            .unwrap()
            .len(),
        2
    );
    let mut opened = service
        .open_file(owner, NodeSpace::Default, &current.id, None)
        .await
        .unwrap();
    let mut bytes = Vec::new();
    opened.reader.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"ok");
}

#[tokio::test]
async fn imagebed_published_version_is_locked_after_overwrite() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "version-imagebed-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    service
        .update_imagebed_settings(owner, ImagebedSettingsUpdate { enabled: true })
        .await
        .unwrap();
    service
        .update_imagebed_compression(owner, ImagebedCompressionUpdate { enabled: false })
        .await
        .unwrap();
    let bytes = b"published-image-v1".to_vec();
    let source = directory.path().join("published.png");
    std::fs::write(&source, &bytes).unwrap();
    service
        .upload_imagebed(
            owner,
            ImagebedUploadInput {
                name: "published.png".to_string(),
                mime_type: "image/png".to_string(),
                extension: "png".to_string(),
                size_bytes: bytes.len() as i64,
                checksum_sha256: Some(hex::encode(Sha256::digest(&bytes))),
                source_path: source,
                expires_at: None,
            },
            None,
        )
        .await
        .unwrap();
    let image = service
        .list_imagebed_images(owner)
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let node = service
        .get_node(owner, NodeSpace::Default, &image.node_id)
        .await
        .unwrap();
    let published_version = node.current_version_id.clone().unwrap();
    let overwritten = upload_owned(
        &service,
        owner,
        node.parent_id.as_deref(),
        "published.png",
        "image/png",
        b"unpublished-image-v2".to_vec(),
        UploadConflictPolicy::Overwrite,
    )
    .await;
    let versions = service
        .list_file_versions(owner, NodeSpace::Default, &overwritten.id)
        .await
        .unwrap();
    let published = versions
        .iter()
        .find(|version| version.id == published_version)
        .unwrap();
    assert!(published.published);
    assert!(!published.current);
    assert!(matches!(
        service
            .delete_file_version(
                owner,
                NodeSpace::Default,
                &overwritten.id,
                &published_version,
            )
            .await,
        Err(AppError::Conflict(_))
    ));
    let mut historical = service
        .open_file_version(
            owner,
            NodeSpace::Default,
            &overwritten.id,
            &published_version,
            None,
        )
        .await
        .unwrap();
    let mut downloaded = Vec::new();
    historical
        .reader
        .read_to_end(&mut downloaded)
        .await
        .unwrap();
    assert_eq!(downloaded, bytes);
}

#[tokio::test]
async fn imagebed_uploads_stay_in_hidden_folder_and_out_of_media_album() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "imagebed-hidden-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    service
        .update_imagebed_settings(owner, ImagebedSettingsUpdate { enabled: true })
        .await
        .unwrap();
    service
        .update_imagebed_compression(owner, ImagebedCompressionUpdate { enabled: false })
        .await
        .unwrap();
    let imagebed_bytes = b"imagebed-png-content".to_vec();
    let source = directory.path().join("pixel.png");
    std::fs::write(&source, &imagebed_bytes).unwrap();
    let checksum = hex::encode(Sha256::digest(&imagebed_bytes));
    let uploaded = service
        .upload_imagebed(
            owner,
            ImagebedUploadInput {
                name: "pixel.png".to_string(),
                mime_type: "image/png".to_string(),
                extension: "png".to_string(),
                size_bytes: imagebed_bytes.len() as i64,
                checksum_sha256: Some(checksum.clone()),
                source_path: source,
                expires_at: None,
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(uploaded.name, "pixel.png");

    let images = service.list_imagebed_images(owner).await.unwrap();
    assert_eq!(images.len(), 1);
    let imagebed_node = service
        .get_node(owner, NodeSpace::Default, &images[0].node_id)
        .await
        .unwrap();
    let folder = service
        .get_node(
            owner,
            NodeSpace::Default,
            imagebed_node.parent_id.as_deref().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(folder.name, ".图床");
    assert!(
        service
            .list_nodes(owner, NodeSpace::Default, None, None, None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        service
            .list_media(owner, Some("photo"))
            .await
            .unwrap()
            .is_empty()
    );

    let normal = upload(
        &service,
        owner,
        None,
        "normal.png",
        "image/png",
        b"normal-image-content",
    )
    .await;
    let media = service.list_media(owner, Some("photo")).await.unwrap();
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].primary_file_id, normal.id);
    let root_nodes = service
        .list_nodes(owner, NodeSpace::Default, None, None, None)
        .await
        .unwrap();
    assert_eq!(root_nodes.len(), 1);
    assert_eq!(root_nodes[0].id, normal.id);

    let shared = upload_owned(
        &service,
        owner,
        None,
        "shared.png",
        "image/png",
        imagebed_bytes,
        UploadConflictPolicy::Strict,
    )
    .await;
    let media = service.list_media(owner, Some("photo")).await.unwrap();
    assert_eq!(media.len(), 2);
    let shared_media = media
        .iter()
        .find(|asset| asset.name == "shared.png")
        .expect("normal upload of imagebed content should appear in album");
    assert_eq!(shared_media.primary_file_id, shared.id);
    assert_eq!(blob_file_count(&directory), 2);
}

#[tokio::test]
async fn upload_conflict_policies_handle_rename_and_overwrite() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "conflict-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let original = upload(&service, owner, None, "report.txt", "text/plain", b"alpha").await;

    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "report.txt".to_string(),
                size_bytes: 5,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(owner, NodeSpace::Default, &session.id, 1, chunks(b"bravo"))
        .await
        .unwrap();
    let check = service
        .check_upload(owner, NodeSpace::Default, &session.id)
        .await
        .unwrap();
    assert_eq!(
        check.name_conflict.as_ref().map(|node| node.id.as_str()),
        Some(original.id.as_str())
    );
    assert_eq!(check.suggested_name.as_deref(), Some("report (1).txt"));
    assert_eq!(
        check.overwrite_target.as_ref().map(|node| node.id.as_str()),
        Some(original.id.as_str())
    );
    assert!(check.content_duplicate.is_none());

    assert!(matches!(
        service
            .complete_upload(
                owner,
                NodeSpace::Default,
                &session.id,
                UploadConflictPolicy::Strict
            )
            .await,
        Err(AppError::Conflict(_))
    ));
    let kept = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::KeepBoth,
        )
        .await
        .unwrap();
    assert!(kept.renamed);
    assert!(!kept.overwritten);
    assert!(!kept.blob_reused);
    assert_eq!(kept.node.name, "report (1).txt");
    assert_ne!(kept.node.id, original.id);

    let overwrite_session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "report.txt".to_string(),
                size_bytes: 7,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Default,
            &overwrite_session.id,
            1,
            chunks(b"charlie"),
        )
        .await
        .unwrap();
    let second_check = service
        .check_upload(owner, NodeSpace::Default, &overwrite_session.id)
        .await
        .unwrap();
    assert_eq!(
        second_check.suggested_name.as_deref(),
        Some("report (2).txt")
    );
    let overwritten = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &overwrite_session.id,
            UploadConflictPolicy::Overwrite,
        )
        .await
        .unwrap();
    assert!(overwritten.overwritten);
    assert!(!overwritten.renamed);
    assert!(!overwritten.blob_reused);
    assert_eq!(overwritten.node.id, original.id);
    assert_eq!(overwritten.node.version, 2);
    assert_eq!(overwritten.node.name, "report.txt");

    let mut opened = service
        .open_file(owner, NodeSpace::Default, &original.id, None)
        .await
        .unwrap();
    let mut bytes = Vec::new();
    opened.reader.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"charlie");

    let same_content = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "report.txt".to_string(),
                size_bytes: 7,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Default,
            &same_content.id,
            1,
            chunks(b"charlie"),
        )
        .await
        .unwrap();
    let same_check = service
        .check_upload(owner, NodeSpace::Default, &same_content.id)
        .await
        .unwrap();
    assert_eq!(
        same_check
            .content_duplicate
            .as_ref()
            .map(|node| node.id.as_str()),
        Some(original.id.as_str())
    );
    let reuse_overwrite = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &same_content.id,
            UploadConflictPolicy::Overwrite,
        )
        .await
        .unwrap();
    assert!(reuse_overwrite.blob_reused);
    assert!(reuse_overwrite.overwritten);
    assert_eq!(reuse_overwrite.node.version, 3);
    assert_eq!(blob_file_count(&directory), 3);

    let nodes = service
        .list_nodes(owner, NodeSpace::Default, None, None, None)
        .await
        .unwrap();
    assert_eq!(nodes.len(), 2);
    let user = service.authenticate_session(&auth.token).await.unwrap();
    assert_eq!(user.used_bytes, 12);
}

#[tokio::test]
async fn overwrite_never_replaces_a_folder() {
    let (service, _directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "folder-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    service
        .create_folder(owner, NodeSpace::Default, None, "blocked")
        .await
        .unwrap();
    let session = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "blocked".to_string(),
                size_bytes: 4,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(owner, NodeSpace::Default, &session.id, 1, chunks(b"data"))
        .await
        .unwrap();
    let check = service
        .check_upload(owner, NodeSpace::Default, &session.id)
        .await
        .unwrap();
    assert!(check.name_conflict.is_some());
    assert!(check.overwrite_target.is_none());
    assert_eq!(check.suggested_name.as_deref(), Some("blocked (1)"));
    assert!(matches!(
        service
            .complete_upload(
                owner,
                NodeSpace::Default,
                &session.id,
                UploadConflictPolicy::Overwrite
            )
            .await,
        Err(AppError::Conflict(_))
    ));
    let kept = service
        .complete_upload(
            owner,
            NodeSpace::Default,
            &session.id,
            UploadConflictPolicy::KeepBoth,
        )
        .await
        .unwrap();
    assert!(kept.renamed);
    assert_eq!(kept.node.name, "blocked (1)");
}

#[tokio::test]
async fn dedup_never_crosses_private_and_default_spaces() {
    let (service, directory) = test_service(1_000_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "space-owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = &auth.user.id;
    let public = upload(&service, owner, None, "public.txt", "text/plain", b"bridge").await;

    let private_session = service
        .initialize_upload(
            owner,
            NodeSpace::Private,
            NewUpload {
                parent_id: None,
                name: "vault-copy.txt".to_string(),
                size_bytes: 6,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Private,
            &private_session.id,
            1,
            chunks(b"bridge"),
        )
        .await
        .unwrap();
    let private_check = service
        .check_upload(owner, NodeSpace::Private, &private_session.id)
        .await
        .unwrap();
    assert!(private_check.content_duplicate.is_none());
    let private_file = service
        .complete_upload(
            owner,
            NodeSpace::Private,
            &private_session.id,
            UploadConflictPolicy::Strict,
        )
        .await
        .unwrap();
    assert!(!private_file.blob_reused);
    assert_eq!(blob_file_count(&directory), 2);

    let private_duplicate = service
        .initialize_upload(
            owner,
            NodeSpace::Private,
            NewUpload {
                parent_id: None,
                name: "vault-copy-2.txt".to_string(),
                size_bytes: 6,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Private,
            &private_duplicate.id,
            1,
            chunks(b"bridge"),
        )
        .await
        .unwrap();
    let duplicate_check = service
        .check_upload(owner, NodeSpace::Private, &private_duplicate.id)
        .await
        .unwrap();
    assert_eq!(
        duplicate_check
            .content_duplicate
            .as_ref()
            .map(|node| node.id.as_str()),
        Some(private_file.node.id.as_str())
    );
    let reused = service
        .complete_upload(
            owner,
            NodeSpace::Private,
            &private_duplicate.id,
            UploadConflictPolicy::KeepBoth,
        )
        .await
        .unwrap();
    assert!(reused.blob_reused);
    assert_eq!(blob_file_count(&directory), 2);

    let default_duplicate = service
        .initialize_upload(
            owner,
            NodeSpace::Default,
            NewUpload {
                parent_id: None,
                name: "public-copy.txt".to_string(),
                size_bytes: 6,
                mime_type: "text/plain".to_string(),
                chunk_size: None,
            },
        )
        .await
        .unwrap();
    service
        .stage_part(
            owner,
            NodeSpace::Default,
            &default_duplicate.id,
            1,
            chunks(b"bridge"),
        )
        .await
        .unwrap();
    let default_check = service
        .check_upload(owner, NodeSpace::Default, &default_duplicate.id)
        .await
        .unwrap();
    assert_eq!(
        default_check
            .content_duplicate
            .as_ref()
            .map(|node| node.id.as_str()),
        Some(public.id.as_str())
    );
}

#[tokio::test]
async fn batch_copy_reuses_content_and_move_reports_item_conflicts() {
    let (service, directory) = test_service(10_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = auth.user.id.as_str();
    let source = service
        .create_folder(owner, NodeSpace::Default, None, "Photos")
        .await
        .unwrap();
    let nested = service
        .create_folder(owner, NodeSpace::Default, Some(&source.id), "Summer")
        .await
        .unwrap();
    let original = upload(
        &service,
        owner,
        Some(&nested.id),
        "cover.jpg",
        "image/jpeg",
        b"same-image-bytes",
    )
    .await;

    let first = service
        .batch_copy_nodes(
            owner,
            NodeSpace::Default,
            std::slice::from_ref(&source.id),
            None,
        )
        .await
        .unwrap();
    assert!(first[0].success);
    let first_copy = first[0].node.as_ref().unwrap();
    assert_eq!(first_copy.name, "Photos (copy 1)");
    assert_ne!(first_copy.id, source.id);
    let copied_nested = service
        .list_nodes(owner, NodeSpace::Default, Some(&first_copy.id), None, None)
        .await
        .unwrap();
    assert_eq!(copied_nested.len(), 1);
    assert_ne!(copied_nested[0].id, nested.id);
    let copied_file = service
        .list_nodes(
            owner,
            NodeSpace::Default,
            Some(&copied_nested[0].id),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(copied_file.len(), 1);
    assert_ne!(copied_file[0].id, original.id);
    assert_eq!(blob_file_count(&directory), 1);
    let mut opened = service
        .open_file(owner, NodeSpace::Default, &copied_file[0].id, None)
        .await
        .unwrap();
    let mut copied_bytes = Vec::new();
    opened.reader.read_to_end(&mut copied_bytes).await.unwrap();
    assert_eq!(copied_bytes, b"same-image-bytes");

    let second = service
        .batch_copy_nodes(
            owner,
            NodeSpace::Default,
            std::slice::from_ref(&source.id),
            None,
        )
        .await
        .unwrap();
    assert_eq!(second[0].node.as_ref().unwrap().name, "Photos (copy 2)");

    let destination = service
        .create_folder(owner, NodeSpace::Default, None, "Archive")
        .await
        .unwrap();
    let moved = service
        .batch_move_nodes(
            owner,
            NodeSpace::Default,
            std::slice::from_ref(&nested.id),
            Some(&destination.id),
        )
        .await
        .unwrap();
    assert!(moved[0].success);
    assert_eq!(
        moved[0].node.as_ref().unwrap().parent_id.as_deref(),
        Some(destination.id.as_str())
    );

    let rejected = service
        .batch_copy_nodes(
            owner,
            NodeSpace::Default,
            std::slice::from_ref(&source.id),
            Some(&source.id),
        )
        .await
        .unwrap();
    assert!(!rejected[0].success);
    assert_eq!(rejected[0].error.as_ref().unwrap().code, "bad_request");
}

#[tokio::test]
async fn archive_manifest_keeps_tree_paths_and_excludes_hidden_subtrees() {
    let (service, _directory) = test_service(10_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = auth.user.id.as_str();
    let root = service
        .create_folder(owner, NodeSpace::Default, None, "Trip")
        .await
        .unwrap();
    let empty = service
        .create_folder(owner, NodeSpace::Default, Some(&root.id), "Empty")
        .await
        .unwrap();
    let nested = service
        .create_folder(owner, NodeSpace::Default, Some(&root.id), "Photos")
        .await
        .unwrap();
    let file = upload(
        &service,
        owner,
        Some(&nested.id),
        "cover.jpg",
        "image/jpeg",
        b"cover",
    )
    .await;
    let hidden = service
        .create_folder(owner, NodeSpace::Default, Some(&root.id), ".图床")
        .await
        .unwrap();
    upload(
        &service,
        owner,
        Some(&hidden.id),
        "private.jpg",
        "image/jpeg",
        b"private",
    )
    .await;

    let archive = service
        .archive_manifest(owner, NodeSpace::Default, std::slice::from_ref(&root.id))
        .await
        .unwrap();
    assert_eq!(archive.filename, "Trip.zip");
    let paths = archive
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect::<Vec<_>>();
    assert!(paths.contains(&"Trip"));
    assert!(paths.contains(&"Trip/Empty"));
    assert!(paths.contains(&"Trip/Photos/cover.jpg"));
    assert!(!paths.iter().any(|path| path.contains(".图床")));
    assert!(
        archive
            .entries
            .iter()
            .any(|entry| entry.node_id == empty.id)
    );
    assert!(archive.entries.iter().any(|entry| entry.node_id == file.id));

    let nested_archive = service
        .archive_manifest(
            owner,
            NodeSpace::Default,
            &[root.id.clone(), nested.id.clone()],
        )
        .await;
    assert!(matches!(nested_archive, Err(AppError::BadRequest(_))));
}

#[tokio::test]
async fn favorites_recent_and_global_search_filter_hidden_nodes() {
    let (service, _directory) = test_service(10_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = auth.user.id.as_str();
    let folder = service
        .create_folder(owner, NodeSpace::Default, None, "Reports")
        .await
        .unwrap();
    let report = upload(
        &service,
        owner,
        Some(&folder.id),
        "100% report.txt",
        "text/plain",
        b"report",
    )
    .await;
    let hidden = service
        .create_folder(owner, NodeSpace::Default, None, ".图床")
        .await
        .unwrap();
    upload(
        &service,
        owner,
        Some(&hidden.id),
        "100% hidden.txt",
        "text/plain",
        b"hidden",
    )
    .await;
    let _ = service
        .open_file(owner, NodeSpace::Default, &report.id, None)
        .await
        .unwrap();

    let recent_accessed = service
        .list_recent_nodes(owner, NodeSpace::Default, false, 20)
        .await
        .unwrap();
    assert!(recent_accessed.iter().any(|item| item.node.id == report.id));
    assert!(
        recent_accessed
            .iter()
            .all(|item| !item.node.name.contains("hidden"))
    );
    let recent_uploaded = service
        .list_recent_nodes(owner, NodeSpace::Default, true, 20)
        .await
        .unwrap();
    assert!(recent_uploaded.iter().any(|item| item.node.id == report.id));
    assert!(
        recent_uploaded
            .iter()
            .all(|item| item.node.kind == NodeKind::File)
    );

    let favorite = service
        .set_favorite(owner, NodeSpace::Default, &report.id, true)
        .await
        .unwrap();
    assert!(favorite.favorited);
    assert_eq!(favorite.path, "Reports / 100% report.txt");
    let favorites = service
        .list_favorites(owner, NodeSpace::Default, 20)
        .await
        .unwrap();
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].node.id, report.id);
    service
        .set_favorite(owner, NodeSpace::Default, &report.id, false)
        .await
        .unwrap();
    assert!(
        service
            .list_favorites(owner, NodeSpace::Default, 20)
            .await
            .unwrap()
            .is_empty()
    );

    let literal = service
        .search_nodes(owner, NodeSpace::Default, "100%", 20)
        .await
        .unwrap();
    assert_eq!(literal.len(), 1);
    assert_eq!(literal[0].node.id, report.id);
    assert_eq!(literal[0].path, "Reports / 100% report.txt");
    let hidden_search = service
        .search_nodes(owner, NodeSpace::Default, "hidden", 20)
        .await
        .unwrap();
    assert!(hidden_search.is_empty());

    service
        .trash_nodes(owner, NodeSpace::Default, std::slice::from_ref(&report.id))
        .await
        .unwrap();
    assert!(
        service
            .search_nodes(owner, NodeSpace::Default, "100% report", 20)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn album_management_cover_favorite_archive_and_capture_time() {
    let (service, _directory) = test_service(10_000).await;
    let auth = service
        .initialize_owner(InitializeOwner {
            username: "owner".to_string(),
            password: "correct-horse".to_string(),
        })
        .await
        .unwrap();
    let owner = auth.user.id.as_str();
    upload(
        &service,
        owner,
        None,
        "alpha.png",
        "image/png",
        b"album-alpha-content",
    )
    .await;
    upload(
        &service,
        owner,
        None,
        "beta.png",
        "image/png",
        b"album-beta-content",
    )
    .await;
    let media = service.list_media(owner, Some("photo")).await.unwrap();
    assert_eq!(media.len(), 2);
    let alpha = media
        .iter()
        .find(|asset| asset.name == "alpha.png")
        .unwrap()
        .clone();
    let beta = media
        .iter()
        .find(|asset| asset.name == "beta.png")
        .unwrap()
        .clone();

    let collection = service
        .create_collection(
            owner,
            CollectionInput {
                name: "Trip".to_string(),
                description: String::new(),
            },
        )
        .await
        .unwrap();
    let renamed = service
        .update_collection(
            owner,
            &collection.id,
            CollectionUpdateInput {
                name: Some("Summer Trip".to_string()),
                description: Some("2026".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(renamed.name, "Summer Trip");
    assert_eq!(renamed.description, "2026");
    assert!(renamed.cover_asset_id.is_none());

    service
        .collection_asset(owner, &collection.id, &alpha.id, true)
        .await
        .unwrap();
    service
        .collection_asset(owner, &collection.id, &beta.id, true)
        .await
        .unwrap();
    let with_cover = service
        .update_collection(
            owner,
            &collection.id,
            CollectionUpdateInput {
                cover_asset_id: Some(alpha.id.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        with_cover.cover_asset_id.as_deref(),
        Some(alpha.id.as_str())
    );

    service
        .collection_asset(owner, &collection.id, &alpha.id, false)
        .await
        .unwrap();
    let fallback = service.list_collections(owner).await.unwrap();
    assert_eq!(
        fallback[0].cover_asset_id.as_deref(),
        Some(beta.id.as_str()),
        "removing the cover member falls back to another visible member"
    );
    let invalid_cover = service
        .update_collection(
            owner,
            &collection.id,
            CollectionUpdateInput {
                cover_asset_id: Some(alpha.id.clone()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(invalid_cover, Err(AppError::BadRequest(_))));

    service
        .update_media(
            owner,
            &alpha.id,
            MediaUpdateInput {
                favorite: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let favorites = service
        .search_media_page(
            owner,
            &MediaSearchFilter {
                favorite_only: true,
                ..Default::default()
            },
            0,
            50,
        )
        .await
        .unwrap();
    assert_eq!(favorites.items.len(), 1);
    assert_eq!(favorites.items[0].id, alpha.id);
    assert!(favorites.items[0].favorite);

    service
        .update_media(
            owner,
            &beta.id,
            MediaUpdateInput {
                archived: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let visible = service.list_media(owner, Some("photo")).await.unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(
        visible[0].id, alpha.id,
        "archived assets leave the timeline"
    );
    let archived = service
        .search_media_page(
            owner,
            &MediaSearchFilter {
                archived_only: true,
                ..Default::default()
            },
            0,
            50,
        )
        .await
        .unwrap();
    assert_eq!(archived.items.len(), 1);
    assert_eq!(archived.items[0].id, beta.id);
    assert!(archived.items[0].archived);
    service
        .update_media(
            owner,
            &beta.id,
            MediaUpdateInput {
                archived: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        service
            .list_media(owner, Some("photo"))
            .await
            .unwrap()
            .len(),
        2
    );

    service
        .update_media(
            owner,
            &alpha.id,
            MediaUpdateInput {
                capture_time: Some("2020-01-02T03:04:05Z".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let corrected = service
        .list_media(owner, Some("photo"))
        .await
        .unwrap()
        .into_iter()
        .find(|asset| asset.id == alpha.id)
        .unwrap();
    assert!(corrected.capture_time_manual);
    assert_eq!(
        corrected.capture_time.unwrap().to_rfc3339(),
        "2020-01-02T03:04:05+00:00"
    );
    service
        .update_media(
            owner,
            &alpha.id,
            MediaUpdateInput {
                reset_capture_time: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let reset = service
        .list_media(owner, Some("photo"))
        .await
        .unwrap()
        .into_iter()
        .find(|asset| asset.id == alpha.id)
        .unwrap();
    assert!(!reset.capture_time_manual);
    assert_ne!(
        reset
            .capture_time
            .map(|value| value.to_rfc3339())
            .as_deref(),
        Some("2020-01-02T03:04:05+00:00")
    );

    service
        .delete_collection(owner, &collection.id)
        .await
        .unwrap();
    assert!(service.list_collections(owner).await.unwrap().is_empty());
    assert_eq!(
        service
            .list_media(owner, Some("photo"))
            .await
            .unwrap()
            .len(),
        2,
        "deleting a collection never deletes media"
    );
}
