//! GitHub webhook payload models.

use serde::{Deserialize, Serialize};

/// A GitHub webhook event (generic)
#[derive(Debug, Deserialize, Clone)]
pub struct WebhookEvent {
    /// The webhook event type (e.g., "push", "pull_request")
    #[serde(rename = "X-GitHub-Event")]
    pub event_type: String,
    /// GitHub's delivery ID for tracing
    #[serde(rename = "X-GitHub-Delivery")]
    pub delivery_id: String,
    /// The webhook payload body
    #[serde(skip)]
    pub payload: serde_json::Value,
}

/// Push event payload
#[derive(Debug, Deserialize, Clone)]
pub struct PushPayload {
    /// The repository
    pub repository: Repository,
    /// The pushed branch/ref
    #[serde(rename = "ref")]
    pub ref_str: String,
    /// The head commit
    pub head_commit: Commit,
    /// Number of commits
    pub commits: Vec<Commit>,
    /// Previous head commit (for force pushes, etc.)
    pub before: String,
    /// Pusher information
    #[serde(rename = "pusher")]
    pub pusher: Pusher,
}

/// Pull request event payload
#[derive(Debug, Deserialize, Clone)]
pub struct PullRequestPayload {
    /// The repository
    pub repository: Repository,
    /// The pull request action (opened, synchronize, etc.)
    pub action: String,
    /// The pull request
    pub pull_request: PullRequest,
    /// The sender
    pub sender: Sender,
}

/// Pull request object
#[derive(Debug, Deserialize, Clone)]
pub struct PullRequest {
    /// PR number
    pub number: u64,
    /// PR title
    pub title: String,
    /// PR body
    pub body: Option<String>,
    /// PR head reference
    pub head: GitRef,
    /// PR base reference
    pub base: GitRef,
    /// PR state (open, closed)
    pub state: String,
    /// PR merge commit SHA
    pub merge_commit_sha: Option<String>,
}

/// Git reference info
#[derive(Debug, Deserialize, Clone)]
pub struct GitRef {
    /// Branch or tag name
    #[serde(rename = "ref")]
    pub ref_str: String,
    /// Commit SHA
    pub sha: String,
    /// Repository
    pub repo: Option<Repository>,
}

/// Repository information
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct Repository {
    /// Full repository name (owner/repo)
    pub full_name: String,
    /// Repository name
    pub name: String,
    /// Repository owner
    pub owner: Owner,
    /// Repository default branch
    #[serde(rename = "default_branch")]
    pub default_branch: String,
    /// Whether the repository is private
    #[serde(default)]
    pub private: bool,
    /// Repository URL
    pub html_url: String,
}

/// Repository owner
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct Owner {
    /// Login name
    pub login: String,
}

/// Commit information
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct Commit {
    /// Commit SHA (short)
    pub id: String,
    /// Full commit SHA
    #[serde(rename = "uuid")]
    pub full_sha: Option<String>,
    /// Commit message
    pub message: String,
    /// Commit author
    pub author: Author,
    /// Commit URL
    pub url: Option<String>,
}

/// Author information
#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct Author {
    /// Name
    pub name: String,
    /// Email
    pub email: String,
}

/// Sender information
#[derive(Debug, Deserialize, Clone)]
pub struct Sender {
    /// Login name
    pub login: String,
}

/// Pusher information
#[derive(Debug, Deserialize, Clone)]
pub struct Pusher {
    /// Name
    pub name: String,
    /// Email
    pub email: String,
}

/// Webhook context extracted from a GitHub webhook event
#[derive(Debug, Clone)]
pub struct WebhookContext {
    pub event_type: String,
    pub delivery_id: String,
    pub payload: serde_json::Value,
    pub repository: String,
    pub git_ref: String,
    pub commit_sha: String,
    pub commit_message: String,
    pub author: String,
}

impl WebhookEvent {
    /// Parse a GitHub webhook event from raw bytes
    pub fn parse(
        event_type: &str,
        delivery_id: &str,
        payload: &[u8],
    ) -> Result<Self, serde_json::Error> {
        let payload_value: serde_json::Value = serde_json::from_slice(payload)?;

        Ok(Self {
            event_type: event_type.to_string(),
            delivery_id: delivery_id.to_string(),
            payload: payload_value,
        })
    }

    /// Parse as a push event
    pub fn as_push(&self) -> Option<PushPayload> {
        if self.event_type == "push" {
            serde_json::from_value(self.payload.clone()).ok()
        } else {
            None
        }
    }

    /// Parse as a pull request event
    pub fn as_pull_request(&self) -> Option<PullRequestPayload> {
        if self.event_type == "pull_request" {
            serde_json::from_value(self.payload.clone()).ok()
        } else {
            None
        }
    }

    /// Extract a webhook context from this event
    pub fn extract_context(&self) -> Option<WebhookContext> {
        let repo = match &self.payload["repository"] {
            serde_json::Value::Object(map) => map.get("full_name")?.as_str()?.to_string(),
            _ => return None,
        };

        match self.event_type.as_str() {
            "push" => {
                let push: PushPayload = serde_json::from_value(self.payload.clone()).ok()?;
                Some(WebhookContext {
                    event_type: self.event_type.clone(),
                    delivery_id: self.delivery_id.clone(),
                    payload: self.payload.clone(),
                    repository: repo,
                    git_ref: push.ref_str.clone().replace("refs/heads/", ""),
                    commit_sha: push.head_commit.id.clone(),
                    commit_message: push.head_commit.message.clone(),
                    author: push.head_commit.author.name.clone(),
                })
            }
            "pull_request" => {
                let pr: PullRequestPayload = serde_json::from_value(self.payload.clone()).ok()?;
                // Only trigger on synchronize (new commits) or opened
                if !["opened", "synchronize", "reopened"].contains(&pr.action.as_str()) {
                    return None;
                }
                Some(WebhookContext {
                    event_type: self.event_type.clone(),
                    delivery_id: self.delivery_id.clone(),
                    payload: self.payload.clone(),
                    repository: repo,
                    git_ref: pr.pull_request.head.ref_str.clone(),
                    commit_sha: pr.pull_request.head.sha.clone(),
                    commit_message: pr.pull_request.title.clone(),
                    author: pr.sender.login.clone(),
                })
            }
            _ => None,
        }
    }
}
