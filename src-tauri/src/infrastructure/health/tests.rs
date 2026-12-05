use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

fn id() -> ServiceId {
    ServiceId::new("health-service").expect("valid ID")
}
fn runner(probe: HealthProbe, timeout_ms: u64) -> HealthProbeRunner {
    HealthProbeRunner::new(
        HealthCheck {
            probe,
            interval_ms: 100,
            timeout_ms,
            retries: 0,
        },
        &id(),
    )
    .expect("valid probe")
}

#[tokio::test]
async fn process_alive_and_tcp_connection_success_and_refusal() {
    assert_eq!(
        runner(HealthProbe::ProcessAlive {}, 200)
            .run(&id())
            .await
            .expect("alive"),
        HealthStatus::Healthy
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let port = listener.local_addr().expect("address").port();
    let probe = runner(
        HealthProbe::Tcp {
            host: "127.0.0.1".to_owned(),
            port,
        },
        5000,
    );
    assert_eq!(probe.run(&id()).await.expect("TCP"), HealthStatus::Healthy);
    drop(listener);
    assert_eq!(
        probe.run(&id()).await.expect_err("refused").kind,
        AdapterErrorKind::Io
    );
}

async fn response(status: &str) -> (HealthProbeRunner, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let port = listener.local_addr().expect("address").port();
    let response =
        format!("HTTP/1.1 {status}\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n");
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        let mut request = [0; 4096];
        let size = socket.read(&mut request).await.expect("request");
        let request = String::from_utf8_lossy(&request[..size]);
        assert!(request.starts_with("GET /health HTTP/1.1"));
        assert!(!request.to_ascii_lowercase().contains("authorization:"));
        socket
            .write_all(response.as_bytes())
            .await
            .expect("response");
    });
    (
        runner(
            HealthProbe::Http {
                host: "127.0.0.1".to_owned(),
                port,
                path: "/health".to_owned(),
                https: false,
                expected_status: 200,
            },
            1000,
        ),
        server,
    )
}

#[tokio::test]
async fn http_checks_status_without_reading_response_body_or_following_redirects() {
    let (probe, server) = response("200 OK").await;
    assert_eq!(probe.run(&id()).await.expect("HTTP"), HealthStatus::Healthy);
    server.await.expect("join");
    let (probe, server) = response("503 Unavailable").await;
    assert_eq!(
        probe.run(&id()).await.expect("HTTP"),
        HealthStatus::Unhealthy("unexpected_http_status".to_owned())
    );
    server.await.expect("join");
    let (probe, server) = response("302 Found\r\nLocation: http://127.0.0.1:1/private").await;
    assert_eq!(
        probe.run(&id()).await.expect("no redirect"),
        HealthStatus::Unhealthy("unexpected_http_status".to_owned())
    );
    server.await.expect("join");
}

#[tokio::test]
async fn http_header_wait_times_out_without_revealing_target() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let port = listener.local_addr().expect("address").port();
    let probe = runner(
        HealthProbe::Http {
            host: "127.0.0.1".to_owned(),
            port,
            path: "/".to_owned(),
            https: false,
            expected_status: 200,
        },
        50,
    );
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.expect("accept");
        std::future::pending::<()>().await;
        drop(socket);
    });
    let error = probe.run(&id()).await.expect_err("timeout");
    assert_eq!(error.kind, AdapterErrorKind::Timeout);
    assert!(!error.message.contains("127.0.0.1"));
    server.abort();
    assert!(server.await.expect_err("cancel").is_cancelled());
}

#[tokio::test]
async fn cancelling_http_probe_closes_in_flight_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let port = listener.local_addr().expect("address").port();
    let (received, request) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        let mut headers = Vec::new();
        let mut byte = [0];
        while !headers.ends_with(b"\r\n\r\n") {
            assert_eq!(socket.read(&mut byte).await.expect("request"), 1);
            headers.push(byte[0]);
            assert!(headers.len() <= 4096);
        }
        received.send(()).expect("client should be waiting");
        assert_eq!(socket.read(&mut byte).await.expect("connection closes"), 0);
    });
    let probe = runner(
        HealthProbe::Http {
            host: "127.0.0.1".to_owned(),
            port,
            path: "/health".to_owned(),
            https: false,
            expected_status: 200,
        },
        60_000,
    );
    let client = tokio::spawn(async move { probe.run(&id()).await });
    tokio::time::timeout(Duration::from_secs(3), request)
        .await
        .expect("request timeout")
        .expect("request should arrive");
    client.abort();
    assert!(client.await.expect_err("cancelled probe").is_cancelled());
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("connection should close promptly")
        .expect("server");
}
