use super::*;

impl DriveService {
    pub fn with_storage_settings(
        mut self,
        applied: StorageSettings,
        fallback: StorageSettings,
        fallback_source: StorageSettingsSource,
    ) -> Self {
        self.applied_storage = RwLock::new(applied);
        self.fallback_storage = fallback;
        self.fallback_storage_source = fallback_source;
        self
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub async fn site_overrides(&self) -> Result<crate::SiteOverrides, AppError> {
        self.store.site_overrides().await
    }

    pub async fn site_settings(&self) -> Result<crate::SiteSettings, AppError> {
        Ok(self.site_overrides().await?.resolve(&self.config))
    }

    pub async fn is_initialized(&self) -> Result<bool, AppError> {
        self.store.has_users().await
    }

    pub async fn update_site_settings(
        &self,
        mut input: crate::SiteSettingsUpdate,
    ) -> Result<crate::SiteSettingsUpdate, AppError> {
        input.validate(&self.config)?;
        self.store
            .patch_site_overrides(serde_json::json!(input), self.clock.now())
            .await?;
        Ok(input)
    }

    pub async fn instance_id(&self) -> Result<String, AppError> {
        if let Some(instance_id) = self.store.instance_id().await? {
            return Ok(instance_id);
        }
        let candidate = format!("srv_{}", Uuid::now_v7());
        self.store
            .save_instance_id(&candidate, self.clock.now())
            .await?;
        self.store
            .instance_id()
            .await?
            .ok_or_else(|| AppError::Internal("无法读取服务器实例标识".to_string()))
    }

    pub async fn imagebed_enabled(&self) -> Result<bool, AppError> {
        self.store.imagebed_enabled().await
    }

    pub async fn storage_settings(&self) -> Result<StorageSettingsView, AppError> {
        self.reload_storage_settings().await?;
        let has_s3_objects = self.store.storage_has_objects("s3").await?;
        match self.store.storage_settings().await? {
            Some(record) => Ok(StorageSettingsView::from_settings(
                &record.settings,
                StorageSettingsSource::Database,
                Some(record.updated_at),
                has_s3_objects,
            )),
            None => Ok(StorageSettingsView::from_settings(
                &self.fallback_storage,
                self.fallback_storage_source,
                None,
                has_s3_objects,
            )),
        }
    }

    pub async fn update_storage_settings(
        &self,
        input: StorageSettingsUpdate,
    ) -> Result<StorageSettingsView, AppError> {
        let existing = match self.store.storage_settings().await? {
            Some(record) => record.settings,
            None => self.applied_storage()?,
        };
        let candidate = build_storage_settings(&existing, input)?;
        let has_s3_objects = self.store.storage_has_objects("s3").await?;
        if candidate.backend == StorageBackend::S3
            && has_s3_objects
            && let (Some(previous), Some(next)) = (existing.s3.as_ref(), candidate.s3.as_ref())
            && (previous.endpoint != next.endpoint
                || previous.bucket != next.bucket
                || previous.prefix != next.prefix)
        {
            return Err(AppError::BadRequest(
                "已有 S3 对象，暂不支持直接更换 Endpoint、Bucket 或 Prefix".to_string(),
            ));
        }
        let previous_applied = self.applied_storage()?;
        if let Err(error) = self.blobs.apply_storage_settings(&candidate).await {
            return Err(match error {
                AppError::Internal(message) => AppError::BadRequest(message),
                other => other,
            });
        }
        let record = match self
            .store
            .save_storage_settings(&candidate, self.clock.now())
            .await
        {
            Ok(record) => record,
            Err(error) => {
                let _ = self.blobs.apply_storage_settings(&previous_applied).await;
                return Err(error);
            }
        };
        *self
            .applied_storage
            .write()
            .map_err(|_| AppError::Internal("存储配置锁已损坏".to_string()))? = candidate;
        Ok(StorageSettingsView::from_settings(
            &record.settings,
            StorageSettingsSource::Database,
            Some(record.updated_at),
            has_s3_objects,
        ))
    }

    pub(crate) fn applied_storage(&self) -> Result<StorageSettings, AppError> {
        self.applied_storage
            .read()
            .map(|settings| settings.clone())
            .map_err(|_| AppError::Internal("存储配置锁已损坏".to_string()))
    }

    pub(crate) async fn reload_storage_settings(&self) -> Result<(), AppError> {
        let Some(record) = self.store.storage_settings().await? else {
            return Ok(());
        };
        if self.applied_storage()? == record.settings {
            return Ok(());
        }
        self.blobs.apply_storage_settings(&record.settings).await?;
        *self
            .applied_storage
            .write()
            .map_err(|_| AppError::Internal("存储配置锁已损坏".to_string()))? = record.settings;
        Ok(())
    }
}
