use std::path::{Path, PathBuf};

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path as AxumPath, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tower_http::{services::ServeFile, trace::TraceLayer};

use crate::{
    AppState,
    models::{
        AnalyzeRequest, HealthResponse, MetadataRequest, PublishRequest, RenderRequest,
        ResolveRequest, Stage, VideoTask,
    },
    providers,
};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const COVERS_JS: &str = include_str!("../web/covers.js");

pub fn router(state: AppState) -> Router {
    let upload_limit = state.config.upload_max_bytes;
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(stylesheet))
        .route("/assets/app.js", get(script))
        .route(
            "/assets/covers.js",
            get(|| async {
                (
                    [(
                        axum::http::header::CONTENT_TYPE,
                        "text/javascript; charset=utf-8",
                    )],
                    COVERS_JS,
                )
            }),
        )
        .route("/api/health", get(health))
        .route("/api/tasks", get(list_tasks))
        .route("/api/tasks/{id}", get(get_task))
        .route("/api/tasks/{id}/source", get(get_source))
        .route("/api/tasks/{id}/metadata", post(update_metadata))
        .route("/api/tasks/{id}/preview", get(preview_video))
        .route(
            "/api/tasks/{id}/covers",
            post(update_covers).layer(DefaultBodyLimit::max(2 * crate::covers::MAX_BYTES + 16384)),
        )
        .route("/api/tasks/{id}/covers/{ratio}", get(get_cover))
        .route("/api/tasks/{id}/shots/{index}/frame", get(get_shot_frame))
        .route("/api/tasks/{id}/package/{asset}", get(get_package_asset))
        .route("/api/tasks/{id}/analysis/report", get(get_analysis_report))
        .route("/api/tasks/{id}/analyze", post(start_analysis))
        .route("/api/tasks/{id}/render", post(start_render))
        .route("/api/tasks/{id}/publish", post(publish_task))
        .route("/api/resolve", post(resolve_link))
        .route(
            "/api/import",
            post(import_media).layer(DefaultBodyLimit::max(upload_limit)),
        )
        .fallback(not_found)
        .with_state(state)
        .layer(TraceLayer::new_for_http())
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn stylesheet() -> Response {
    (
        [(axum::http::header::CONTENT_TYPE, "text/css; charset=utf-8")],
        APP_CSS,
    )
        .into_response()
}

async fn script() -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/javascript; charset=utf-8",
        )],
        APP_JS,
    )
        .into_response()
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, "Not found")
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        data_dir: state.config.data_dir.display().to_string(),
        upload_max_mib: state.config.upload_max_bytes / (1024 * 1024),
    })
}

async fn get_source(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    request: axum::extract::Request,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    let source = task
        .douyin
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "未找到抖音原视频"))?;
    if uuid::Uuid::parse_str(&id).is_err() || !source.video_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "无效的视频记录"));
    }
    let file = state
        .config
        .data_dir
        .join("media")
        .join(format!("douyin-{}-{id}.mp4", source.video_id));
    ServeFile::new(file)
        .try_call(request)
        .await
        .map(IntoResponse::into_response)
        .map_err(|_| ApiError::internal("读取本机原视频失败"))
}

async fn get_shot_frame(
    State(state): State<AppState>,
    AxumPath((id, index)): AxumPath<(String, usize)>,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    let analysis = task
        .analysis
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Analysis frames are not available"))?;
    let shot = analysis
        .shots
        .iter()
        .find(|shot| shot.index == index)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Shot not found"))?;
    let expected_name = format!("shot-{index:04}.jpg");
    if shot.keyframe_file != expected_name || uuid::Uuid::parse_str(&task.id).is_err() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Shot frame not found"));
    }
    let path = state
        .config
        .data_dir
        .join("analysis")
        .join(&task.id)
        .join(expected_name);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "Shot frame not found"))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "image/jpeg")
        .header(axum::http::header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .map_err(|error| ApiError::internal(format!("Build frame response: {error}")))
}

async fn get_analysis_report(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    if task.analysis.is_none() || uuid::Uuid::parse_str(&task.id).is_err() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Analysis report not found",
        ));
    }
    let path = state
        .config
        .data_dir
        .join("analysis")
        .join(&task.id)
        .join("report.html");
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "Analysis report not found"))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(bytes))
        .map_err(|error| ApiError::internal(format!("Build analysis response: {error}")))
}

