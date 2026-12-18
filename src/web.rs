//! Built-in web interface for creating and editing usrcfg sessions.
//!
//! The server is intentionally small: it serves one embedded HTML page and a
//! JSON API, stores session metadata and configurations in SQLite, and copies
//! uploaded images into a per-session directory. Rendering reuses the normal
//! [`crate::Engine`] pipeline.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::app_config::AppConfig;
use crate::config::{
    AnimationConfig, ImageConfig, OutputConfig, TransitionConfig, UserConfig,
    SUPPORTED_IMAGE_EXTENSIONS, SUPPORTED_OUTPUT_EXTENSIONS,
};
use crate::Engine;

const INDEX_HTML: &str = include_str!("web/index.html");
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_OUTPUT: &str = "animation.mp4";

/// Options for the built-in web server.
#[derive(Debug, Clone)]
pub struct WebOptions {
    /// Address to bind to. Use `0.0.0.0` to allow access from a phone on the
    /// same network.
    pub bind: String,
    /// TCP port to listen on.
    pub port: u16,
    /// Directory for the SQLite database and session workspaces.
    pub data_dir: PathBuf,
}

#[derive(Clone)]
struct AppState {
    engine: Arc<Engine>,
    root: Arc<PathBuf>,
    db: Arc<Mutex<Connection>>,
}

impl AppState {
    fn new(app: AppConfig, data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir.join("sessions")).with_context(|| {
            format!(
                "failed to create web session directory {}",
                data_dir.join("sessions").display()
            )
        })?;
        let connection = Connection::open(data_dir.join("sessions.sqlite3"))
            .context("failed to open web session database")?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .context("failed to configure web session database")?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    config_json TEXT NOT NULL,
                    image_count INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL,
                    video_file TEXT
                );
                CREATE INDEX IF NOT EXISTS sessions_updated_at
                    ON sessions(updated_at DESC);",
            )
            .context("failed to create web session tables")?;

        Ok(Self {
            engine: Arc::new(Engine::new(app)),
            root: Arc::new(data_dir.to_path_buf()),
            db: Arc::new(Mutex::new(connection)),
        })
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>, ApiError> {
        self.db
            .lock()
            .map_err(|_| ApiError::internal("session database lock was poisoned"))
    }

    fn session_dir(&self, id: &str) -> Result<PathBuf, ApiError> {
        if !is_safe_component(id) {
            return Err(ApiError::not_found("session not found"));
        }
        Ok(self.root.join("sessions").join(id))
    }
}

/// Start the web interface and block until the server stops.
pub fn serve(app: AppConfig, options: WebOptions) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("failed to create the web server runtime")?;

    runtime.block_on(async move {
        let address = format!("{}:{}", options.bind, options.port);
        let listener = tokio::net::TcpListener::bind(&address)
            .await
            .with_context(|| format!("failed to bind web server to {address}"))?;
        let local = listener.local_addr()?;
        let state = AppState::new(app, &options.data_dir)?;

        let shown_host = if options.bind == "0.0.0.0" || options.bind == "::" {
            "<this machine's IP>"
        } else {
            options.bind.as_str()
        };
        println!("Web interface: http://{shown_host}:{}", local.port());
        println!("Sessions: {}", options.data_dir.display());
        tracing::info!(
            bind = %options.bind,
            port = local.port(),
            data_dir = %options.data_dir.display(),
            "web interface started"
        );

        axum::serve(listener, router(state))
            .await
            .context("web server stopped unexpectedly")
    })
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route(
            "/api/sessions/{id}",
            get(get_session).put(update_session).delete(delete_session),
        )
        .route("/api/sessions/{id}/images", post(upload_image))
        .route("/api/sessions/{id}/images/{index}", delete(delete_image))
        .route("/api/sessions/{id}/fonts", post(upload_font))
        .route("/api/sessions/{id}/files/{name}", get(serve_image))
        .route("/api/sessions/{id}/video", get(serve_video))
        .route("/api/sessions/{id}/usrcfg", get(export_usrcfg))
        .route("/api/sessions/{id}/render", post(render_session))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .with_state(state)
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

