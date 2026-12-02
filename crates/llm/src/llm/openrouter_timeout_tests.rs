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

/// The classification must not depend on the random port: the same stalled post to every port
/// whose digits read as a status code (#732).
#[test]
fn the_stalled_post_classifier_does_not_depend_on_the_port() {
    for code in ["401", "402", "403", "429", "500", "502", "503", "504"] {
        let text = format!(
            "OpenRouter API request failed: error sending request for url (http://127.0.0.1:{code}/chat): operation timed out"
        );
        assert!(is_retryable_for_chain(&text), "{text}");
    }
}
