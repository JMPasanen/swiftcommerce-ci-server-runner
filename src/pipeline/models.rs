//! Pipeline models representing builds, steps, and status.

use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// Status of a pipeline run
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum PipelineStatus {
    Pending,
    Queued,
    Running,
    Success,
    Failed,
    Canceled,
    Error,
}

/// Type of pipeline trigger
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum PipelineTrigger {
    Push,
    PullRequest,
    Manual,
    Schedule,
}

/// Represents a step in a pipeline
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStep {
    pub name: String,
    pub command: String,
    pub status: PipelineStatus,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    pub exit_code: Option<i32>,
}

/// A pipeline run instance
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pipeline {
    /// Unique identifier
    pub id: String,
    /// The triggering event type
    pub trigger: PipelineTrigger,
    /// Repository identifier (owner/repo)
    pub repo: String,
    /// Git reference (branch, tag, or SHA)
    pub git_ref: String,
    /// Commit SHA
    pub commit_sha: String,
    /// Commit message
    pub commit_message: String,
    /// Author of the commit
    pub author: String,
    /// Pipeline status
    pub status: PipelineStatus,
    /// Steps to execute
    pub steps: Vec<PipelineStep>,
    /// Created timestamp (unix epoch seconds)
    pub created_at: u64,
    /// Started timestamp (unix epoch seconds)
    pub started_at: Option<u64>,
    /// Finished timestamp (unix epoch seconds)
    pub finished_at: Option<u64>,
    /// Working directory for this pipeline
    pub work_dir: String,
    /// Error message (if failed)
    pub error_message: Option<String>,
}

impl Pipeline {
    /// Create a new pending pipeline
    pub fn new(
        id: String,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        steps: Vec<PipelineStep>,
    ) -> Self {
        Self {
            id,
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            status: PipelineStatus::Pending,
            steps,
            created_at: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            started_at: None,
            finished_at: None,
            work_dir: String::new(),
            error_message: None,
        }
    }

    /// Mark the pipeline as running
    pub fn start(&mut self) {
        self.status = PipelineStatus::Running;
        self.started_at = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Mark the pipeline as successful
    pub fn success(&mut self) {
        self.status = PipelineStatus::Success;
        self.finished_at = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Mark the pipeline as failed with an error message
    pub fn fail(&mut self, error: String) {
        self.status = PipelineStatus::Failed;
        self.error_message = Some(error);
        self.finished_at = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Mark the pipeline as error (non-user error)
    pub fn error(&mut self, error: String) {
        self.status = PipelineStatus::Error;
        self.error_message = Some(error);
        self.finished_at = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Cancel the pipeline
    pub fn cancel(&mut self) {
        self.status = PipelineStatus::Canceled;
        self.finished_at = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Check if the pipeline is complete (terminal state)
    pub fn is_complete(&self) -> bool {
        matches!(
            self.status,
            PipelineStatus::Success
                | PipelineStatus::Failed
                | PipelineStatus::Canceled
                | PipelineStatus::Error
        )
    }

    /// Check if the pipeline can still be canceled
    pub fn can_cancel(&self) -> bool {
        matches!(
            self.status,
            PipelineStatus::Pending | PipelineStatus::Queued | PipelineStatus::Running
        )
    }

    /// Get pipeline duration in seconds, if complete
    pub fn duration_secs(&self) -> Option<u64> {
        match (self.started_at, self.finished_at) {
            (Some(start), Some(end)) => Some(end - start),
            _ => None,
        }
    }

    /// Get duration string representation
    pub fn duration_str(&self) -> String {
        match self.duration_secs() {
            Some(0) => "0s".to_string(),
            Some(s) if s < 60 => format!("{}s", s),
            Some(s) if s < 3600 => format!("{}m{}s", s / 60, s % 60),
            Some(s) => format!("{}h{}m", s / 3600, (s % 3600) / 60),
            None => "running".to_string(),
        }
    }
}
