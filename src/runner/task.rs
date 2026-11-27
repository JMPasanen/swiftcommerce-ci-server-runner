//! Pipeline execution task management.

use super::executor::PipelineExecutor;
use crate::pipeline::models::*;
use crate::storage::PipelineStorage;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

/// Manages concurrent pipeline execution tasks.
pub struct TaskManager {
    active_tasks: Arc<Mutex<Vec<(String, tokio::task::JoinHandle<()>)>>>,
    executor: Arc<PipelineExecutor>,
    storage: Arc<PipelineStorage>,
    max_concurrent: usize,
}

impl TaskManager {
    pub fn new(executor: Arc<PipelineExecutor>, storage: Arc<PipelineStorage>, max_concurrent: usize) -> Self {
        Self {
            active_tasks: Arc::new(Mutex::new(Vec::new())),
            executor,
            storage,
            max_concurrent,
        }
    }

    /// Submit a pipeline for execution.
    ///
    /// If the maximum number of concurrent tasks has been reached,
    /// the pipeline is queued in storage.
    pub async fn submit(&self, mut pipeline: Pipeline) {
        let pipeline_id = pipeline.id.clone();
        let max_concurrent = self.max_concurrent;

        // Move the pipeline to the executor's work directory
        let work_dir = self.executor.create_work_dir(&pipeline_id);
        pipeline.work_dir = work_dir.to_string_lossy().to_string();
        self.storage.save_pipeline(&pipeline);

        // Check if we have room for a new task
        let mut active = self.active_tasks.lock().await;
        if active.len() >= max_concurrent {
            info!(
                "Max concurrent tasks ({}) reached, queuing pipeline {}",
                max_concurrent, pipeline_id
            );
            pipeline.status = PipelineStatus::Queued;
            self.storage.update_pipeline(&pipeline);
            return;
        }

        info!("Submitting pipeline {} for execution (slot {}/{})", pipeline_id, active.len() + 1, max_concurrent);
        pipeline.status = PipelineStatus::Running;
        pipeline.start();
        self.storage.update_pipeline(&pipeline);

        let executor = self.executor.clone();
        let storage = self.storage.clone();
        let task_manager = self.active_tasks.clone();

        let handle = tokio::spawn(async move {
            info!("Running pipeline {}", pipeline_id);
            
            // Clone the pipeline for logging
            let pipeline_id_clone = pipeline_id.clone();
            
            // Execute the pipeline
            match executor.execute(&pipeline).await {
                Ok(result) => {
                    info!("Pipeline {} completed with status: {:?}", pipeline_id_clone, result);
                    if result {
                        storage.update_pipeline_with_fn(&pipeline_id_clone, |p| {
                            p.success();
                        });
                    } else {
                        storage.update_pipeline_with_fn(&pipeline_id_clone, |p| {
                            p.fail("Pipeline step failed".to_string());
                        });
                    }
                }
                Err(e) => {
                    error!("Pipeline {} failed with error: {}", pipeline_id_clone, e);
                    storage.update_pipeline_with_fn(&pipeline_id_clone, |p| {
                        p.fail(e);
                    });
                }
            }

            // Clean up active tasks
            let mut tasks = task_manager.lock().await;
            tasks.retain(|(id, _)| id != &pipeline_id_clone);
        });

        active.push((pipeline_id, handle));
    }

    /// Stop a running pipeline
    pub async fn stop(&self, pipeline_id: &str) -> Result<(), String> {
        self.storage.stop_pipeline(pipeline_id)
    }

    /// Clean up completed/failed tasks from the active list
    pub async fn cleanup(&self) {
        let mut active = self.active_tasks.lock().await;
        active.retain(|(_, handle)| !handle.is_finished());
    }
}
