//! Pipeline executor - runs commands in a working directory.

use crate::config::PipelineConfig;
use crate::pipeline::models::*;
use git2::Repository as GitRepository;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;
use tracing::{error, info, warn};

/// Executor for pipeline commands.
pub struct PipelineExecutor {
    base_work_dir: PathBuf,
}

impl PipelineExecutor {
    pub fn new(base_work_dir: PathBuf) -> Self {
        Self { base_work_dir }
    }

    /// Create a work directory for a pipeline
    pub fn create_work_dir(&self, pipeline_id: &str) -> PathBuf {
        let dir = self.base_work_dir.join(pipeline_id);
        if let Err(e) = fs::create_dir_all(&dir) {
            error!("Failed to create work directory {}: {}", dir.display(), e);
        }
        dir
    }

    /// Clone a repository into the work directory using git2
    pub async fn clone_repository(&self, repo_url: &str, target: &Path) -> Result<PathBuf, String> {
        info!("Cloning {} into {}", repo_url, target.display());

        let result = tokio::task::spawn_blocking(move || {
            let flags = git2::CloneBuilderFlags::new();
            let repo = GitRepository::clone_with_options(repo_url, target, &flags)
                .map_err(|e| e.to_string());
            match repo {
                Ok(repo) => {
                    info!("Repository cloned successfully with git2");
                    Ok(target.to_path_buf())
                }
                Err(_) => {
                    // Fallback: try git CLI
                    Self::clone_with_git_cli(repo_url, target)
                }
            }
        })
        .await;

        match result {
            Ok(Ok(path)) => Ok(path),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(format!("Clone task panicked: {}", e)),
        }
    }

    /// Fallback clone using git CLI
    fn clone_with_git_cli(url: &str, target: &Path) -> Result<PathBuf, String> {
        let output = std::process::Command::new("git")
            .arg("clone")
            .arg(url)
            .arg(target)
            .output()
            .map_err(|e| format!("Failed to run git clone: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("git clone failed: {}", stderr));
        }

        info!("Repository cloned via git CLI");
        Ok(target.to_path_buf())
    }

    /// Execute a single pipeline step
    async fn execute_step(
        &self,
        step: &PipelineStep,
        work_dir: &Path,
        env_vars: &HashMap<String, String>,
        timeout_secs: u64,
    ) -> Result<PipelineStep, String> {
        info!("Executing step: {} - {}", step.name, step.command);

        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(&step.command)
            .current_dir(work_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        // Set environment variables
        for (key, value) in env_vars {
            cmd.env(key, value);
        }

        let log_path = work_dir.join(format!("{}.log", step.name.replace(' ', "_")));
        let start_time = std::time::Instant::now();

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(timeout_secs),
            cmd.output(),
        )
        .await;

        let duration = start_time.elapsed();

        let (output, exit_code) = match result {
            Ok(Ok(output)) => (output, output.status.code().unwrap_or(-1)),
            Ok(Err(e)) => {
                error!("Step {} failed: {}", step.name, e);
                (
                    std::process::Output {
                        status: std::process::ExitStatus::from_raw(-1),
                        stdout: Vec::new(),
                        stderr: format!("Command error: {}", e).into_bytes(),
                    },
                    -1,
                )
            }
            Err(_) => {
                error!("Step {} timed out after {}s", step.name, timeout_secs);
                (
                    std::process::Output {
                        status: std::process::ExitStatus::from_raw(-1),
                        stdout: Vec::new(),
                        stderr: format!("Timed out after {} seconds", timeout_secs).into_bytes(),
                    },
                    -1,
                )
            }
        };

        // Write output to log file
        let log_content = format!(
            "Step: {}\nCommand: {}\nDuration: {:?}\nExit Code: {}\n\n--- STDOUT ---\n{}\n\n--- STDERR ---\n{}\n",
            step.name,
            step.command,
            duration,
            exit_code,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        if let Err(e) = tokio::fs::write(&log_path, &log_content).await {
            warn!("Failed to write step log: {}", e);
        }

        let step_status = if exit_code == 0 {
            PipelineStatus::Success
        } else {
            PipelineStatus::Failed
        };

        Ok(PipelineStep {
            name: step.name.clone(),
            command: step.command.clone(),
            status: step_status,
            started_at: Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_secs(),
            ),
            finished_at: Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_secs(),
            ),
            exit_code: Some(exit_code),
        })
    }

    /// Execute a full pipeline
    pub async fn execute(&self, pipeline: &Pipeline, config: &PipelineConfig) -> Result<bool, String> {
        let pipeline_id = pipeline.id.clone();

        // Check if pipeline should be canceled
        if matches!(pipeline.status, PipelineStatus::Canceled) {
            return Ok(true);
        }

        // Clone repository if configured
        if config.clone {
            let repo_url = format!("https://github.com/{}/.git", pipeline.repo);
            let work_dir = self.create_work_dir(&pipeline_id);
            self.clone_repository(&repo_url, &work_dir).await?;
        }

        let work_dir = PathBuf::from(&pipeline.work_dir);

        // Execute each step
        let mut success = true;
        let mut updated_steps = Vec::new();

        for step in &pipeline.steps {
            let step_result = self
                .execute_step(
                    step,
                    &work_dir,
                    &config.environment,
                    if config.timeout > 0 { config.timeout } else { config.clone() }
                )
                .await?;

            updated_steps.push(step_result);

            if !matches!(step.status, PipelineStatus::Success) {
                success = false;
                info!("Pipeline {} failed at step: {}", pipeline_id, step.name);
                break;
            }
        }

        Ok(success)
    }

    /// Get the base work directory
    pub fn base_work_dir(&self) -> &Path {
        &self.base_work_dir
    }
}
