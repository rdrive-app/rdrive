use crate::*;

#[derive(Serialize)]
pub(crate) struct HealthView {
    status: &'static str,
    version: &'static str,
    instance_id: String,
}

pub(crate) async fn health(State(state): State<HttpState>) -> ApiResult<Json<HealthView>> {
    Ok(Json(HealthView {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        instance_id: state.service.instance_id().await?,
    }))
}

pub(crate) async fn upload_limits(
    State(state): State<HttpState>,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let site = state.service.site_settings().await?;
    let limit = if request.method() == axum::http::Method::PUT {
        site.max_avatar_bytes
    } else {
        site.max_imagebed_bytes
    };
    request.extensions_mut().insert(site);
    let body_limit = usize::try_from(limit)
        .unwrap_or(0)
        .saturating_add(1024 * 1024);
    let Ok(response) = DefaultBodyLimit::max(body_limit)
        .layer(next)
        .oneshot(request)
        .await;
    Ok(response)
}

pub(crate) async fn public_site(State(state): State<HttpState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "title": state.service.site_settings().await?.title,
        "initialized": state.service.is_initialized().await?,
    })))
}

pub(crate) fn site_settings_view(
    state: &HttpState,
    overrides: rdrive_application::SiteSettingsUpdate,
) -> Json<Value> {
    let defaults = rdrive_application::SiteOverrides::default().resolve(state.service.config());
    Json(json!({
        "defaults": {
            "title": defaults.title,
            "default_chunk_size": defaults.default_chunk_size,
            "max_part_size": defaults.max_part_size,
            "max_media_bytes": defaults.max_media_bytes,
            "trash_retention_days": defaults.trash_retention_days,
        },
        "overrides": overrides,
    }))
}

pub(crate) async fn get_site_settings(
    State(state): State<HttpState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    authenticate_user(&state, &headers).await?;
    Ok(site_settings_view(
        &state,
        state.service.site_overrides().await?.site_update(),
    ))
}

pub(crate) async fn update_site_settings(
    State(state): State<HttpState>,
    headers: HeaderMap,
    Json(input): Json<rdrive_application::SiteSettingsUpdate>,
) -> ApiResult<Json<Value>> {
    authenticate_user(&state, &headers).await?;
    let overrides = state.service.update_site_settings(input).await?;
    Ok(site_settings_view(&state, overrides))
}

pub(crate) async fn capabilities(State(state): State<HttpState>) -> ApiResult<Json<Value>> {
    let config = state.service.site_settings().await?;
    Ok(Json(json!({
        "instance_id": state.service.instance_id().await?,
        "sync_protocol_version": 1,
        "sync_protocol_versions":[1,2],
        "pagination":{"nodes":true,"media":true,"cursor":"v1"},
        "media_references":true,
        "device_assets":true,
        "realtime_events":{"transport":"sse","path":"/api/v1/events","resume":"last-event-id"},
        "api_version": "v1",
        "server_version": env!("CARGO_PKG_VERSION"),
        "features": {
            "uploads": [
                "multipart",
                "resumable",
                "streaming",
                "dedup",
                "conflict_policy"
            ],
            "shares": ["password", "expiry", "limits"],
            "gallery": ["collections", "media", "photo", "video", "music"],
            "documents": ["text", "etag"],
            "sync": ["device_pairing", "bootstrap", "delta", "offline_mutations"],
            "media": [
                "pagination",
                "remote_reconcile",
                "upload_plan",
                "live_photo_grouping",
                "timeline_search",
                "map_clusters",
                "stacks",
                "duplicate_groups",
                "memories"
            ],
            "workspace": ["files", "gallery", "videos", "music", "snippets"],
            "vault": ["independent_password", "session_grants", "isolated_space"],
            "imagebed": [
                "feature_toggle",
                "scoped_api_token",
                "multipart_upload",
                "idempotency",
                "immutable_short_links",
                "picgo_compatibility"
            ],
            "account": ["avatar"]
        },
        "limits": {
            "default_chunk_size": config.default_chunk_size,
            "max_part_size": config.max_part_size,
            "max_imagebed_bytes": config.max_imagebed_bytes,
            "max_avatar_bytes": config.max_avatar_bytes,
            "max_media_bytes": config.max_media_bytes,
            "default_quota_bytes": state.service.config().default_quota_bytes,
            "max_document_bytes": state.service.config().max_document_bytes
        }
    })))
}