async fn get_package_asset(
    State(state): State<AppState>,
    AxumPath((id, asset)): AxumPath<(String, String)>,
    request: axum::extract::Request,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    let manifest = task.publish_manifest.as_ref().ok_or_else(|| {
        ApiError::new(StatusCode::NOT_FOUND, "Publishing package is not available")
    })?;
    let (file_name, content_type) = if asset == "manifest.json" {
        ("manifest.json", "application/json; charset=utf-8")
    } else if asset == "caption.txt" && manifest.caption_file.as_deref() == Some("caption.txt") {
        ("caption.txt", "text/plain; charset=utf-8")
    } else if manifest.covers.iter().any(|c| c.file == asset)
        && matches!(
            asset.as_str(),
            "cover-3x4.jpg" | "cover-4x3.jpg" | "cover-3x4.png" | "cover-4x3.png"
        )
    {
        (
            asset.as_str(),
            if asset.ends_with(".png") {
                "image/png"
            } else {
                "image/jpeg"
            },
        )
    } else if asset == manifest.video_file
        && Path::new(&asset).file_name().and_then(|name| name.to_str()) == Some(asset.as_str())
    {
        let content_type = match Path::new(&asset)
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "mp4" | "m4v" => "video/mp4",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            "mkv" => "video/x-matroska",
            "avi" => "video/x-msvideo",
            _ => "application/octet-stream",
        };
        (manifest.video_file.as_str(), content_type)
    } else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Package asset not found",
        ));
    };
    if uuid::Uuid::parse_str(&task.id).is_err() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Package not found"));
    }
    let mut path = state.config.data_dir.join("packages").join(&task.id);
    if let Some(revision) = manifest.revision {
        path = path.join(revision.to_string());
    }
    let mut response = ServeFile::new(path.join(file_name))
        .try_call(request)
        .await
        .map_err(|_| ApiError::internal("读取发布包失败"))?
        .into_response();
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        content_type.parse().unwrap(),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        "no-store".parse().unwrap(),
    );
    headers.insert(
        axum::http::header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"{file_name}\"")
            .parse()
            .map_err(|_| ApiError::internal("文件名无效"))?,
    );
    Ok(response)
}

async fn list_tasks(State(state): State<AppState>) -> Json<Vec<VideoTask>> {
    Json(state.store.list().await)
}

async fn get_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<VideoTask>, ApiError> {
    state
        .store
        .get(&id)
        .await
        .map(Json)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Task not found"))
}

fn bad(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, message)
}
fn conflict() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "任务已更新，请刷新并核对文案后重试")
}
fn check_revision(
    task: &VideoTask,
    expected: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<(), ApiError> {
    if expected.is_some_and(|time| time != task.updated_at) {
        return Err(conflict());
    }
    Ok(())
}

async fn editable_task(state: &AppState, id: &str) -> Result<VideoTask, ApiError> {
    let task = find_task(state, id).await?;
    if matches!(
        task.stage,
        Stage::Analyzing | Stage::Rendering | Stage::Packaging
    ) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "任务正在处理，请稍后再试",
        ));
    }
    Ok(task)
}

async fn preview_video(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    request: axum::extract::Request,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    let (file, dir) = if let Some(path) = task.rendered_path {
        (path, "renders")
    } else {
        (task.file_path.ok_or_else(|| bad("缺少视频文件"))?, "media")
    };
    let path = Path::new(&file);
    if path.parent() != Some(state.config.data_dir.join(dir).as_path()) {
        return Err(bad("视频不在工作台目录内"));
    }
    let mut response = ServeFile::new(path)
        .try_call(request)
        .await
        .map_err(|_| ApiError::internal("无法读取视频"))?
        .into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        "private, no-cache".parse().unwrap(),
    );
    Ok(response)
}

async fn get_cover(
    State(state): State<AppState>,
    AxumPath((id, ratio)): AxumPath<(String, String)>,
    request: axum::extract::Request,
) -> Result<Response, ApiError> {
    let task = find_task(&state, &id).await?;
    let cover = task
        .covers
        .iter()
        .find(|c| c.ratio == ratio)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "未设置封面"))?;
    let path =
        crate::covers::path(&state.config.data_dir, &id, cover).map_err(|e| bad(e.to_string()))?;
    let mut response = ServeFile::new(path)
        .try_call(request)
        .await
        .map_err(|_| ApiError::internal("无法读取封面"))?
        .into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        "no-store".parse().unwrap(),
    );
    Ok(response)
}

