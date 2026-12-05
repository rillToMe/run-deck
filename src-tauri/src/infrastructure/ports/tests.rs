use super::*;
use tokio::net::TcpListener;

fn id() -> ServiceId {
    ServiceId::new("port-test").expect("ID")
}

fn port(address: std::net::SocketAddr) -> ListenPort {
    ListenPort {
        host: address.ip(),
        port: address.port(),
    }
}

#[tokio::test]
async fn occupied_tcp_port_is_rejected_without_closing_existing_listener() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let target = port(listener.local_addr().expect("address"));
    let error = PortReservation::acquire(std::slice::from_ref(&target), &id())
        .err()
        .expect("conflict");
    assert_eq!(error.kind, AdapterErrorKind::PortConflict);
    assert_eq!(error.port, Some(target.clone()));
    let connected = tokio::net::TcpStream::connect(target.address())
        .await
        .expect("existing listener remains active");
    drop(connected);
}

#[tokio::test]
async fn claims_prevent_parallel_starts_and_release_when_preparation_is_dropped() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("free port");
    let target = port(listener.local_addr().expect("address"));
    drop(listener);
    let mut reservation =
        PortReservation::acquire(std::slice::from_ref(&target), &id()).expect("reserve");
    reservation.release_sockets();
    let conflict = PortReservation::acquire(std::slice::from_ref(&target), &id())
        .err()
        .expect("claimed even without an OS listener");
    assert_eq!(conflict.kind, AdapterErrorKind::PortConflict);
    drop(reservation);
    let retry =
        PortReservation::acquire(std::slice::from_ref(&target), &id()).expect("claim released");
    drop(retry);
    TcpListener::bind(target.address())
        .await
        .expect("probe sockets released");
}

#[tokio::test]
async fn partial_reservation_failure_releases_all_earlier_sockets_and_claims() {
    let available = TcpListener::bind("127.0.0.1:0").await.expect("available");
    let first = port(available.local_addr().expect("address"));
    drop(available);
    let occupied = TcpListener::bind("127.0.0.1:0").await.expect("occupied");
    let last = port(occupied.local_addr().expect("address"));
    let failure = PortReservation::acquire(&[first.clone(), last.clone()], &id())
        .err()
        .expect("partial failure");
    assert_eq!(failure.port, Some(last));
    let retry = PortReservation::acquire(std::slice::from_ref(&first), &id())
        .expect("no leaked claim or socket");
    drop(retry);
}

#[tokio::test]
async fn wildcard_listener_conflicts_with_a_declared_loopback_port() {
    let listener = TcpListener::bind("0.0.0.0:0")
        .await
        .expect("wildcard listener");
    let target = ListenPort {
        host: "127.0.0.1".parse().expect("IP"),
        port: listener.local_addr().expect("address").port(),
    };
    let error = PortReservation::acquire(&[target], &id())
        .err()
        .expect("wildcard conflict");
    assert_eq!(error.kind, AdapterErrorKind::PortConflict);
}

#[tokio::test]
async fn native_port_claims_survive_spawn_and_release_after_stop_and_exit() {
    use crate::domain::{
        AdapterKind, AdapterRuntime, CommandSpec, EnvironmentValue, ReadinessPolicy, Service,
        ServiceAdapter,
    };
    use crate::infrastructure::NativeProcessAdapter;
    use std::{collections::BTreeMap, time::Duration};

    let probe = TcpListener::bind("127.0.0.1:0").await.expect("free port");
    let target = port(probe.local_addr().expect("address"));
    drop(probe);
    let service = Service::new(
        id(),
        "Test",
        AdapterKind::NativeProcess,
        CommandSpec::new(
            std::env::current_exe().expect("test executable"),
            vec![
                "--exact".to_owned(),
                "infrastructure::native_process::tests::child_process_helper".to_owned(),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
        )
        .expect("command"),
        None,
        BTreeMap::from([
            (
                "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            ),
            (
                "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            ),
            (
                "DEVDECK_PROCESS_TEST_HOLD_MS".to_owned(),
                EnvironmentValue::Literal("100".to_owned()),
            ),
        ]),
        true,
        vec![],
    )
    .expect("service")
    .with_startup_policy(vec![target], ReadinessPolicy::ProcessRunning)
    .expect("ports");
    let adapter = NativeProcessAdapter;
    let runtime = adapter
        .start(adapter.prepare(&service).await.expect("prepare"))
        .await
        .expect("spawn");
    let conflict = adapter
        .prepare(&service)
        .await
        .err()
        .expect("claim must survive socket release");
    assert_eq!(conflict.kind, AdapterErrorKind::PortConflict);
    adapter
        .stop(&runtime, Duration::from_secs(3))
        .await
        .expect("stop");
    let prepared = adapter
        .prepare(&service)
        .await
        .expect("claim released despite retained runtime");
    runtime.wait_for_exit().await.expect("join stopped process");
    let next = adapter.start(prepared).await.expect("next process");
    next.wait_for_exit().await.expect("natural exit");
    drop(
        adapter
            .prepare(&service)
            .await
            .expect("natural exit released claim"),
    );
}

#[tokio::test]
async fn ipv6_wildcard_listener_conflicts_with_loopback() {
    let listener = TcpListener::bind("[::]:0").await.expect("IPv6 listener");
    let target = ListenPort {
        host: "::1".parse().expect("IPv6"),
        port: listener.local_addr().expect("address").port(),
    };
    let error = PortReservation::acquire(&[target], &id())
        .err()
        .expect("IPv6 wildcard conflict");
    assert_eq!(error.kind, AdapterErrorKind::PortConflict);
}