impl From<std::io::Error> for ApiError {
    fn from(error: std::io::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

impl From<toml::ser::Error> for ApiError {
    fn from(error: toml::ser::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

fn bad_config(error: anyhow::Error) -> ApiError {
    ApiError::bad(format!("{error:#}"))
}

#[derive(Debug, Clone)]
struct Session {
    id: String,
    name: String,
    config: UserConfig,
    created_at: i64,
    updated_at: i64,
    video_file: Option<String>,
}

#[derive(Serialize)]
struct SessionSummary {
    id: String,
    name: String,
    image_count: usize,
    created_at: i64,
    updated_at: i64,
    has_video: bool,
}

#[derive(Serialize)]
struct SessionDetail {
    id: String,
    name: String,
    config: UserConfig,
    created_at: i64,
    updated_at: i64,
    video_url: Option<String>,
    usrcfg_url: String,
    image_urls: Vec<String>,
    /// Font files uploaded to this session, relative to the session directory.
    fonts: Vec<String>,
}

impl Session {
    fn detail(&self, state: &AppState) -> SessionDetail {
        let directory = state
            .session_dir(&self.id)
            .unwrap_or_else(|_| state.root.join("sessions").join(&self.id));
        let video_url = self
            .video_file
            .as_ref()
            .filter(|file| directory.join(file).is_file())
            .map(|_| format!("/api/sessions/{}/video?v={}", self.id, self.updated_at));
        let image_urls = self
            .config
            .images
            .iter()
            .map(|image| {
                let path = image.path.as_deref().or_else(|| {
                    image
                        .template
                        .as_deref()
                        .and_then(|name| self.config.templates.get(name))
                        .map(|template| template.path.as_path())
                });
                let name = path
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                format!("/api/sessions/{}/files/{name}", self.id)
            })
            .collect();

        SessionDetail {
            id: self.id.clone(),
            name: self.name.clone(),
            config: self.config.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            video_url,
            usrcfg_url: format!("/api/sessions/{}/usrcfg", self.id),
            image_urls,
            fonts: session_fonts(&directory),
        }
    }
}

/// Font files in a session's `fonts` directory, as `fonts/<name>` paths.
fn session_fonts(directory: &Path) -> Vec<String> {
    let mut fonts: Vec<String> = std::fs::read_dir(directory.join("fonts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let extension = Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())?
                .to_ascii_lowercase();
            matches!(extension.as_str(), "ttf" | "otf").then(|| format!("fonts/{name}"))
        })
        .collect();
    fonts.sort();
    fonts
}

#[derive(Deserialize)]
struct CreateSession {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct UpdateSession {
    #[serde(default)]
    name: Option<String>,
    config: UserConfig,
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

async fn list_sessions(
    State(state): State<AppState>,
) -> Result<Json<Vec<SessionSummary>>, ApiError> {
    let connection = state.db()?;
    let mut statement = connection.prepare(
        "SELECT id, name, config_json, image_count, created_at, updated_at, video_file
         FROM sessions ORDER BY updated_at DESC LIMIT 100",
    )?;
    let rows = statement.query_map([], |row| {
        let video_file: Option<String> = row.get(6)?;
        let directory = state.root.join("sessions").join(row.get::<_, String>(0)?);
        Ok(SessionSummary {
            id: row.get(0)?,
            name: row.get(1)?,
            image_count: row.get::<_, i64>(3)? as usize,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
            has_video: video_file
                .map(|file| directory.join(file).is_file())
                .unwrap_or(false),
        })
    })?;

    let mut sessions = Vec::new();
    for row in rows {
        sessions.push(row?);
    }
    Ok(Json(sessions))
}

async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSession>,
) -> Result<Json<SessionDetail>, ApiError> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let directory = state.session_dir(&id)?;
    std::fs::create_dir_all(directory.join("images"))?;
    std::fs::create_dir_all(directory.join("fonts"))?;

    let name = payload
        .name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Untitled session".to_owned());
    let config = default_config();
    write_usrcfg(&directory, &config)?;
    let now = unix_timestamp();
    let config_json = serde_json::to_string(&config)?;

    {
        let connection = state.db()?;
        connection.execute(
            "INSERT INTO sessions
                (id, name, config_json, image_count, created_at, updated_at, video_file)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![id, name, config_json, 0_i64, now, now],
        )?;
    }

    let session = Session {
        id,
        name,
        config,
        created_at: now,
        updated_at: now,
        video_file: None,
    };
    Ok(Json(session.detail(&state)))
}

async fn get_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<SessionDetail>, ApiError> {
    let session = load_session(&state, &id)?;
    Ok(Json(session.detail(&state)))
}

async fn update_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<UpdateSession>,
) -> Result<Json<SessionDetail>, ApiError> {
    let mut session = load_session(&state, &id)?;
    if let Some(name) = payload.name {
        let name = name.trim();
        if !name.is_empty() {
            session.name = name.to_owned();
        }
    }
    session.config = payload.config;

    let directory = state.session_dir(&id)?;
    sanitize_config(&mut session.config, &directory).map_err(bad_config)?;
    validate_config(&state, &session.config, &directory).map_err(bad_config)?;
    persist_session(&state, &mut session)?;

    Ok(Json(session.detail(&state)))
}

async fn delete_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, ApiError> {
    let directory = state.session_dir(&id)?;
    let removed = {
        let connection = state.db()?;
        connection.execute("DELETE FROM sessions WHERE id = ?1", params![id])?
    };
    if removed == 0 {
        return Err(ApiError::not_found("session not found"));
    }
    let _ = std::fs::remove_dir_all(directory);
    Ok(StatusCode::NO_CONTENT)
}

async fn upload_image(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> Result<Json<SessionDetail>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad("the uploaded image is empty"));
    }

    let mut session = load_session(&state, &id)?;
    let directory = state.session_dir(&id)?;
    let filename = sanitize_image_name(&query.name)?;
    let dimensions = image_dimensions(&body)?;
    std::fs::create_dir_all(directory.join("images"))?;
    std::fs::write(directory.join("images").join(&filename), &body)?;

    let relative = PathBuf::from("images").join(&filename);
    // The first image defines the video size, matching `animation_builder init`.
    apply_first_image_size(&mut session.config, dimensions);
    session
        .config
        .images
        .push(new_image_config(relative, state.engine.app_config()));
    persist_session(&state, &mut session)?;

    Ok(Json(session.detail(&state)))
}

#[derive(Serialize)]
struct UploadedFont {
    path: String,
}

async fn upload_font(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> Result<Json<UploadedFont>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad("the uploaded font is empty"));
    }

    let _session = load_session(&state, &id)?;
    let directory = state.session_dir(&id)?;
    let filename = sanitize_font_name(&query.name)?;
    crate::watermark::validate_font(&body).map_err(|error| ApiError::bad(format!("{error:#}")))?;
    std::fs::create_dir_all(directory.join("fonts"))?;
    std::fs::write(directory.join("fonts").join(&filename), &body)?;

    Ok(Json(UploadedFont {
        path: format!("fonts/{filename}"),
    }))
}