async fn update_covers(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    mut multipart: Multipart,
) -> Result<Json<VideoTask>, ApiError> {
    use crate::covers::{self, MAX_BYTES, SLOTS};
    let mut task = editable_task(&state, &id).await?;
    let mut seen = std::collections::HashSet::new();
    let mut pending = Vec::new();
    let mut remove = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| bad("请检查图片，每张限 10 MiB"))?
    {
        let name = field.name().unwrap_or_default().to_owned();
        if name == "expected_updated_at" {
            let time = field.text().await.map_err(|_| bad("读取版本失败"))?;
            check_revision(&task, Some(time.parse().map_err(|_| bad("无效的版本"))?))?;
            continue;
        }
        let ratio = name.strip_prefix("remove-").unwrap_or(&name);
        if !SLOTS.contains(&ratio) || !seen.insert(ratio.to_owned()) {
            return Err(bad("每种比例只能选择一次"));
        }
        if name.starts_with("remove-") {
            if field.text().await.unwrap_or_default() != "true" {
                return Err(bad("移除参数无效"));
            }
            remove.push(ratio.to_owned());
            continue;
        }
        let bytes = field.bytes().await.map_err(|_| bad("封面读取失败"))?;
        if bytes.len() > MAX_BYTES {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "每张封面最大 10 MiB",
            ));
        }
        let (cover, bytes) = tokio::task::spawn_blocking(move || {
            covers::validate(&name, &bytes).map(|cover| (cover, bytes))
        })
        .await
        .map_err(|_| ApiError::internal("校验图片失败"))?
        .map_err(|e| bad(e.to_string()))?;
        pending.push((cover, bytes));
    }
    if seen.is_empty() {
        return Err(bad("请选择封面"));
    }
    let old = task.covers.clone();
    task.covers.retain(|c| !remove.contains(&c.ratio));
    let mut written = Vec::new();
    let result = async {
        for (cover, bytes) in pending {
            let path = covers::path(&state.config.data_dir, &id, &cover)
                .map_err(|e| bad(e.to_string()))?;
            tokio::fs::create_dir_all(path.parent().unwrap())
                .await
                .map_err(|_| ApiError::internal("创建封面目录失败"))?;
            written.push(path.clone());
            tokio::fs::write(&path, bytes)
                .await
                .map_err(|_| ApiError::internal("保存封面失败"))?;
            task.covers.retain(|c| c.ratio != cover.ratio);
            task.covers.push(cover);
        }
        task.covers.sort_by(|a, b| a.ratio.cmp(&b.ratio));
        if task.covers == old {
            return Ok(task);
        }
        task.invalidate_package();
        save_task(&state, task).await
    }
    .await;
    match result {
        Ok(saved) => {
            for c in &old {
                if !saved.covers.contains(c)
                    && let Ok(path) = covers::path(&state.config.data_dir, &id, c)
                {
                    let _ = tokio::fs::remove_file(path).await;
                }
            }
            Ok(Json(saved))
        }
        Err(err) => {
            for path in written {
                let _ = tokio::fs::remove_file(path).await;
            }
            Err(err)
        }
    }
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut result = Vec::new();
    for tag in tags
        .iter()
        .flat_map(|s| s.split([',', '，', '\n', '#', '＃']))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !result.iter().any(|v| v == tag) {
            result.push(tag.to_owned());
        }
        if result.len() == 30 {
            break;
        }
    }
    result
}

fn apply_metadata(task: &mut VideoTask, input: MetadataRequest) -> Result<(), ApiError> {
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(bad("标题需为 1 至 120 个字符"));
    }
    let description = input.description.trim();
    let tags = normalize_tags(input.tags);
    if task.title != title || task.description != description || task.tags != tags {
        task.invalidate_package();
        task.title = title.to_owned();
        task.description = description.to_owned();
        task.tags = tags;
    }
    Ok(())
}

async fn update_metadata(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<MetadataRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    let mut task = editable_task(&state, &id).await?;
    check_revision(&task, input.expected_updated_at)?;
    apply_metadata(&mut task, input)?;
    save_task(&state, task).await.map(Json)
}

async fn resolve_link(
    State(state): State<AppState>,
    Json(input): Json<ResolveRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    if !input.rights_confirmed {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Confirm that you own this content or have permission to process it",
        ));
    }
    let link = input.link.trim();
    if link.len() > 4_096 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Link is too long"));
    }
    let parsed = providers::douyin::extract_link(link)
        .map_err(|error| ApiError::new(StatusCode::BAD_REQUEST, error.to_string()))?;
    if !providers::douyin::is_douyin(&parsed) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "仅支持抖音公开视频链接，其他素材请从本地导入",
        ));
    }
    let task = providers::douyin::import(&state.config, &parsed)
        .await
        .map_err(|error| ApiError::new(StatusCode::BAD_GATEWAY, error.to_string()))?;
    save_task(&state, task).await.map(Json)
}

