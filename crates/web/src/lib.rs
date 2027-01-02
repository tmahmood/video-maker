//! Built-in web interface for creating and editing usrcfg sessions.
//!
//! The server is intentionally small: it serves one embedded HTML page, its
//! embedded TailwindCSS/daisyUI stylesheets, and a JSON API, stores session
//! metadata and configurations in SQLite, and copies uploaded images into a
//! per-session directory. Rendering reuses the normal
//! [`animation_builder_render::Engine`] pipeline.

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
use image::codecs::gif::{GifEncoder, Repeat};
use image::imageops::FilterType;
use image::{Delay, Frame, RgbaImage};
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use animation_builder_core::app_config::AppConfig;
use animation_builder_core::config::{
    AnimationConfig, AnimationKind, ImageConfig, OutputConfig, ResolvedTextAnimation,
    TextAnimationKind, TextAnimationPreset, TextAnimationSecondary, TransitionConfig, UserConfig,
    SUPPORTED_IMAGE_EXTENSIONS, SUPPORTED_OUTPUT_EXTENSIONS,
};
use animation_builder_core::text_animation::TextAnimation;
use animation_builder_render::Engine;

const INDEX_HTML: &str = include_str!("index.html");
const TAILWIND_DAISYUI_CSS: &str = include_str!("assets/tailwind-daisyui.css");
const APP_CSS: &str = include_str!("assets/app.css");
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
const VIDEO_STREAM_CHUNK_BYTES: usize = 64 * 1024;
const DEFAULT_OUTPUT: &str = "animation.mp4";
/// Size and sampling caps for inline animation previews.
const PREVIEW_MAX_WIDTH: u32 = 400;
const PREVIEW_MAX_HEIGHT: u32 = 300;
const PREVIEW_MAX_FPS: f64 = 24.0;
const PREVIEW_MAX_INTERVALS: usize = 40;
/// GIF frame delays are stored in centiseconds and browsers clamp delays
/// below 20 ms, so text-animation previews use 10 ms steps with a 20 ms floor.
const PREVIEW_GIF_DELAY_STEP_MS: u32 = 10;
const PREVIEW_GIF_MIN_DELAY_MS: u32 = 20;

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
        for directory in ["sessions", "templates"] {
            std::fs::create_dir_all(data_dir.join(directory)).with_context(|| {
                format!(
                    "failed to create web {directory} directory {}",
                    data_dir.join(directory).display()
                )
            })?;
        }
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
                    video_file TEXT,
                    template_pending_image INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS sessions_updated_at
                    ON sessions(updated_at DESC);
                CREATE TABLE IF NOT EXISTS templates (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    config_json TEXT NOT NULL,
                    image_file TEXT,
                    transition_count INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS templates_updated_at
                    ON templates(updated_at DESC);
                CREATE TABLE IF NOT EXISTS text_animations (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    config_json TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS text_animations_updated_at
                    ON text_animations(updated_at DESC);",
            )
            .context("failed to create web session tables")?;
        // Older databases predate session templates.
        if !table_has_column(&connection, "sessions", "template_pending_image")? {
            connection
                .execute_batch(
                    "ALTER TABLE sessions
                     ADD COLUMN template_pending_image INTEGER NOT NULL DEFAULT 0;",
                )
                .context("failed to migrate web session table")?;
        }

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

    fn template_dir(&self, id: &str) -> Result<PathBuf, ApiError> {
        if !is_safe_component(id) {
            return Err(ApiError::not_found("template not found"));
        }
        Ok(self.root.join("templates").join(id))
    }
}

