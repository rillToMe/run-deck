use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use super::DomainError;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HealthProbe {
    ProcessAlive {},
    Tcp {
        host: String,
        port: u16,
    },
    Http {
        host: String,
        port: u16,
        path: String,
        https: bool,
        expected_status: u16,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HealthCheck {
    pub probe: HealthProbe,
    pub interval_ms: u64,
    pub timeout_ms: u64,
    pub retries: u8,
}

impl HealthCheck {
    pub fn validate(&self) -> Result<(), DomainError> {
        if !(100..=3_600_000).contains(&self.interval_ms)
            || !(10..=60_000).contains(&self.timeout_ms)
            || self.retries > 10
        {
            return Err(DomainError::InvalidHealthCheck);
        }
        match &self.probe {
            HealthProbe::ProcessAlive {} => {}
            HealthProbe::Tcp { host, port } | HealthProbe::Http { host, port, .. } => {
                let valid_host = host.parse::<IpAddr>().is_ok()
                    || (host.len() <= 253
                        && host.split('.').all(|label| {
                            !label.is_empty()
                                && label.len() <= 63
                                && !label.starts_with('-')
                                && !label.ends_with('-')
                                && label
                                    .bytes()
                                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                        }));
                if !valid_host || *port == 0 {
                    return Err(DomainError::InvalidHealthCheck);
                }
            }
        }
        if let HealthProbe::Http {
            path,
            expected_status,
            ..
        } = &self.probe
            && (!path.starts_with('/')
                || path.starts_with("//")
                || path.len() > 2048
                || path.chars().any(|character| {
                    character.is_control()
                        || character.is_whitespace()
                        || matches!(character, '?' | '#' | '\\')
                })
                || !(200..=599).contains(expected_status))
        {
            return Err(DomainError::InvalidHealthCheck);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HealthState {
    #[default]
    Unknown,
    Healthy,
    Degraded,
    Unhealthy,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HealthIssue {
    Timeout,
    ConnectionFailed,
    UnexpectedHttpStatus,
    CheckFailed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HealthSnapshot {
    pub state: HealthState,
    pub checked_at_unix_ms: Option<u64>,
    pub consecutive_failures: u32,
    pub issue: Option<HealthIssue>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_probe_targets_limits_and_unknown_fields() {
        let valid = HealthCheck {
            probe: HealthProbe::Http {
                host: "::1".to_owned(),
                port: 8080,
                path: "/health".to_owned(),
                https: false,
                expected_status: 200,
            },
            interval_ms: 1000,
            timeout_ms: 500,
            retries: 2,
        };
        valid.validate().expect("valid HTTP check");
        for probe in [
            HealthProbe::Tcp {
                host: "localhost/secret".to_owned(),
                port: 80,
            },
            HealthProbe::Tcp {
                host: "localhost".to_owned(),
                port: 0,
            },
            HealthProbe::Http {
                host: "localhost".to_owned(),
                port: 80,
                path: "/health?token=secret".to_owned(),
                https: false,
                expected_status: 200,
            },
        ] {
            assert!(
                HealthCheck {
                    probe,
                    ..valid.clone()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            HealthCheck {
                interval_ms: 0,
                ..valid.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            HealthCheck {
                timeout_ms: u64::MAX,
                ..valid
            }
            .validate()
            .is_err()
        );
        for probe in [
            serde_json::json!({ "type": "process_alive", "shell": "danger" }),
            serde_json::json!({ "type": "tcp", "host": "localhost", "port": 80, "shell": "danger" }),
            serde_json::json!({ "type": "http", "host": "localhost", "port": 80, "path": "/", "https": false, "expectedStatus": 200, "shell": "danger" }),
        ] {
            assert!(
                serde_json::from_value::<HealthCheck>(serde_json::json!({
                    "probe": probe, "intervalMs": 1000, "timeoutMs": 500, "retries": 0
                }))
                .is_err()
            );
        }
    }
}
