use std::time::Duration;

use crate::domain::{
    AdapterError, AdapterErrorKind, AdapterOperation, HealthCheck, HealthProbe, HealthStatus,
    ServiceId,
};

pub(super) struct HealthProbeRunner {
    check: HealthCheck,
    client: Option<reqwest::Client>,
}

impl HealthProbeRunner {
    pub fn new(check: HealthCheck, id: &ServiceId) -> Result<Self, AdapterError> {
        check
            .validate()
            .map_err(|_| error(id, AdapterErrorKind::InvalidConfiguration))?;
        let client = if matches!(check.probe, HealthProbe::Http { .. }) {
            Some(
                reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_millis(check.timeout_ms))
                    .connect_timeout(Duration::from_millis(check.timeout_ms))
                    .pool_max_idle_per_host(0)
                    .build()
                    .map_err(|_| error(id, AdapterErrorKind::Other))?,
            )
        } else {
            None
        };
        Ok(Self { check, client })
    }

    pub async fn run(&self, id: &ServiceId) -> Result<HealthStatus, AdapterError> {
        let probe = async {
            match &self.check.probe {
                HealthProbe::ProcessAlive {} => Ok(HealthStatus::Healthy),
                HealthProbe::Tcp { host, port } => {
                    tokio::net::TcpStream::connect((host.as_str(), *port))
                        .await
                        .map_err(|cause| {
                            error(
                                id,
                                if cause.kind() == std::io::ErrorKind::TimedOut {
                                    AdapterErrorKind::Timeout
                                } else {
                                    AdapterErrorKind::Io
                                },
                            )
                        })?;
                    Ok(HealthStatus::Healthy)
                }
                HealthProbe::Http {
                    host,
                    port,
                    path,
                    https,
                    expected_status,
                } => {
                    let host = if host.contains(':') {
                        format!("[{host}]")
                    } else {
                        host.clone()
                    };
                    let url = format!(
                        "{}://{host}:{port}{path}",
                        if *https { "https" } else { "http" }
                    );
                    let client = self
                        .client
                        .as_ref()
                        .ok_or_else(|| error(id, AdapterErrorKind::Other))?;
                    let response = client.get(url).send().await.map_err(|cause| {
                        error(
                            id,
                            if cause.is_timeout() {
                                AdapterErrorKind::Timeout
                            } else {
                                AdapterErrorKind::Io
                            },
                        )
                    })?;
                    if response.status().as_u16() == *expected_status {
                        Ok(HealthStatus::Healthy)
                    } else {
                        Ok(HealthStatus::Unhealthy("unexpected_http_status".to_owned()))
                    }
                }
            }
        };
        tokio::time::timeout(Duration::from_millis(self.check.timeout_ms), probe)
            .await
            .map_err(|_| error(id, AdapterErrorKind::Timeout))?
    }
}

fn error(id: &ServiceId, kind: AdapterErrorKind) -> AdapterError {
    AdapterError::new(
        id.clone(),
        AdapterOperation::HealthCheck,
        kind,
        "The configured health check could not complete",
        true,
    )
}

#[cfg(test)]
mod tests;