async fn delete_image(
    State(state): State<AppState>,
    AxumPath((id, index)): AxumPath<(String, usize)>,
) -> Result<Json<SessionDetail>, ApiError> {
    let mut session = load_session(&state, &id)?;
    if index >= session.config.images.len() {
        return Err(ApiError::not_found("image not found"));
    }
    let removed = session.config.images.remove(index);
    let directory = state.session_dir(&id)?;
    if let Some(path) = removed.path.as_deref() {
        remove_unused_image_file(&session.config, &directory, path);
    }
    persist_session(&state, &mut session)?;

    Ok(Json(session.detail(&state)))
}

/// Delete an image file only when no remaining image or template references it.
fn remove_unused_image_file(config: &UserConfig, directory: &Path, path: &Path) {
    let still_used = config
        .images
        .iter()
        .any(|image| image.path.as_deref() == Some(path))
        || config
            .templates
            .values()
            .any(|template| template.path == path);
    if !still_used {
        if let Some(name) = path.file_name() {
            let _ = std::fs::remove_file(directory.join("images").join(name));
        }
    }
}

async fn serve_image(
    State(state): State<AppState>,
    AxumPath((id, name)): AxumPath<(String, String)>,
) -> Result<Response, ApiError> {
    let _session = load_session(&state, &id)?;
    if !is_safe_component(&name) {
        return Err(ApiError::not_found("image not found"));
    }
    let path = state.session_dir(&id)?.join("images").join(name);
    if !path.is_file() {
        return Err(ApiError::not_found("image not found"));
    }
    file_response(path).await
}

async fn serve_video(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let session = load_session(&state, &id)?;
    let Some(file) = session.video_file else {
        return Err(ApiError::not_found(
            "this session has no rendered video yet",
        ));
    };
    let path = state.session_dir(&id)?.join(file);
    if !path.is_file() {
        return Err(ApiError::not_found("the rendered video is missing"));
    }
    video_response(path, &headers).await
}

