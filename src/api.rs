use crate::{
    db,
    domain::{BatchInput, Job, input_key, sha256, staging_key},
    storage::Storage,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use object_store::{ObjectStore, ObjectStoreExt};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

const COOKIE: &str = "raster_workspace";
const LIFETIME: u32 = 60 * 60 * 24 * 30;

#[derive(Clone)]
pub struct App {
    pub pool: PgPool,
    pub storage: Storage,
    pub origin: String,
    pub secure: bool,
}

pub fn router(app: App) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/jobs", get(list).post(create))
        .route("/jobs/{id}/queue", post(queue))
        .route("/jobs/{id}/discard", post(discard))
        .route("/jobs/{id}/retry", post(retry))
        .route("/jobs/{id}/outputs/{format}", get(download))
        .fallback(|| async { ApiError::missing() })
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .with_state(app)
}

#[derive(Debug)]
struct ApiError(StatusCode, &'static str);

impl ApiError {
    fn invalid() -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, "invalid_batch")
    }
    fn missing() -> Self {
        Self(StatusCode::NOT_FOUND, "missing")
    }
    fn conflict(code: &'static str) -> Self {
        Self(StatusCode::CONFLICT, code)
    }
    fn unavailable(error: impl std::fmt::Display) -> Self {
        tracing::warn!(%error, "request dependency unavailable");
        Self(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::unavailable(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

#[derive(Serialize)]
struct Upload {
    id: Uuid,
    upload_url: String,
}

async fn health(State(app): State<App>) -> Result<StatusCode, ApiError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&app.pool)
        .await?;
    app.storage
        .private
        .list_with_delimiter(None)
        .await
        .map_err(ApiError::unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(State(app): State<App>, headers: HeaderMap) -> Result<Response, ApiError> {
    let token = token(&headers);
    let created = token.is_none();
    let token = token
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()));
    let jobs = db::jobs(&app.pool, &sha256(token.as_bytes())).await?;
    let mut response = Json(jobs).into_response();
    if created {
        let secure = if app.secure { "; Secure" } else { "" };
        let cookie = format!(
            "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={LIFETIME}{secure}"
        );
        response.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&cookie).expect("cookie is ASCII"),
        );
    }
    Ok(response)
}

async fn create(
    State(app): State<App>,
    headers: HeaderMap,
    payload: Result<Json<BatchInput>, JsonRejection>,
) -> Result<(StatusCode, Json<Vec<Upload>>), ApiError> {
    let workspace = mutate(&app, &headers)?;
    let Json(input) = payload.map_err(|_| ApiError::invalid())?;
    if !input.validate() {
        return Err(ApiError::invalid());
    }
    let formats: Vec<&str> = input.formats.iter().map(|format| format.name()).collect();
    let mut transaction = app.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&workspace)
        .execute(&mut *transaction)
        .await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM jobs WHERE workspace=$1 AND created_at > now() - interval '1 day'",
    )
    .bind(&workspace)
    .fetch_one(&mut *transaction)
    .await?;
    if count + input.files.len() as i64 > 64 {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "daily_limit"));
    }
    let mut uploads = Vec::with_capacity(input.files.len());
    for file in input.files {
        let id = Uuid::new_v4();
        let upload_url = app
            .storage
            .upload_url(id, file.bytes)
            .map_err(ApiError::unavailable)?;
        sqlx::query("INSERT INTO jobs(id, workspace, filename, source_bytes, edge, formats) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(&workspace).bind(file.name.trim()).bind(file.bytes).bind(input.edge).bind(&formats)
            .execute(&mut *transaction).await?;
        uploads.push(Upload { id, upload_url });
    }
    transaction.commit().await?;
    Ok((StatusCode::CREATED, Json(uploads)))
}

async fn queue(
    State(app): State<App>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let workspace = mutate(&app, &headers)?;
    let mut transaction = app.pool.begin().await?;
    let job: Job = sqlx::query_as("SELECT * FROM jobs WHERE id=$1 AND workspace=$2 FOR UPDATE")
        .bind(id)
        .bind(workspace)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or_else(ApiError::missing)?;
    if job.status == "failed" {
        return Err(ApiError::conflict("already_failed"));
    }
    if job.status != "awaiting" {
        return Ok(StatusCode::NO_CONTENT);
    }
    let staged = object_store::path::Path::from(staging_key(id));
    let source = object_store::path::Path::from(input_key(id));
    let object = app
        .storage
        .private
        .head(&staged)
        .await
        .map_err(|error| match error {
            object_store::Error::NotFound { .. } => ApiError::conflict("upload_missing"),
            _ => ApiError::unavailable(error),
        })?;
    if object.size != job.source_bytes as u64 {
        return Err(ApiError::conflict("wrong_size"));
    }
    app.storage
        .private
        .copy(&staged, &source)
        .await
        .map_err(ApiError::unavailable)?;
    sqlx::query("UPDATE jobs SET status='queued', run_after=now(), updated_at=now() WHERE id=$1")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn discard(
    State(app): State<App>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let workspace = mutate(&app, &headers)?;
    let result = sqlx::query("UPDATE jobs SET status='failed', error='discarded', updated_at=now() WHERE id=$1 AND workspace=$2 AND status='awaiting'")
        .bind(id).bind(workspace).execute(&app.pool).await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn retry(
    State(app): State<App>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let workspace = mutate(&app, &headers)?;
    let result = sqlx::query("UPDATE jobs SET status='queued', attempts=0, error=NULL, run_after=now(), updated_at=now() WHERE id=$1 AND workspace=$2 AND status='failed' AND error IN ('temporary','interrupted')")
        .bind(id).bind(workspace).execute(&app.pool).await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn download(
    State(app): State<App>,
    Path((id, format)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> Result<Redirect, ApiError> {
    let workspace = workspace(&headers)?;
    let job: Job =
        sqlx::query_as("SELECT * FROM jobs WHERE id=$1 AND workspace=$2 AND status='ready'")
            .bind(id)
            .bind(workspace)
            .fetch_optional(&app.pool)
            .await?
            .ok_or_else(ApiError::missing)?;
    let artifact = job
        .outputs
        .iter()
        .find(|artifact| artifact.format.name() == format)
        .ok_or_else(ApiError::missing)?;
    let url = app
        .storage
        .download_url(&artifact.key)
        .await
        .map_err(ApiError::unavailable)?;
    Ok(Redirect::temporary(&url))
}

fn mutate(app: &App, headers: &HeaderMap) -> Result<String, ApiError> {
    if headers
        .get("x-raster-workspace")
        .and_then(|value| value.to_str().ok())
        != Some("1")
        || headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            == Some("cross-site")
        || headers
            .get(header::ORIGIN)
            .is_some_and(|value| value.as_bytes() != app.origin.as_bytes())
    {
        return Err(ApiError(StatusCode::FORBIDDEN, "forbidden"));
    }
    workspace(headers)
}

fn workspace(headers: &HeaderMap) -> Result<String, ApiError> {
    token(headers)
        .map(|value| sha256(value.as_bytes()))
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "workspace_missing"))
}

fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|cookie| {
            let (name, value) = cookie.trim().split_once('=')?;
            (name == COOKIE
                && value.len() == 64
                && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then_some(value)
        })
}
