use super::*;
use crate::domain::{
    AdapterKind, CommandSpec, DomainError, HealthCheck, HealthProbe, Service, ServiceId,
};
use std::collections::BTreeMap;

fn port(host: &str, port: u16) -> ListenPort {
    ListenPort {
        host: host.parse().expect("IP address"),
        port,
    }
}

fn service() -> Service {
    Service::new(
        ServiceId::new("api").expect("ID"),
        "API",
        AdapterKind::NativeProcess,
        CommandSpec::new("app", vec![]).expect("command"),
        None,
        BTreeMap::new(),
        true,
        vec![],
    )
    .expect("service")
}

#[test]
fn port_validation_rejects_zero_overlaps_unknown_fields_and_unbounded_lists() {
    for ports in [
        vec![port("127.0.0.1", 0)],
        vec![port("0.0.0.0", 8080), port("127.0.0.1", 8080)],
        vec![port("::", 8080), port("127.0.0.1", 8080)],
        vec![port("::ffff:127.0.0.1", 8080), port("127.0.0.1", 8080)],
        (1..=33).map(|number| port("127.0.0.1", number)).collect(),
    ] {
        assert_eq!(
            service()
                .with_startup_policy(ports, ReadinessPolicy::NotChecked)
                .expect_err("invalid ports"),
            DomainError::InvalidListenPorts
        );
    }
    assert!(!port("127.0.0.1", 8080).overlaps(&port("::1", 8080)));
    assert!(!port("127.0.0.1", 8080).overlaps(&port("127.0.0.2", 8080)));
    service()
        .with_startup_policy(
            vec![port("127.0.0.1", 8080), port("::1", 8080)],
            ReadinessPolicy::ProcessRunning,
        )
        .expect("distinct addresses");
    for value in [
        serde_json::json!({ "host": "localhost", "port": 8080 }),
        serde_json::json!({ "host": "127.0.0.1", "port": 8080, "reuse": true }),
    ] {
        assert!(serde_json::from_value::<ListenPort>(value).is_err());
    }
}

#[test]
fn readiness_requires_explicit_policy_and_a_healthy_check() {
    let mut health = HealthSnapshot::default();
    for process in [
        ProcessState::Stopped,
        ProcessState::Starting,
        ProcessState::Running,
        ProcessState::Stopping,
        ProcessState::Failed,
    ] {
        assert_eq!(
            ReadinessPolicy::NotChecked.evaluate(process, &health),
            ReadinessState::NotChecked
        );
        if process != ProcessState::Running {
            assert_eq!(
                ReadinessPolicy::HealthCheck.evaluate(process, &health),
                ReadinessState::NotReady
            );
        }
    }
    assert_eq!(
        ReadinessPolicy::HealthCheck.evaluate(ProcessState::Running, &health),
        ReadinessState::Waiting
    );
    for state in [
        HealthState::Healthy,
        HealthState::Degraded,
        HealthState::Unhealthy,
    ] {
        health.state = state;
        assert_eq!(
            ReadinessPolicy::HealthCheck.evaluate(ProcessState::Running, &health),
            if state == HealthState::Healthy {
                ReadinessState::Ready
            } else {
                ReadinessState::NotReady
            }
        );
    }
    assert_eq!(
        ReadinessPolicy::ProcessRunning.evaluate(ProcessState::Running, &health),
        ReadinessState::Ready
    );
    assert_eq!(
        service()
            .with_startup_policy(vec![], ReadinessPolicy::HealthCheck)
            .expect_err("health required"),
        DomainError::MissingReadinessCheck
    );
}

#[test]
fn startup_configuration_round_trips_and_old_configuration_keeps_legacy_policy() {
    let legacy = service();
    let value = serde_json::to_value(&legacy).expect("JSON");
    assert!(value.get("ports").is_none());
    assert!(value.get("readinessPolicy").is_none());
    assert_eq!(
        serde_json::from_value::<Service>(value.clone())
            .expect("legacy")
            .readiness_policy(),
        ReadinessPolicy::NotChecked
    );
    let configured = legacy
        .with_health_check(Some(HealthCheck {
            probe: HealthProbe::ProcessAlive {},
            interval_ms: 100,
            timeout_ms: 50,
            retries: 1,
        }))
        .expect("health")
        .with_startup_policy(vec![port("::1", 8080)], ReadinessPolicy::HealthCheck)
        .expect("startup policy");
    assert_eq!(
        serde_json::from_value::<Service>(serde_json::to_value(&configured).expect("JSON"))
            .expect("round trip"),
        configured
    );
    let mut invalid = value;
    invalid["readinessPolicy"] = serde_json::json!("assume_ready");
    assert!(serde_json::from_value::<Service>(invalid).is_err());
}
