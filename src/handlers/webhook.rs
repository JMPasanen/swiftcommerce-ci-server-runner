//! GitHub webhook handler.

use crate::AppState;
use crate::config::PipelineConfig;
use crate::webhook::{WebhookEvent, validate_signature};
use axum::Json;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;
use tracing::{error, info, warn};

const MAX_WEBHOOK_BODY_BYTES: usize = 5 * 1024 * 1024;

/// Handle incoming GitHub webhook events.
pub async fn handle_github_webhook(State(state): State<AppState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let headers = parts.headers;
    let body = match to_bytes(body, MAX_WEBHOOK_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => {
            warn!("Failed to read webhook body: {}", error);
            return (StatusCode::BAD_REQUEST, "Invalid webhook body").into_response();
        }
    };

    let event_type = header_value(&headers, "X-GitHub-Event").unwrap_or("unknown");
    let delivery_id = header_value(&headers, "X-GitHub-Delivery").unwrap_or("unknown");
    let signature = header_value(&headers, "X-Hub-Signature-256").unwrap_or("");

    if let Err(error) = validate_signature(&state.config.github.secret_token, &body, signature) {
        error!("Invalid webhook signature: {}", error);
        return (StatusCode::UNAUTHORIZED, "Invalid signature").into_response();
    }

    let event = match WebhookEvent::parse(event_type, delivery_id, &body) {
        Ok(event) => event,
        Err(error) => {
            warn!("Invalid webhook payload: {}", error);
            return (StatusCode::BAD_REQUEST, "Invalid webhook payload").into_response();
        }
    };

    let Some(context) = event.extract_context() else {
        info!("Ignoring unsupported or non-actionable GitHub event {event_type}");
        return (StatusCode::ACCEPTED, "Event ignored").into_response();
    };

    if !state
        .config
        .is_event_allowed(&context.event_type, &context.repository)
    {
        info!(
            "Event {} for repository {} is not allowed",
            context.event_type, context.repository
        );
        return (StatusCode::ACCEPTED, "Event ignored").into_response();
    }

    let pipeline = match crate::webhook::process_webhook(&state.config, &event) {
        Ok(Some(pipeline)) => pipeline,
        Ok(None) => return (StatusCode::ACCEPTED, "Event ignored").into_response(),
        Err(error) => {
            warn!("Unable to create pipeline from webhook: {}", error);
            return (StatusCode::UNPROCESSABLE_ENTITY, "Invalid pipeline event").into_response();
        }
    };

    let pipeline_config = state
        .config
        .get_pipeline_config(&pipeline.repo)
        .cloned()
        .unwrap_or_else(|| PipelineConfig::for_pipeline(&pipeline));

    let task_manager = state.task_manager.lock().await.clone();
    let Some(task_manager) = task_manager else {
        error!("Task manager is unavailable; refusing webhook delivery");
        return (StatusCode::SERVICE_UNAVAILABLE, "CI runner unavailable").into_response();
    };

    let pipeline_id = pipeline.id.clone();
    task_manager.submit(pipeline, pipeline_config).await;
    (
        StatusCode::ACCEPTED,
        Json(json!({
            "status": "accepted",
            "pipeline_id": pipeline_id,
            "event": event_type,
        })),
    )
        .into_response()
}

fn header_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_headers_case_insensitively() {
        let mut headers = HeaderMap::new();
        headers.insert("x-github-event", "push".parse().unwrap());
        assert_eq!(header_value(&headers, "X-GitHub-Event"), Some("push"));
    }
}
