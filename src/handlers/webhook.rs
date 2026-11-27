//! GitHub webhook handler.

use crate::config::AppState;
use crate::pipeline::Pipeline;
use crate::runner::TaskManager;
use crate::webhook::{validate_signature, validate_timestamp, WebhookEvent};
use axum::extract::{State, RawBody, Request};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

/// Handle incoming GitHub webhook events.
pub async fn handle_github_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: RawBody<Vec<u8>>,
) -> Response {
    let body = match body.0.await {
        Ok(b) => b,
        Err(e) => {
            warn!("Failed to read webhook body: {}", e);
            return Response::builder()
                .status(400)
                .body(axum::http::Body::from("Failed to read body"))
                .unwrap();
        }
    };

    // Extract event type and delivery ID from headers
    let event_type = headers
        .get("X-GitHub-Event")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("unknown")
        .to_string();
    let delivery_id = headers
        .get("X-GitHub-Delivery")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("unknown")
        .to_string();

    // Validate webhook signature
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    
    if let Err(e) = validate_signature(&state.config.github.secret_token, &body, signature) {
        error!("Invalid webhook signature: {}", e);
        return Response::builder()
            .status(401)
            .body(axum::http::Body::from("Invalid signature"))
            .unwrap();
    }

    // Validate timestamp
    let timestamp = headers
        .get("X-Hub-Signature-256")
        .and_then(|h| h.to_str().ok())
        .map(|s| s.split('=').last().unwrap_or(""))
        .unwrap_or("");
    if let Err(e) = validate_timestamp(timestamp) {
        warn!("Invalid webhook timestamp: {}", e);
        return Response::builder()
            .status(403)
            .body(axum::http::Body::from("Invalid timestamp"))
            .unwrap();
    }

    // Parse the webhook event
    let event = match WebhookEvent::parse(&event_type, &delivery_id, &body) {
        Ok(e) => e,
        Err(e) => {
            error!("Failed to parse webhook event: {}", e);
            return Response::builder()
                .status(400)
                .body(axum::http::Body::from("Invalid webhook payload"))
                .unwrap();
        }
    };

    // Extract and validate context
    let repo = extract_repo_name(&event.payload);
    if let Some(repo_name) = &repo {
        if !state.config.is_event_allowed(&event_type, repo_name) {
            info!("Event {} for repo {} is not allowed", event_type, repo_name);
            return Response::builder()
                .status(200)
                .body(axum::http::Body::from("Not processing"))
                .unwrap();
        }
    }

    // Check if we should process this event
    let should_process = match event_type.as_str() {
        "push" => event.as_push().is_some(),
        "pull_request" => {
            let pr = event.as_pull_request();
            pr.is_some() && pr.map(|p| p.action)
                .map(|a| ["opened", "synchronize", "reopened"].contains(&a.as_str()))
                .unwrap_or(false)
        }
        _ => false,
    };

    if !should_process {
        info!("Ignoring event {} with action {:?}", event_type, event.payload.get("action"));
        return Response::builder()
            .status(200)
            .body(axum::http::Body::from("Not processing"))
            .unwrap();
    }

    // Process the webhook and create pipeline
    match crate::webhook::process_webhook(&state.config, &event) {
        Ok(Some(pipeline)) => {
            // Submit the pipeline for execution
            let task_manager = get_task_manager(&state);
            task_manager.submit(pipeline).await;
            
            Response::builder()
                .status(202)
                .header("Content-Type", "application/json")
                .body(axum::http::Body::from(
                    serde_json::to_string(&json!({
                        "status": "accepted",
                        "pipeline_id": pipeline.id,
                        "event": event_type,
                    }))
                    .unwrap_or_default(),
                ))
                .unwrap()
        }
        Ok(None) => Response::builder()
            .status(200)
            .body(axum::http::Body::from("Not processing"))
            .unwrap(),
        Err(e) => {
            error!("Failed to process webhook: {}", e);
            Response::builder()
                .status(500)
                .body(axum::http::Body::from("Internal server error"))
                .unwrap()
        }
    }
}

fn extract_repo_name(payload: &serde_json::Value) -> Option<String> {
    payload
        .get("repository")
        .and_then(|r| r.get("full_name"))
        .and_then(|n| n.as_str())
        .map(|s| s.to_string())
}

fn get_task_manager(state: &AppState) -> Arc<tokio::sync::Mutex<Vec<()>>> {
    // In a real implementation, this would be stored in AppState
    // For now, return a placeholder
    Arc::new(tokio::sync::Mutex::new(Vec::new()))
}