async fn export_usrcfg(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
    let session = load_session(&state, &id)?;
    let text = toml::to_string_pretty(&session.config)?;
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"usrcfg.toml\"",
        )
        .body(Body::from(text))
        .map_err(|error| ApiError::internal(format!("failed to build response: {error}")))?;
    Ok(response)
}

#[derive(Serialize)]
struct RenderResult {
    video_url: String,
    width: u32,
    height: u32,
    fps: u32,
    frames: u64,
    duration_seconds: f64,
    file_size_bytes: u64,
}

async fn render_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<RenderResult>, ApiError> {
    let mut session = load_session(&state, &id)?;
    if session.config.images.is_empty() {
        return Err(ApiError::bad(
            "add at least one image before rendering this session",
        ));
    }

    let directory = state.session_dir(&id)?;
    sanitize_config(&mut session.config, &directory).map_err(bad_config)?;
    validate_config(&state, &session.config, &directory).map_err(bad_config)?;

    let engine = state.engine.clone();
    let config = session.config.clone();
    let usrcfg_path = directory.join("usrcfg.toml");
    let report =
        tokio::task::spawn_blocking(move || engine.render_user_config(&config, &usrcfg_path))
            .await
            .map_err(|error| ApiError::internal(format!("render task failed: {error}")))?
            .map_err(|error| ApiError::internal(format!("render failed: {error:#}")))?;

    let file_name = report
        .output_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| ApiError::internal("rendered output has no file name"))?
        .to_owned();
    session.video_file = Some(file_name);
    session.updated_at = unix_timestamp();
    {
        let connection = state.db()?;
        connection.execute(
            "UPDATE sessions SET video_file = ?1, updated_at = ?2 WHERE id = ?3",
            params![session.video_file, session.updated_at, session.id],
        )?;
    }

    Ok(Json(RenderResult {
        video_url: format!(
            "/api/sessions/{}/video?v={}",
            session.id, session.updated_at
        ),
        width: report.width,
        height: report.height,
        fps: report.fps,
        frames: report.frames,
        duration_seconds: report.duration.as_secs_f64(),
        file_size_bytes: report.file_size_bytes,
    }))
}

fn load_session(state: &AppState, id: &str) -> Result<Session, ApiError> {
    let connection = state.db()?;
    let session = connection
        .query_row(
            "SELECT id, name, config_json, created_at, updated_at, video_file
             FROM sessions WHERE id = ?1",
            params![id],
            row_to_session,
        )
        .optional()?
        .ok_or_else(|| ApiError::not_found("session not found"))?;
    Ok(session)
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
    let config_json: String = row.get(2)?;
    let config = serde_json::from_str(&config_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(error))
    })?;
    Ok(Session {
        id: row.get(0)?,
        name: row.get(1)?,
        config,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
        video_file: row.get(5)?,
    })
}

fn persist_session(state: &AppState, session: &mut Session) -> Result<(), ApiError> {
    let directory = state.session_dir(&session.id)?;
    std::fs::create_dir_all(&directory)?;
    write_usrcfg(&directory, &session.config)?;
    session.updated_at = unix_timestamp();
    session.video_file = None;
    let config_json = serde_json::to_string(&session.config)?;
    let connection = state.db()?;
    connection.execute(
        "UPDATE sessions
         SET name = ?1, config_json = ?2, image_count = ?3, updated_at = ?4,
             video_file = NULL
         WHERE id = ?5",
        params![
            session.name,
            config_json,
            session.config.images.len() as i64,
            session.updated_at,
            session.id
        ],
    )?;
    Ok(())
}

fn default_config() -> UserConfig {
    UserConfig {
        output: OutputConfig {
            path: Some(PathBuf::from(DEFAULT_OUTPUT)),
            width: None,
            height: None,
            fps: None,
            background: None,
        },
        effects: None,
        transition: TransitionConfig::default(),
        motion: None,
        watermark: None,
        templates: Default::default(),
        images: Vec::new(),
    }
}

/// Read pixel dimensions from an uploaded image header without decoding it.
fn image_dimensions(bytes: &[u8]) -> Result<(u32, u32), ApiError> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ApiError::bad("the uploaded file is not a supported image"))?
        .into_dimensions()
        .map_err(|_| ApiError::bad("could not read the dimensions of the uploaded image"))
}

