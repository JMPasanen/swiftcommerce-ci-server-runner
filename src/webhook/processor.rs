//! Process webhook events and create pipeline runs.

use super::models::*;
use crate::config::AppConfig;
use crate::pipeline::{Pipeline, PipelineBuilder, PipelineTrigger};
use crate::util;
use tracing::{error, info};

/// Process a webhook event and create a pipeline if appropriate.
///
/// Returns `Some(Pipeline)` if a pipeline should be created, `None` otherwise.
pub fn process_webhook(
    config: &AppConfig,
    event: &WebhookEvent,
) -> Result<Option<Pipeline>, String> {
    // Check if the event and repo are allowed
    let repo = extract_repo_name(&event.payload)?;
    if !config.is_event_allowed(&event.event_type, &repo) {
        info!(
            "Event {} for repo {} is not allowed, skipping",
            event.event_type, repo
        );
        return Ok(None);
    }

    // Extract context from the webhook event
    let ctx = event.extract_context().ok_or_else(|| {
        format!(
            "Could not extract context from {} event",
            event.event_type
        )
    })?;

    info!(
        "Processing {} event for {} ({}) from {} delivery={}",
        ctx.event_type, ctx.repository, ctx.git_ref, ctx.author, ctx.delivery_id
    );

    // Determine the trigger type
    let trigger = match ctx.event_type.as_str() {
        "push" => PipelineTrigger::Push,
        "pull_request" => PipelineTrigger::PullRequest,
        _ => PipelineTrigger::Manual,
    };

    // Get pipeline config for this repository
    let pipeline_config = config.get_pipeline_config(&repo);

    // Build the pipeline
    let pipeline = PipelineBuilder::build(
        repo,
        ctx.git_ref,
        ctx.commit_sha,
        ctx.commit_message,
        ctx.author,
        trigger,
        pipeline_config,
    );

    info!("Created pipeline {} for event", pipeline.id);
    Ok(Some(pipeline))
}

/// Extract repository name from webhook payload
fn extract_repo_name(payload: &serde_json::Value) -> Result<String, String> {
    payload
        .get("repository")
        .and_then(|r| r.get("full_name"))
        .and_then(|n| n.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "No repository found in webhook payload".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_repo_name() {
        let payload = serde_json::json!({
            "repository": {
                "full_name": "JMPasanen/swiftcommerce-app"
            }
        });
        assert_eq!(
            extract_repo_name(&payload).unwrap(),
            "JMPasanen/swiftcommerce-app"
        );
    }

    #[test]
    fn test_extract_repo_name_missing() {
        let payload = serde_json::json!({"action": "push"});
        assert!(extract_repo_name(&payload).is_err());
    }
}
