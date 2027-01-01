use super::*;

impl DriveService {
    pub async fn authenticate_imagebed_token(&self, token: &str) -> Result<String, AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::Forbidden("图床功能未开启".to_string()));
        }
        if let Ok(user) = self.authenticate_session(token).await {
            return Ok(user.id);
        }
        let Some(rest) = token.strip_prefix("rdi_img_") else {
            return Err(AppError::Unauthorized);
        };
        let Some((key_id, secret)) = rest.split_once('_') else {
            return Err(AppError::Unauthorized);
        };
        if key_id.is_empty() || secret.is_empty() {
            return Err(AppError::Unauthorized);
        }
        let now = self.clock.now();
        let Some(record) = self.store.api_token_by_key_id(key_id).await? else {
            return Err(AppError::Unauthorized);
        };
        if record.purpose != IMAGEBED_PURPOSE
            || record.revoked_at.is_some()
            || record
                .expires_at
                .is_some_and(|expires_at| expires_at <= now)
            || record.token_hash != token_hash(token)
            || !record
                .scopes
                .split(',')
                .any(|scope| scope.trim() == IMAGEBED_UPLOAD_SCOPE)
        {
            return Err(AppError::Unauthorized);
        }
        self.store.touch_api_token(&record.id, now).await?;
        Ok(record.owner_id)
    }

    pub async fn imagebed_settings(
        &self,
        owner_id: &str,
    ) -> Result<ImagebedSettingsView, AppError> {
        let enabled = self.store.imagebed_enabled().await?;
        let compression_enabled = self.store.imagebed_compression_enabled().await?;
        let now = self.clock.now();
        let token = self
            .store
            .active_api_token(owner_id, IMAGEBED_PURPOSE, now)
            .await?;
        let overrides = self.site_overrides().await?;
        let site = overrides.resolve(&self.config);
        Ok(ImagebedSettingsView {
            enabled,
            compression_enabled,
            public_base_url: site.public_base_url,
            max_upload_bytes: site.max_imagebed_bytes,
            defaults: crate::ImagebedOverrides {
                public_base_url: self.config.public_base_url.clone(),
                max_imagebed_bytes: Some(self.config.max_imagebed_bytes),
            },
            overrides: crate::ImagebedOverrides {
                public_base_url: overrides.public_base_url,
                max_imagebed_bytes: overrides.max_imagebed_bytes,
            },
            upload_scope: IMAGEBED_UPLOAD_SCOPE,
            authorization: token
                .as_ref()
                .map(imagebed_authorization_view)
                .unwrap_or_else(empty_imagebed_authorization_view),
        })
    }

    pub async fn update_imagebed_settings(
        &self,
        owner_id: &str,
        input: ImagebedSettingsUpdate,
    ) -> Result<ImagebedSettingsView, AppError> {
        self.store
            .save_imagebed_enabled(input.enabled, self.clock.now())
            .await?;
        self.imagebed_settings(owner_id).await
    }

    pub async fn update_imagebed_overrides(
        &self,
        owner_id: &str,
        mut input: crate::ImagebedOverrides,
    ) -> Result<ImagebedSettingsView, AppError> {
        input.validate()?;
        self.store
            .patch_site_overrides(serde_json::json!(input), self.clock.now())
            .await?;
        self.imagebed_settings(owner_id).await
    }

    pub async fn update_imagebed_compression(
        &self,
        owner_id: &str,
        input: ImagebedCompressionUpdate,
    ) -> Result<ImagebedSettingsView, AppError> {
        self.store
            .save_imagebed_compression_enabled(input.enabled, self.clock.now())
            .await?;
        self.imagebed_settings(owner_id).await
    }

    pub async fn reset_imagebed_authorization(
        &self,
        owner_id: &str,
        input: ResetImagebedAuthorization,
    ) -> Result<IssuedImagebedAuthorization, AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::Forbidden("图床功能未开启".to_string()));
        }
        let user = self
            .store
            .user_by_id(owner_id)
            .await?
            .ok_or(AppError::Unauthorized)?;
        if !self
            .hasher
            .verify(&input.password, &user.password_hash)
            .await?
        {
            return Err(AppError::Forbidden("当前密码不正确".to_string()));
        }
        let now = self.clock.now();
        let key_id = random_alphanumeric(16);
        let secret = random_alphanumeric(48);
        let token = format!("rdi_img_{key_id}_{secret}");
        let record = ApiTokenRecord {
            id: new_id(),
            owner_id: owner_id.to_string(),
            name: "PicGo 图床".to_string(),
            purpose: IMAGEBED_PURPOSE.to_string(),
            key_id,
            token_hash: token_hash(&token),
            display_prefix: format!("rdi_img_{}", &token[8..24]),
            display_suffix: token[token.len().saturating_sub(4)..].to_string(),
            scopes: IMAGEBED_UPLOAD_SCOPE.to_string(),
            created_at: now,
            last_used_at: None,
            expires_at: None,
            revoked_at: None,
        };
        self.store
            .revoke_api_tokens(owner_id, IMAGEBED_PURPOSE, now)
            .await?;
        self.store.insert_api_token(&record).await?;
        Ok(IssuedImagebedAuthorization {
            token,
            authorization: imagebed_authorization_view(&record),
        })
    }

    pub async fn upload_imagebed(
        &self,
        owner_id: &str,
        input: ImagebedUploadInput,
        idempotency_key: Option<&str>,
    ) -> Result<ImagebedUploadView, AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::Forbidden("图床功能未开启".to_string()));
        }
        if input.size_bytes <= 0 {
            return Err(AppError::BadRequest("图片文件不能为空".to_string()));
        }
        let max_upload_bytes = self.site_settings().await?.max_imagebed_bytes;
        if input.size_bytes > max_upload_bytes {
            return Err(AppError::PayloadTooLarge("图片超过图床上传大小限制".into()));
        }
        let now = self.clock.now();
        if input.expires_at.is_some_and(|expires_at| expires_at <= now) {
            return Err(AppError::BadRequest(
                "图片过期时间必须晚于当前时间".to_string(),
            ));
        }
        let extension = input.extension.trim().to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif"
        ) {
            return Err(AppError::BadRequest("不支持的图床图片格式".to_string()));
        }
        if let (Some(key), Some(checksum)) = (
            idempotency_key.filter(|value| !value.trim().is_empty()),
            input.checksum_sha256.as_deref(),
        ) && let Some(previous) = self.store.imagebed_request(owner_id, key, now).await?
        {
            if previous.checksum_sha256 != checksum {
                return Err(AppError::Conflict(
                    "相同的 Idempotency-Key 不能用于不同图片".to_string(),
                ));
            }
            return serde_json::from_str(&previous.response_json)
                .map_err(|error| AppError::Internal(format!("解析幂等上传结果失败: {error}")));
        }
        let source_size = tokio::fs::metadata(&input.source_path)
            .await
            .map_err(|error| AppError::Internal(format!("读取图片暂存文件失败: {error}")))?
            .len();
        if source_size != input.size_bytes as u64 {
            return Err(AppError::BadRequest("图片暂存大小不一致".to_string()));
        }
        let mut upload_name = input.name.clone();
        let mut upload_mime_type = input.mime_type.clone();
        let link_extension = extension.clone();
        let mut upload_size_bytes = input.size_bytes;
        let mut upload_source_path = input.source_path.clone();
        let compression_enabled = self.store.imagebed_compression_enabled().await?;
        let representation = if compression_enabled {
            "compressed"
        } else {
            "original"
        };
        let mut compression_workspace = None;
        if compression_enabled && extension != "webp" {
            let workspace = tempfile::tempdir()
                .map_err(|error| AppError::Internal(format!("创建图片压缩目录失败: {error}")))?;
            let compressed = self
                .media
                .compress_image(MediaCompressionInput {
                    work_dir: workspace.path().to_path_buf(),
                    source_path: input.source_path.clone(),
                    name: input.name.clone(),
                    mime_type: input.mime_type.clone(),
                })
                .await?;
            let (size_bytes, _) = super::operations::checksum_file(&compressed.path).await?;
            if size_bytes > u64::try_from(max_upload_bytes).unwrap_or(0) {
                return Err(AppError::PayloadTooLarge(
                    "压缩后的图片超过图床上传大小限制".into(),
                ));
            }
            upload_name = compressed_name(&input.name, &compressed.extension);
            upload_mime_type = compressed.mime_type;
            upload_size_bytes = i64::try_from(size_bytes)
                .map_err(|_| AppError::Internal("压缩图片大小无效".to_string()))?;
            upload_source_path = compressed.path;
            compression_workspace = Some(workspace);
        }
        let _compression_workspace = compression_workspace;
        let folder = self.ensure_imagebed_folder(owner_id, now).await?;
        let session = self
            .create_upload_session(
                owner_id,
                NodeSpace::Default,
                NewUpload {
                    parent_id: Some(folder.id),
                    name: upload_name,
                    size_bytes: upload_size_bytes,
                    mime_type: upload_mime_type,
                    chunk_size: None,
                },
                false,
            )
            .await?;
        let upload_result = async {
            for part_no in 1..=session.part_count {
                let offset = (part_no - 1) * session.chunk_size;
                let part_len = (upload_size_bytes - offset).min(session.chunk_size);
                let mut file =
                    tokio::fs::File::open(&upload_source_path)
                        .await
                        .map_err(|error| {
                            AppError::Internal(format!("打开图片暂存文件失败: {error}"))
                        })?;
                file.seek(SeekFrom::Start(offset as u64))
                    .await
                    .map_err(|error| {
                        AppError::Internal(format!("定位图片暂存文件失败: {error}"))
                    })?;
                let stream: crate::ports::ChunkStream =
                    Box::pin(ReaderStream::new(file.take(part_len as u64)));
                self.stage_part(owner_id, NodeSpace::Default, &session.id, part_no, stream)
                    .await?;
            }
            self.complete_upload(
                owner_id,
                NodeSpace::Default,
                &session.id,
                UploadConflictPolicy::KeepBoth,
            )
            .await
        }
        .await;
        let completed = match upload_result {
            Ok(completed) => completed,
            Err(error) => {
                let _ = self
                    .cancel_upload(owner_id, NodeSpace::Default, &session.id)
                    .await;
                return Err(error);
            }
        };
        let version_id = completed
            .node
            .current_version_id
            .clone()
            .ok_or_else(|| AppError::Internal("图片文件缺少版本记录".to_string()))?;
        let checksum_sha256 = self
            .store
            .get_file_info(owner_id, &completed.node.id, false)
            .await?
            .ok_or_else(|| AppError::Internal("图片文件内容不可用".to_string()))?
            .blob
            .checksum_sha256;
        for _ in 0..12 {
            let slug = random_alphanumeric(10);
            let publication = NewImagePublication {
                id: new_id(),
                owner_id: owner_id.to_string(),
                node_id: completed.node.id.clone(),
                node_version_id: version_id.clone(),
                slug: slug.clone(),
                extension: link_extension.clone(),
                representation: representation.to_string(),
                mime_type: completed.node.mime_type.clone(),
                size_bytes: completed.node.size_bytes,
                checksum_sha256: checksum_sha256.clone(),
                expires_at: input.expires_at,
                created_at: now,
            };
            if self.store.insert_image_publication(&publication).await? {
                let view = ImagebedUploadView {
                    id: publication.id,
                    name: completed.node.name,
                    content_type: completed.node.mime_type,
                    size_bytes: completed.node.size_bytes,
                    width: None,
                    height: None,
                    slug,
                    extension: link_extension.clone(),
                    expires_at: input.expires_at,
                    deduplicated: completed.blob_reused,
                };
                if let (Some(key), Some(checksum)) = (
                    idempotency_key.filter(|value| !value.trim().is_empty()),
                    input.checksum_sha256.as_deref(),
                ) {
                    let response_json = serde_json::to_string(&view).map_err(|error| {
                        AppError::Internal(format!("序列化上传结果失败: {error}"))
                    })?;
                    self.store
                        .save_imagebed_request(
                            owner_id,
                            key,
                            checksum,
                            &response_json,
                            now + Duration::hours(24),
                            now,
                        )
                        .await?;
                }
                return Ok(view);
            }
        }
        let _ = self
            .trash_nodes(
                owner_id,
                NodeSpace::Default,
                std::slice::from_ref(&completed.node.id),
            )
            .await;
        let _ = self
            .purge_nodes(
                owner_id,
                NodeSpace::Default,
                std::slice::from_ref(&completed.node.id),
            )
            .await;
        Err(AppError::Internal("无法生成唯一图片短链".to_string()))
    }

    pub(crate) async fn ensure_imagebed_folder(
        &self,
        owner_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Node, AppError> {
        if let Some(folder) = self.find_root_folder(owner_id, ".图床").await? {
            return Ok(folder);
        }
        match self
            .store
            .create_folder(owner_id, NodeSpace::Default, &new_id(), None, ".图床", now)
            .await
        {
            Ok(folder) => Ok(folder),
            Err(AppError::Conflict(_)) => self
                .find_root_folder(owner_id, ".图床")
                .await?
                .ok_or_else(|| AppError::Conflict("无法创建图床目录".to_string())),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn find_root_folder(
        &self,
        owner_id: &str,
        name: &str,
    ) -> Result<Option<Node>, AppError> {
        Ok(self
            .store
            .list_nodes(
                owner_id,
                NodeSpace::Default,
                None,
                Some(NodeKind::Folder),
                Some(name),
                false,
                None,
            )
            .await?
            .into_iter()
            .find(|node| node.parent_id.is_none() && node.name == name))
    }

    pub async fn open_public_image(
        &self,
        slug: &str,
        extension: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> Result<OpenedPublicImage, AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::NotFound("图片不存在".to_string()));
        }
        let now = self.clock.now();
        let publication = self
            .store
            .image_publication_by_slug(slug, extension, now)
            .await?
            .ok_or_else(|| AppError::NotFound("图片不存在".to_string()))?;
        if publication.status != "active"
            || publication
                .expires_at
                .is_some_and(|expires_at| expires_at <= now)
        {
            return Err(AppError::Gone("图片已失效".to_string()));
        }
        let size = u64::try_from(publication.size_bytes)
            .map_err(|_| AppError::Internal("图片大小无效".to_string()))?;
        let (start, end) = resolve_range(range, size)?;
        let len = end.saturating_sub(start);
        let locator = BlobLocator::new(publication.storage_id, publication.storage_key);
        let reader = self.blobs.open(&locator, start, len).await?;
        Ok(OpenedPublicImage {
            content_type: publication.mime_type,
            name: format!("{}.{}", publication.slug, publication.extension),
            range_start: start,
            range_len: len,
            total_size: size,
            etag: publication.checksum_sha256,
            reader,
        })
    }

    pub async fn list_imagebed_images(
        &self,
        owner_id: &str,
    ) -> Result<Vec<ImagebedImageView>, AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::Forbidden("图床功能未开启".to_string()));
        }
        let now = self.clock.now();
        Ok(self
            .store
            .list_image_publications(owner_id, now)
            .await?
            .into_iter()
            .map(|publication| ImagebedImageView {
                id: publication.id,
                node_id: publication.node_id,
                name: publication.node_name,
                content_type: publication.mime_type,
                size_bytes: publication.size_bytes,
                slug: publication.slug,
                extension: publication.extension,
                created_at: publication.created_at,
                expires_at: publication.expires_at,
            })
            .collect())
    }

    pub async fn delete_imagebed_image(
        &self,
        owner_id: &str,
        publication_id: &str,
    ) -> Result<(), AppError> {
        if !self.store.imagebed_enabled().await? {
            return Err(AppError::Forbidden("图床功能未开启".to_string()));
        }
        let publication = self
            .store
            .image_publication_by_id(owner_id, publication_id)
            .await?
            .ok_or_else(|| AppError::NotFound("图片不存在".to_string()))?;
        self.trash_nodes(
            owner_id,
            NodeSpace::Default,
            std::slice::from_ref(&publication.node_id),
        )
        .await?;
        Ok(())
    }
}

fn compressed_name(name: &str, extension: &str) -> String {
    let stem = name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or(name);
    format!("{stem}.{extension}")
}
