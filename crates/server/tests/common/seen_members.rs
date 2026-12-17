//! Fill `seen_members` on a node decision the way the app does, for the end to end tests.

#![allow(dead_code)]

/// Percent-encode one query value (node ids hold `:` and `/`).
fn query_value(raw: &str) -> String {
    raw.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Fill `seen_members` on a node decision the way the app does (#1215): read the node's sites
/// through the review route, every page, and send their keys. A site decision, or a body that
/// already carries a list, is returned as it came.
pub async fn with_seen_members(
    app: &axum::Router,
    decisions_uri: &str,
    mut body: serde_json::Value,
) -> serde_json::Value {
    use tower::ServiceExt;
    let Some(node) = body["scope"]["node"].as_str().map(str::to_string) else {
        return body;
    };
    if !body["seen_members"].is_null() {
        return body;
    }
    // The review route lists the sites of the tree's own nodes. A Fix or a place is not one of
    // them, and the app does not decide one from a list of sites: a test that decides one sends
    // the list itself.
    if node.starts_with("fix:") || node.starts_with("place:") {
        return body;
    }
    let base = decisions_uri.trim_end_matches("/decisions");
    let mut seen: Vec<serde_json::Value> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut uri = format!("{base}/review/sites?node={}", query_value(&node));
        if let Some(c) = &cursor {
            uri.push_str(&format!("&cursor={}", query_value(c)));
        }
        let resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri(uri)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        if resp.status() != axum::http::StatusCode::OK {
            // An unknown node: send an empty list; the route refuses the node first.
            break;
        }
        let bytes = http_body_util::BodyExt::collect(resp.into_body())
            .await
            .unwrap()
            .to_bytes();
        let page: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for row in page["rows"].as_array().unwrap() {
            seen.push(serde_json::json!({
                "key": row["site_key"].as_str().unwrap(),
                "held": !row["held"].is_null(),
            }));
        }
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    body["seen_members"] = serde_json::json!(seen);
    body
}

/// `body` with the list of members the screen showed set to `members`, each with its held flag.
pub fn with_members(
    mut body: serde_json::Value,
    members: Vec<camerata_api_types::decisions::SeenMember>,
) -> serde_json::Value {
    body["seen_members"] = serde_json::to_value(members).unwrap();
    body
}

/// `body` with the list of member keys the screen showed, none of them held.
pub fn with_list(body: serde_json::Value, members: Vec<String>) -> serde_json::Value {
    let members: Vec<camerata_api_types::decisions::SeenMember> = members
        .into_iter()
        .map(|key| camerata_api_types::decisions::SeenMember { key, held: false })
        .collect();
    with_members(body, members)
}
