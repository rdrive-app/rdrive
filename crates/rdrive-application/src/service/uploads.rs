use super::*;

impl DriveService {
    pub async fn initialize_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        input: NewUpload,
    ) -> Result<UploadSession, AppError> {
        self.create_upload_session(owner_id, space, input, true)
            .await
    }

    pub(crate) async fn create_upload_session(
        &self,
        owner_id: &str,
        space: NodeSpace,
        input: NewUpload,
        enforce_media_limit: bool,
    ) -> Result<UploadSession, AppError> {
        self.reload_storage_settings().await?;
        if input.size_bytes < 0 {
            return Err(AppError::BadRequest("文件大小不能为负数".to_string()));
        }
        let site = self.site_settings().await?;
        let mime_type = normalize_upload_mime(&input.name, &input.mime_type);
        if enforce_media_limit {
            validate_media_size(
                &input.name,
                &mime_type,
                input.size_bytes,
                site.max_media_bytes,
            )?;
        }
        if site.max_part_size < 64 * 1024 {
            return Err(AppError::Internal("分片大小配置无效".into()));
        }
        let chunk_size = input
            .chunk_size
            .unwrap_or(site.default_chunk_size)
            .clamp(64 * 1024, site.max_part_size);
        let part_count = if input.size_bytes == 0 {
            1
        } else {
            (input.size_bytes - 1) / chunk_size + 1
        };
        if part_count > 100_000 {
            return Err(AppError::BadRequest("分片数量过多".to_string()));
        }
        let now = self.clock.now();
        let upload = UploadSession {
            id: new_id(),
            owner_id: owner_id.to_string(),
            parent_id: input.parent_id,
            space,
            storage_id: self.blobs.default_storage_id().to_string(),
            name: clean_name(&input.name),
            size_bytes: input.size_bytes,
            mime_type,
            chunk_size,
            part_count,
            state: "initialized".to_string(),
            reserved_bytes: input.size_bytes,
            result_node_id: None,
            checksum_sha256: None,
            expires_at: now + Duration::hours(self.config.upload_ttl_hours),
            created_at: now,
            updated_at: now,
        };
        self.store.create_upload(&upload).await
    }

    pub async fn upload_session(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
    ) -> Result<UploadSession, AppError> {
        let upload = self
            .store
            .get_upload(owner_id, session_id)
            .await?
            .ok_or_else(|| AppError::NotFound("上传会话不存在".to_string()))?;
        if upload.space != space {
            return Err(AppError::NotFound("上传会话不存在".to_string()));
        }
        Ok(upload)
    }

    pub async fn upload_parts(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
    ) -> Result<Vec<UploadPart>, AppError> {
        let upload = self.upload_session(owner_id, space, session_id).await?;
        if upload.state != "initialized" {
            return Err(AppError::Conflict("上传会话当前不可续传".to_string()));
        }
        if upload.expires_at <= self.clock.now() {
            return Err(AppError::Gone("上传会话已过期".to_string()));
        }
        self.store.list_upload_parts(session_id).await
    }

    pub async fn stage_part(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
        part_no: i64,
        stream: crate::ports::ChunkStream,
    ) -> Result<UploadPart, AppError> {
        let upload = self.upload_session(owner_id, space, session_id).await?;
        if upload.state != "initialized" {
            return Err(AppError::Conflict("上传会话当前不可写".to_string()));
        }
        let now = self.clock.now();
        if upload.expires_at <= now {
            return Err(AppError::Gone("上传会话已过期".to_string()));
        }
        if part_no < 1 || part_no > upload.part_count {
            return Err(AppError::BadRequest("分片编号超出范围".to_string()));
        }
        let max = u64::try_from(upload.chunk_size)
            .map_err(|_| AppError::Internal("分片大小配置无效".to_string()))?;
        let stored = self
            .blobs
            .write_part(session_id, part_no, stream, max)
            .await?;
        if stored.size_bytes > upload.chunk_size {
            self.blobs.discard_upload(session_id).await?;
            return Err(AppError::PayloadTooLarge(
                "分片超过会话分片大小".to_string(),
            ));
        }
        let part = UploadPart {
            session_id: session_id.to_string(),
            part_no,
            size_bytes: stored.size_bytes,
            checksum_sha256: stored.checksum_sha256,
            received_at: now,
        };
        if let Err(error) = self.store.save_upload_part(&part).await {
            let _ = self.blobs.discard_upload(session_id).await;
            return Err(error);
        }
        Ok(part)
    }

    pub async fn check_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
    ) -> Result<UploadCheck, AppError> {
        let upload = self.upload_session(owner_id, space, session_id).await?;
        if upload.state != "initialized" {
            return Err(AppError::Conflict("上传会话当前不可检测".to_string()));
        }
        let now = self.clock.now();
        if upload.expires_at <= now {
            return Err(AppError::Gone("上传会话已过期".to_string()));
        }
        let parts = self.store.list_upload_parts(session_id).await?;
        let numbers = validate_upload_parts(&upload, &parts)?;
        let checksum = match upload.checksum_sha256.as_deref() {
            Some(checksum) => checksum.to_string(),
            None => {
                let stored = self.blobs.checksum_upload(session_id, &numbers).await?;
                if stored.size_bytes != upload.size_bytes {
                    return Err(AppError::BadRequest("分片总大小与声明不一致".to_string()));
                }
                self.store
                    .set_upload_checksum(owner_id, session_id, &stored.checksum_sha256, now)
                    .await?;
                stored.checksum_sha256
            }
        };
        self.store
            .check_upload_conflicts(
                owner_id,
                space,
                upload.parent_id.as_deref(),
                &upload.name,
                upload.size_bytes,
                &checksum,
            )
            .await
    }

    pub async fn preflight_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        input: UploadLookupInput,
    ) -> Result<UploadCheck, AppError> {
        if input.size_bytes < 0 {
            return Err(AppError::BadRequest("文件大小无效".to_string()));
        }
        let max = self.site_settings().await?.max_media_bytes;
        validate_media_size(
            &input.name,
            input.mime_type.as_deref().unwrap_or_default(),
            input.size_bytes,
            max,
        )?;
        let checksum = normalize_checksum(&input.checksum_sha256)?;
        self.store
            .check_upload_conflicts(
                owner_id,
                space,
                input.parent_id.as_deref(),
                &clean_name(&input.name),
                input.size_bytes,
                &checksum,
            )
            .await
    }

    pub async fn instant_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        input: UploadLookupInput,
        policy: UploadConflictPolicy,
    ) -> Result<UploadFinalizeResult, AppError> {
        self.instant_upload_checked(owner_id, space, input, policy, None)
            .await
    }

    pub async fn instant_upload_checked(
        &self,
        owner_id: &str,
        space: NodeSpace,
        input: UploadLookupInput,
        policy: UploadConflictPolicy,
        expected: Option<(&str, i64)>,
    ) -> Result<UploadFinalizeResult, AppError> {
        if input.size_bytes <= 0 {
            return Err(AppError::BadRequest("文件大小无效".to_string()));
        }
        let max = self.site_settings().await?.max_media_bytes;
        validate_media_size(
            &input.name,
            input.mime_type.as_deref().unwrap_or_default(),
            input.size_bytes,
            max,
        )?;
        let checksum = normalize_checksum(&input.checksum_sha256)?;
        self.store
            .finalize_reference(
                owner_id,
                space,
                input.parent_id.as_deref(),
                &clean_name(&input.name),
                input.size_bytes,
                &checksum,
                policy,
                expected,
                self.clock.now(),
                max,
            )
            .await
    }

    pub async fn complete_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
        policy: UploadConflictPolicy,
    ) -> Result<UploadFinalizeResult, AppError> {
        self.complete_upload_checked(owner_id, space, session_id, policy, None)
            .await
    }

    pub async fn complete_upload_checked(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
        policy: UploadConflictPolicy,
        expected: Option<(&str, i64)>,
    ) -> Result<UploadFinalizeResult, AppError> {
        let upload = self.upload_session(owner_id, space, session_id).await?;
        if upload.state == "completed" {
            if let Some(node_id) = upload.result_node_id
                && let Some(node) = self.store.get_node(owner_id, &node_id, false).await?
                && node.space == space
            {
                return Ok(UploadFinalizeResult {
                    renamed: node.name != upload.name,
                    node,
                    blob_reused: false,
                    overwritten: false,
                });
            }
            return Err(AppError::Conflict("上传已完成但结果不可用".to_string()));
        }
        if upload.state != "initialized" {
            return Err(AppError::Conflict("上传会话当前不可完成".to_string()));
        }
        if upload.expires_at <= self.clock.now() {
            return Err(AppError::Gone("上传会话已过期".to_string()));
        }

        let parts = self.store.list_upload_parts(session_id).await?;
        let numbers = validate_upload_parts(&upload, &parts)?;

        let blob_id = new_id();
        let storage_key = format!("blobs/{blob_id}");
        let target = BlobLocator::new(upload.storage_id.clone(), storage_key.clone());
        let stored = self
            .blobs
            .assemble_upload(session_id, &numbers, &target)
            .await?;
        if stored.size_bytes != upload.size_bytes {
            let _ = self.blobs.delete(&target).await;
            return Err(AppError::Internal("合并后的对象大小不一致".to_string()));
        }
        let blob = NewBlob {
            id: blob_id,
            storage_id: upload.storage_id,
            storage_key,
            size_bytes: stored.size_bytes,
            checksum_sha256: stored.checksum_sha256,
        };
        let result = self
            .store
            .finalize_upload(
                owner_id,
                session_id,
                &blob,
                policy,
                expected,
                self.clock.now(),
            )
            .await;
        match result {
            Ok(result) => {
                if result.blob_reused
                    && let Err(error) = self.blobs.delete(&target).await
                {
                    tracing::warn!(%error, key = %target.key, "删除重复合并对象失败");
                }
                if let Err(error) = self.blobs.discard_upload(session_id).await {
                    tracing::warn!(%error, %session_id, "清理已完成上传暂存失败");
                }
                Ok(result)
            }
            Err(error) => {
                let _ = self.blobs.delete(&target).await;
                Err(error)
            }
        }
    }

    pub async fn cancel_upload(
        &self,
        owner_id: &str,
        space: NodeSpace,
        session_id: &str,
    ) -> Result<(), AppError> {
        let Some(upload) = self.store.get_upload(owner_id, session_id).await? else {
            return Ok(());
        };
        if upload.space != space {
            return Ok(());
        }
        let result = self
            .store
            .cancel_upload(owner_id, session_id, self.clock.now())
            .await?;
        if result.is_some() {
            self.blobs.discard_upload(session_id).await?;
        }
        Ok(())
    }
}