/// Size a new session's canvas from its first image. Later uploads keep the
/// size so that adding or replacing images does not resize an edited session.
fn apply_first_image_size(config: &mut UserConfig, dimensions: (u32, u32)) {
    if config.images.is_empty() {
        config.output.width = Some(dimensions.0);
        config.output.height = Some(dimensions.1);
    }
}

fn new_image_config(path: PathBuf, app: &AppConfig) -> ImageConfig {
    let animation = |kind| AnimationConfig {
        kind: Some(kind),
        duration: Some(app.defaults.animation_duration),
        easing: Some(app.defaults.easing),
        ..AnimationConfig::default()
    };

    ImageConfig {
        path: Some(path),
        template: None,
        duration: Some(app.defaults.duration),
        fit: Some(app.defaults.fit),
        entry: Some(animation(app.defaults.entry)),
        exit: Some(animation(app.defaults.exit)),
        sub_animations: Vec::new(),
        effects: None,
        motion: None,
    }
}

/// Keep every path inside the session directory and reject missing images.
fn sanitize_config(config: &mut UserConfig, directory: &Path) -> Result<()> {
    let output_name = config
        .output
        .path
        .as_ref()
        .and_then(|path| path.file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(DEFAULT_OUTPUT);
    let extension = Path::new(output_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !SUPPORTED_OUTPUT_EXTENSIONS.contains(&extension.as_str()) {
        bail!(
            "unsupported output extension {extension:?}; use one of: {}",
            SUPPORTED_OUTPUT_EXTENSIONS.join(", ")
        );
    }
    config.output.path = Some(PathBuf::from(output_name));

    for (name, template) in config.templates.iter_mut() {
        if name.trim().is_empty() {
            bail!("template name must not be empty");
        }
        let file_name = template
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| anyhow::anyhow!("template {name:?} has no image file name"))?
            .to_owned();
        let relative = PathBuf::from("images").join(&file_name);
        if !directory.join(&relative).is_file() {
            bail!("template {name:?} image ({file_name}) is missing");
        }
        template.path = relative;
    }

    for (index, image) in config.images.iter_mut().enumerate() {
        if image.path.is_none() && image.template.is_none() {
            bail!("image #{} needs a path or template", index + 1);
        }
        let Some(path) = image.path.as_mut() else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| anyhow::anyhow!("image #{} has no file name", index + 1))?
            .to_owned();
        let relative = PathBuf::from("images").join(&name);
        if !directory.join(&relative).is_file() {
            bail!("image #{} ({name}) is missing", index + 1);
        }
        *path = relative;
    }

    if config
        .watermark
        .as_ref()
        .is_some_and(|watermark| watermark.text.trim().is_empty())
    {
        config.watermark = None;
    }
    if let Some(watermark) = config.watermark.as_mut() {
        if let Some(font) = &watermark.font {
            let name = font
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| anyhow::anyhow!("watermark font has no file name"))?
                .to_owned();
            let relative = PathBuf::from("fonts").join(&name);
            if !directory.join(&relative).is_file() {
                bail!("watermark font {name} is missing; upload it again");
            }
            watermark.font = Some(relative);
        }
    }

    Ok(())
}

fn validate_config(state: &AppState, config: &UserConfig, directory: &Path) -> Result<()> {
    if config.images.is_empty() {
        return Ok(());
    }
    state
        .engine
        .resolve(config, directory.join("usrcfg.toml"))
        .map(|_| ())
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

fn write_usrcfg(directory: &Path, config: &UserConfig) -> Result<()> {
    let text = toml::to_string_pretty(config).context("failed to serialise usrcfg")?;
    std::fs::write(directory.join("usrcfg.toml"), text).with_context(|| {
        format!(
            "failed to write {}",
            directory.join("usrcfg.toml").display()
        )
    })
}

fn sanitize_image_name(original: &str) -> Result<String, ApiError> {
    let name = Path::new(original)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| ApiError::bad("the uploaded file has no name"))?;
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| ApiError::bad("the uploaded file has no extension"))?;
    if !SUPPORTED_IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(ApiError::bad(format!(
            "unsupported image type {extension:?}; use one of: {}",
            SUPPORTED_IMAGE_EXTENSIONS.join(", ")
        )));
    }

    let stem: String = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("image")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.is_empty() { "image" } else { &stem };
    let id = uuid::Uuid::new_v4().simple().to_string();
    Ok(format!("{stem}-{}.{extension}", &id[..8]))
}

