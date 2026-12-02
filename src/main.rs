//! # SwiftCommerce CI Server Runner
//!
//! A Rust-based CI/CD webhook receiver and pipeline runner.
//! Listens for GitHub webhook events (push, pull_request, etc.) and
//! triggers build pipelines including `swift build`, `swift test`,
//! `docker build`, and `docker run`.

pub mod config;
pub mod handlers;
pub mod pipeline;
pub mod runner;
pub mod storage;
pub mod util;
pub mod webhook;

use axum::Router;
use config::AppConfig;
use runner::TaskManager;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing::{error, info};

/// Shared application state passed to handlers
#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub storage: Arc<storage::PipelineStorage>,
    pub task_manager: Arc<tokio::sync::Mutex<Option<Arc<TaskManager>>>>,
}

#[tokio::main]
async fn main() {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .pretty()
        .init();

    // Load configuration
    let config = match AppConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            error!("Failed to load configuration: {}", e);
            std::process::exit(1);
        }
    };

    if config.github.secret_token.trim().is_empty() {
        error!("GitHub webhook secret is required; refusing to accept unsigned webhooks");
        std::process::exit(1);
    }

    info!("Configuration loaded");
    info!(
        "  Server: {}:{}",
        config.server.listen_host, config.server.listen_port
    );
    info!(
        "  GitHub webhook secret: {}",
        if config.github.secret_token.is_empty() {
            "(not set)"
        } else {
            "(set)"
        }
    );
    info!(
        "  Max concurrent pipelines: {}",
        config.runner.max_concurrent
    );

    // Initialize pipeline storage
    let storage = Arc::new(storage::PipelineStorage::new(&config.storage_dir));
    info!(
        "Pipeline storage initialized at: {}",
        config.storage_dir.display()
    );

    // Initialize pipeline executor
    let executor = Arc::new(runner::executor::PipelineExecutor::with_default_timeout(
        config.runner.work_dir.clone(),
        config.runner.default_timeout,
    ));
    info!("Pipeline executor configured");

    // Initialize task manager
    let task_manager = Arc::new(TaskManager::new(
        executor,
        storage.clone(),
        config.runner.max_concurrent,
    ));
    info!("Task manager initialized");

    // Build the application router
    let app_state = AppState {
        config: config.clone(),
        storage,
        task_manager: Arc::new(tokio::sync::Mutex::new(Some(task_manager))),
    };

    let app = build_router(app_state);

    // Start the server
    let addr = format!(
        "{}:{}",
        config.server.listen_host, config.server.listen_port
    );
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            error!("Failed to bind to {}: {}", addr, e);
            std::process::exit(1);
        }
    };

    info!("SwiftCommerce CI Server Runner listening on {}", addr);
    info!(
        "Webhook URL: http://{}:{}/api/v1/webhooks/github",
        config.server.listen_host, config.server.listen_port
    );

    if let Err(e) = axum::serve(listener, app).await {
        error!("Server error: {}", e);
        std::process::exit(1);
    }
}

fn build_router(state: AppState) -> Router {
    Router::new()
        // Health check
        .route("/health", axum::routing::get(handlers::health_check))
        // GitHub webhook endpoint
        .route(
            "/api/v1/webhooks/github",
            axum::routing::post(handlers::handle_github_webhook),
        )
        // Pipeline management endpoints
        .route(
            "/api/v1/pipelines",
            axum::routing::get(handlers::list_pipelines),
        )
        .route(
            "/api/v1/pipelines/{id}",
            axum::routing::get(handlers::get_pipeline_status),
        )
        .route(
            "/api/v1/pipelines/{id}/stop",
            axum::routing::post(handlers::stop_pipeline),
        )
        .route(
            "/api/v1/pipelines/{id}/logs",
            axum::routing::get(handlers::get_pipeline_logs),
        )
        // Serve static pipeline logs as text
        .route(
            "/logs/{id}",
            axum::routing::get(handlers::serve_pipeline_logs),
        )
        .with_state(state)
}
