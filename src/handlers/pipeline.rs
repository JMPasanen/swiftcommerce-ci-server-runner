//! Pipeline management handlers.

use crate::AppState;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// List all pipelines
pub async fn list_pipelines(State(state): State<AppState>) -> impl IntoResponse {
    let pipelines = state.storage.list_pipelines();
    Json(json!({
        "count": pipelines.len(),
        "pipelines": pipelines
    }))
}

/// Get a specific pipeline's status
pub async fn get_pipeline_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.storage.get_pipeline(&id) {
        Some(pipeline) => (
            StatusCode::OK,
            Json(json!({
                "status": "ok",
                "pipeline": pipeline,
            })),
        ),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Pipeline not found" })),
        ),
    }
}

/// Stop a running pipeline
pub async fn stop_pipeline(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.storage.stop_pipeline(&id) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "status": "canceled", "pipeline_id": id })),
        ),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
    }
}

/// Get pipeline execution logs
pub async fn get_pipeline_logs(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let logs = state.storage.get_pipeline_logs(&id);
    Json(json!({
        "pipeline_id": id,
        "logs": logs,
    }))
}

/// Serve pipeline logs as plain text (for browser viewing)
pub async fn serve_pipeline_logs(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let logs = state.storage.get_pipeline_logs(&id);
    let content = logs.join("\n---\n\n");

    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/plain")
        .body(axum::body::Body::from(content))
        .unwrap()
}
