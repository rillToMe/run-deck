use std::net::{IpAddr, SocketAddr};

use serde::{Deserialize, Serialize};

use super::{DomainError, HealthSnapshot, HealthState, ProcessState};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "ListenPortData")]
pub struct ListenPort {
    pub host: IpAddr,
    pub port: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListenPortData {
    host: String,
    port: u16,
}

impl TryFrom<ListenPortData> for ListenPort {
    type Error = DomainError;

    fn try_from(value: ListenPortData) -> Result<Self, Self::Error> {
        let host = value
            .host
            .parse()
            .map_err(|_| DomainError::InvalidListenPorts)?;
        if value.port == 0 {
            return Err(DomainError::InvalidListenPorts);
        }
        Ok(Self {
            host,
            port: value.port,
        })
    }
}

impl ListenPort {
    pub fn address(&self) -> SocketAddr {
        SocketAddr::new(self.host.to_canonical(), self.port)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        let left = self.host.to_canonical();
        let right = other.host.to_canonical();
        self.port == other.port
            && (left == right
                || (left.is_ipv4() == right.is_ipv4()
                    && (left.is_unspecified() || right.is_unspecified()))
                || (left.is_ipv6() && left.is_unspecified())
                || (right.is_ipv6() && right.is_unspecified()))
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum ReadinessPolicy {
    #[default]
    NotChecked,
    ProcessRunning,
    HealthCheck,
}

impl TryFrom<String> for ReadinessPolicy {
    type Error = DomainError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "not_checked" => Ok(Self::NotChecked),
            "process_running" => Ok(Self::ProcessRunning),
            "health_check" => Ok(Self::HealthCheck),
            _ => Err(DomainError::InvalidReadinessPolicy),
        }
    }
}

impl ReadinessPolicy {
    pub fn is_not_checked(&self) -> bool {
        *self == Self::NotChecked
    }

    pub fn evaluate(self, process: ProcessState, health: &HealthSnapshot) -> ReadinessState {
        if self == Self::NotChecked {
            return ReadinessState::NotChecked;
        }
        if process != ProcessState::Running {
            return ReadinessState::NotReady;
        }
        match self {
            Self::ProcessRunning => ReadinessState::Ready,
            Self::HealthCheck => match health.state {
                HealthState::Healthy => ReadinessState::Ready,
                HealthState::Unknown => ReadinessState::Waiting,
                HealthState::Degraded | HealthState::Unhealthy => ReadinessState::NotReady,
            },
            Self::NotChecked => ReadinessState::NotChecked,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessState {
    NotChecked,
    Waiting,
    Ready,
    NotReady,
}

#[cfg(test)]
mod tests;
