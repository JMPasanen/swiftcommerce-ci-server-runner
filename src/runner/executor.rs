//! Pipeline executor - runs commands in a working directory.

use crate::config::PipelineConfig;
use crate::pipeline::models::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;
use tracing::{error, info, warn};

/// Executor for pipeline commands.
pub struct PipelineExecutor {
    base_work_dir: PathBuf,
    default_timeout_secs: u64,
}

impl PipelineExecutor {
    pub fn new(base_work_dir: PathBuf) -> Self {
        Self::with_default_timeout(base_work_dir, 3600)
    }

    pub fn with_default_timeout(base_work_dir: PathBuf, default_timeout_secs: u64) -> Self {
        Self {
            base_work_dir,
            default_timeout_secs: default_timeout_secs.max(1),
        }
    }

    /// Create a work directory for a pipeline
    pub fn create_work_dir(&self, pipeline_id: &str) -> PathBuf {
        let dir = self.base_work_dir.join(pipeline_id);
        if let Err(e) = fs::create_dir_all(&dir) {
            error!("Failed to create work directory {}: {}", dir.display(), e);
        }
        dir
    }

    /// Clone and check out the exact webhook commit.
    pub async fn clone_repository(
        &self,
        repo_url: &str,
        target: &Path,
        git_ref: &str,
        commit_sha: &str,
    ) -> Result<PathBuf, String> {
        info!("Cloning {} into {}", repo_url, target.display());
        let repo_url = repo_url.to_owned();
        let target = target.to_path_buf();
        let branch = git_ref
            .strip_prefix("refs/heads/")
            .unwrap_or(git_ref)
            .to_owned();
        let commit_sha = commit_sha.to_owned();
        let result = tokio::task::spawn_blocking(move || {
            let mut builder = git2::build::RepoBuilder::new();
            if !branch.is_empty() {
                builder.branch(&branch);
            }
            match builder.clone(&repo_url, &target) {
                Ok(repo) => {
                    let oid = git2::Oid::from_str(&commit_sha)
                        .map_err(|error| format!("Invalid commit SHA: {error}"))?;
                    let object = repo.find_object(oid, None).map_err(|error| {
                        format!("Commit {commit_sha} is not available: {error}")
                    })?;
                    repo.checkout_tree(&object, None)
                        .map_err(|error| format!("Unable to check out {commit_sha}: {error}"))?;
                    repo.set_head_detached(oid)
                        .map_err(|error| format!("Unable to set HEAD to {commit_sha}: {error}"))?;
                    info!("Repository cloned and checked out at {commit_sha}");
                    Ok(target)
                }
                Err(error) => {
                    warn!("git2 clone failed; trying git CLI: {error}");
                    Self::clone_with_git_cli(&repo_url, &target, &branch, &commit_sha)
                }
            }
        })
        .await;

        match result {
            Ok(Ok(path)) => Ok(path),
            Ok(Err(error)) => Err(error),
            Err(error) => Err(format!("Clone task failed: {error}")),
        }
    }

