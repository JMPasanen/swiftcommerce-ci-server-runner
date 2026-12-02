//! File-based pipeline storage implementation.

use crate::pipeline::models::*;
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{debug, error};

/// Storage backend for pipeline data
pub struct PipelineStorage {
    pipelines_dir: PathBuf,
    logs_dir: PathBuf,
}

impl PipelineStorage {
    /// Create a new PipelineStorage instance
    pub fn new(base_dir: &Path) -> Self {
        let pipelines_dir = base_dir.join("pipelines");
        let logs_dir = base_dir.join("logs");

        // Create directories if they don't exist
        fs::create_dir_all(&pipelines_dir).unwrap_or_else(|e| {
            error!("Failed to create pipelines directory: {}", e);
        });
        fs::create_dir_all(&logs_dir).unwrap_or_else(|e| {
            error!("Failed to create logs directory: {}", e);
        });

        Self {
            pipelines_dir,
            logs_dir,
        }
    }

    /// Save a pipeline to disk
    pub fn save_pipeline(&self, pipeline: &Pipeline) {
        if !valid_pipeline_id(&pipeline.id) {
            error!("Refusing to save pipeline with invalid ID");
            return;
        }
        let path = self.pipeline_path(&pipeline.id);
        if let Err(e) = fs::write(
            &path,
            serde_json::to_string_pretty(pipeline).unwrap_or_default(),
        ) {
            error!("Failed to save pipeline {}: {}", pipeline.id, e);
        } else {
            debug!("Saved pipeline {}", pipeline.id);
        }
    }

    /// Update a pipeline (overwrite)
    pub fn update_pipeline(&self, pipeline: &Pipeline) {
        self.save_pipeline(pipeline);
    }

    /// Update a pipeline using a closure
    pub fn update_pipeline_with_fn(&self, pipeline_id: &str, f: impl FnOnce(&mut Pipeline)) {
        if let Some(mut pipeline) = self.get_pipeline(pipeline_id) {
            f(&mut pipeline);
            self.save_pipeline(&pipeline);
        }
    }

    /// Get a pipeline by ID
    pub fn get_pipeline(&self, id: &str) -> Option<Pipeline> {
        if !valid_pipeline_id(id) {
            return None;
        }
        let path = self.pipeline_path(id);
        if !path.exists() {
            return None;
        }
        match fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).ok(),
            Err(e) => {
                error!("Failed to read pipeline {}: {}", id, e);
                None
            }
        }
    }

    /// List all pipelines
    pub fn list_pipelines(&self) -> Vec<Pipeline> {
        let mut pipelines = Vec::new();
        if !self.pipelines_dir.exists() {
            return pipelines;
        }

        let entries = match fs::read_dir(&self.pipelines_dir) {
            Ok(entries) => entries,
            Err(e) => {
                error!("Failed to read pipelines directory: {}", e);
                return pipelines;
            }
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path.extension().is_some_and(|ext| ext == "json")
                && let Some(id) = path.file_stem().and_then(|stem| stem.to_str())
                && let Some(pipeline) = self.get_pipeline(id)
            {
                pipelines.push(pipeline);
            }
        }

        // Sort by created_at descending
        pipelines.sort_by_key(|pipeline| std::cmp::Reverse(pipeline.created_at));
        pipelines
    }

    /// Get pipeline logs (stdout/stderr from step execution)
    pub fn get_pipeline_logs(&self, pipeline_id: &str) -> Vec<String> {
        if !valid_pipeline_id(pipeline_id) {
            return Vec::new();
        }
        let log_dir = self.logs_dir.join(pipeline_id);
        let mut logs = Vec::new();

        if !log_dir.exists() {
            return logs;
        }

        let entries = match fs::read_dir(&log_dir) {
            Ok(entries) => entries,
            Err(_) => return logs,
        };

        let mut paths = entries
            .flatten()
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        paths.sort();
        for path in paths {
            if path.is_file()
                && path.extension().is_some_and(|ext| ext == "log")
                && let Ok(content) = fs::read_to_string(&path)
            {
                logs.push(content);
            }
        }

        logs
    }

    /// Stop a pipeline (mark as canceled)
    pub fn stop_pipeline(&self, pipeline_id: &str) -> Result<(), String> {
        if let Some(mut pipeline) = self.get_pipeline(pipeline_id) {
            if pipeline.can_cancel() {
                pipeline.cancel();
                self.save_pipeline(&pipeline);
                Ok(())
            } else {
                Err("Pipeline cannot be canceled".to_string())
            }
        } else {
            Err("Pipeline not found".to_string())
        }
    }

    /// Clean up old pipeline data (older than N days)
    pub fn cleanup(&self, max_age_days: u64) -> usize {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let cutoff = now.saturating_sub(max_age_days.saturating_mul(86400));
        let mut cleaned = 0;

        let entries = match fs::read_dir(&self.pipelines_dir) {
            Ok(entries) => entries,
            Err(_) => return 0,
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(id) = path.file_stem().and_then(|stem| stem.to_str())
                && let Some(pipeline) = self.get_pipeline(id)
                && pipeline
                    .finished_at
                    .is_some_and(|finished| finished < cutoff)
            {
                if let Err(error) = fs::remove_file(&path) {
                    error!("Failed to remove old pipeline {}: {}", pipeline.id, error);
                } else {
                    cleaned += 1;
                }
            }
        }

        cleaned
    }

    fn pipeline_path(&self, id: &str) -> PathBuf {
        self.pipelines_dir.join(format!("{}.json", id))
    }
}

fn valid_pipeline_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}
