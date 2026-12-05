use std::{
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use super::*;
use crate::domain::{HealthCheck, HealthIssue, HealthSnapshot, HealthState, HealthStatus};

static HEALTH_SLOTS: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(8));

pub(super) async fn monitor<A: ServiceAdapter>(
    adapter: Arc<A>,
    runtime: Arc<A::Runtime>,
    configuration: Option<HealthCheck>,
    status: Arc<StdMutex<LifecycleStatus<A::Runtime>>>,
    generation: u64,
) {
    let Some(check) = configuration else {
        std::future::pending::<()>().await;
        return;
    };
    loop {
        let permit = match HEALTH_SLOTS.acquire().await {
            Ok(permit) => permit,
            Err(_) => return,
        };
        let result = tokio::time::timeout(
            Duration::from_millis(check.timeout_ms),
            adapter.health_check(&runtime),
        )
        .await;
        drop(permit);
        {
            let mut current = status.lock().unwrap_or_else(PoisonError::into_inner);
            if current.generation != generation || current.state != ProcessState::Running {
                return;
            }
            let issue = match result {
                Ok(Ok(Some(HealthStatus::Healthy))) => None,
                Ok(Ok(Some(HealthStatus::Unhealthy(reason))))
                    if reason == "unexpected_http_status" =>
                {
                    Some(HealthIssue::UnexpectedHttpStatus)
                }
                Ok(Err(error)) if error.kind == AdapterErrorKind::Timeout => {
                    Some(HealthIssue::Timeout)
                }
                Ok(Err(error)) if error.kind == AdapterErrorKind::Io => {
                    Some(HealthIssue::ConnectionFailed)
                }
                Err(_) => Some(HealthIssue::Timeout),
                Ok(Ok(None)) => Some(HealthIssue::CheckFailed),
                _ => Some(HealthIssue::CheckFailed),
            };
            let failures = if issue.is_some() {
                current.health.consecutive_failures.saturating_add(1)
            } else {
                0
            };
            current.health = HealthSnapshot {
                state: if issue.is_none() {
                    HealthState::Healthy
                } else if failures <= u32::from(check.retries) {
                    HealthState::Degraded
                } else {
                    HealthState::Unhealthy
                },
                checked_at_unix_ms: Some(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                        .min(u64::MAX as u128) as u64,
                ),
                consecutive_failures: failures,
                issue,
            };
            if issue.is_none()
                && current
                    .last_error
                    .as_ref()
                    .is_some_and(|error| error.kind == AdapterErrorKind::ReadinessTimeout)
            {
                current.last_error = None;
            }
            current.changed();
        }
        tokio::time::sleep(Duration::from_millis(check.interval_ms)).await;
    }
}

#[cfg(test)]
mod tests;