async fn import_media(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<VideoTask>, ApiError> {
    let mut rights_confirmed = false;
    let mut title = None;
    let mut description = None;
    let mut tags = None;
    let mut saved_path: Option<PathBuf> = None;
    let mut original_name = "video.mp4".to_owned();
    let mut bytes_written = 0usize;

    while let Some(field) = multipart.next_field().await.map_err(|error| {
        ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid upload: {error}"))
    })? {
        let name = field.name().unwrap_or_default().to_owned();
        match name.as_str() {
            "rights_confirmed" => {
                rights_confirmed = field.text().await.unwrap_or_default() == "true";
            }
            "title" => title = Some(field.text().await.unwrap_or_default()),
            "description" => description = Some(field.text().await.unwrap_or_default()),
            "tags" => tags = Some(field.text().await.unwrap_or_default()),
            "file" => {
                if saved_path.is_some() {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "Upload one video file at a time",
                    ));
                }
                original_name = field.file_name().unwrap_or("video.mp4").to_owned();
                let extension = Path::new(&original_name)
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !matches!(
                    extension.as_str(),
                    "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi"
                ) {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "Supported file types: MP4, MOV, M4V, MKV, WebM, AVI",
                    ));
                }
                let path = state.config.data_dir.join("media").join(format!(
                    "{}.{}",
                    uuid::Uuid::new_v4(),
                    extension
                ));
                let mut file = tokio::fs::File::create(&path)
                    .await
                    .map_err(|error| ApiError::internal(format!("Create media file: {error}")))?;
                let mut field = field;
                while let Some(chunk) = field.chunk().await.map_err(|error| {
                    ApiError::new(StatusCode::BAD_REQUEST, format!("Read upload: {error}"))
                })? {
                    bytes_written = bytes_written.saturating_add(chunk.len());
                    if bytes_written > state.config.upload_max_bytes {
                        let _ = tokio::fs::remove_file(&path).await;
                        return Err(ApiError::new(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "Uploaded video exceeds the configured limit",
                        ));
                    }
                    file.write_all(&chunk).await.map_err(|error| {
                        ApiError::internal(format!("Write media file: {error}"))
                    })?;
                }
                file.flush()
                    .await
                    .map_err(|error| ApiError::internal(format!("Finish media file: {error}")))?;
                saved_path = Some(path);
            }
            _ => {}
        }
    }

    let Some(file_path) = saved_path else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Choose a video file first",
        ));
    };
    if !rights_confirmed {
        let _ = tokio::fs::remove_file(&file_path).await;
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Confirm that you own this content or have permission to process it",
        ));
    }

    let file_title = Path::new(&original_name)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("video");
    let title = title
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| file_title.to_owned());
    let description = description.unwrap_or_default();
    let tags = normalize_tags(vec![tags.unwrap_or_default()]);

    let mut task = VideoTask::new(Stage::Imported, title);
    task.file_path = Some(file_path.display().to_string());
    if !description.trim().is_empty() {
        task.description = description;
    }
    if !tags.is_empty() {
        task.tags = tags;
    }
    task.last_error = None;
    save_task(&state, task).await.map(Json)
}

async fn start_analysis(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<AnalyzeRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    let mut task = editable_task(&state, &id).await?;
    let source = task
        .file_path
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "Import the video file before analysis",
            )
        })?;
    if !source.is_file() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "The imported video file is missing",
        ));
    }
    let (threshold, minimum) =
        crate::analysis::settings(request.scene_threshold, request.min_shot_seconds)
            .map_err(|e| bad(e.to_string()))?;
    task.stage = Stage::Analyzing;
    task.last_error = None;
    task.last_log = None;
    let task = save_task(&state, task).await?;
    let background_state = state.clone();
    let task_id = task.id.clone();
    tokio::spawn(async move {
        let output_dir = background_state
            .config
            .data_dir
            .join("analysis")
            .join(&task_id);
        let result = crate::analysis::analyze(
            &background_state.config.ffmpeg_command,
            &background_state.config.ffprobe_command,
            &source,
            &output_dir,
            threshold,
            minimum,
        )
        .await;
        let Some(mut task) = background_state.store.get(&task_id).await else {
            return;
        };
        match result {
            Ok(log) => {
                task.analysis_dir = Some(output_dir.display().to_string());
                task.analysis = Some(log);
                task.stage = task.resting_stage();
                task.last_error = None;
                task.last_log = None;
            }
            Err(error) => {
                task.stage = Stage::Failed;
                task.last_error = Some(error.to_string());
                task.last_log = None;
            }
        }
        if let Err(error) = background_state.store.save(task).await {
            tracing::error!(%error, "could not save local analysis result");
        }
    });
    Ok(Json(task))
}

