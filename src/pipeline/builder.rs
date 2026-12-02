//! Pipeline builders for common CI/CD scenarios.

use super::models::*;
use crate::config::PipelineConfig;

/// Builder for Swift project pipelines
pub struct SwiftPipelineBuilder;

impl SwiftPipelineBuilder {
    /// Create a standard Swift pipeline with build + test steps
    pub fn new() -> Self {
        Self
    }

    /// Build a pipeline with default Swift steps (build, test)
    pub fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        let steps = vec![
            PipelineStep {
                name: "Build".to_string(),
                command: "swift build".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
            PipelineStep {
                name: "Test".to_string(),
                command: "swift test".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
        ];

        Pipeline::new(
            uuid::Uuid::new_v4().to_string(),
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            steps,
        )
    }

    /// Build a pipeline with custom steps from configuration
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline {
        let steps: Vec<PipelineStep> = config
            .commands
            .iter()
            .map(|cmd| PipelineStep {
                name: cmd.clone(),
                command: cmd.clone(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            })
            .collect();

        Pipeline::new(
            uuid::Uuid::new_v4().to_string(),
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            steps,
        )
    }
}

impl Default for SwiftPipelineBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Builder for Docker project pipelines
pub struct DockerPipelineBuilder;

impl DockerPipelineBuilder {
    /// Create a new Docker pipeline builder
    pub fn new() -> Self {
        Self
    }

    /// Build a pipeline with Docker build + run steps
    pub fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        let steps = vec![
            PipelineStep {
                name: "Docker Build".to_string(),
                command: "docker build -t swiftcommerce-app .".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
            PipelineStep {
                name: "Docker Run (Test)".to_string(),
                command: "docker run --rm swiftcommerce-app".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
        ];

        Pipeline::new(
            uuid::Uuid::new_v4().to_string(),
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            steps,
        )
    }
}

impl Default for DockerPipelineBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Builder for Docker + Swift combined pipelines
pub struct DockerSwiftPipelineBuilder;

impl DockerSwiftPipelineBuilder {
    /// Create a new Docker + Swift pipeline builder
    pub fn new() -> Self {
        Self
    }

    /// Build a pipeline with Swift build/test + Docker build/run steps
    pub fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        let steps = vec![
            PipelineStep {
                name: "Swift Build".to_string(),
                command: "swift build".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
            PipelineStep {
                name: "Swift Test".to_string(),
                command: "swift test".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
            PipelineStep {
                name: "Docker Build".to_string(),
                command: "docker build -t swiftcommerce-app .".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
            PipelineStep {
                name: "Docker Run (Health Check)".to_string(),
                command: "docker run --rm swiftcommerce-app /health".to_string(),
                status: PipelineStatus::Pending,
                started_at: None,
                finished_at: None,
                exit_code: None,
            },
        ];

        Pipeline::new(
            uuid::Uuid::new_v4().to_string(),
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            steps,
        )
    }
}

impl Default for DockerSwiftPipelineBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Generic pipeline builder that selects the right builder based on repository
pub struct PipelineBuilder;

impl PipelineBuilder {
    /// Choose the appropriate builder based on repository name or config
    pub fn choose(repo: &str, config: Option<&PipelineConfig>) -> Box<dyn PipelineBuilderTrait> {
        // If custom config is provided, use it
        if config.is_some() {
            return Box::new(ConfigDrivenBuilder);
        }

        // Default: try to detect project type from repo name
        if repo.to_lowercase().contains("docker") {
            Box::new(DockerPipelineBuilder::new())
        } else {
            // Default to Swift pipeline
            Box::new(SwiftPipelineBuilder::new())
        }
    }

    /// Build a pipeline with automatic type detection
    pub fn build(
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: Option<&PipelineConfig>,
    ) -> Pipeline {
        let builder = Self::choose(&repo, config);
        match config {
            Some(cfg) => builder.build_with_config(
                repo,
                git_ref,
                commit_sha,
                commit_message,
                author,
                trigger,
                cfg,
            ),
            None => builder.build(repo, git_ref, commit_sha, commit_message, author, trigger),
        }
    }
}

/// Trait for pipeline builders
pub trait PipelineBuilderTrait {
    fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline;

    #[allow(clippy::too_many_arguments)]
    fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline;
}

impl PipelineBuilderTrait for SwiftPipelineBuilder {
    fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        Self::build(
            self,
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
        )
    }

    fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline {
        SwiftPipelineBuilder::new().build_with_config(
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            config,
        )
    }
}

impl PipelineBuilderTrait for DockerPipelineBuilder {
    fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        Self::build(
            self,
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
        )
    }

    fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline {
        SwiftPipelineBuilder::new().build_with_config(
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            config,
        )
    }
}

impl PipelineBuilderTrait for DockerSwiftPipelineBuilder {
    fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        Self::build(
            self,
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
        )
    }

    fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline {
        SwiftPipelineBuilder::new().build_with_config(
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            config,
        )
    }
}

/// Config-driven builder that uses the provided pipeline config
struct ConfigDrivenBuilder;

impl PipelineBuilderTrait for ConfigDrivenBuilder {
    fn build(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
    ) -> Pipeline {
        SwiftPipelineBuilder::new().build(
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
        )
    }

    fn build_with_config(
        &self,
        repo: String,
        git_ref: String,
        commit_sha: String,
        commit_message: String,
        author: String,
        trigger: PipelineTrigger,
        config: &PipelineConfig,
    ) -> Pipeline {
        SwiftPipelineBuilder::new().build_with_config(
            repo,
            git_ref,
            commit_sha,
            commit_message,
            author,
            trigger,
            config,
        )
    }
}
