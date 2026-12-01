use super::*;

async fn stalled_listener() -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((sock, _)) = listener.accept().await {
            held.push(sock);
        }
    });
    addr
}

#[tokio::test]
async fn a_stalled_openrouter_post_reads_as_a_retryable_transport_failure() {
    let addr = stalled_listener().await;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(400))
        .build()
        .unwrap();
    let err = send_openrouter(client.post(format!("http://{addr}/chat")))
        .await
        .expect_err("the provider never answers");
    assert_eq!(
        crate::failure::classify_error(&err),
        crate::failure::FailureClass::Transport,
        "{err:#}"
    );
    assert!(is_retryable_for_chain(&format!("{err:#}")), "{err:#}");
}
