//! Pipeline execution task management.

use super::executor::PipelineExecutor;
use crate::config::PipelineConfig;
use crate::pipeline::models::*;
use crate::storage::PipelineStorage;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinHandle;
use tracing::{error, info};

type ActiveTasks = Arc<Mutex<Vec<(String, JoinHandle<()>)>>>;

/// Manages concurrent pipeline execution tasks.
pub struct TaskManager {
    active_tasks: ActiveTasks,
    executor: Arc<PipelineExecutor>,
    storage: Arc<PipelineStorage>,
    semaphore: Arc<Semaphore>,
}

impl TaskManager {
    pub fn new(
        executor: Arc<PipelineExecutor>,
        storage: Arc<PipelineStorage>,
        max_concurrent: usize,
    ) -> Self {
        Self {
            active_tasks: Arc::new(Mutex::new(Vec::new())),
            executor,
            storage,
            semaphore: Arc::new(Semaphore::new(max_concurrent.max(1))),
        }
    }

    /// Submit a pipeline. A semaphore keeps execution bounded while tasks that
    /// cannot start immediately remain visible as queued in storage.
    pub async fn submit(&self, mut pipeline: Pipeline, config: PipelineConfig) {
        let pipeline_id = pipeline.id.clone();
        let work_dir = self.executor.create_work_dir(&pipeline_id);
        pipeline.work_dir = work_dir.to_string_lossy().to_string();
        if self.semaphore.available_permits() == 0 {
            pipeline.status = PipelineStatus::Queued;
        }
        self.storage.save_pipeline(&pipeline);

        let executor = self.executor.clone();
        let storage = self.storage.clone();
        let semaphore = self.semaphore.clone();
        let task_id = pipeline_id.clone();
        let handle = tokio::spawn(async move {
            let permit = match semaphore.acquire_owned().await {
                Ok(permit) => permit,
                Err(error) => {
                    storage.update_pipeline_with_fn(&task_id, |stored| {
                        stored.error(format!("Pipeline executor stopped: {error}"));
                    });
                    return;
                }
            };

            let Some(mut stored_pipeline) = storage.get_pipeline(&task_id) else {
                return;
            };
            if stored_pipeline.status == PipelineStatus::Canceled {
                return;
            }
            stored_pipeline.start();
            storage.save_pipeline(&stored_pipeline);

            info!("Running pipeline {task_id}");
            match executor.execute_with_steps(&stored_pipeline, &config).await {
                Ok(updated_steps) => {
                    for (index, step) in updated_steps.into_iter().enumerate() {
                        if let Some(stored_step) = stored_pipeline.steps.get_mut(index) {
                            *stored_step = step;
                        }
                    }
                    if stored_pipeline
                        .steps
                        .iter()
                        .all(|step| step.status == PipelineStatus::Success)
                    {
                        stored_pipeline.success();
                        info!("Pipeline {task_id} completed successfully");
                    } else {
                        let failure = stored_pipeline
                            .steps
                            .iter()
                            .find(|step| step.status == PipelineStatus::Failed)
                            .map(|step| {
                                format!(
                                    "Pipeline failed at step '{}' (exit code {})",
                                    step.name,
                                    step.exit_code.unwrap_or(-1)
                                )
                            })
                            .unwrap_or_else(|| "Pipeline did not complete all steps".to_string());
                        stored_pipeline.fail(failure);
                        error!("Pipeline {task_id} failed");
                    }
                    storage.save_pipeline(&stored_pipeline);
                }
                Err(error) => {
                    error!("Pipeline {task_id} execution error: {error}");
                    stored_pipeline.error(error);
                    storage.save_pipeline(&stored_pipeline);
                }
            }

            drop(permit);
        });

        let mut active = self.active_tasks.lock().await;
        active.retain(|(_, active_handle)| !active_handle.is_finished());
        active.push((pipeline_id, handle));
    }

    /// Stop a running pipeline. Aborting the async executor drops its child
    /// command future; storage records the terminal canceled state first.
    pub async fn stop(&self, pipeline_id: &str) -> Result<(), String> {
        self.storage.stop_pipeline(pipeline_id)?;
        let active = self.active_tasks.lock().await;
        if let Some((_, handle)) = active.iter().find(|(id, _)| id == pipeline_id) {
            handle.abort();
        }
        Ok(())
    }

    /// Remove completed tasks from the active list.
    pub async fn cleanup(&self) {
        self.active_tasks
            .lock()
            .await
            .retain(|(_, handle)| !handle.is_finished());
    }
}
