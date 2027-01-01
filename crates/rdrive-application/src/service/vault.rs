use super::*;

impl DriveService {
    pub async fn vault_status(
        &self,
        owner_id: &str,
        token: Option<&str>,
    ) -> Result<VaultStatus, AppError> {
        let configured = self.store.vault_password_hash(owner_id).await?.is_some();
        let expires_at = match token.filter(|value| !value.is_empty()) {
            Some(token) => {
                self.store
                    .vault_grant_expiry(owner_id, &token_hash(token), self.clock.now())
                    .await?
            }
            None => None,
        };
        Ok(VaultStatus {
            configured,
            unlocked: expires_at.is_some(),
            expires_at,
        })
    }

    pub async fn setup_vault(
        &self,
        owner_id: &str,
        password: &str,
    ) -> Result<VaultGrant, AppError> {
        self.setup_vault_with_client(owner_id, password, "Unknown client")
            .await
    }

    pub async fn setup_vault_with_client(
        &self,
        owner_id: &str,
        password: &str,
        client_name: &str,
    ) -> Result<VaultGrant, AppError> {
        if self.store.vault_password_hash(owner_id).await?.is_some() {
            return Err(AppError::Conflict("私密空间已经初始化".to_string()));
        }
        validate_vault_password(password)?;
        let now = self.clock.now();
        let password_hash = self.hasher.hash(password).await?;
        self.store
            .create_vault_password(owner_id, &password_hash, now)
            .await?;
        let grant = self.issue_vault_grant(owner_id, now).await?;
        self.record_security_event(
            owner_id,
            "vault_password_set",
            client_name,
            serde_json::json!({}),
        )
        .await?;
        Ok(grant)
    }

    pub async fn unlock_vault(
        &self,
        owner_id: &str,
        password: &str,
    ) -> Result<VaultGrant, AppError> {
        self.unlock_vault_with_client(owner_id, password, "Unknown client")
            .await
    }

    pub async fn unlock_vault_with_client(
        &self,
        owner_id: &str,
        password: &str,
        client_name: &str,
    ) -> Result<VaultGrant, AppError> {
        let hash = self
            .store
            .vault_password_hash(owner_id)
            .await?
            .ok_or_else(|| AppError::Conflict("私密空间尚未初始化".to_string()))?;
        if !self.hasher.verify(password, &hash).await? {
            self.record_security_event(
                owner_id,
                "vault_unlock_failed",
                client_name,
                serde_json::json!({}),
            )
            .await?;
            return Err(AppError::Forbidden("私密空间密码错误".to_string()));
        }
        let grant = self.issue_vault_grant(owner_id, self.clock.now()).await?;
        self.record_security_event(
            owner_id,
            "vault_unlocked",
            client_name,
            serde_json::json!({}),
        )
        .await?;
        Ok(grant)
    }

    pub async fn lock_vault(&self, owner_id: &str) -> Result<(), AppError> {
        self.lock_vault_with_client(owner_id, "Unknown client")
            .await
    }

    pub async fn lock_vault_with_client(
        &self,
        owner_id: &str,
        client_name: &str,
    ) -> Result<(), AppError> {
        self.store
            .revoke_vault_grants(owner_id, self.clock.now())
            .await?;
        self.record_security_event(owner_id, "vault_locked", client_name, serde_json::json!({}))
            .await
    }

    pub async fn change_vault_password(
        &self,
        owner_id: &str,
        current_password: &str,
        new_password: &str,
        client_name: &str,
    ) -> Result<(), AppError> {
        let hash = self
            .store
            .vault_password_hash(owner_id)
            .await?
            .ok_or_else(|| AppError::Conflict("私密空间尚未初始化".to_string()))?;
        if !self.hasher.verify(current_password, &hash).await? {
            self.record_security_event(
                owner_id,
                "vault_password_change_failed",
                client_name,
                serde_json::json!({}),
            )
            .await?;
            return Err(AppError::Forbidden("私密空间密码错误".to_string()));
        }
        validate_vault_password(new_password)?;
        if self.hasher.verify(new_password, &hash).await? {
            return Err(AppError::BadRequest("新密码不能与当前密码相同".to_string()));
        }
        let new_hash = self.hasher.hash(new_password).await?;
        if !self
            .store
            .change_vault_password(owner_id, &new_hash, self.clock.now())
            .await?
        {
            return Err(AppError::Conflict("私密空间尚未初始化".to_string()));
        }
        self.record_security_event(
            owner_id,
            "vault_password_changed",
            client_name,
            serde_json::json!({}),
        )
        .await
    }

    pub(crate) async fn issue_vault_grant(
        &self,
        owner_id: &str,
        now: DateTime<Utc>,
    ) -> Result<VaultGrant, AppError> {
        let token = random_token(32);
        let expires_at = now + Duration::minutes(self.config.vault_grant_ttl_minutes);
        self.store
            .insert_vault_grant(&new_id(), owner_id, &token_hash(&token), expires_at, now)
            .await?;
        Ok(VaultGrant { token, expires_at })
    }

    pub async fn authenticate_vault(&self, owner_id: &str, token: &str) -> Result<(), AppError> {
        self.store
            .vault_grant_expiry(owner_id, &token_hash(token), self.clock.now())
            .await?
            .map(|_| ())
            .ok_or(AppError::Unauthorized)
    }
}