fn sanitize_font_name(original: &str) -> Result<String, ApiError> {
    let name = Path::new(original)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| ApiError::bad("the uploaded font has no name"))?;
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| ApiError::bad("the uploaded font has no extension"))?;
    if !matches!(extension.as_str(), "ttf" | "otf") {
        return Err(ApiError::bad(format!(
            "unsupported font type {extension:?}; use a .ttf or .otf file"
        )));
    }

    let stem: String = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("font")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.is_empty() { "font" } else { &stem };
    let id = uuid::Uuid::new_v4().simple().to_string();
    Ok(format!("{stem}-{}.{extension}", &id[..8]))
}

fn is_safe_component(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || character == '-'
                || character == '_'
                || character == '.'
        })
        && value != "."
        && value != ".."
}

async fn file_response(path: PathBuf) -> Result<Response, ApiError> {
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?;
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let body = Body::from_stream(ReaderStream::new(file));
    Response::builder()
        .header(header::CONTENT_TYPE, mime.as_ref())
        .body(body)
        .map_err(|error| ApiError::internal(format!("failed to build response: {error}")))
}

/// Stream a video with byte-range support so mobile browsers can seek and
/// start playback without waiting for the whole file.
async fn video_response(path: PathBuf, headers: &HeaderMap) -> Result<Response, ApiError> {
    let size = tokio::fs::metadata(&path)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?
        .len();
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_range(value, size));

    if let Some((start, end)) = range {
        let mut file = tokio::fs::File::open(&path)
            .await
            .map_err(|_| ApiError::not_found("file not found"))?;
        file.seek(SeekFrom::Start(start))
            .await
            .map_err(|error| ApiError::internal(format!("failed to seek video: {error}")))?;
        let stream = ReaderStream::new(file.take(end - start + 1));
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, mime.as_ref())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
            .header(header::CONTENT_LENGTH, (end - start + 1).to_string())
            .body(Body::from_stream(stream))
            .map_err(|error| ApiError::internal(format!("failed to build response: {error}")));
    }

    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, size.to_string())
        .body(Body::from_stream(ReaderStream::new(file)))
        .map_err(|error| ApiError::internal(format!("failed to build response: {error}")))
}

fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    if size == 0 {
        return None;
    }
    let value = value.strip_prefix("bytes=")?;
    if value.contains(',') {
        return None;
    }
    let (start, end) = value.split_once('-')?;
    if start.is_empty() {
        let suffix = end.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = size.saturating_sub(suffix);
        return Some((start, size - 1));
    }

    let start = start.parse::<u64>().ok()?;
    if start >= size {
        return None;
    }
    let end = if end.is_empty() {
        size - 1
    } else {
        end.parse::<u64>().ok()?.min(size - 1)
    };
    (start <= end).then_some((start, end))
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{EffectsConfig, Fit};

    fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let state = AppState::new(AppConfig::default(), directory.path()).unwrap();
        (directory, state)
    }

    #[test]
    fn sanitized_image_names_reject_unknown_types_and_paths() {
        assert!(sanitize_image_name("../../photo.jpg")
            .unwrap()
            .ends_with(".jpg"));
        assert!(sanitize_image_name("my photo.PNG")
            .unwrap()
            .ends_with(".png"));
        assert!(sanitize_image_name("clip.mp4").is_err());
        assert!(sanitize_image_name("..").is_err());
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([9, 8, 7, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn uploaded_image_dimensions_are_read_from_the_header() {
        assert_eq!(image_dimensions(&png(64, 48)).unwrap(), (64, 48));
        assert!(image_dimensions(b"not an image").is_err());
    }

    #[test]
    fn only_the_first_image_sets_the_output_size() {
        let mut config = default_config();
        apply_first_image_size(&mut config, (64, 48));
        assert_eq!(config.output.width, Some(64));
        assert_eq!(config.output.height, Some(48));

        config.images.push(new_image_config(
            PathBuf::from("images/second.png"),
            &AppConfig::default(),
        ));
        apply_first_image_size(&mut config, (200, 100));
        assert_eq!(config.output.width, Some(64));
        assert_eq!(config.output.height, Some(48));
    }

    #[test]
    fn default_sessions_serialize_and_roundtrip_through_the_database() {
        let (_directory, state) = test_state();
        let id = "session123".to_owned();
        let directory = state.session_dir(&id).unwrap();
        std::fs::create_dir_all(directory.join("images")).unwrap();
        let config = default_config();
        write_usrcfg(&directory, &config).unwrap();
        let now = unix_timestamp();
        {
            let connection = state.db().unwrap();
            connection
                .execute(
                    "INSERT INTO sessions
                        (id, name, config_json, image_count, created_at, updated_at, video_file)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
                    params![
                        id,
                        "Test",
                        serde_json::to_string(&config).unwrap(),
                        0,
                        now,
                        now
                    ],
                )
                .unwrap();
        }
        let session = load_session(&state, &id).unwrap();
        assert_eq!(session.name, "Test");
        assert!(session.config.images.is_empty());
        assert_eq!(
            session.config.output.path,
            Some(PathBuf::from(DEFAULT_OUTPUT))
        );
    }

    #[test]
    fn config_paths_are_kept_inside_the_session_and_missing_images_are_rejected() {
        let (_directory, state) = test_state();
        let id = "session456";
        let directory = state.session_dir(id).unwrap();
        std::fs::create_dir_all(directory.join("images")).unwrap();
        let image_path = directory.join("images").join("photo.png");
        std::fs::write(&image_path, b"not a real image").unwrap();

        let mut config = default_config();
        config.output.path = Some(PathBuf::from("../outside.mp4"));
        config.images.push(new_image_config(
            PathBuf::from("../photo.png"),
            state.engine.app_config(),
        ));
        sanitize_config(&mut config, &directory).unwrap();
        assert_eq!(config.output.path, Some(PathBuf::from("outside.mp4")));
        assert_eq!(
            config.images[0].path,
            Some(PathBuf::from("images/photo.png"))
        );
        assert_eq!(config.images[0].fit, Some(Fit::Contain));

        config.images.push(new_image_config(
            PathBuf::from("images/missing.png"),
            state.engine.app_config(),
        ));
        assert!(sanitize_config(&mut config, &directory).is_err());
    }

    #[test]
    fn templates_are_sanitized_and_shared_image_files_are_retained() {
        let (_directory, state) = test_state();
        let id = "session789";
        let directory = state.session_dir(id).unwrap();
        std::fs::create_dir_all(directory.join("images")).unwrap();
        std::fs::write(directory.join("images").join("photo.png"), b"x").unwrap();

        let mut config = default_config();
        config.templates.insert(
            "hero".to_owned(),
            crate::config::ImageTemplateConfig {
                path: PathBuf::from("../photo.png"),
                duration: Some(2.0),
                fit: Some(crate::config::Fit::Cover),
                entry: None,
                exit: None,
                sub_animations: Vec::new(),
                effects: None,
                motion: None,
            },
        );
        let mut image = new_image_config(PathBuf::from("unused.png"), state.engine.app_config());
        image.path = None;
        image.template = Some("hero".to_owned());
        config.images.push(image);

        sanitize_config(&mut config, &directory).unwrap();
        assert_eq!(
            config.templates["hero"].path,
            PathBuf::from("images/photo.png")
        );
        assert_eq!(config.images[0].path, None);
        assert_eq!(config.images[0].template.as_deref(), Some("hero"));
        validate_config(&state, &config, &directory).unwrap();

        // Deleting a transition that references a template keeps the shared
        // image file available for the template.
        config.images.clear();
        remove_unused_image_file(&config, &directory, Path::new("images/photo.png"));
        assert!(directory.join("images").join("photo.png").is_file());

        config.templates.clear();
        remove_unused_image_file(&config, &directory, Path::new("images/photo.png"));
        assert!(!directory.join("images").join("photo.png").is_file());
    }

    #[test]
    fn effect_configs_are_optional() {
        let effects = EffectsConfig::default();
        assert!(effects.blur.is_none());
    }

    #[test]
    fn byte_ranges_cover_full_and_suffix_requests() {
        assert_eq!(parse_range("bytes=0-99", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=-20", 100), Some((80, 99)));
        assert_eq!(parse_range("bytes=10-200", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("bytes=20-10", 100), None);
        assert_eq!(parse_range("bytes=0-1,4-5", 100), None);
        assert_eq!(parse_range("bytes=-20", 0), None);
    }
}