async fn start_render(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<RenderRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    let mut task = editable_task(&state, &id).await?;
    let source = task
        .file_path
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "Import the video file before rendering",
            )
        })?;
    if !source.is_file() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "The imported video file is missing",
        ));
    }
    if !matches!(input.aspect.as_str(), "vertical" | "square" | "landscape") {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Aspect must be vertical, square, or landscape",
        ));
    }
    task.stage = Stage::Rendering;
    task.last_error = None;
    task.last_log = None;
    let task = save_task(&state, task).await?;
    let background_state = state.clone();
    let task_id = task.id.clone();
    tokio::spawn(async move {
        let output = background_state
            .config
            .data_dir
            .join("renders")
            .join(format!("{}-{}.mp4", task_id, uuid::Uuid::new_v4()));
        let result = providers::ffmpeg::render(
            &background_state.config.ffmpeg_command,
            &source,
            &output,
            &input.aspect,
        )
        .await;
        let Some(mut task) = background_state.store.get(&task_id).await else {
            return;
        };
        match result {
            Ok(()) => {
                task.invalidate_package();
                task.stage = Stage::Ready;
                task.rendered_path = Some(output.display().to_string());
                task.last_error = None;
                task.last_log = None;
            }
            Err(error) => {
                task.stage = Stage::Failed;
                task.last_error = Some(error.to_string());
                task.last_log = None;
            }
        }
        if let Err(error) = background_state.store.save(task).await {
            tracing::error!(%error, "could not save FFmpeg task result");
        }
    });
    Ok(Json(task))
}

async fn publish_task(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PublishRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    if !input.rights_confirmed {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Confirm that you have rights to publish this video on the selected platforms",
        ));
    }
    if input.platforms.is_empty()
        || input.platforms.iter().any(|platform| {
            !crate::publish::PLATFORMS
                .iter()
                .any(|(code, _)| *code == platform.as_str())
        })
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Choose one or more listed target platforms",
        ));
    }
    let creative_statement = input.creative_statement.as_deref().unwrap_or("none");
    if !matches!(
        creative_statement,
        "none"
            | "ai_generated"
            | "fiction"
            | "marketing"
            | "personal_opinion"
            | "repost"
            | "self_made_no_repost"
    ) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Choose a supported creative statement",
        ));
    }
    let mut task = editable_task(&state, &id).await?;
    check_revision(&task, input.expected_updated_at)?;
    if let Some(meta) = input.metadata {
        apply_metadata(&mut task, meta)?;
    }
    let file = task
        .rendered_path
        .as_deref()
        .or(task.file_path.as_deref())
        .map(PathBuf::from)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "Import or render a video before publishing",
            )
        })?;
    if !file.is_file() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "The video file for publishing is missing",
        ));
    }
    task.stage = Stage::Packaging;
    task.last_error = None;
    let task = save_task(&state, task).await?;
    let result = crate::publish::prepare_bundle(
        &state.config.data_dir,
        &task,
        &file,
        &input.platforms,
        creative_statement,
    )
    .await;
    let mut task = find_task(&state, &task.id).await?;
    match result {
        Ok((package_dir, manifest)) => {
            task.stage = Stage::Packaged;
            task.package_dir = Some(package_dir);
            task.publish_manifest = Some(manifest);
            task.last_error = None;
        }
        Err(error) => {
            task.stage = task.resting_stage();
            task.last_error = Some(error.to_string());
            save_task(&state, task).await?;
            return Err(ApiError::internal(error.to_string()));
        }
    }
    save_task(&state, task).await.map(Json)
}

async fn find_task(state: &AppState, id: &str) -> Result<VideoTask, ApiError> {
    state
        .store
        .get(id)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Task not found"))
}

async fn save_task(state: &AppState, task: VideoTask) -> Result<VideoTask, ApiError> {
    state.store.save(task).await.map_err(|error| {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists)
        {
            conflict()
        } else {
            ApiError::internal(format!("Save task: {error}"))
        }
    })
}

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}
