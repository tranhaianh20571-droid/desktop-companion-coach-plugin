use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

const RESULT_TTL: Duration = Duration::from_secs(10 * 60);

pub struct Job {
    stage: &'static str,
    started: Instant,
    finished: Option<Instant>,
    error: Option<String>,
    result: Option<Value>,
    abort: Option<tokio::task::AbortHandle>,
}

#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Job>>);

pub enum CancelOutcome {
    Unknown,
    Finished,
    Cancelled,
}

pub fn new_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    format!("job-{nanos:x}")
}

impl Jobs {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Job>>, String> {
        self.0.lock().map_err(|_| "invalid_request".to_string())
    }

    pub fn insert(&self, id: &str) -> Result<(), String> {
        let mut jobs = self.lock()?;
        jobs.retain(|_, job| {
            job.finished
                .map(|at| at.elapsed() < RESULT_TTL)
                .unwrap_or(true)
        });
        jobs.insert(
            id.to_string(),
            Job {
                stage: "queued",
                started: Instant::now(),
                finished: None,
                error: None,
                result: None,
                abort: None,
            },
        );
        Ok(())
    }

    pub fn attach(&self, id: &str, handle: tokio::task::AbortHandle) {
        if let Ok(mut jobs) = self.lock() {
            if let Some(job) = jobs.get_mut(id) {
                job.abort = Some(handle);
            }
        }
    }

    pub fn stage(&self, id: &str, stage: &'static str) {
        if let Ok(mut jobs) = self.lock() {
            if let Some(job) = jobs.get_mut(id) {
                job.stage = stage;
            }
        }
    }

    pub fn finish(&self, id: &str, result: Result<Value, String>) {
        if let Ok(mut jobs) = self.lock() {
            if let Some(job) = jobs.get_mut(id) {
                job.finished = Some(Instant::now());
                job.abort = None;
                match result {
                    Ok(value) => {
                        job.stage = "done";
                        job.result = Some(value);
                    }
                    Err(error) => {
                        job.stage = "failed";
                        job.error = Some(error);
                    }
                }
            }
        }
    }

    pub fn status(&self, id: &str) -> Option<Value> {
        let jobs = self.lock().ok()?;
        let job = jobs.get(id)?;
        Some(json!({
            "jobId": id,
            "stage": job.stage,
            "elapsedMs": job.started.elapsed().as_millis() as u64,
            "error": job.error,
            "hasResult": job.result.is_some(),
        }))
    }

    pub fn result(&self, id: &str) -> Option<Result<Value, String>> {
        let jobs = self.lock().ok()?;
        let job = jobs.get(id)?;
        if let Some(error) = &job.error {
            return Some(Err(error.clone()));
        }
        job.result.clone().map(Ok)
    }

    pub fn cancel(&self, id: &str) -> CancelOutcome {
        let Ok(mut jobs) = self.lock() else {
            return CancelOutcome::Unknown;
        };
        let Some(job) = jobs.get_mut(id) else {
            return CancelOutcome::Unknown;
        };
        if job.finished.is_some() {
            return CancelOutcome::Finished;
        }
        if let Some(handle) = job.abort.take() {
            handle.abort();
        }
        job.stage = "cancelled";
        job.finished = Some(Instant::now());
        CancelOutcome::Cancelled
    }

    pub fn known(&self, id: &str) -> bool {
        self.lock().map(|jobs| jobs.contains_key(id)).unwrap_or(false)
    }
}
