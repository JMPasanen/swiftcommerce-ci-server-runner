//! Request handlers for HTTP routes.

pub mod webhook;
pub mod pipeline;
pub mod health;

pub use webhook::handle_github_webhook;
pub use pipeline::list_pipelines;
pub use pipeline::get_pipeline_status;
pub use pipeline::stop_pipeline;
pub use pipeline::get_pipeline_logs;
pub use pipeline::serve_pipeline_logs;
pub use health::health_check;
