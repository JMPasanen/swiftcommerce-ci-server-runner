//! Application configuration management.
//!
//! Loads configuration from `config.yaml`, environment variables, and default values.

use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::info;

/// Main application configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppConfig {
    /// Server configuration
    pub server: ServerConfig,
    /// GitHub webhook configuration
    pub github: GithubConfig,
    /// Pipeline runner configuration
    pub runner: RunnerConfig,
    /// Storage configuration
    pub storage_dir: PathBuf,
}

/// Server configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServerConfig {
    #[serde(default = "default_listen_host")]
    pub listen_host: String,
    #[serde(default = "default_listen_port")]
    pub listen_port: u16,
}

/// GitHub webhook configuration
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct GithubConfig {
    /// Secret token for webhook validation (REQUIRED in production)
    pub secret_token: String,
    /// Allowed repository names (owner/repo format). Empty = allow all.
    #[serde(default)]
    pub allowed_repos: Vec<String>,
    /// Allowed event types. Empty = allow all.
    #[serde(default)]
    pub allowed_events: Vec<String>,
}

/// Pipeline runner configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RunnerConfig {
    /// Maximum number of concurrent pipeline runs
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
    /// Default timeout for pipeline runs (in seconds)
    #[serde(default = "default_timeout")]
    pub default_timeout: u64,
    /// Default working directory for clone operations
    pub work_dir: PathBuf,
    /// Pipeline configuration overrides
    pub pipelines: HashMap<String, PipelineConfig>,
}

/// Pipeline configuration for a specific project or pattern
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PipelineConfig {
    /// Build command(s) to run
    pub commands: Vec<String>,
    /// Environment variables to set
    #[serde(default)]
    pub environment: HashMap<String, String>,
    /// Timeout override (in seconds). 0 = use default.
    #[serde(default)]
    pub timeout: u64,
    /// Whether to clone the repository before running
    #[serde(default = "default_true")]
    pub clone: bool,
    /// Additional git clone arguments
    #[serde(default)]
    pub clone_args: Vec<String>,
}

impl PipelineConfig {
    /// Build a default execution config from the stages selected by the builder.
    pub fn for_pipeline(pipeline: &crate::pipeline::Pipeline) -> Self {
        Self {
            commands: pipeline
                .steps
                .iter()
                .map(|step| step.command.clone())
                .collect(),
            environment: HashMap::new(),
            timeout: 0,
            clone: true,
            clone_args: Vec::new(),
        }
    }
}

fn default_listen_host() -> String {
    "0.0.0.0".to_string()
}

fn default_listen_port() -> u16 {
    8080
}

fn default_max_concurrent() -> usize {
    4
}

fn default_timeout() -> u64 {
    3600 // 1 hour
}

fn default_true() -> bool {
    true
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen_host: default_listen_host(),
            listen_port: default_listen_port(),
        }
    }
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            max_concurrent: default_max_concurrent(),
            default_timeout: default_timeout(),
            work_dir: PathBuf::from("/tmp/swiftcommerce-ci"),
            pipelines: HashMap::new(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            github: GithubConfig::default(),
            runner: RunnerConfig::default(),
            storage_dir: PathBuf::from("./pipelines"),
        }
    }
}

impl AppConfig {
    /// Load configuration from config.yaml and environment variables.
    ///
    /// Priority (highest to lowest):
    /// 1. Environment variables (SWIFTCOMMERCE_* prefix)
    /// 2. config.yaml
    /// 3. Hardcoded defaults
    #[allow(clippy::result_large_err)]
    pub fn load() -> figment::Result<Self> {
        let mut figment = Figment::from(Serialized::defaults(AppConfig::default()));

        // Load config file if it exists
        let config_path = PathBuf::from("config.yaml");
        if config_path.exists() {
            info!("Loading configuration from config.yaml");
            figment = figment.merge(Yaml::file(&config_path));
        }

        // Load from environment variables with SWIFTCOMMERCE_ prefix
        figment = figment.merge(Env::prefixed("SWIFTCOMMERCE_"));

        figment.extract()
    }

    /// Check if a given event and repo combination is allowed
    pub fn is_event_allowed(&self, event: &str, repo: &str) -> bool {
        // Check repo filter
        if !self.github.allowed_repos.is_empty()
            && !self.github.allowed_repos.iter().any(|r| r == repo)
        {
            return false;
        }

        // Check event filter
        if !self.github.allowed_events.is_empty()
            && !self.github.allowed_events.iter().any(|e| e == event)
        {
            return false;
        }

        true
    }

    /// Get pipeline config for a given repository name
    pub fn get_pipeline_config(&self, repo: &str) -> Option<&PipelineConfig> {
        self.runner.pipelines.get(repo).or_else(|| {
            // Try pattern matching on repo name (e.g., "myproject-*")
            self.runner.pipelines.iter().find_map(|(key, config)| {
                if key.contains('*') && repo.starts_with(&key.replace('*', "")) {
                    Some(config)
                } else {
                    None
                }
            })
        })
    }
}