    /// Fallback clone using git CLI.
    fn clone_with_git_cli(
        url: &str,
        target: &Path,
        branch: &str,
        commit_sha: &str,
    ) -> Result<PathBuf, String> {
        let mut command = std::process::Command::new("git");
        command.arg("clone");
        if !branch.is_empty() {
            command.args(["--branch", branch]);
        }
        let output = command
            .arg(url)
            .arg(target)
            .output()
            .map_err(|error| format!("Failed to run git clone: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "git clone failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        let checkout = std::process::Command::new("git")
            .arg("-C")
            .arg(target)
            .args(["checkout", "--detach", commit_sha])
            .output()
            .map_err(|error| format!("Failed to check out commit: {error}"))?;
        if !checkout.status.success() {
            return Err(format!(
                "git checkout failed: {}",
                String::from_utf8_lossy(&checkout.stderr)
            ));
        }

        info!("Repository cloned and checked out at {commit_sha} via git CLI");
        Ok(target.to_path_buf())
    }

    /// Execute a single pipeline step
    async fn execute_step(
        &self,
        index: usize,
        step: &PipelineStep,
        work_dir: &Path,
        env_vars: &HashMap<String, String>,
        timeout_secs: u64,
    ) -> Result<PipelineStep, String> {
        info!("Executing step: {} - {}", step.name, step.command);
        let started_at = unix_timestamp_secs();

        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(&step.command)
            .current_dir(work_dir)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        // Set environment variables
        for (key, value) in env_vars {
            cmd.env(key, value);
        }

        let stage_slug = step
            .name
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                    character.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .take(64)
            .collect::<String>();
        let log_path = work_dir.join(format!("step-{}-{}.log", index + 1, stage_slug));
        let start_time = std::time::Instant::now();

        let result =
            tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), cmd.output()).await;

        let duration = start_time.elapsed();

        let (stdout, stderr, exit_code) = match result {
            Ok(Ok(output)) => (
                output.stdout,
                output.stderr,
                output.status.code().unwrap_or(-1),
            ),
            Ok(Err(e)) => {
                error!("Step {} failed: {}", step.name, e);
                (Vec::new(), format!("Command error: {e}").into_bytes(), -1)
            }
            Err(_) => {
                error!("Step {} timed out after {}s", step.name, timeout_secs);
                (
                    Vec::new(),
                    format!("Timed out after {timeout_secs} seconds").into_bytes(),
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
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr),
        );

        if let Err(e) = tokio::fs::write(&log_path, &log_content).await {
            warn!("Failed to write step log: {}", e);
        }

        let step_status = if exit_code == 0 {
            PipelineStatus::Success
        } else {
            PipelineStatus::Failed
        };

        let finished_at = unix_timestamp_secs();
        Ok(PipelineStep {
            name: step.name.clone(),
            command: step.command.clone(),
            status: step_status,
            started_at: Some(started_at),
            finished_at: Some(finished_at),
            exit_code: Some(exit_code),
        })
    }

    /// Execute a full pipeline
    pub async fn execute(
        &self,
        pipeline: &Pipeline,
        config: &PipelineConfig,
    ) -> Result<bool, String> {
        let updated_steps = self.execute_with_steps(pipeline, config).await?;
        Ok(updated_steps.len() == pipeline.steps.len()
            && updated_steps
                .iter()
                .all(|step| step.status == PipelineStatus::Success))
    }

    /// Execute a pipeline and return the final status of each attempted step.
    pub async fn execute_with_steps(
        &self,
        pipeline: &Pipeline,
        config: &PipelineConfig,
    ) -> Result<Vec<PipelineStep>, String> {
        let pipeline_id = pipeline.id.clone();

        // Check if pipeline should be canceled
        if matches!(pipeline.status, PipelineStatus::Canceled) {
            return Ok(pipeline.steps.clone());
        }

        // Clone repository if configured
        if config.clone {
            let repo_url = format!("https://github.com/{}/.git", pipeline.repo);
            let work_dir = self.create_work_dir(&pipeline_id);
            self.clone_repository(
                &repo_url,
                &work_dir,
                &pipeline.git_ref,
                &pipeline.commit_sha,
            )
            .await?;
        }

        let work_dir = PathBuf::from(&pipeline.work_dir);

        // Execute each step
        let mut updated_steps = Vec::new();
        let timeout_secs = if config.timeout > 0 {
            config.timeout
        } else {
            self.default_timeout_secs
        };

        for (index, step) in pipeline.steps.iter().enumerate() {
            let step_result = self
                .execute_step(index, step, &work_dir, &config.environment, timeout_secs)
                .await?;

            let failed = step_result.status != PipelineStatus::Success;
            updated_steps.push(step_result);

            if failed {
                info!("Pipeline {} failed at step: {}", pipeline_id, step.name);
                break;
            }
        }

        Ok(updated_steps)
    }

    /// Get the base work directory
    pub fn base_work_dir(&self) -> &Path {
        &self.base_work_dir
    }
}

fn unix_timestamp_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_step(name: &str, command: &str) -> PipelineStep {
        PipelineStep {
            name: name.to_string(),
            command: command.to_string(),
            status: PipelineStatus::Pending,
            started_at: None,
            finished_at: None,
            exit_code: None,
        }
    }

    fn test_config() -> PipelineConfig {
        PipelineConfig {
            commands: Vec::new(),
            environment: HashMap::new(),
            timeout: 10,
            clone: false,
            clone_args: Vec::new(),
        }
    }

    fn test_pipeline(id: &str, work_dir: &Path, steps: Vec<PipelineStep>) -> Pipeline {
        let mut pipeline = Pipeline::new(
            id.to_string(),
            "owner/repo".to_string(),
            "development".to_string(),
            "0123456789012345678901234567890123456789".to_string(),
            "test pipeline".to_string(),
            "tester".to_string(),
            PipelineTrigger::Push,
            steps,
        );
        pipeline.work_dir = work_dir.to_string_lossy().to_string();
        pipeline
    }

    fn temp_work_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "swiftcommerce-runner-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&path).expect("create test work directory");
        path
    }

    #[tokio::test]
    async fn execute_records_real_step_timestamps_and_success() {
        let work_dir = temp_work_dir("timestamps");
        let executor = PipelineExecutor::new(work_dir.clone());
        let pipeline = test_pipeline("timestamps", &work_dir, vec![test_step("Sleep", "sleep 2")]);

        let steps = executor
            .execute_with_steps(&pipeline, &test_config())
            .await
            .expect("pipeline execution succeeds");

        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].status, PipelineStatus::Success);
        assert_eq!(steps[0].exit_code, Some(0));
        assert!(steps[0].finished_at.unwrap() > steps[0].started_at.unwrap());
        fs::remove_dir_all(work_dir).expect("remove test work directory");
    }

    #[tokio::test]
    async fn execute_stops_after_first_failed_step() {
        let work_dir = temp_work_dir("failure");
        let executor = PipelineExecutor::new(work_dir.clone());
        let pipeline = test_pipeline(
            "failure",
            &work_dir,
            vec![
                test_step("Fail", "exit 7"),
                test_step("Should not run", "touch unexpected.txt"),
            ],
        );

        let steps = executor
            .execute_with_steps(&pipeline, &test_config())
            .await
            .expect("command failure is a pipeline result");

        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].status, PipelineStatus::Failed);
        assert_eq!(steps[0].exit_code, Some(7));
        assert!(!work_dir.join("unexpected.txt").exists());
        fs::remove_dir_all(work_dir).expect("remove test work directory");
    }
}