fn table_has_column(connection: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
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
        .route("/assets/tailwind-daisyui.css", get(tailwind_daisyui_css))
        .route("/assets/app.css", get(app_css))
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
        .route(
            "/api/sessions/{id}/video/download",
            get(serve_video_download),
        )
        .route("/api/sessions/{id}/usrcfg", get(export_usrcfg))
        .route("/api/sessions/{id}/render", post(render_session))
        .route("/api/sessions/{id}/preview", post(preview_session))
        .route(
            "/api/sessions/{id}/watermark-preview",
            post(preview_watermark_session),
        )
        .route(
            "/api/sessions/{id}/text-animation-preview",
            post(preview_text_animation_session),
        )
        .route("/api/templates", get(list_templates).post(create_template))
        .route(
            "/api/templates/{id}",
            get(get_template)
                .put(update_template)
                .delete(delete_template),
        )
        .route("/api/templates/{id}/images", post(upload_template_image))
        .route("/api/templates/{id}/fonts", post(upload_template_font))
        .route("/api/templates/{id}/image", get(serve_template_image))
        .route("/api/templates/{id}/preview", post(preview_template))
        .route(
            "/api/templates/{id}/watermark-preview",
            post(preview_watermark_template),
        )
        .route(
            "/api/templates/{id}/text-animation-preview",
            post(preview_text_animation_template),
        )
        .route(
            "/api/text-animations",
            get(list_text_animations).post(create_text_animation),
        )
        .route(
            "/api/text-animations/preview",
            post(preview_text_animation_preset),
        )
        .route(
            "/api/text-animations/{id}",
            get(get_text_animation)
                .put(update_text_animation)
                .delete(delete_text_animation),
        )
        .route(
            "/api/text-animations/{id}/preview",
            get(preview_saved_text_animation),
        )
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .with_state(state)
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn tailwind_daisyui_css() -> Response {
    css_asset(TAILWIND_DAISYUI_CSS)
}

async fn app_css() -> Response {
    css_asset(APP_CSS)
}

fn css_asset(body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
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
    /// Set when a session is started from a template; the first uploaded
    /// image replaces the shared template image on every transition.
    template_pending_image: bool,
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
    video_download_url: Option<String>,
    usrcfg_url: String,
    image_urls: Vec<String>,
    /// Pixel dimensions of the first available image, used to size the output
    /// width/height controls to the actual source image.
    image_width: Option<u32>,
    image_height: Option<u32>,
    /// Font files uploaded to this session, relative to the session directory.
    fonts: Vec<String>,
    /// True until the first image replaces the template image on every
    /// transition of a session started from a template.
    template_pending_image: bool,
}

impl Session {
    fn detail(&self, state: &AppState) -> SessionDetail {
        let directory = state
            .session_dir(&self.id)
            .unwrap_or_else(|_| state.root.join("sessions").join(&self.id));
        let has_video = self
            .video_file
            .as_ref()
            .is_some_and(|file| directory.join(file).is_file());
        let video_url =
            has_video.then(|| format!("/api/sessions/{}/video?v={}", self.id, self.updated_at));
        let video_download_url = has_video.then(|| {
            format!(
                "/api/sessions/{}/video/download?v={}",
                self.id, self.updated_at
            )
        });
        let image_urls = self
            .config
            .images
            .iter()
            .map(|image| {
                let name = image
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                if name.is_empty() {
                    String::new()
                } else {
                    format!("/api/sessions/{}/files/{name}", self.id)
                }
            })
            .collect();
        let image_size = self.config.images.iter().find_map(|image| {
            let name = image.path.file_name()?;
            let path = directory.join("images").join(name);
            image::image_dimensions(path).ok()
        });

        SessionDetail {
            id: self.id.clone(),
            name: self.name.clone(),
            config: self.config.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            video_url,
            video_download_url,
            usrcfg_url: format!("/api/sessions/{}/usrcfg", self.id),
            image_urls,
            image_width: image_size.map(|(width, _)| width),
            image_height: image_size.map(|(_, height)| height),
            fonts: session_fonts(&directory),
            template_pending_image: self.template_pending_image,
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

#[derive(Debug, Clone)]
struct Template {
    id: String,
    name: String,
    config: UserConfig,
    image_file: Option<String>,
    created_at: i64,
    updated_at: i64,
}

#[derive(Serialize)]
struct TemplateSummary {
    id: String,
    name: String,
    transition_count: usize,
    has_image: bool,
    created_at: i64,
    updated_at: i64,
}

#[derive(Serialize)]
struct TemplateDetail {
    id: String,
    name: String,
    config: UserConfig,
    created_at: i64,
    updated_at: i64,
    image_url: Option<String>,
    /// Pixel dimensions of the template image, used to size the output
    /// width/height controls to the actual source image.
    image_width: Option<u32>,
    image_height: Option<u32>,
    /// Font files uploaded to this template, relative to its directory.
    fonts: Vec<String>,
}

impl Template {
    fn detail(&self, state: &AppState) -> TemplateDetail {
        let directory = state
            .template_dir(&self.id)
            .unwrap_or_else(|_| state.root.join("templates").join(&self.id));
        let image_url = self.image_file.as_ref().map(|file| {
            format!(
                "/api/templates/{}/image?v={}&file={file}",
                self.id, self.updated_at
            )
        });
        let image_size = self
            .image_file
            .as_ref()
            .and_then(|file| image::image_dimensions(directory.join("images").join(file)).ok());
        TemplateDetail {
            id: self.id.clone(),
            name: self.name.clone(),
            config: self.config.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            image_url,
            image_width: image_size.map(|(width, _)| width),
            image_height: image_size.map(|(_, height)| height),
            fonts: session_fonts(&directory),
        }
    }
}

/// A saved text animation style. It deliberately stores no text or font; the
/// style is applied to custom text when used in a session or template.
#[derive(Debug, Clone)]
struct StoredTextAnimation {
    id: String,
    name: String,
    config: TextAnimationPreset,
    created_at: i64,
    updated_at: i64,
}

#[derive(Serialize)]
struct TextAnimationDetail {
    id: String,
    name: String,
    config: TextAnimationPreset,
    preview_url: String,
    created_at: i64,
    updated_at: i64,
}

impl StoredTextAnimation {
    fn detail(&self) -> TextAnimationDetail {
        TextAnimationDetail {
            id: self.id.clone(),
            name: self.name.clone(),
            config: self.config.clone(),
            preview_url: format!(
                "/api/text-animations/{}/preview?v={}",
                self.id, self.updated_at
            ),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct CreateTextAnimation {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    config: TextAnimationPreset,
}

#[derive(Deserialize)]
struct UpdateTextAnimation {
    #[serde(default)]
    name: Option<String>,
    config: TextAnimationPreset,
}

#[derive(Deserialize)]
struct TextAnimationPreviewRequest {
    config: TextAnimationPreset,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct TextAnimationPreviewQuery {
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct CreateSession {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    template_id: Option<String>,
}

#[derive(Deserialize)]
struct UpdateSession {
    #[serde(default)]
    name: Option<String>,
    config: UserConfig,
}

#[derive(Deserialize)]
struct CreateTemplate {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct UpdateTemplate {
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
    let template = match payload.template_id.as_deref() {
        Some(template_id) => Some(load_template(&state, template_id)?),
        None => None,
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let directory = state.session_dir(&id)?;
    std::fs::create_dir_all(directory.join("images"))?;
    std::fs::create_dir_all(directory.join("fonts"))?;

    let name = payload
        .name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .or_else(|| template.as_ref().map(|template| template.name.clone()))
        .unwrap_or_else(|| "Untitled session".to_owned());
    let mut config = template
        .as_ref()
        .map(|template| template.config.clone())
        .unwrap_or_else(default_config);
    let template_pending_image = template.is_some() && !config.images.is_empty();
    if let Some(template) = template.as_ref() {
        for image in &mut config.images {
            if let Some(image_file) = template.image_file.as_deref() {
                let source = state
                    .template_dir(&template.id)?
                    .join("images")
                    .join(image_file);
                if source.is_file() {
                    let destination = directory.join("images").join(image_file);
                    if !destination.exists() {
                        std::fs::copy(&source, &destination).with_context(|| {
                            format!("failed to copy template image to {}", destination.display())
                        })?;
                    }
                }
                image.path = PathBuf::from("images").join(image_file);
            } else {
                image.path = PathBuf::new();
            }
        }
    }
    write_usrcfg(&directory, &config)?;
    let now = unix_timestamp();
    let config_json = serde_json::to_string(&config)?;

    {
        let connection = state.db()?;
        connection.execute(
            "INSERT INTO sessions
                (id, name, config_json, image_count, created_at, updated_at, video_file,
                 template_pending_image)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            params![
                id,
                name,
                config_json,
                config.images.len() as i64,
                now,
                now,
                template_pending_image as i64
            ],
        )?;
    }

    let session = Session {
        id,
        name,
        config,
        created_at: now,
        updated_at: now,
        video_file: None,
        template_pending_image,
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
    if session.template_pending_image && !session.config.images.is_empty() {
        // The first image in a template-derived session replaces the shared
        // template image on every transition instead of adding a new slot.
        let old_paths: Vec<PathBuf> = session
            .config
            .images
            .iter()
            .map(|image| image.path.clone())
            .collect();
        for image in &mut session.config.images {
            image.path = relative.clone();
        }
        if session.config.output.width.is_none() {
            session.config.output.width = Some(dimensions.0);
        }
        if session.config.output.height.is_none() {
            session.config.output.height = Some(dimensions.1);
        }
        session.template_pending_image = false;
        persist_session(&state, &mut session)?;
        for old_path in old_paths {
            if old_path != relative {
                remove_image_if_unreferenced(&directory, &old_path, &session.config.images);
            }
        }
    } else {
        session.template_pending_image = false;
        // The first image defines the video size, matching `animation_builder init`.
        apply_first_image_size(&mut session.config, dimensions);
        session
            .config
            .images
            .push(new_image_config(relative, state.engine.app_config()));
        persist_session(&state, &mut session)?;
    }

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
    animation_builder_core::watermark::validate_font(&body)
        .map_err(|error| ApiError::bad(format!("{error:#}")))?;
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
    persist_session(&state, &mut session)?;
    remove_image_if_unreferenced(&directory, &removed.path, &session.config.images);

    Ok(Json(session.detail(&state)))
}

/// Delete an image file only when no remaining transition references it.
fn remove_image_if_unreferenced(directory: &Path, path: &Path, images: &[ImageConfig]) {
    if images.iter().any(|image| image.path == path) {
        return;
    }
    let Some(name) = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| is_safe_component(name))
    else {
        return;
    };
    let _ = std::fs::remove_file(directory.join("images").join(name));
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
    let (path, _) = resolve_video_path(&state, &id)?;
    video_response(path, &headers, None).await
}

/// Stream the rendered video as an attachment so the browser can hand large
/// files straight to its download manager without buffering them in memory.
async fn serve_video_download(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (path, file) = resolve_video_path(&state, &id)?;
    video_response(path, &headers, Some(&file)).await
}

fn resolve_video_path(state: &AppState, id: &str) -> Result<(PathBuf, String), ApiError> {
    let session = load_session(state, id)?;
    let Some(file) = session.video_file else {
        return Err(ApiError::not_found(
            "this session has no rendered video yet",
        ));
    };
    let path = state.session_dir(id)?.join(&file);
    if !path.is_file() {
        return Err(ApiError::not_found("the rendered video is missing"));
    }
    Ok((path, file))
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

async fn list_templates(
    State(state): State<AppState>,
) -> Result<Json<Vec<TemplateSummary>>, ApiError> {
    let connection = state.db()?;
    let mut statement = connection.prepare(
        "SELECT id, name, transition_count, image_file, created_at, updated_at
         FROM templates ORDER BY updated_at DESC LIMIT 100",
    )?;
    let rows = statement.query_map([], |row| {
        let image_file: Option<String> = row.get(3)?;
        Ok(TemplateSummary {
            id: row.get(0)?,
            name: row.get(1)?,
            transition_count: row.get::<_, i64>(2)? as usize,
            has_image: image_file.is_some(),
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        })
    })?;

    let mut templates = Vec::new();
    for row in rows {
        templates.push(row?);
    }
    Ok(Json(templates))
}

async fn create_template(
    State(state): State<AppState>,
    Json(payload): Json<CreateTemplate>,
) -> Result<Json<TemplateDetail>, ApiError> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let directory = state.template_dir(&id)?;
    std::fs::create_dir_all(directory.join("images"))?;
    std::fs::create_dir_all(directory.join("fonts"))?;

    let name = payload
        .name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Untitled template".to_owned());
    let mut config = default_config();
    config
        .images
        .push(new_image_config(PathBuf::new(), state.engine.app_config()));
    let now = unix_timestamp();
    let config_json = serde_json::to_string(&config)?;

    {
        let connection = state.db()?;
        connection.execute(
            "INSERT INTO templates
                (id, name, config_json, image_file, transition_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6)",
            params![id, name, config_json, config.images.len() as i64, now, now],
        )?;
    }

    let template = Template {
        id,
        name,
        config,
        image_file: None,
        created_at: now,
        updated_at: now,
    };
    Ok(Json(template.detail(&state)))
}

async fn get_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<TemplateDetail>, ApiError> {
    let template = load_template(&state, &id)?;
    Ok(Json(template.detail(&state)))
}

async fn update_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<UpdateTemplate>,
) -> Result<Json<TemplateDetail>, ApiError> {
    let mut template = load_template(&state, &id)?;
    if let Some(name) = payload.name {
        let name = name.trim();
        if !name.is_empty() {
            template.name = name.to_owned();
        }
    }
    template.config = payload.config;

    let directory = state.template_dir(&id)?;
    sanitize_template_config(
        &mut template.config,
        &directory,
        template.image_file.as_deref(),
    )
    .map_err(bad_config)?;
    validate_template(
        &state,
        &template.config,
        &directory,
        template.image_file.is_some(),
    )
    .map_err(bad_config)?;
    persist_template(&state, &mut template)?;

    Ok(Json(template.detail(&state)))
}

async fn delete_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, ApiError> {
    let directory = state.template_dir(&id)?;
    let removed = {
        let connection = state.db()?;
        connection.execute("DELETE FROM templates WHERE id = ?1", params![id])?
    };
    if removed == 0 {
        return Err(ApiError::not_found("template not found"));
    }
    let _ = std::fs::remove_dir_all(directory);
    Ok(StatusCode::NO_CONTENT)
}

async fn list_text_animations(
    State(state): State<AppState>,
) -> Result<Json<Vec<TextAnimationDetail>>, ApiError> {
    let connection = state.db()?;
    let mut statement = connection.prepare(
        "SELECT id, name, config_json, created_at, updated_at
         FROM text_animations ORDER BY updated_at DESC LIMIT 200",
    )?;
    let rows = statement.query_map([], row_to_text_animation)?;
    let mut animations = Vec::new();
    for row in rows {
        animations.push(row?.detail());
    }
    Ok(Json(animations))
}

async fn create_text_animation(
    State(state): State<AppState>,
    Json(payload): Json<CreateTextAnimation>,
) -> Result<Json<TextAnimationDetail>, ApiError> {
    validate_text_animation_preset(&payload.config).map_err(bad_config)?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let name = payload
        .name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Untitled text animation".to_owned());
    let now = unix_timestamp();
    let config_json = serde_json::to_string(&payload.config)?;
    {
        let connection = state.db()?;
        connection.execute(
            "INSERT INTO text_animations
                (id, name, config_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, config_json, now, now],
        )?;
    }
    let animation = StoredTextAnimation {
        id,
        name,
        config: payload.config,
        created_at: now,
        updated_at: now,
    };
    Ok(Json(animation.detail()))
}

async fn get_text_animation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<TextAnimationDetail>, ApiError> {
    let animation = load_text_animation(&state, &id)?;
    Ok(Json(animation.detail()))
}

async fn update_text_animation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<UpdateTextAnimation>,
) -> Result<Json<TextAnimationDetail>, ApiError> {
    validate_text_animation_preset(&payload.config).map_err(bad_config)?;
    let mut animation = load_text_animation(&state, &id)?;
    if let Some(name) = payload.name {
        let name = name.trim();
        if !name.is_empty() {
            animation.name = name.to_owned();
        }
    }
    animation.config = payload.config;
    animation.updated_at = unix_timestamp();
    let config_json = serde_json::to_string(&animation.config)?;
    {
        let connection = state.db()?;
        connection.execute(
            "UPDATE text_animations
             SET name = ?1, config_json = ?2, updated_at = ?3
             WHERE id = ?4",
            params![
                animation.name,
                config_json,
                animation.updated_at,
                animation.id
            ],
        )?;
    }
    Ok(Json(animation.detail()))
}

async fn delete_text_animation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, ApiError> {
    let connection = state.db()?;
    let removed = connection.execute("DELETE FROM text_animations WHERE id = ?1", params![id])?;
    if removed == 0 {
        return Err(ApiError::not_found("text animation not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn preview_text_animation_preset(
    Json(payload): Json<TextAnimationPreviewRequest>,
) -> Result<Response, ApiError> {
    let bytes = tokio::task::spawn_blocking(move || {
        render_text_animation_gallery_preview_gif(&payload.config, payload.text.as_deref())
    })
    .await
    .map_err(|error| ApiError::internal(format!("text animation preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

async fn preview_saved_text_animation(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<TextAnimationPreviewQuery>,
) -> Result<Response, ApiError> {
    let animation = load_text_animation(&state, &id)?;
    let bytes = tokio::task::spawn_blocking(move || {
        render_text_animation_gallery_preview_gif(&animation.config, query.text.as_deref())
    })
    .await
    .map_err(|error| ApiError::internal(format!("text animation preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

fn load_text_animation(state: &AppState, id: &str) -> Result<StoredTextAnimation, ApiError> {
    let connection = state.db()?;
    connection
        .query_row(
            "SELECT id, name, config_json, created_at, updated_at
             FROM text_animations WHERE id = ?1",
            params![id],
            row_to_text_animation,
        )
        .optional()?
        .ok_or_else(|| ApiError::not_found("text animation not found"))
}

fn row_to_text_animation(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredTextAnimation> {
    let config_json: String = row.get(2)?;
    let config = serde_json::from_str(&config_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(error))
    })?;
    Ok(StoredTextAnimation {
        id: row.get(0)?,
        name: row.get(1)?,
        config,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn validate_text_animation_preset(config: &TextAnimationPreset) -> Result<()> {
    config.resolve("Sample text").map(|_| ())
}

fn render_text_animation_gallery_preview_gif(
    config: &TextAnimationPreset,
    text: Option<&str>,
) -> Result<Vec<u8>> {
    let text = text
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Sample text");
    let resolved = config.resolve(text)?;
    let animation = TextAnimation::load(&resolved)?;
    let background = text_animation_preview_background(320, 180);
    if let Some(duration) = one_shot_text_animation_duration(&resolved) {
        let times = preview_sample_times(0.0, duration);
        let frames: Vec<RgbaImage> = times
            .iter()
            .map(|&time| {
                let mut frame = background.clone();
                animation.draw(&mut frame, time);
                frame
            })
            .collect();
        let delay_ms = preview_delay_ms(duration, frames.len());
        encode_preview_gif(&frames, delay_ms)
    } else if resolved.kind != TextAnimationKind::None
        || resolved.secondary_effect == TextAnimationSecondary::ColorTransition
    {
        let (times, delays) = text_animation_preview_timing(resolved.speed);
        let frames: Vec<RgbaImage> = times
            .iter()
            .map(|&time| {
                let mut frame = background.clone();
                animation.draw(&mut frame, time);
                frame
            })
            .collect();
        encode_preview_gif_with_delays(&frames, &delays)
    } else {
        let mut frame = background;
        animation.draw(&mut frame, 0.0);
        encode_preview_gif_with_delays(&[frame], &[1000])
    }
}

fn text_animation_preview_background(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let tx = x as f32 / width.max(1) as f32;
        let ty = y as f32 / height.max(1) as f32;
        let stripe = if ((x / 24) + (y / 24)) % 2 == 0 {
            1.0
        } else {
            0.94
        };
        let red = ((22.0 + 28.0 * tx + 12.0 * (1.0 - ty)) * stripe) as u8;
        let green = ((34.0 + 26.0 * ty + 14.0 * tx) * stripe) as u8;
        let blue = ((56.0 + 48.0 * (1.0 - tx) + 22.0 * ty) * stripe) as u8;
        image::Rgba([red, green, blue, 255])
    })
}

async fn upload_template_image(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> Result<Json<TemplateDetail>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad("the uploaded image is empty"));
    }

    let mut template = load_template(&state, &id)?;
    let directory = state.template_dir(&id)?;
    let filename = sanitize_image_name(&query.name)?;
    let dimensions = image_dimensions(&body)?;
    std::fs::create_dir_all(directory.join("images"))?;
    let destination = directory.join("images").join(&filename);
    std::fs::write(&destination, &body)?;

    let old_file = template.image_file.replace(filename.clone());

    let relative = PathBuf::from("images").join(&filename);
    for image in &mut template.config.images {
        image.path = relative.clone();
    }
    if template.config.output.width.is_none() {
        template.config.output.width = Some(dimensions.0);
    }
    if template.config.output.height.is_none() {
        template.config.output.height = Some(dimensions.1);
    }
    if let Err(error) = sanitize_template_config(
        &mut template.config,
        &directory,
        template.image_file.as_deref(),
    )
    .and_then(|()| {
        validate_template(
            &state,
            &template.config,
            &directory,
            template.image_file.is_some(),
        )
    }) {
        let _ = std::fs::remove_file(&destination);
        return Err(bad_config(error));
    }
    persist_template(&state, &mut template)?;
    if old_file.as_deref() != Some(filename.as_str()) {
        if let Some(old_file) = old_file {
            if is_safe_component(&old_file) {
                let _ = std::fs::remove_file(directory.join("images").join(old_file));
            }
        }
    }

    Ok(Json(template.detail(&state)))
}

async fn upload_template_font(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> Result<Json<UploadedFont>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad("the uploaded font is empty"));
    }

    let _template = load_template(&state, &id)?;
    let directory = state.template_dir(&id)?;
    let filename = sanitize_font_name(&query.name)?;
    animation_builder_core::watermark::validate_font(&body)
        .map_err(|error| ApiError::bad(format!("{error:#}")))?;
    std::fs::create_dir_all(directory.join("fonts"))?;
    std::fs::write(directory.join("fonts").join(&filename), &body)?;

    Ok(Json(UploadedFont {
        path: format!("fonts/{filename}"),
    }))
}

async fn serve_template_image(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
    let template = load_template(&state, &id)?;
    let Some(name) = template.image_file else {
        return Err(ApiError::not_found("this template has no image yet"));
    };
    if !is_safe_component(&name) {
        return Err(ApiError::not_found("template image not found"));
    }
    let path = state.template_dir(&id)?.join("images").join(name);
    if !path.is_file() {
        return Err(ApiError::not_found("template image not found"));
    }
    file_response(path).await
}

#[derive(Serialize)]
struct RenderResult {
    video_url: String,
    video_download_url: String,
    width: u32,
    height: u32,
    fps: u32,
    frames: u64,
    duration_seconds: f64,
    file_size_bytes: u64,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RenderStreamEvent {
    Progress {
        frames: u64,
        total_frames: u64,
        percent: u8,
    },
    Complete(RenderResult),
    Error {
        error: String,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PreviewAnimation {
    Entry,
    Exit,
    SubAnimation { index: usize },
    Motion,
}

#[derive(Deserialize)]
struct PreviewRequest {
    config: UserConfig,
    image_index: usize,
    animation: PreviewAnimation,
}

#[derive(Deserialize)]
struct WatermarkPreviewRequest {
    config: UserConfig,
    #[serde(default)]
    image_index: usize,
}

async fn preview_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<PreviewRequest>,
) -> Result<Response, ApiError> {
    let _session = load_session(&state, &id)?;
    let directory = state.session_dir(&id)?;
    let engine = state.engine.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        render_animation_preview_gif(
            &engine,
            payload.config,
            &directory,
            None,
            payload.image_index,
            payload.animation,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

async fn preview_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<PreviewRequest>,
) -> Result<Response, ApiError> {
    let template = load_template(&state, &id)?;
    let Some(image_file) = template.image_file else {
        return Err(ApiError::bad(
            "upload a template image before previewing animations",
        ));
    };
    let directory = state.template_dir(&id)?;
    let engine = state.engine.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        render_animation_preview_gif(
            &engine,
            payload.config,
            &directory,
            Some(&image_file),
            payload.image_index,
            payload.animation,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

async fn preview_watermark_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<WatermarkPreviewRequest>,
) -> Result<Response, ApiError> {
    let _session = load_session(&state, &id)?;
    let directory = state.session_dir(&id)?;
    let engine = state.engine.clone();
    let (bytes, width, height) = tokio::task::spawn_blocking(move || {
        render_watermark_preview_png(
            &engine,
            payload.config,
            &directory,
            None,
            payload.image_index,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("watermark preview task failed: {error}")))?
    .map_err(bad_config)?;
    watermark_preview_response(bytes, width, height)
}

async fn preview_watermark_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<WatermarkPreviewRequest>,
) -> Result<Response, ApiError> {
    let template = load_template(&state, &id)?;
    let Some(image_file) = template.image_file else {
        return Err(ApiError::bad(
            "upload a template image before previewing the watermark",
        ));
    };
    let directory = state.template_dir(&id)?;
    let engine = state.engine.clone();
    let (bytes, width, height) = tokio::task::spawn_blocking(move || {
        render_watermark_preview_png(
            &engine,
            payload.config,
            &directory,
            Some(&image_file),
            payload.image_index,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("watermark preview task failed: {error}")))?
    .map_err(bad_config)?;
    watermark_preview_response(bytes, width, height)
}

async fn preview_text_animation_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<WatermarkPreviewRequest>,
) -> Result<Response, ApiError> {
    let _session = load_session(&state, &id)?;
    let directory = state.session_dir(&id)?;
    let engine = state.engine.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        render_text_animation_preview_gif(
            &engine,
            payload.config,
            &directory,
            None,
            payload.image_index,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("text animation preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

async fn preview_text_animation_template(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<WatermarkPreviewRequest>,
) -> Result<Response, ApiError> {
    let template = load_template(&state, &id)?;
    let Some(image_file) = template.image_file else {
        return Err(ApiError::bad(
            "upload a template image before previewing text animations",
        ));
    };
    let directory = state.template_dir(&id)?;
    let engine = state.engine.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        render_text_animation_preview_gif(
            &engine,
            payload.config,
            &directory,
            Some(&image_file),
            payload.image_index,
        )
    })
    .await
    .map_err(|error| ApiError::internal(format!("text animation preview task failed: {error}")))?
    .map_err(bad_config)?;
    gif_response(bytes)
}

/// Render a short animation loop of the text overlay above one still image.
/// Image animations and the showcase timeline are disabled so only the text
/// animation is shown.
fn render_text_animation_preview_gif(
    engine: &Engine,
    mut config: UserConfig,
    directory: &Path,
    template_image: Option<&str>,
    image_index: usize,
) -> Result<Vec<u8>> {
    config.showcase = None;
    config.motion = None;
    if let Some(image_file) = template_image {
        if config.images.is_empty() {
            let relative = PathBuf::from("images").join(image_file);
            config
                .images
                .push(new_image_config(relative, engine.app_config()));
        }
        sanitize_template_config(&mut config, directory, Some(image_file))?;
    } else {
        sanitize_config(&mut config, directory)?;
        if config.images.is_empty() {
            bail!("add an image to preview the text animation");
        }
    }
    let image = config
        .images
        .get_mut(image_index)
        .context("image index is out of range")?;
    image.entry = Some(disabled_animation());
    image.exit = Some(disabled_animation());
    image.sub_animations.clear();
    image.motion = None;
    config.images = vec![image.clone()];

    let mut resolved = engine.resolve(&config, directory.join("usrcfg.toml"))?;
    let animated = resolved.text_animation.as_ref().is_some_and(|text| {
        text.kind != animation_builder_core::config::TextAnimationKind::None
            || text.secondary_effect
                == animation_builder_core::config::TextAnimationSecondary::ColorTransition
    });
    let frames = if animated {
        let text = resolved.text_animation.as_ref().unwrap();
        if let Some(duration) = one_shot_text_animation_duration(text) {
            resolved.images[0].duration = duration;
            let times = preview_sample_times(0.0, duration);
            let rendered =
                animation_builder_render::render::render_preview_frames(&resolved, 0, &times)?;
            let rendered: Vec<RgbaImage> = rendered
                .into_iter()
                .map(|frame| shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT))
                .collect();
            let delay_ms = preview_delay_ms(duration, rendered.len());
            encode_preview_gif(&rendered, delay_ms)?
        } else {
            let speed = resolved
                .text_animation
                .as_ref()
                .map(|text| text.speed)
                .unwrap_or(0.5);
            let (times, delays) = text_animation_preview_timing(speed);
            let loop_ms: u32 = delays.iter().sum();
            // Keep the still image valid for the whole animation cycle so late
            // preview frames are not clamped back to the image's own duration.
            resolved.images[0].duration = f64::from(loop_ms) / 1000.0;
            let rendered =
                animation_builder_render::render::render_preview_frames(&resolved, 0, &times)?;
            let rendered: Vec<RgbaImage> = rendered
                .into_iter()
                .map(|frame| shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT))
                .collect();
            encode_preview_gif_with_delays(&rendered, &delays)?
        }
    } else {
        let duration = resolved.images[0].duration.clamp(0.5, 2.5);
        let times = preview_sample_times(0.0, duration);
        let rendered =
            animation_builder_render::render::render_preview_frames(&resolved, 0, &times)?;
        let rendered: Vec<RgbaImage> = rendered
            .into_iter()
            .map(|frame| shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT))
            .collect();
        let delay_ms = preview_delay_ms(duration, rendered.len());
        encode_preview_gif(&rendered, delay_ms)?
    };
    Ok(frames)
}

/// Build one seamless loop of a periodic text animation.
///
/// The loop covers exactly one animation cycle (`1 / speed` seconds) with no
/// duplicated endpoint frame. Frame delays are integer milliseconds whose sum
/// matches the cycle duration as closely as GIF timing allows, so playback
/// keeps the configured speed while the animation completes a full cycle on
/// every loop instead of jumping or dropping frames at the seam.
fn text_animation_preview_timing(speed: f64) -> (Vec<f64>, Vec<u32>) {
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        0.5
    };
    let period_ms = 1000.0 / speed;
    let desired = (period_ms * PREVIEW_MAX_FPS / 1000.0).round().max(1.0) as usize;
    let max_by_delay = (period_ms / f64::from(PREVIEW_GIF_MIN_DELAY_MS))
        .floor()
        .max(1.0) as usize;
    let frame_count = desired.min(PREVIEW_MAX_INTERVALS).min(max_by_delay).max(1);
    // Distribute the cycle across frames in the GIF's centisecond resolution.
    // The delay sum matches the configured speed's cycle duration as closely as
    // a GIF can, and sample times advance by each frame's actual display delay.
    let min_delay_cs = u64::from(PREVIEW_GIF_MIN_DELAY_MS / PREVIEW_GIF_DELAY_STEP_MS);
    let total_cs = ((period_ms / f64::from(PREVIEW_GIF_DELAY_STEP_MS)).round() as u64)
        .max(frame_count as u64 * min_delay_cs);
    let base_cs = total_cs / frame_count as u64;
    let remainder = total_cs % frame_count as u64;
    let delays: Vec<u32> = (0..frame_count)
        .map(|index| {
            ((base_cs + u64::from((index as u64) < remainder))
                * u64::from(PREVIEW_GIF_DELAY_STEP_MS)) as u32
        })
        .collect();
    let mut times = Vec::with_capacity(frame_count);
    let mut elapsed_ms = 0u64;
    for delay in &delays {
        times.push(elapsed_ms as f64 / 1000.0);
        elapsed_ms += u64::from(*delay);
    }
    (times, delays)
}

fn typewriter_preview_duration(character_count: usize, speed: f64) -> f64 {
    let reveal_duration = if speed.is_finite() && speed > 0.0 {
        character_count as f64 / speed
    } else {
        0.0
    };
    reveal_duration + 0.5
}

/// Duration of a one-shot text animation preview: the full animation plus a
/// short hold on the settled text before the GIF loops.
fn one_shot_text_animation_duration(text: &ResolvedTextAnimation) -> Option<f64> {
    match text.kind {
        TextAnimationKind::Typewriter => Some(typewriter_preview_duration(
            text.text.chars().count(),
            text.speed,
        )),
        TextAnimationKind::Path => {
            let travel = if text.speed.is_finite() && text.speed > 0.0 {
                1.0 / text.speed
            } else {
                0.0
            };
            Some(travel + 0.5)
        }
        _ => None,
    }
}

fn render_watermark_preview_png(
    engine: &Engine,
    mut config: UserConfig,
    directory: &Path,
    template_image: Option<&str>,
    image_index: usize,
) -> Result<(Vec<u8>, u32, u32)> {
    if let Some(image_file) = template_image {
        if config.images.is_empty() {
            // Keep the watermark preview usable even after every transition
            // has been removed from a template that still has an image.
            let relative = PathBuf::from("images").join(image_file);
            config
                .images
                .push(new_image_config(relative, engine.app_config()));
        }
        sanitize_template_config(&mut config, directory, Some(image_file))?;
    } else {
        sanitize_config(&mut config, directory)?;
        if config.images.is_empty() {
            bail!("add an image to preview the watermark");
        }
    }
    let resolved = engine.resolve(&config, directory.join("usrcfg.toml"))?;
    let (width, height) = (resolved.output.width, resolved.output.height);
    let frame =
        animation_builder_render::render::render_static_preview_frame(&resolved, image_index)?;
    let preview = shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT);
    let bytes = encode_preview_png(&preview)?;
    Ok((bytes, width, height))
}

fn encode_preview_png(frame: &RgbaImage) -> Result<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    frame
        .write_to(&mut cursor, image::ImageFormat::Png)
        .context("failed to encode watermark preview PNG")?;
    Ok(cursor.into_inner())
}

fn watermark_preview_response(
    bytes: Vec<u8>,
    width: u32,
    height: u32,
) -> Result<Response, ApiError> {
    Response::builder()
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-preview-width", width.to_string())
        .header("x-preview-height", height.to_string())
        .body(Body::from(bytes))
        .map_err(|error| ApiError::internal(format!("failed to build preview response: {error}")))
}

fn gif_response(bytes: Vec<u8>) -> Result<Response, ApiError> {
    Response::builder()
        .header(header::CONTENT_TYPE, "image/gif")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .map_err(|error| ApiError::internal(format!("failed to build preview response: {error}")))
}

fn disabled_animation() -> AnimationConfig {
    AnimationConfig {
        kind: Some(AnimationKind::None),
        ..AnimationConfig::default()
    }
}

/// Keep only the target image and the selected animation so the preview shows
/// that animation in isolation. Saving and full renders are untouched.
fn isolate_preview_config(
    config: &mut UserConfig,
    image_index: usize,
    animation: PreviewAnimation,
) -> Result<()> {
    let Some(target) = config.images.get(image_index).cloned() else {
        bail!("image index is out of range");
    };
    // Animation previews show one entry/exit/sub-animation in isolation, so
    // the global showcase timeline must not replace the previewed slot.
    config.showcase = None;
    config.images = vec![target];
    let image = &mut config.images[0];

    match animation {
        PreviewAnimation::Entry => {
            image.exit = Some(disabled_animation());
            image.sub_animations.clear();
        }
        PreviewAnimation::Exit => {
            image.entry = Some(disabled_animation());
            image.sub_animations.clear();
        }
        PreviewAnimation::SubAnimation { index } => {
            let Some(sub) = image.sub_animations.get(index).cloned() else {
                bail!("sub-animation index is out of range");
            };
            image.entry = Some(disabled_animation());
            image.exit = Some(disabled_animation());
            image.sub_animations = vec![sub];
        }
        PreviewAnimation::Motion => {
            image.entry = Some(disabled_animation());
            image.exit = Some(disabled_animation());
            image.sub_animations.clear();
        }
    }
    Ok(())
}

fn render_animation_preview_gif(
    engine: &Engine,
    mut config: UserConfig,
    directory: &Path,
    template_image: Option<&str>,
    image_index: usize,
    animation: PreviewAnimation,
) -> Result<Vec<u8>> {
    isolate_preview_config(&mut config, image_index, animation)?;
    if let Some(image_file) = template_image {
        sanitize_template_config(&mut config, directory, Some(image_file))?;
    } else {
        sanitize_config(&mut config, directory)?;
    }
    let resolved = engine.resolve(&config, directory.join("usrcfg.toml"))?;
    let image = &resolved.images[0];
    let (start, duration) = match animation {
        PreviewAnimation::Entry => {
            if image.entry.is_active() {
                (0.0, image.entry.duration)
            } else {
                (0.0, 0.0)
            }
        }
        PreviewAnimation::Exit => {
            if image.exit.is_active() {
                let duration = image.exit.duration;
                ((image.duration - duration).max(0.0), duration)
            } else {
                (0.0, 0.0)
            }
        }
        PreviewAnimation::SubAnimation { .. } => image
            .sub_animations
            .first()
            .map(|sub| (sub.start, sub.animation.duration))
            .unwrap_or((0.0, 0.0)),
        PreviewAnimation::Motion => {
            if image.motion.is_active() {
                let start = image.motion.start.clamp(0.0, image.duration);
                let available = (image.duration - start).max(0.0);
                let duration = image.motion.duration.unwrap_or(available).min(available);
                (start, duration)
            } else {
                (0.0, 0.0)
            }
        }
    };

    let times = preview_sample_times(start, duration);
    let frames = animation_builder_render::render::render_preview_frames(&resolved, 0, &times)?;
    let frames: Vec<RgbaImage> = frames
        .into_iter()
        .map(|frame| shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT))
        .collect();
    let delay_ms = preview_delay_ms(duration, frames.len());
    encode_preview_gif(&frames, delay_ms)
}

/// Sample both animation endpoints so entry/exit previews reach their final
/// state and always contain a frame even for `none` or zero-length animations.
fn preview_sample_times(start: f64, duration: f64) -> Vec<f64> {
    if !duration.is_finite() || duration <= 0.0 {
        return vec![start.max(0.0)];
    }
    let intervals = (duration * PREVIEW_MAX_FPS).round() as usize;
    let intervals = intervals.clamp(1, PREVIEW_MAX_INTERVALS);
    (0..=intervals)
        .map(|index| start + duration * index as f64 / intervals as f64)
        .collect()
}

fn preview_delay_ms(duration: f64, frame_count: usize) -> u32 {
    if frame_count <= 1 || !duration.is_finite() || duration <= 0.0 {
        return 100;
    }
    let intervals = frame_count.saturating_sub(1).max(1) as f64;
    let delay = (duration * 1000.0 / intervals).round() as i64;
    delay.clamp(20, i64::from(u32::MAX)) as u32
}

fn shrink_preview_frame(frame: RgbaImage, max_width: u32, max_height: u32) -> RgbaImage {
    let (width, height) = frame.dimensions();
    if width <= max_width && height <= max_height {
        return frame;
    }
    let scale =
        (f64::from(max_width) / f64::from(width)).min(f64::from(max_height) / f64::from(height));
    let preview_width = ((f64::from(width) * scale).round() as u32).max(1);
    let preview_height = ((f64::from(height) * scale).round() as u32).max(1);
    image::imageops::resize(&frame, preview_width, preview_height, FilterType::Triangle)
}

fn encode_preview_gif(frames: &[RgbaImage], delay_ms: u32) -> Result<Vec<u8>> {
    let delays = vec![delay_ms; frames.len()];
    encode_preview_gif_with_delays(frames, &delays)
}

fn encode_preview_gif_with_delays(frames: &[RgbaImage], delays: &[u32]) -> Result<Vec<u8>> {
    if frames.len() != delays.len() {
        bail!("preview frame and delay counts differ");
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut bytes, 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .context("failed to configure preview GIF")?;
        for (frame, delay_ms) in frames.iter().zip(delays) {
            let delay = Delay::from_numer_denom_ms(*delay_ms, 1);
            encoder
                .encode_frame(Frame::from_parts(frame.clone(), 0, 0, delay))
                .context("failed to encode preview GIF frame")?;
        }
    }
    Ok(bytes)
}

async fn render_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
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
    let task_state = state.clone();
    let (sender, receiver) = tokio::sync::mpsc::channel::<String>(128);

    tokio::task::spawn_blocking(move || {
        let progress_sender = sender.clone();
        let render_result =
            engine.render_user_config_with_progress(&config, &usrcfg_path, |progress| {
                let event = RenderStreamEvent::Progress {
                    frames: progress.frames,
                    total_frames: progress.total_frames,
                    percent: progress.percent,
                };
                if let Ok(mut line) = serde_json::to_string(&event) {
                    line.push('\n');
                    let _ = progress_sender.try_send(line);
                }
            });

        let event = match render_result {
            Ok(report) => match finish_render(&task_state, &mut session, report) {
                Ok(result) => RenderStreamEvent::Complete(result),
                Err(error) => RenderStreamEvent::Error {
                    error: error.message,
                },
            },
            Err(error) => RenderStreamEvent::Error {
                error: format!("render failed: {error:#}"),
            },
        };
        if let Ok(mut line) = serde_json::to_string(&event) {
            line.push('\n');
            let _ = sender.blocking_send(line);
        }
    });

    let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver
            .recv()
            .await
            .map(|line| (Ok::<Bytes, std::io::Error>(Bytes::from(line)), receiver))
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(stream))
        .map_err(|error| ApiError::internal(format!("failed to build response: {error}")))
}

fn finish_render(
    state: &AppState,
    session: &mut Session,
    report: animation_builder_render::RenderReport,
) -> Result<RenderResult, ApiError> {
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

    Ok(RenderResult {
        video_url: format!(
            "/api/sessions/{}/video?v={}",
            session.id, session.updated_at
        ),
        video_download_url: format!(
            "/api/sessions/{}/video/download?v={}",
            session.id, session.updated_at
        ),
        width: report.width,
        height: report.height,
        fps: report.fps,
        frames: report.frames,
        duration_seconds: report.duration.as_secs_f64(),
        file_size_bytes: report.file_size_bytes,
    })
}

fn load_session(state: &AppState, id: &str) -> Result<Session, ApiError> {
    let connection = state.db()?;
    let session = connection
        .query_row(
            "SELECT id, name, config_json, created_at, updated_at, video_file,
                    template_pending_image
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
        template_pending_image: row.get::<_, i64>(6)? != 0,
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
             video_file = NULL, template_pending_image = ?5
         WHERE id = ?6",
        params![
            session.name,
            config_json,
            session.config.images.len() as i64,
            session.updated_at,
            session.template_pending_image as i64,
            session.id
        ],
    )?;
    Ok(())
}

fn load_template(state: &AppState, id: &str) -> Result<Template, ApiError> {
    let connection = state.db()?;
    let template = connection
        .query_row(
            "SELECT id, name, config_json, image_file, created_at, updated_at
             FROM templates WHERE id = ?1",
            params![id],
            row_to_template,
        )
        .optional()?
        .ok_or_else(|| ApiError::not_found("template not found"))?;
    Ok(template)
}

fn row_to_template(row: &rusqlite::Row<'_>) -> rusqlite::Result<Template> {
    let config_json: String = row.get(2)?;
    let config = serde_json::from_str(&config_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(error))
    })?;
    Ok(Template {
        id: row.get(0)?,
        name: row.get(1)?,
        config,
        image_file: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn persist_template(state: &AppState, template: &mut Template) -> Result<(), ApiError> {
    let directory = state.template_dir(&template.id)?;
    std::fs::create_dir_all(&directory)?;
    template.updated_at = unix_timestamp();
    let config_json = serde_json::to_string(&template.config)?;
    let connection = state.db()?;
    connection.execute(
        "UPDATE templates
         SET name = ?1, config_json = ?2, image_file = ?3, transition_count = ?4,
             updated_at = ?5
         WHERE id = ?6",
        params![
            template.name,
            config_json,
            template.image_file,
            template.config.images.len() as i64,
            template.updated_at,
            template.id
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
        text_animation: None,
        text_animations: Vec::new(),
        showcase: None,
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
        path,
        duration: Some(app.defaults.duration),
        fit: Some(app.defaults.fit),
        disable_crossfade: None,
        entry: Some(animation(app.defaults.entry)),
        exit: Some(animation(app.defaults.exit)),
        sub_animations: Vec::new(),
        effects: None,
        motion: None,
    }
}

/// Keep every path inside the session directory and reject missing images.
fn sanitize_config(config: &mut UserConfig, directory: &Path) -> Result<()> {
    sanitize_output_path(config)?;

    for (index, image) in config.images.iter_mut().enumerate() {
        let name = image
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| anyhow::anyhow!("image #{} has no file name", index + 1))?
            .to_owned();
        let relative = PathBuf::from("images").join(&name);
        if !directory.join(&relative).is_file() {
            bail!("image #{} ({name}) is missing", index + 1);
        }
        image.path = relative;
    }

    sanitize_watermark(config, directory)?;
    sanitize_text_animation(config, directory)
}

/// Template transitions all share one image stored in the template directory.
/// Without a template image the transition paths stay empty placeholders.
fn sanitize_template_config(
    config: &mut UserConfig,
    directory: &Path,
    image_file: Option<&str>,
) -> Result<()> {
    sanitize_output_path(config)?;
    for image in &mut config.images {
        if let Some(image_file) = image_file {
            let relative = PathBuf::from("images").join(image_file);
            if !directory.join(&relative).is_file() {
                bail!("template image ({image_file}) is missing");
            }
            image.path = relative;
        } else {
            image.path = PathBuf::new();
        }
    }
    sanitize_watermark(config, directory)?;
    sanitize_text_animation(config, directory)
}

fn sanitize_output_path(config: &mut UserConfig) -> Result<()> {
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
    Ok(())
}

fn sanitize_watermark(config: &mut UserConfig, directory: &Path) -> Result<()> {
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

fn sanitize_text_animation(config: &mut UserConfig, directory: &Path) -> Result<()> {
    if config
        .text_animation
        .as_ref()
        .is_some_and(|text| text.text.trim().is_empty())
    {
        config.text_animation = None;
    }
    if let Some(text) = config.text_animation.as_mut() {
        if let Some(font) = &text.font {
            let name = font
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| anyhow::anyhow!("text animation font has no file name"))?
                .to_owned();
            let relative = PathBuf::from("fonts").join(&name);
            if !directory.join(&relative).is_file() {
                bail!("text animation font {name} is missing; upload it again");
            }
            text.font = Some(relative);
        }
    }
    for (index, clip) in config.text_animations.iter_mut().enumerate() {
        if clip.animation.text.trim().is_empty() {
            continue;
        }
        if let Some(font) = &clip.animation.font {
            let name = font
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| {
                    anyhow::anyhow!("text animation clip #{} font has no file name", index + 1)
                })?
                .to_owned();
            let relative = PathBuf::from("fonts").join(&name);
            if !directory.join(&relative).is_file() {
                bail!(
                    "text animation clip #{} font {name} is missing; upload it again",
                    index + 1
                );
            }
            clip.animation.font = Some(relative);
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

fn validate_template(
    state: &AppState,
    config: &UserConfig,
    directory: &Path,
    has_image: bool,
) -> Result<()> {
    if !has_image || config.images.is_empty() {
        return Ok(());
    }
    validate_config(state, config, directory)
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
/// start playback without waiting for the whole file. Downloads use the same
/// streaming path and only add an attachment disposition.
async fn video_response(
    path: PathBuf,
    headers: &HeaderMap,
    download_name: Option<&str>,
) -> Result<Response, ApiError> {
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
        let stream =
            ReaderStream::with_capacity(file.take(end - start + 1), VIDEO_STREAM_CHUNK_BYTES);
        let builder = Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
            .header(header::CONTENT_LENGTH, (end - start + 1).to_string());
        return video_headers(builder, mime.as_ref(), download_name)
            .body(Body::from_stream(stream))
            .map_err(|error| ApiError::internal(format!("failed to build response: {error}")));
    }

    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?;
    let stream = ReaderStream::with_capacity(file, VIDEO_STREAM_CHUNK_BYTES);
    let builder = Response::builder().header(header::CONTENT_LENGTH, size.to_string());
    video_headers(builder, mime.as_ref(), download_name)
        .body(Body::from_stream(stream))
        .map_err(|error| ApiError::internal(format!("failed to build response: {error}")))
}

fn video_headers(
    builder: axum::http::response::Builder,
    mime: &str,
    download_name: Option<&str>,
) -> axum::http::response::Builder {
    let builder = builder
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes");
    match download_name {
        Some(name) => builder.header(header::CONTENT_DISPOSITION, download_disposition(name)),
        None => builder,
    }
}

fn download_disposition(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.is_empty() { "animation" } else { &safe };
    format!("attachment; filename=\"{safe}\"")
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
    use animation_builder_core::config::{AnimationConfig, EffectsConfig, Fit};

    fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let state = AppState::new(AppConfig::default(), directory.path()).unwrap();
        (directory, state)
    }

    #[test]
    fn animation_previews_render_the_selected_animation_with_current_settings() {
        use animation_builder_core::config::{Easing, SubAnimationConfig, SubAnimationMode};
        use image::codecs::gif::GifDecoder;
        use image::AnimationDecoder;
        use std::io::Cursor;

        let directory = tempfile::tempdir().unwrap();
        let session_dir = directory.path();
        std::fs::create_dir_all(session_dir.join("images")).unwrap();
        let source = image::RgbaImage::from_pixel(80, 60, image::Rgba([255, 0, 0, 255]));
        source
            .save(session_dir.join("images").join("a.png"))
            .unwrap();

        let mut config = default_config();
        config.output.width = Some(80);
        config.output.height = Some(60);
        config.output.background = Some("#000000".to_owned());
        let mut image = new_image_config(PathBuf::from("images/a.png"), &AppConfig::default());
        image.duration = Some(2.0);
        image.fit = Some(Fit::Stretch);
        image.entry = Some(AnimationConfig {
            kind: Some(AnimationKind::Pixel),
            duration: Some(1.0),
            easing: Some(Easing::Linear),
            pixel_width: Some(20),
            pixel_height: Some(15),
            ..AnimationConfig::default()
        });
        image.exit = Some(AnimationConfig {
            kind: Some(AnimationKind::Fade),
            duration: Some(1.0),
            easing: Some(Easing::Linear),
            ..AnimationConfig::default()
        });
        image.sub_animations = vec![SubAnimationConfig {
            start: 0.5,
            mode: SubAnimationMode::Pulse,
            animation: AnimationConfig {
                kind: Some(AnimationKind::Slide),
                duration: Some(0.5),
                easing: Some(Easing::Linear),
                ..AnimationConfig::default()
            },
        }];
        config.images.push(image);

        let engine = Engine::with_defaults();
        let preview = |config: &UserConfig, animation| {
            render_animation_preview_gif(&engine, config.clone(), session_dir, None, 0, animation)
                .unwrap()
        };
        let entry = preview(&config, PreviewAnimation::Entry);
        let exit = preview(&config, PreviewAnimation::Exit);
        let sub = preview(&config, PreviewAnimation::SubAnimation { index: 0 });
        for gif in [&entry, &exit, &sub] {
            assert!(gif.starts_with(b"GIF89a") || gif.starts_with(b"GIF87a"));
        }
        assert_ne!(entry, exit);
        assert_ne!(entry, sub);

        config.images[0].motion = Some(animation_builder_core::config::MotionConfig {
            kind: Some(animation_builder_core::config::MotionKind::KenBurns),
            start: Some(0.2),
            duration: Some(0.8),
            ..Default::default()
        });
        let motion = preview(&config, PreviewAnimation::Motion);
        assert!(motion.starts_with(b"GIF89a") || motion.starts_with(b"GIF87a"));
        config.images[0].motion = None;

        let mut changed = config.clone();
        changed.images[0].entry.as_mut().unwrap().pixel_width = Some(10);
        assert_ne!(entry, preview(&changed, PreviewAnimation::Entry));

        let frames = GifDecoder::new(Cursor::new(entry))
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert!(frames.len() >= 2);
        assert_eq!(frames[0].buffer().dimensions(), (80, 60));
        assert!(frames[0]
            .buffer()
            .pixels()
            .all(|pixel| pixel.0 == [0, 0, 0, 255]));
        assert!(frames
            .last()
            .unwrap()
            .buffer()
            .pixels()
            .all(|pixel| pixel.0[0] > 200));

        assert!(render_animation_preview_gif(
            &engine,
            config.clone(),
            session_dir,
            None,
            1,
            PreviewAnimation::Entry
        )
        .is_err());
        assert!(render_animation_preview_gif(
            &engine,
            config.clone(),
            session_dir,
            None,
            0,
            PreviewAnimation::SubAnimation { index: 1 }
        )
        .is_err());
    }

    #[test]
    fn node_graph_animation_previews_render_and_report_invalid_graphs() {
        use animation_builder_core::config::{
            AnimationConfig, AnimationKind, Easing, SubAnimationConfig, SubAnimationMode,
        };
        use animation_builder_core::node_graph::builtin_preset;

        let directory = tempfile::tempdir().unwrap();
        let session_dir = directory.path();
        std::fs::create_dir_all(session_dir.join("images")).unwrap();
        let source = image::RgbaImage::from_fn(80, 60, |x, y| {
            image::Rgba([(x * 3) as u8, (y * 4) as u8, 160, 255])
        });
        source
            .save(session_dir.join("images").join("a.png"))
            .unwrap();

        let mut config = default_config();
        config.output.width = Some(80);
        config.output.height = Some(60);
        config.output.background = Some("#000000".to_owned());
        let mut image = new_image_config(PathBuf::from("images/a.png"), &AppConfig::default());
        image.duration = Some(2.0);
        image.fit = Some(Fit::Stretch);

        // Match the JSON shape produced by the web node graph editor.
        let custom_entry: AnimationConfig = serde_json::from_value(serde_json::json!({
            "type": "node-graph",
            "duration": 1.0,
            "easing": "linear",
            "node_graph": {
                "output": "result",
                "nodes": [
                    { "id": "reveal", "type": "reveal" },
                    { "id": "fade", "type": "fade", "inputs": { "reveal": "reveal" } },
                    {
                        "id": "slide",
                        "type": "slide",
                        "direction": "right",
                        "distance": 0.6,
                        "inputs": { "reveal": "reveal" }
                    },
                    { "id": "result", "type": "merge", "sources": ["slide", "fade"] }
                ]
            }
        }))
        .unwrap();
        let graph_animation = |kind| AnimationConfig {
            kind: Some(AnimationKind::NodeGraph),
            duration: Some(1.0),
            easing: Some(Easing::Linear),
            node_graph: builtin_preset(kind),
            ..AnimationConfig::default()
        };
        image.entry = Some(custom_entry);
        image.exit = Some(graph_animation(AnimationKind::CardWipe));
        image.sub_animations = vec![SubAnimationConfig {
            start: 0.5,
            mode: SubAnimationMode::Pulse,
            animation: graph_animation(AnimationKind::LiquidDrops),
        }];
        config.images.push(image);

        let engine = Engine::with_defaults();
        let preview = |config: &UserConfig, animation| {
            render_animation_preview_gif(&engine, config.clone(), session_dir, None, 0, animation)
        };
        let entry = preview(&config, PreviewAnimation::Entry).unwrap();
        let exit = preview(&config, PreviewAnimation::Exit).unwrap();
        let sub = preview(&config, PreviewAnimation::SubAnimation { index: 0 }).unwrap();
        for gif in [&entry, &exit, &sub] {
            assert!(gif.starts_with(b"GIF89a") || gif.starts_with(b"GIF87a"));
        }
        assert_ne!(entry, exit);
        assert_ne!(entry, sub);

        let mut invalid = config.clone();
        invalid.images[0]
            .entry
            .as_mut()
            .unwrap()
            .node_graph
            .as_mut()
            .unwrap()
            .output = "missing".to_owned();
        let error = preview(&invalid, PreviewAnimation::Entry)
            .expect_err("unknown graph output must fail preview rendering");
        assert!(format!("{error:#}").contains("missing"));
    }

    #[tokio::test]
    async fn preview_endpoints_return_gifs_for_sessions_and_templates() {
        let (_directory, state) = test_state();
        let Json(session) = create_session(
            State(state.clone()),
            Json(CreateSession {
                name: None,
                template_id: None,
            }),
        )
        .await
        .unwrap();
        let Json(session) = upload_image(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Query(UploadQuery {
                name: "a.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();

        let request = || PreviewRequest {
            config: session.config.clone(),
            image_index: 0,
            animation: PreviewAnimation::Entry,
        };
        let response = preview_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(request()),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(body.starts_with(b"GIF"));

        let Json(template) = create_template(
            State(state.clone()),
            Json(CreateTemplate {
                name: Some("Preview".to_owned()),
            }),
        )
        .await
        .unwrap();
        let missing = preview_template(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Json(PreviewRequest {
                config: template.config.clone(),
                image_index: 0,
                animation: PreviewAnimation::Exit,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(missing.status, StatusCode::BAD_REQUEST);

        let Json(template) = upload_template_image(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Query(UploadQuery {
                name: "template.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();
        let response = preview_template(
            State(state.clone()),
            AxumPath(template.id),
            Json(PreviewRequest {
                config: template.config,
                image_index: 0,
                animation: PreviewAnimation::Exit,
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");

        for (json, expected) in [
            (r#"{"kind":"entry"}"#, "entry"),
            (r#"{"kind":"exit"}"#, "exit"),
            (r#"{"kind":"motion"}"#, "motion"),
        ] {
            let parsed: PreviewAnimation = serde_json::from_str(json).unwrap();
            let roundtrip = match parsed {
                PreviewAnimation::Entry => "entry",
                PreviewAnimation::Exit => "exit",
                PreviewAnimation::SubAnimation { .. } => "sub_animation",
                PreviewAnimation::Motion => "motion",
            };
            assert_eq!(roundtrip, expected);
        }
        let parsed: PreviewAnimation =
            serde_json::from_str(r#"{"kind":"sub_animation","index":2}"#).unwrap();
        assert!(matches!(
            parsed,
            PreviewAnimation::SubAnimation { index: 2 }
        ));
    }

    fn watermark_config(
        x: Option<f32>,
        y: Option<f32>,
    ) -> animation_builder_core::config::WatermarkConfig {
        animation_builder_core::config::WatermarkConfig {
            text: "MARK".to_owned(),
            font: None,
            size: Some(16.0),
            letter_spacing: None,
            color: Some("#ff0000".to_owned()),
            opacity: None,
            position: Some(animation_builder_core::config::WatermarkPosition::TopLeft),
            margin: Some(2.0),
            x,
            y,
            style: Default::default(),
        }
    }

    fn text_animation_config() -> animation_builder_core::config::TextAnimationConfig {
        animation_builder_core::config::TextAnimationConfig {
            text: "MOVE".to_owned(),
            kind: Some(animation_builder_core::config::TextAnimationKind::Wave),
            secondary_effect: Some(
                animation_builder_core::config::TextAnimationSecondary::ColorTransition,
            ),
            speed: Some(1.0),
            strength: None,
            font: None,
            size: Some(20.0),
            letter_spacing: None,
            color: Some("#ff0000".to_owned()),
            color_to: None,
            opacity: None,
            position: Some(animation_builder_core::config::WatermarkPosition::Center),
            margin: None,
            x: None,
            y: None,
            path: None,
            style: Default::default(),
        }
    }

    #[tokio::test]
    async fn text_animation_gallery_stores_only_animation_fields_and_previews_custom_text() {
        let (_directory, state) = test_state();
        let payload: CreateTextAnimation = serde_json::from_value(serde_json::json!({
            "name": "Bouncing title",
            "config": {
                "type": "bounce",
                "secondary_effect": "color-transition",
                "speed": 1.25,
                "strength": 1.5,
                "size": 64,
                "letter_spacing": 2.0,
                "color": "#00ff00",
                "color_to": "#0000ff",
                "opacity": 0.8,
                "position": "top-center",
                "margin": 12,
                "x": 30,
                "y": 40,
                "shadow_color": "#010203",
                "shadow_offset_x": -3,
                "shadow_offset_y": 4,
                "shadow_blur": 5,
                "shadow_opacity": 0.5,
                "outline_color": "#aabbcc",
                "outline_width": 1.5,
                "glow_color": "#00ffff",
                "glow_radius": 8,
                "glow_opacity": 0.4,
                "gradient_color": "#0000ff",
                "gradient_direction": "horizontal",
                "text": "MUST NOT BE STORED",
                "font": "fonts/custom.ttf"
            }
        }))
        .unwrap();
        let Json(created) = create_text_animation(State(state.clone()), Json(payload))
            .await
            .unwrap();
        assert_eq!(created.name, "Bouncing title");
        let serialized = serde_json::to_value(&created).unwrap();
        assert!(serialized["config"].get("text").is_none());
        assert!(serialized["config"].get("font").is_none());
        assert_eq!(serialized["config"]["type"], "bounce");
        assert_eq!(serialized["config"]["secondary_effect"], "color-transition");
        assert_eq!(serialized["config"]["color_to"], "#0000ff");
        assert_eq!(serialized["config"]["shadow_color"], "#010203");
        assert_eq!(serialized["config"]["shadow_offset_x"], -3.0);
        assert_eq!(serialized["config"]["shadow_blur"], 5.0);
        assert_eq!(serialized["config"]["outline_color"], "#aabbcc");
        assert_eq!(serialized["config"]["outline_width"], 1.5);
        assert_eq!(serialized["config"]["glow_radius"], 8.0);
        assert!((serialized["config"]["glow_opacity"].as_f64().unwrap() - 0.4).abs() < 1e-5);
        assert_eq!(serialized["config"]["gradient_color"], "#0000ff");
        assert_eq!(serialized["config"]["gradient_direction"], "horizontal");
        assert!(serialized["preview_url"]
            .as_str()
            .unwrap()
            .starts_with("/api/text-animations/"));

        let Json(list) = list_text_animations(State(state.clone())).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, created.id);
        let Json(fetched) = get_text_animation(State(state.clone()), AxumPath(created.id.clone()))
            .await
            .unwrap();
        assert_eq!(fetched.name, "Bouncing title");
        assert_eq!(fetched.config.kind, Some(TextAnimationKind::Bounce));

        let preview = preview_text_animation_preset(Json(TextAnimationPreviewRequest {
            config: created.config.clone(),
            text: Some("Any custom caption".to_owned()),
        }))
        .await
        .unwrap();
        assert_eq!(preview.headers()[header::CONTENT_TYPE], "image/gif");
        assert_eq!(preview.headers()[header::CACHE_CONTROL], "no-store");
        let preview_body = axum::body::to_bytes(preview.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(preview_body.starts_with(b"GIF"));

        let saved_preview = preview_saved_text_animation(
            State(state.clone()),
            AxumPath(created.id.clone()),
            Query(TextAnimationPreviewQuery {
                text: Some("Another custom caption".to_owned()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(saved_preview.headers()[header::CONTENT_TYPE], "image/gif");

        let tron_preview = preview_text_animation_preset(Json(TextAnimationPreviewRequest {
            config: TextAnimationPreset {
                kind: Some(TextAnimationKind::TronLightCycle),
                speed: Some(2.0),
                color: Some("#00e5ff".to_owned()),
                ..TextAnimationPreset::default()
            },
            text: Some("TRON".to_owned()),
        }))
        .await
        .unwrap();
        assert_eq!(tron_preview.headers()[header::CONTENT_TYPE], "image/gif");
        let tron_body = axum::body::to_bytes(tron_preview.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(tron_body.starts_with(b"GIF"));

        let path_preview = preview_text_animation_preset(Json(TextAnimationPreviewRequest {
            config: TextAnimationPreset {
                kind: Some(TextAnimationKind::Path),
                speed: Some(2.0),
                path: Some(vec![
                    animation_builder_core::config::TextAnimationPathPoint { x: 0.1, y: 0.2 },
                    animation_builder_core::config::TextAnimationPathPoint { x: 0.5, y: 0.8 },
                    animation_builder_core::config::TextAnimationPathPoint { x: 0.9, y: 0.2 },
                ]),
                ..TextAnimationPreset::default()
            },
            text: Some("PATH".to_owned()),
        }))
        .await
        .unwrap();
        assert_eq!(path_preview.headers()[header::CONTENT_TYPE], "image/gif");
        let path_body = axum::body::to_bytes(path_preview.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(path_body.starts_with(b"GIF"));

        let Json(updated) = update_text_animation(
            State(state.clone()),
            AxumPath(created.id.clone()),
            Json(UpdateTextAnimation {
                name: Some("Renamed animation".to_owned()),
                config: TextAnimationPreset {
                    kind: Some(TextAnimationKind::Pulse),
                    speed: Some(2.0),
                    ..TextAnimationPreset::default()
                },
            }),
        )
        .await
        .unwrap();
        assert_eq!(updated.name, "Renamed animation");
        assert_eq!(updated.config.kind, Some(TextAnimationKind::Pulse));
        assert_eq!(updated.config.speed, Some(2.0));
        assert_eq!(updated.config.color, None);
        let updated_json = serde_json::to_value(&updated).unwrap();
        assert!(updated_json["config"].get("text").is_none());
        assert!(updated_json["config"].get("font").is_none());

        let invalid = CreateTextAnimation {
            name: None,
            config: TextAnimationPreset {
                speed: Some(0.0),
                ..TextAnimationPreset::default()
            },
        };
        let error = create_text_animation(State(state.clone()), Json(invalid))
            .await
            .err()
            .expect("invalid preset should be rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        let invalid_style = CreateTextAnimation {
            name: None,
            config: TextAnimationPreset {
                style: animation_builder_core::config::TextStyleConfig {
                    shadow_blur: Some(-1.0),
                    ..Default::default()
                },
                ..TextAnimationPreset::default()
            },
        };
        let error = create_text_animation(State(state.clone()), Json(invalid_style))
            .await
            .err()
            .expect("invalid text style should be rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);

        let status = delete_text_animation(State(state.clone()), AxumPath(created.id.clone()))
            .await
            .unwrap();
        assert_eq!(status, StatusCode::NO_CONTENT);
        let missing = get_text_animation(State(state.clone()), AxumPath(created.id))
            .await
            .err()
            .expect("deleted animation should not be found");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
        let Json(empty) = list_text_animations(State(state)).await.unwrap();
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn text_animation_gallery_saves_and_validates_drawn_paths() {
        let (_directory, state) = test_state();
        let payload: CreateTextAnimation = serde_json::from_value(serde_json::json!({
            "name": "Curved path",
            "config": {
                "type": "path",
                "speed": 1.0,
                "path": [
                    { "x": 0.1, "y": 0.2 },
                    { "x": 0.5, "y": 0.8 },
                    { "x": 0.9, "y": 0.3 }
                ]
            }
        }))
        .unwrap();
        let Json(created) = create_text_animation(State(state.clone()), Json(payload))
            .await
            .unwrap();
        assert_eq!(created.config.kind, Some(TextAnimationKind::Path));
        let path = created.config.path.expect("path should round-trip");
        assert_eq!(path.len(), 3);
        assert_eq!(path[1].x, 0.5);
        assert_eq!(path[1].y, 0.8);

        let preview = preview_saved_text_animation(
            State(state.clone()),
            AxumPath(created.id.clone()),
            Query(TextAnimationPreviewQuery {
                text: Some("PATH".to_owned()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(preview.headers()[header::CONTENT_TYPE], "image/gif");
        let body = axum::body::to_bytes(preview.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(body.starts_with(b"GIF"));

        let too_few_points = CreateTextAnimation {
            name: None,
            config: TextAnimationPreset {
                kind: Some(TextAnimationKind::Path),
                path: Some(vec![
                    animation_builder_core::config::TextAnimationPathPoint { x: 0.1, y: 0.2 },
                ]),
                ..TextAnimationPreset::default()
            },
        };
        let error = create_text_animation(State(state.clone()), Json(too_few_points))
            .await
            .err()
            .expect("one-point path should be rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);

        let out_of_bounds = TextAnimationPreset {
            kind: Some(TextAnimationKind::Path),
            path: Some(vec![
                animation_builder_core::config::TextAnimationPathPoint { x: 0.1, y: 0.2 },
                animation_builder_core::config::TextAnimationPathPoint { x: 1.2, y: 0.8 },
            ]),
            ..TextAnimationPreset::default()
        };
        let error = create_text_animation(
            State(state),
            Json(CreateTextAnimation {
                name: None,
                config: out_of_bounds,
            }),
        )
        .await
        .err()
        .expect("out-of-range path should be rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn text_animation_preview_endpoints_render_gifs_for_sessions_and_templates() {
        let (_directory, state) = test_state();
        let Json(session) = create_session(
            State(state.clone()),
            Json(CreateSession {
                name: None,
                template_id: None,
            }),
        )
        .await
        .unwrap();
        let no_image = preview_text_animation_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(WatermarkPreviewRequest {
                config: session.config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(no_image.status, StatusCode::BAD_REQUEST);

        let Json(session) = upload_image(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Query(UploadQuery {
                name: "a.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();
        let mut config = session.config.clone();
        config.text_animation = Some(text_animation_config());
        let response = preview_text_animation_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(WatermarkPreviewRequest {
                config: config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(body.starts_with(b"GIF"));

        let mut empty = config.clone();
        empty.text_animation.as_mut().unwrap().text = "   ".to_owned();
        assert!(
            preview_text_animation_session(
                State(state.clone()),
                AxumPath(session.id.clone()),
                Json(WatermarkPreviewRequest {
                    config: empty,
                    image_index: 0,
                }),
            )
            .await
            .unwrap()
            .headers()[header::CONTENT_TYPE]
                == "image/gif"
        );

        let Json(template) = create_template(
            State(state.clone()),
            Json(CreateTemplate {
                name: Some("Animated".to_owned()),
            }),
        )
        .await
        .unwrap();
        let missing = preview_text_animation_template(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Json(WatermarkPreviewRequest {
                config: template.config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(missing.status, StatusCode::BAD_REQUEST);

        let Json(template) = upload_template_image(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Query(UploadQuery {
                name: "template.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();
        let mut template_config = template.config;
        template_config.text_animation = Some(text_animation_config());
        let response = preview_text_animation_template(
            State(state.clone()),
            AxumPath(template.id),
            Json(WatermarkPreviewRequest {
                config: template_config,
                image_index: 0,
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
    }

    #[tokio::test]
    async fn watermark_preview_endpoints_render_static_png_for_sessions_and_templates() {
        let (_directory, state) = test_state();
        let Json(session) = create_session(
            State(state.clone()),
            Json(CreateSession {
                name: None,
                template_id: None,
            }),
        )
        .await
        .unwrap();
        let no_image = preview_watermark_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(WatermarkPreviewRequest {
                config: session.config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(no_image.status, StatusCode::BAD_REQUEST);

        let Json(session) = upload_image(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Query(UploadQuery {
                name: "a.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();
        let mut config = session.config.clone();
        config.watermark = Some(watermark_config(None, None));
        let response = preview_watermark_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(WatermarkPreviewRequest {
                config: config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()["x-preview-width"], "80");
        assert_eq!(response.headers()["x-preview-height"], "60");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let frame = image::load_from_memory(&body).unwrap().to_rgba8();
        assert_eq!(frame.dimensions(), (80, 60));
        // The static preview ignores entry animations, so the image is visible
        // at full strength behind the red watermark.
        assert_eq!(*frame.get_pixel(70, 50), image::Rgba([9, 8, 7, 255]));
        let red_pixels = |frame: &RgbaImage| {
            frame
                .enumerate_pixels()
                .filter(|(_, _, pixel)| pixel.0[0] > 120 && pixel.0[1] < 80)
                .map(|(x, y, _)| (x, y))
                .collect::<Vec<_>>()
        };
        assert!(!red_pixels(&frame).is_empty());

        let mut moved = config.clone();
        moved.watermark = Some(watermark_config(Some(40.0), Some(30.0)));
        let response = preview_watermark_session(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Json(WatermarkPreviewRequest {
                config: moved,
                image_index: 0,
            }),
        )
        .await
        .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let moved_frame = image::load_from_memory(&body).unwrap().to_rgba8();
        let moved_red = red_pixels(&moved_frame);
        assert!(!moved_red.is_empty());
        assert!(moved_red.iter().all(|&(x, y)| x >= 40 && y >= 30));

        let Json(template) = create_template(
            State(state.clone()),
            Json(CreateTemplate {
                name: Some("Watermark preview".to_owned()),
            }),
        )
        .await
        .unwrap();
        let missing_image = preview_watermark_template(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Json(WatermarkPreviewRequest {
                config: template.config.clone(),
                image_index: 0,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(missing_image.status, StatusCode::BAD_REQUEST);

        let Json(template) = upload_template_image(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Query(UploadQuery {
                name: "template.png".to_owned(),
            }),
            Bytes::from(png(80, 60)),
        )
        .await
        .unwrap();
        let mut template_config = template.config.clone();
        template_config.watermark = Some(watermark_config(None, None));
        template_config.images.clear();
        let response = preview_watermark_template(
            State(state.clone()),
            AxumPath(template.id),
            Json(WatermarkPreviewRequest {
                config: template_config,
                image_index: 0,
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(response.headers()["x-preview-width"], "80");
        assert_eq!(response.headers()["x-preview-height"], "60");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let template_frame = image::load_from_memory(&body).unwrap().to_rgba8();
        assert!(!red_pixels(&template_frame).is_empty());
    }

    #[test]
    fn preview_frames_are_bounded_and_include_both_endpoints() {
        assert_eq!(preview_sample_times(0.5, 0.0), vec![0.5]);
        let times = preview_sample_times(0.5, 1.0);
        assert_eq!(times.first().copied(), Some(0.5));
        assert!((times.last().copied().unwrap() - 1.5).abs() < 1e-9);
        assert!(times.len() <= PREVIEW_MAX_INTERVALS + 1);
        assert_eq!(preview_delay_ms(1.0, 25), 42);

        let frame = RgbaImage::from_pixel(1600, 900, image::Rgba([1, 2, 3, 255]));
        let shrunk = shrink_preview_frame(frame, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT);
        assert_eq!(shrunk.dimensions(), (400, 225));
    }

    #[test]
    fn text_animation_preview_timing_completes_a_full_cycle_at_configured_speed() {
        for speed in [0.05, 0.5, 1.0, 2.5, 10.0] {
            let (times, delays) = text_animation_preview_timing(speed);
            assert_eq!(times.len(), delays.len());
            assert!(!times.is_empty() && times.len() <= PREVIEW_MAX_INTERVALS);
            assert!(delays
                .iter()
                .all(|delay| *delay >= PREVIEW_GIF_MIN_DELAY_MS));
            assert!(delays
                .iter()
                .all(|delay| delay % PREVIEW_GIF_DELAY_STEP_MS == 0));
            let total_ms: f64 = delays.iter().map(|delay| f64::from(*delay)).sum();
            let period_ms = 1000.0 / speed;
            assert!(
                (total_ms - period_ms).abs() <= f64::from(PREVIEW_GIF_DELAY_STEP_MS) / 2.0 + 1e-9,
                "speed {speed}: {total_ms}ms vs {period_ms}ms"
            );
            // Samples cover one full cycle without duplicating the endpoint.
            assert_eq!(times[0], 0.0);
            let period = total_ms / 1000.0;
            assert!(times
                .iter()
                .all(|time| *time < period - 1e-9 || times.len() == 1));
            // Consecutive frames advance by exactly their display delay.
            for index in 1..times.len() {
                let delta = times[index] - times[index - 1];
                assert!((delta - f64::from(delays[index - 1]) / 1000.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn typewriter_preview_duration_uses_character_rate_and_holds_completed_text() {
        assert_eq!(typewriter_preview_duration(10, 5.0), 2.5);
        assert_eq!(typewriter_preview_duration(0, 5.0), 0.5);
        assert_eq!(typewriter_preview_duration(10, 0.0), 0.5);
    }

    #[test]
    fn path_preview_duration_traverses_the_path_and_holds_the_settled_text() {
        let text = ResolvedTextAnimation {
            text: "PATH".to_owned(),
            font: std::sync::Arc::new(animation_builder_core::watermark::default_font().to_vec()),
            font_name: "embedded DejaVu Sans".to_owned(),
            size: 48.0,
            letter_spacing: 0.0,
            color: image::Rgba([255, 255, 255, 255]),
            color_to: image::Rgba([255, 0, 0, 255]),
            opacity: 1.0,
            position: animation_builder_core::config::WatermarkPosition::Center,
            margin: 24.0,
            x: None,
            y: None,
            kind: TextAnimationKind::Path,
            secondary_effect: TextAnimationSecondary::None,
            speed: 2.0,
            strength: 1.0,
            path: Vec::new(),
            style: Default::default(),
        };
        assert_eq!(one_shot_text_animation_duration(&text), Some(1.0));
        let mut slow = text.clone();
        slow.speed = 0.0;
        assert_eq!(one_shot_text_animation_duration(&slow), Some(0.5));
        let mut periodic = text;
        periodic.kind = TextAnimationKind::Wave;
        assert_eq!(one_shot_text_animation_duration(&periodic), None);
    }

    #[test]
    fn encoded_preview_gif_preserves_per_frame_delays() {
        use image::codecs::gif::GifDecoder;
        use image::AnimationDecoder;
        use std::io::Cursor;

        let colors = [
            image::Rgba([255, 0, 0, 255]),
            image::Rgba([0, 255, 0, 255]),
            image::Rgba([0, 0, 255, 255]),
        ];
        let frames: Vec<RgbaImage> = colors
            .iter()
            .map(|&color| RgbaImage::from_pixel(4, 4, color))
            .collect();
        let delays = [50, 40, 40];
        let bytes = encode_preview_gif_with_delays(&frames, &delays).unwrap();
        let decoder = GifDecoder::new(Cursor::new(bytes)).unwrap();
        let decoded: Vec<u32> = decoder
            .into_frames()
            .map(|frame| {
                let (numer, denom) = frame.unwrap().delay().numer_denom_ms();
                numer / denom
            })
            .collect();
        assert_eq!(decoded, delays);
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
        assert_eq!(config.images[0].path, PathBuf::from("images/photo.png"));
        assert_eq!(config.images[0].fit, Some(Fit::Contain));

        config.images.push(new_image_config(
            PathBuf::from("images/missing.png"),
            state.engine.app_config(),
        ));
        assert!(sanitize_config(&mut config, &directory).is_err());
    }

    #[test]
    fn effect_configs_are_optional() {
        let effects = EffectsConfig::default();
        assert!(effects.blur.is_none());
    }

    #[tokio::test]
    async fn template_transitions_share_one_image_and_sessions_replace_it() {
        let (_directory, state) = test_state();

        let Json(template) = create_template(
            State(state.clone()),
            Json(CreateTemplate {
                name: Some("Hero".to_owned()),
            }),
        )
        .await
        .unwrap();
        let mut config = template.config.clone();
        config.images.push(config.images[0].clone());
        config.images[0].entry = Some(AnimationConfig {
            kind: Some(animation_builder_core::config::AnimationKind::Slide),
            ..AnimationConfig::default()
        });
        config.images[1].exit = Some(AnimationConfig {
            kind: Some(animation_builder_core::config::AnimationKind::Fade),
            ..AnimationConfig::default()
        });
        let Json(template) = update_template(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Json(UpdateTemplate { name: None, config }),
        )
        .await
        .unwrap();
        assert_eq!(template.config.images.len(), 2);
        assert!(template
            .config
            .images
            .iter()
            .all(|image| image.path.as_os_str().is_empty()));

        let Json(template) = upload_template_image(
            State(state.clone()),
            AxumPath(template.id.clone()),
            Query(UploadQuery {
                name: "first.png".to_owned(),
            }),
            Bytes::from(png(32, 24)),
        )
        .await
        .unwrap();
        assert!(template.image_url.is_some());
        assert_eq!(template.image_width, Some(32));
        assert_eq!(template.image_height, Some(24));
        assert_eq!(template.config.output.width, Some(32));
        assert_eq!(template.config.output.height, Some(24));
        assert_eq!(template.config.images.len(), 2);
        let first_path = template.config.images[0].path.clone();
        assert_eq!(
            first_path,
            PathBuf::from("images").join(first_path.file_name().unwrap())
        );
        assert!(template
            .config
            .images
            .iter()
            .all(|image| image.path == first_path));

        let Json(session) = create_session(
            State(state.clone()),
            Json(CreateSession {
                name: None,
                template_id: Some(template.id.clone()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(session.name, "Hero");
        assert_eq!(session.image_width, Some(32));
        assert_eq!(session.image_height, Some(24));
        assert!(session.template_pending_image);
        assert_eq!(session.config.images.len(), 2);
        assert!(session
            .config
            .images
            .iter()
            .all(|image| image.path == first_path));
        let session_directory = state.session_dir(&session.id).unwrap();
        let old_file = session_directory
            .join("images")
            .join(first_path.file_name().unwrap());
        assert!(old_file.is_file());

        let Json(session) = upload_image(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Query(UploadQuery {
                name: "replacement.png".to_owned(),
            }),
            Bytes::from(png(40, 30)),
        )
        .await
        .unwrap();
        assert!(!session.template_pending_image);
        assert_eq!(session.image_width, Some(40));
        assert_eq!(session.image_height, Some(30));
        assert_eq!(session.config.images.len(), 2);
        let replacement_path = session.config.images[0].path.clone();
        assert!(session
            .config
            .images
            .iter()
            .all(|image| image.path == replacement_path));
        assert_ne!(replacement_path, first_path);
        assert!(!old_file.exists());
        let replacement_file = session_directory
            .join("images")
            .join(replacement_path.file_name().unwrap());
        assert!(replacement_file.is_file());
        assert_eq!(session.config.output.width, Some(32));
        assert_eq!(session.config.output.height, Some(24));

        let Json(session) = delete_image(State(state.clone()), AxumPath((session.id.clone(), 0)))
            .await
            .unwrap();
        assert_eq!(session.config.images.len(), 1);
        assert!(replacement_file.is_file());
        let _ = delete_image(State(state.clone()), AxumPath((session.id.clone(), 0)))
            .await
            .unwrap();
        assert!(!replacement_file.is_file());
    }

    #[tokio::test]
    async fn render_endpoint_streams_progress_and_completion() {
        let (_directory, state) = test_state();
        let Json(session) = create_session(
            State(state.clone()),
            Json(CreateSession {
                name: None,
                template_id: None,
            }),
        )
        .await
        .unwrap();
        let Json(session) = upload_image(
            State(state.clone()),
            AxumPath(session.id.clone()),
            Query(UploadQuery {
                name: "a.png".to_owned(),
            }),
            Bytes::from(png(32, 24)),
        )
        .await
        .unwrap();

        let response = render_session(State(state.clone()), AxumPath(session.id.clone()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/x-ndjson; charset=utf-8"
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let events: Vec<serde_json::Value> = std::str::from_utf8(&body)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(events.iter().any(|event| event["type"] == "progress"));
        let complete = events
            .iter()
            .find(|event| event["type"] == "complete")
            .expect("render stream should finish with a complete event");
        assert!(complete["video_url"]
            .as_str()
            .unwrap()
            .contains("/video?v="));
        assert!(complete["video_download_url"]
            .as_str()
            .unwrap()
            .contains("/video/download?v="));
        assert!(complete["frames"].as_u64().unwrap() > 0);
        assert_eq!(events.last().unwrap()["type"], "complete");

        let Json(detail) = get_session(State(state.clone()), AxumPath(session.id))
            .await
            .unwrap();
        assert!(detail.video_url.is_some());
        assert!(detail.video_download_url.is_some());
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

    #[tokio::test]
    async fn video_download_streams_large_files_without_buffering() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("animation.mp4");
        let file = std::fs::File::create(&path).unwrap();
        let size = 1024 * 1024 * 1024u64;
        file.set_len(size).unwrap();

        let headers = HeaderMap::new();
        let started = std::time::Instant::now();
        let response = video_response(path, &headers, Some("animation.mp4"))
            .await
            .unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_LENGTH).unwrap(),
            size.to_string().as_str()
        );
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"animation.mp4\""
        );
        assert_eq!(
            response.headers().get(header::ACCEPT_RANGES).unwrap(),
            "bytes"
        );
    }

    #[tokio::test]
    async fn video_download_supports_byte_ranges() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("animation.mp4");
        std::fs::write(&path, b"0123456789").unwrap();

        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, "bytes=2-5".parse().unwrap());
        let response = video_response(path, &headers, Some("animation.mp4"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 2-5/10"
        );
        assert_eq!(response.headers().get(header::CONTENT_LENGTH).unwrap(), "4");
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"animation.mp4\""
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(body.as_ref(), b"2345");
    }

    #[test]
    fn web_ui_uses_sliders_for_numeric_controls() {
        assert!(!INDEX_HTML.contains("type=\"number\""));
        assert!(!INDEX_HTML.contains("type: 'number'"));
        assert!(INDEX_HTML.contains("type: 'range'"));
        assert!(INDEX_HTML.contains("function createSliderControl"));
    }

    #[test]
    fn web_ui_previews_watermark_and_repositions_on_click() {
        assert!(INDEX_HTML.contains("id=\"watermark-preview\""));
        assert!(INDEX_HTML.contains("id=\"watermark-preview-stage\""));
        assert!(INDEX_HTML.contains("id=\"watermark-preview-image\""));
        assert!(INDEX_HTML.contains("id=\"watermark-preview-hint\""));
        assert!(INDEX_HTML.contains("/watermark-preview"));
        assert!(INDEX_HTML.contains("function refreshWatermarkPreview"));
        assert!(INDEX_HTML.contains("function watermarkPositionFromClick"));
        assert!(INDEX_HTML.contains("x-preview-width"));
        assert!(INDEX_HTML.contains("x-preview-height"));
        assert!(INDEX_HTML.contains("addEventListener('click', applyWatermarkPreviewClick)"));
        assert!(INDEX_HTML.contains("watermarkPositionControls.x?.setValue(position.xPercent)"));
        assert!(INDEX_HTML.contains("watermarkPositionControls.y?.setValue(position.yPercent)"));
        assert!(INDEX_HTML.contains("scheduleWatermarkPreviewRefresh(0)"));
        assert!(INDEX_HTML.contains("Click the image to place the watermark at that X/Y position."));
    }

    #[test]
    fn web_ui_configures_text_animations_with_animated_preview() {
        assert!(INDEX_HTML.contains("id=\"settings-tab-text-animation\""));
        assert!(INDEX_HTML.contains("id=\"settings-panel-text-animation\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-preview\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-preview-image\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-text\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-type\""));
        assert!(INDEX_HTML.contains("/text-animation-preview"));
        assert!(INDEX_HTML.contains("function refreshTextAnimationPreview"));
        assert!(INDEX_HTML.contains("function renderTextAnimation"));
        assert!(INDEX_HTML.contains("function ensureTextAnimation"));
        assert!(INDEX_HTML.contains("TEXT_ANIMATION_KINDS"));
        assert!(INDEX_HTML
            .contains("'pulse', 'wave', 'bounce', 'shake', 'glow', 'rainbow', 'tron-light-cycle', 'typewriter', 'path'"));
        assert!(INDEX_HTML.contains("id=\"text-animation-path-overlay\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-path-tools\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-path-reset\""));
        assert!(INDEX_HTML.contains("function bindTextPathCanvas"));
        assert!(INDEX_HTML.contains("function drawTextPathCanvas"));
        assert!(INDEX_HTML.contains("function defaultTextAnimationPath"));
        assert!(INDEX_HTML.contains("function ensureTextAnimationPath"));
        assert!(INDEX_HTML.contains("function syncTextAnimationPathTools"));
        assert!(INDEX_HTML.contains("function textPathPad"));
        assert!(APP_CSS.contains(".text-path-overlay"));
        assert!(APP_CSS.contains(".text-path-pad"));
        assert!(INDEX_HTML.contains("function textAnimationSpeedLabel(kind)"));
        assert!(INDEX_HTML.contains("'Speed (characters/s)'"));
        assert!(INDEX_HTML.contains("function textAnimationSpeedDefault(kind)"));
        assert!(INDEX_HTML.contains("scheduleTextAnimationPreviewRefresh(0)"));
        assert!(INDEX_HTML.contains("X position (%)"));
        assert!(INDEX_HTML.contains("Y position (%)"));
        assert!(INDEX_HTML.contains("valueSuffix: '%'"));
        assert!(INDEX_HTML.contains("function percentPositionControl"));
        assert!(INDEX_HTML.contains("id=\"text-animation-color-to\""));
        assert!(INDEX_HTML.contains("id=\"text-animation-secondary\""));
        assert!(INDEX_HTML.contains("TEXT_ANIMATION_SECONDARY_EFFECTS"));
        assert!(INDEX_HTML.contains("Primary effect"));
        assert!(INDEX_HTML.contains("Secondary effect"));
        assert!(INDEX_HTML.contains("id=\"text-animation-style-fields\""));
        assert!(INDEX_HTML.contains("id=\"watermark-style-fields\""));
        assert!(INDEX_HTML.contains("function textStyleFields"));
        assert!(INDEX_HTML.contains("TEXT_STYLE_FIELDS"));
        assert!(INDEX_HTML.contains("shadow_color"));
        assert!(INDEX_HTML.contains("outline_width"));
        assert!(INDEX_HTML.contains("glow_radius"));
        assert!(INDEX_HTML.contains("gradient_color"));
        assert!(INDEX_HTML.contains("gradient_direction"));
        assert!(INDEX_HTML.contains("GRADIENT_DIRECTIONS"));
    }

    #[test]
    fn web_ui_has_text_animation_gallery_that_stores_styles_not_text() {
        assert!(INDEX_HTML.contains("id=\"text-animation-gallery-card\""));
        assert!(INDEX_HTML.contains("id=\"new-text-animation\""));
        assert!(INDEX_HTML.contains("id=\"text-animations\""));
        assert!(INDEX_HTML.contains("id=\"gallery-editor\""));
        assert!(INDEX_HTML.contains("id=\"gallery-preview-text\""));
        assert!(INDEX_HTML.contains("id=\"gallery-path-overlay\""));
        assert!(INDEX_HTML.contains("id=\"gallery-path-tools\""));
        assert!(INDEX_HTML.contains("id=\"gallery-path-reset\""));
        assert!(INDEX_HTML.contains("id=\"gallery-style-fields\""));
        assert!(INDEX_HTML.contains("Preview text (not saved)"));
        assert!(INDEX_HTML.contains("Only the animation and styling are stored — never the text"));
        assert!(INDEX_HTML.contains("id=\"text-animation-preset\""));
        assert!(INDEX_HTML.contains("id=\"apply-text-animation-preset\""));
        assert!(INDEX_HTML.contains("/api/text-animations"));
        assert!(INDEX_HTML.contains("function loadTextAnimations"));
        assert!(INDEX_HTML.contains("function saveTextAnimationGalleryEntry"));
        assert!(INDEX_HTML.contains("function refreshTextAnimationGalleryPreview"));
        assert!(INDEX_HTML.contains("function applySelectedTextAnimationPreset"));
        assert!(INDEX_HTML.contains("TEXT_ANIMATION_PRESET_FIELDS"));
        assert!(INDEX_HTML
            .contains("'color', 'color_to', 'opacity', 'position', 'margin', 'x', 'y', 'path'"));
        assert!(INDEX_HTML.contains("for (const key of TEXT_ANIMATION_PRESET_FIELDS)"));
        assert!(INDEX_HTML.contains("animation.text = text;"));
        assert!(INDEX_HTML.contains("bindNullable(animation, 'font', font);"));
        assert!(APP_CSS.contains(".text-animation-gallery-grid"));
    }

    #[test]
    fn web_ui_places_and_edits_overlapping_text_timeline_clips() {
        assert!(INDEX_HTML.contains("const textClips = config.text_animations || [];"));
        assert!(INDEX_HTML.contains("attachTimelineLane(textLane, 'text', context)"));
        assert!(INDEX_HTML.contains("function textClipTimelineInspector(textIndex)"));
        assert!(INDEX_HTML.contains("function textClipTransitionEditor(clip, key, textIndex)"));
        assert!(INDEX_HTML.contains("const clipPathPad = clip.type === 'path'"));
        assert!(INDEX_HTML.contains("field('Effect', typeInput)"));
        assert!(INDEX_HTML.contains("selectControl(ANIMATION_TYPES, animation.type"));
        assert!(INDEX_HTML.contains("label: 'Text effects'"));
        assert!(INDEX_HTML.contains("textStyleFields("));
        assert!(INDEX_HTML.contains("Text clips are independent and may overlap."));
        assert!(APP_CSS.contains(".timeline-block.text {"));
    }

    #[test]
    fn sanitize_text_animation_clips_resolves_uploaded_fonts_inside_session() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("fonts")).unwrap();
        std::fs::write(directory.path().join("fonts/custom.ttf"), b"font").unwrap();
        let mut config: UserConfig = toml::from_str(
            r#"
                [[text_animations]]
                text = "title"
                start = 0.0
                duration = 1.0
                font = "../../outside/custom.ttf"
            "#,
        )
        .unwrap();

        sanitize_text_animation(&mut config, directory.path()).unwrap();
        assert_eq!(
            config.text_animations[0].animation.font,
            Some(PathBuf::from("fonts/custom.ttf"))
        );
    }

    #[test]
    fn web_ui_uses_tabbed_global_settings_and_animation_inspectors() {
        assert!(INDEX_HTML.contains("class=\"global-settings "));
        assert!(INDEX_HTML.contains("class=\"global-settings-tabs tabs tabs-box"));
        assert!(INDEX_HTML.contains("class=\"global-settings-panels\""));
        assert!(INDEX_HTML.contains("class=\"card global-settings-panel"));
        assert!(INDEX_HTML.contains("grid-cols-2"));
        assert!(!INDEX_HTML.contains("height: 460px;"));
        assert!(!INDEX_HTML.contains("<style>"));
        assert!(APP_CSS.contains(".timeline-ruler { min-height: 30px; }"));
        assert!(APP_CSS.contains(".timeline-lane-images { min-height: 74px; }"));
        assert!(!APP_CSS.contains(".timeline-ruler { height: 30px"));
        assert!(!APP_CSS.contains(".timeline-lane-images { height: 74px"));
        assert!(INDEX_HTML.contains("class=\"watermark-panel grid"));
        assert!(INDEX_HTML.contains("class=\"global-settings-subpanel"));
        assert!(INDEX_HTML.contains("function setEditorTab"));
        assert!(INDEX_HTML.contains("activeEditorTab = 'timeline'"));
        assert!(INDEX_HTML.contains("function setGlobalSettingsTab"));
        assert!(INDEX_HTML.contains("activeGlobalSettingsTab = 'session'"));
        assert!(INDEX_HTML.contains(
            "class=\"global-settings-tab tab tab-active\" role=\"tab\" id=\"settings-tab-timeline\" data-settings-tab=\"timeline\" aria-controls=\"settings-panel-timeline\" aria-selected=\"true\" tabindex=\"0\">Timeline</button>"
        ));
        assert!(INDEX_HTML.contains(
            "class=\"global-settings-tab tab\" role=\"tab\" id=\"settings-tab-global\" data-settings-tab=\"global\" aria-controls=\"settings-panel-global\""
        ));
        assert!(INDEX_HTML.contains(
            "class=\"card global-settings-panel editor-timeline-card card-border mb-0 border-base-300 bg-base-200\" role=\"tabpanel\" id=\"settings-panel-timeline\" aria-labelledby=\"settings-tab-timeline\">"
        ));
        assert!(INDEX_HTML.contains(
            "class=\"card global-settings-panel card-border mb-0 border-base-300 bg-base-200\" role=\"tabpanel\" id=\"settings-panel-global\" aria-labelledby=\"settings-tab-global\" hidden>"
        ));
        assert!(INDEX_HTML.contains(
            "class=\"global-settings-subtabs tabs tabs-box flex-col gap-1 border border-base-300 bg-base-200 p-1\" role=\"tablist\" aria-label=\"Global settings\" aria-orientation=\"vertical\""
        ));
        assert!(INDEX_HTML.contains("flex-col gap-1"));
        assert!(INDEX_HTML.contains("justify-start text-left"));
        assert!(INDEX_HTML.contains(
            "class=\"global-settings-subtab tab tab-active justify-start text-left\" role=\"tab\" id=\"settings-tab-session\" data-settings-subtab=\"session\" aria-controls=\"settings-panel-session\""
        ));
        assert!(INDEX_HTML.contains(
            "class=\"card global-settings-subpanel card-border mb-0 border-base-300 bg-base-100\" role=\"tabpanel\" id=\"settings-panel-transition\""
        ));
        assert!(INDEX_HTML
            .contains("if (active.dataset.settingsTab === 'timeline') scheduleTimelineResize();"));
        assert!(
            INDEX_HTML.contains("tab.setAttribute('aria-selected', selected ? 'true' : 'false')")
        );
        assert!(INDEX_HTML.contains("tab.classList.toggle('tab-active', selected)"));
        assert!(INDEX_HTML.contains("const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End']"));
        assert!(INDEX_HTML.contains("const keys = ['ArrowUp', 'ArrowDown', 'Home', 'End']"));
        assert!(INDEX_HTML.contains(
            "const active = tabs.find((tab) => tab.dataset.settingsSubtab === name) || tabs[0];"
        ));
        assert!(INDEX_HTML.contains("$('#settings-tab-template').hidden = !editingTemplate"));
        assert!(!INDEX_HTML.contains("class=\"global-settings-grid\""));
        assert!(!INDEX_HTML.contains("minmax(min(100%, 320px), 1fr)"));
        assert!(!INDEX_HTML.contains("class=\"editor-layout\""));
        assert!(INDEX_HTML.contains("editor-images-column"));
        assert!(INDEX_HTML.contains("timeline-inspector-split"));
        assert!(INDEX_HTML.contains("animation-preview-column"));
        assert!(INDEX_HTML.contains("animation-config-column"));
    }
    #[test]
    fn web_ui_keeps_actions_in_header_and_sub_animation_two_column() {
        let header_start = INDEX_HTML.find("<header").expect("header");
        let header_end = INDEX_HTML[header_start..]
            .find("</header>")
            .expect("header end")
            + header_start;
        let header = &INDEX_HTML[header_start..=header_end];
        for marker in [
            "id=\"editor-actions\" class=\"menubar join flex flex-wrap justify-end",
            "id=\"save\" class=\"btn btn-ghost btn-xs join-item",
            "id=\"render\" class=\"btn btn-primary btn-xs join-item",
            "id=\"download-usrcfg\" class=\"btn btn-ghost btn-xs join-item",
            "id=\"delete-session\" class=\"btn btn-ghost btn-error btn-xs join-item",
        ] {
            assert!(
                header.contains(marker),
                "{marker} should be in the header menubar"
            );
        }
        assert!(header.contains("role=\"menubar\" aria-label=\"Editor actions\" hidden"));
        assert!(header.contains("role=\"menuitem\""));
        for marker in [
            "id=\"render-progress\"",
            "id=\"render-progress-label\"",
            "id=\"render-progress-percent\"",
            "id=\"render-progress-bar\" class=\"progress progress-primary",
        ] {
            assert!(
                header.contains(marker),
                "{marker} should be in the header render progress bar"
            );
        }
        assert!(header.contains(">← Back</button>"));
        assert!(!INDEX_HTML.contains("← Sessions"));
        let second_column = INDEX_HTML
            .find("class=\"editor-images-column")
            .expect("images column");
        let inspector = INDEX_HTML
            .find("id=\"image-inspector\"")
            .expect("image inspector");
        for marker in ["id=\"status\"", "id=\"video-wrap\""] {
            let position = INDEX_HTML.find(marker).expect(marker);
            assert!(
                second_column < position && position < inspector,
                "{marker} should be below the tabs"
            );
        }
        assert!(!INDEX_HTML.contains("<button id=\"delete-session\" class=\"ghost danger small\">Delete this session</button>\n    </section>"));
        assert!(!INDEX_HTML.contains("class=\"actions\">\n        <button id=\"save\">"));
        assert!(!INDEX_HTML.contains("id=\"images-heading\""));
        assert!(INDEX_HTML.contains("$('#editor-actions').hidden = true;"));
        assert!(INDEX_HTML.contains("$('#editor-actions').hidden = false;"));

        let sub_inspector = INDEX_HTML
            .find("function subTimelineInspector")
            .expect("sub animation inspector");
        let sub_section = &INDEX_HTML[sub_inspector
            ..INDEX_HTML
                .find("function motionTimelineInspector")
                .expect("motion inspector")];
        assert!(sub_section.contains("initiallyOpen: true"));
        assert!(sub_section.contains("timeline-inspector-content sub-animation-inspector"));
        assert!(INDEX_HTML.contains("animation-config-column flex min-w-0 flex-col gap-2.5"));
        assert!(!INDEX_HTML.contains(".sub-animation-inspector .animation-config-column > .grid"));
    }
    #[test]
    fn web_ui_is_compact_and_places_add_images_in_timeline_panel() {
        let header_start = INDEX_HTML.find("<header").expect("header");
        let header_end = INDEX_HTML[header_start..]
            .find("</header>")
            .expect("header end")
            + header_start;
        let header = &INDEX_HTML[header_start..=header_end];
        assert!(header.contains("class=\"header-heading"));
        assert!(header.contains("id=\"back\""));
        assert!(header.contains(">← Back</button>"));
        assert!(!header.contains("← Sessions"));
        assert!(!INDEX_HTML.contains("<button id=\"back\" class=\"ghost\">"));
        assert!(!INDEX_HTML.contains("<style>"));
        assert!(INDEX_HTML.contains("class=\"btn btn-ghost btn-xs\" hidden>← Back</button>"));
        assert!(INDEX_HTML.contains("btn btn-primary btn-sm"));
        assert!(INDEX_HTML.contains("btn btn-outline btn-sm"));
        assert!(INDEX_HTML.contains("drop btn btn-dash btn-outline btn-sm"));
        assert!(!INDEX_HTML.contains("min-height: 44px"));
        assert!(!INDEX_HTML.contains("min-height: 42px"));
        assert!(!INDEX_HTML.contains("padding: 14px"));

        let timeline_panel = INDEX_HTML
            .find("id=\"settings-panel-timeline\"")
            .expect("timeline panel");
        let drop = INDEX_HTML
            .find("id=\"drop\"")
            .expect("add images drop target");
        let file_input = INDEX_HTML
            .find("id=\"file-input\"")
            .expect("image file input");
        let add_transition = INDEX_HTML
            .find("id=\"add-transition\"")
            .expect("add transition button");
        let hint = INDEX_HTML
            .find("id=\"session-template-hint\"")
            .expect("template hint");
        let timeline = INDEX_HTML.find("id=\"timeline\"").expect("timeline mount");
        let global_panel = INDEX_HTML
            .find("id=\"settings-panel-global\"")
            .expect("global panel");
        let images_column = INDEX_HTML
            .find("class=\"editor-images-column")
            .expect("images column");
        assert!(
            timeline_panel < drop
                && drop < file_input
                && file_input < add_transition
                && add_transition < hint
                && hint < timeline
        );
        assert!(timeline < global_panel && global_panel < images_column);
    }
    #[test]
    fn web_ui_uses_a_responsive_accessible_menubar() {
        assert!(INDEX_HTML.contains(
            "class=\"navbar sticky top-0 z-30 min-h-0 flex-wrap gap-2 border-b border-base-300 bg-base-100/95 px-3 py-1.5 backdrop-blur max-[900px]:flex-col max-[900px]:items-stretch\""
        ));
        assert!(INDEX_HTML.contains("max-[900px]:w-full max-[900px]:justify-stretch"));
        assert!(INDEX_HTML.contains("max-[900px]:flex-auto max-[900px]:justify-center"));
        assert!(
            INDEX_HTML.contains("$('#editor-actions').addEventListener('keydown', (event) => {")
        );
        assert!(INDEX_HTML.contains(
            "const items = Array.from($('#editor-actions').querySelectorAll('[role=\"menuitem\"]'))"
        ));
        assert!(INDEX_HTML.contains("const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End'];"));
        assert!(INDEX_HTML.contains("items[next].focus();"));
        assert!(!INDEX_HTML.contains("class=\"header-actions\""));
    }
    #[test]
    fn web_ui_adapts_output_size_sliders_to_source_image() {
        assert!(INDEX_HTML.contains("function sourceImageSize"));
        assert!(INDEX_HTML.contains("function outputDimensionSlider"));
        assert!(INDEX_HTML.contains("image_width"));
        assert!(INDEX_HTML.contains("image_height"));
        assert!(INDEX_HTML.contains("max: Math.max(2, current ?? 0, fromImage ?? 16384)"));
        assert!(INDEX_HTML.contains("value === null && imageDefault !== undefined"));
    }

    #[test]
    fn web_ui_configures_confetti_motion() {
        assert!(INDEX_HTML.contains("'shimmer', 'confetti']"));
        assert!(INDEX_HTML.contains("confetti_count"));
        assert!(INDEX_HTML.contains("confetti_size"));
        assert!(INDEX_HTML.contains("confetti_colors"));
    }

    #[test]
    fn web_ui_puts_timeline_in_tab_and_images_below() {
        let settings = INDEX_HTML
            .find("class=\"global-settings ")
            .expect("global settings section");
        let timeline_tab = INDEX_HTML
            .find("id=\"settings-tab-timeline\"")
            .expect("timeline tab");
        let global_tab = INDEX_HTML
            .find("id=\"settings-tab-global\"")
            .expect("global tab");
        let settings_panels = INDEX_HTML
            .find("class=\"global-settings-panels\"")
            .expect("global settings panels");
        let timeline_panel = INDEX_HTML
            .find("id=\"settings-panel-timeline\"")
            .expect("timeline panel");
        let global_panel = INDEX_HTML
            .find("id=\"settings-panel-global\"")
            .expect("global panel");
        let transition_panel = INDEX_HTML
            .find("id=\"settings-panel-transition\"")
            .expect("transition panel");
        let timeline = INDEX_HTML
            .find("id=\"timeline\"")
            .expect("timeline mount point");
        let images_column = INDEX_HTML
            .find("class=\"editor-images-column")
            .expect("images column");
        let inspector = INDEX_HTML
            .find("id=\"image-inspector\"")
            .expect("image inspector mount point");
        assert!(settings < timeline_tab && timeline_tab < global_tab);
        assert!(global_tab < settings_panels);
        assert!(settings_panels < timeline_panel && timeline_panel < timeline);
        assert!(timeline < global_panel && global_panel < transition_panel);
        assert!(transition_panel < images_column);
        assert!(images_column < inspector);
        assert!(!INDEX_HTML.contains("class=\"card editor-timeline-card\""));
        assert!(!INDEX_HTML.contains("id=\"images\""));
        assert!(INDEX_HTML.contains("timelineContainer.append(palette, scroller)"));
        assert!(INDEX_HTML.contains("inspectorContainer.append(renderTimelineInspector(images))"));
        assert!(INDEX_HTML.contains("$('#back').hidden = true;"));
        assert!(INDEX_HTML.contains("$('#back').hidden = false;"));
    }
    #[test]
    fn web_ui_shows_timeline_properties_in_bottom_popup_with_close_button() {
        let panel = INDEX_HTML
            .find("id=\"inspector-panel\"")
            .expect("inspector panel");
        let inspector = INDEX_HTML
            .find("id=\"image-inspector\"")
            .expect("image inspector mount point");
        let close = INDEX_HTML
            .find("id=\"inspector-panel-close\"")
            .expect("inspector close button");
        assert!(panel < close && close < inspector);
        assert!(INDEX_HTML.contains(
            "id=\"inspector-panel\" class=\"inspector-panel card fixed bottom-2.5 left-0 right-0 z-60"
        ));
        assert!(!INDEX_HTML.contains("inspector-popup"));
        assert!(!INDEX_HTML.contains("inspector-sidebar"));
        assert!(!INDEX_HTML.contains("aria-modal=\"true\""));
        for marker in [
            "aria-label=\"Close properties\"",
            ">✕</button>",
            "width: min(720px, calc(100vw - 20px));",
            "max-height: min(58vh, 480px);",
            "animation: inspector-panel-in .18s ease-out;",
            "@keyframes inspector-panel-in {\n  from { opacity: 0; transform: translateY(18px); }",
            "@media (prefers-reduced-motion: reduce) {\n  .inspector-panel { animation: none; }\n}",
            ".inspector-panel-bar { cursor: grab; touch-action: none; user-select: none; }",
            ".inspector-panel .field-grid,",
            ".inspector-panel .timeline-inspector-split,",
            ".inspector-panel .node-graph-toolbar {",
            ".inspector-panel .node-port-row {",
        ] {
            assert!(
                INDEX_HTML.contains(marker) || APP_CSS.contains(marker),
                "{marker}"
            );
        }
        assert!(!INDEX_HTML.contains(
            ".inspector-panel .timeline-inspector-split { grid-template-columns: minmax(150px, 32%) minmax(0, 1fr);"
        ));
        assert!(!INDEX_HTML.contains("function positionInspectorPopup"));
        assert!(!INDEX_HTML.contains("timelineView.inspectorOpen"));
        assert!(!INDEX_HTML.contains("timelineCommit(selection, { openInspector"));
        assert!(!INDEX_HTML.contains("sidebar-open"));
        assert!(APP_CSS
            .contains("grid-template-columns: repeat(auto-fit, minmax(min(100%, 170px), 1fr));"));
        assert!(APP_CSS.contains("@media (max-width: 640px)"));
        for marker in [
            "function setInspectorPanelVisible",
            "function closeInspectorPanel",
            "const panel = $('#inspector-panel');",
            "if (panel) panel.hidden = !visible;",
            "const selection = normalizeTimelineSelection(images);\n  setInspectorPanelVisible(Boolean(selection));",
            "if (!selection || !images[selection.imageIndex]) {\n    selection = null;",
            "if (selection) inspectorContainer.append(renderTimelineInspector(images));",
            "$('#inspector-panel-close').addEventListener('click', closeInspectorPanel)",
            "$('#timeline').addEventListener('click', (event) => {",
            "if (timelineView.armed) return;",
            "event.key === 'Escape' && timelineView.selection",
        ] {
            assert!(INDEX_HTML.contains(marker), "{marker}");
        }
    }
    #[test]
    fn web_ui_property_editor_can_be_moved_with_pointer_and_keyboard() {
        for marker in [
            "id=\"inspector-panel-bar\"",
            "id=\"inspector-panel-move\"",
            "aria-label=\"Move properties panel\"",
            "function setInspectorPanelPosition",
            "function clampInspectorPanelToViewport",
            "function startInspectorPanelDrag",
            "function moveInspectorPanelDrag",
            "function stopInspectorPanelDrag",
            "function moveInspectorPanelWithKeyboard",
            "window.addEventListener('pointermove', moveInspectorPanelDrag)",
            "window.addEventListener('pointerup', stopInspectorPanelDrag)",
            "window.addEventListener('pointercancel', stopInspectorPanelDrag)",
            "$('#inspector-panel-move').addEventListener('keydown', moveInspectorPanelWithKeyboard)",
            "window.addEventListener('resize', clampInspectorPanelToViewport)",
        ] {
            assert!(INDEX_HTML.contains(marker), "{marker}");
        }
        assert!(INDEX_HTML.contains("['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home']"));
        assert!(INDEX_HTML.contains("window.innerWidth - bounds.width - margin"));
        assert!(INDEX_HTML.contains("window.innerHeight - bounds.height - margin"));
    }
    #[test]
    fn web_ui_property_editor_title_tracks_selected_item_without_duplicate_heading() {
        assert!(!INDEX_HTML.contains(">Timeline node properties</h2>"));
        for marker in [
            "function updateInspectorPanelTitle(inspector)",
            "inspector?.querySelector('[data-inspector-title]')?.dataset.inspectorTitle",
            "title.textContent = inspectorTitle?.trim() || '';",
            "'data-inspector-title': title",
            "updateInspectorPanelTitle(inspector);",
        ] {
            assert!(INDEX_HTML.contains(marker), "{marker}");
        }
        assert!(
            !INDEX_HTML.contains("h('strong', { class: 'text-sm font-semibold', text: title })")
        );
    }
    #[test]
    fn web_ui_preserves_selected_property_group_across_timeline_selections() {
        assert!(INDEX_HTML.contains("function inspectorPropertyGroups"));
        assert!(INDEX_HTML.contains("property-group-tabs tabs tabs-box"));
        assert!(INDEX_HTML.contains("property-group-tab tab text-xs"));
        assert!(INDEX_HTML.contains("entry.tab.classList.toggle('tab-active', selected)"));
        assert!(APP_CSS.contains(".property-group-panel > .sweep-box > h4 { display: none; }"));
        assert!(
            INDEX_HTML.contains("'aria-label': 'Property groups'")
                || INDEX_HTML.contains("aria-label: 'Property groups'")
                || INDEX_HTML.contains("'aria-label': 'Property groups'")
        );
        assert!(INDEX_HTML.contains("if (!visible.length) return h('div');"));
        assert!(INDEX_HTML.contains("if (visible.length === 1) {"));
        assert!(INDEX_HTML.contains("const propertyGroupState = { index: 0 };"));
        assert!(INDEX_HTML.contains("let active = propertyGroupState.index;"));
        assert!(!INDEX_HTML.contains("const key = timelineView.selection"));
        assert!(!INDEX_HTML.contains("propertyGroupState.index = 0;"));
        assert!(
            INDEX_HTML.contains("!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)")
        );
        assert!(INDEX_HTML.contains("if (selected) entry.group.onShow?.();"));
        assert!(INDEX_HTML.contains("label: 'Animation'"));
        assert!(INDEX_HTML.contains("label: 'Node graph'"));
        assert!(INDEX_HTML.contains("onShow: () => nodeGraph.sync()"));
        assert!(INDEX_HTML.contains("if (box.hidden) continue;"));
        assert!(INDEX_HTML.contains("label: 'Image'"));
        assert!(INDEX_HTML.contains("label: 'Effects'"));
        assert!(INDEX_HTML.contains("propertyGroups: true"));
        assert!(INDEX_HTML.contains("label: 'Motion'"));
        assert!(INDEX_HTML.contains(
            "groups.push({ id: 'kind', label: pretty(kind), content: movementFields[kind] });"
        ));
        assert!(!INDEX_HTML.contains("details('Image effects'"));
    }
    #[test]
    fn web_ui_uses_local_tailwindcss_and_daisyui_assets() {
        assert!(INDEX_HTML.contains("<html lang=\"en\" data-theme=\"dark\">"));
        assert!(
            INDEX_HTML.contains("<link rel=\"stylesheet\" href=\"/assets/tailwind-daisyui.css\">")
        );
        assert!(INDEX_HTML.contains("<link rel=\"stylesheet\" href=\"/assets/app.css\">"));
        assert!(!INDEX_HTML.contains("<style>"));
        assert!(!INDEX_HTML.contains("https://"));
        assert!(!INDEX_HTML.contains("http://cdn"));
        assert!(!INDEX_HTML.contains("unpkg.com"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".btn{"));
        assert!(TAILWIND_DAISYUI_CSS.contains("[data-theme=dark]"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".tab-active"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".input"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".select"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".range"));
        assert!(TAILWIND_DAISYUI_CSS.contains(".checkbox"));
        assert!(APP_CSS.contains(".timeline-scroll"));
        assert!(APP_CSS.contains(".node-graph-stage"));
    }

    #[test]
    fn web_ui_scales_timeline_timeframe_to_available_width() {
        assert!(INDEX_HTML.contains("function timelineAvailableWidth"));
        assert!(INDEX_HTML.contains("function timelineScale"));
        assert!(INDEX_HTML.contains("const { timelineWidth, pxPerSecond } = timelineScale(layout.total, timelineAvailableWidth())"));
        assert!(!INDEX_HTML.contains("Math.max(900, layout.total * pxPerSecond)"));
        assert!(INDEX_HTML.contains("window.addEventListener('resize', scheduleTimelineResize)"));
        assert!(INDEX_HTML
            .contains("new ResizeObserver(scheduleTimelineResize).observe($('#timeline'))"));
        assert!(INDEX_HTML.contains("timelineView.lastWidth = timelineContainer.clientWidth"));
        assert!(INDEX_HTML.contains(
            "const tickSteps = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600]"
        ));
    }
}
