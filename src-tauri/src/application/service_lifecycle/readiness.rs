use super::*;
use crate::domain::{ReadinessPolicy, ReadinessState};

impl<A: ServiceAdapter + 'static> ServiceLifecycle<A> {
    pub(in crate::application) fn dependency_ready(&self) -> bool {
        let snapshot = self.snapshot();
        snapshot.state == ProcessState::Running
            && matches!(
                snapshot.readiness,
                ReadinessState::Ready | ReadinessState::NotChecked
            )
    }

    pub(super) async fn wait_for_readiness(
        &self,
        identity: &ProcessIdentity,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<(), LifecycleError> {
        if self.service.readiness_policy() == ReadinessPolicy::NotChecked {
            return Ok(());
        }
        let mut changes = self.status().changes.subscribe();
        loop {
            if cancellation.is_cancelled() {
                return Err(LifecycleError::Cancelled);
            }
            {
                let status = self.status();
                if status.identity.as_ref() != Some(identity) {
                    return Err(LifecycleError::Cancelled);
                }
                if status.state != ProcessState::Running {
                    return Err(AdapterError::new(
                        self.service.id().clone(),
                        AdapterOperation::HealthCheck,
                        AdapterErrorKind::Other,
                        "The service exited before becoming ready",
                        false,
                    )
                    .into());
                }
                if status.readiness(self.service.readiness_policy()) == ReadinessState::Ready {
                    return Ok(());
                }
            }
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err(LifecycleError::Cancelled),
                _ = tokio::time::sleep_until(deadline) => {
                    let error = AdapterError::new(self.service.id().clone(), AdapterOperation::HealthCheck, AdapterErrorKind::ReadinessTimeout, "The service did not become ready before its startup deadline", true);
                    let mut status = self.status();
                    if status.identity.as_ref() == Some(identity) && status.state == ProcessState::Running {
                        if status.readiness(self.service.readiness_policy()) == ReadinessState::Ready {
                            return Ok(());
                        }
                        status.last_error = Some(error.clone());
                        status.changed();
                    }
                    return Err(error.into());
                },
                result = changes.changed() => {
                    if result.is_err() {
                        return Err(LifecycleError::MonitorFailed);
                    }
                },
            }
        }
    }
}
