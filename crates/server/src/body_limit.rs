//! Request body limits for the routes that carry a whole review (#1579).
//!
//! axum refuses any body over 2 MB by default, with a bare `413` and no words. The onboarding
//! draft of a large inspection is far over that, so it was never saved and the review log and the
//! review view state were lost on every reopen. The routes here each get their own explicit
//! limit, sized from the body an inspection of 20,000 heavy findings makes (the arithmetic is
//! on each limit below and in docs/TECHNICAL.md, "Request body limits"), never an unbounded body.
//! A body over the limit is refused with `413` and a message naming what it is, its size and the
//! limit, so the screen can say why it was not saved.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use axum::Json;
use futures::StreamExt;

/// One mebibyte. The messages call it "MB".
pub const MIB: usize = 1024 * 1024;

/// The inspection the limits are sized for, in findings, each at the heavy end of the row budgets
/// below. It is not the largest one supported: findings average under half that size, so an ordinary
/// inspection of 30,000 fits too, and one that does not is refused in words.
pub const LARGEST_INSPECTION_FINDINGS: usize = 20_000;
/// One finding as JSON at the heavy end: a 600 character detail, a 500 character fix, a 200
/// character snippet, long paths and every optional field present (`a_heavy_finding_fits_its_budget`
/// checks it against the real type). The sample inspection fixture's findings average under 800.
pub const FINDING_BYTES: usize = 2 * 1024;
/// One disposition as JSON with its site key: state, bucket and a reviewer's reason.
pub const DECISION_BYTES: usize = 512;
/// One review-log row as JSON with its site key: who, when and how long.
pub const REVIEW_ROW_BYTES: usize = 256;

/// One route's explicit limit and what its body is called in the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyLimit {
    /// The largest body accepted, in bytes.
    pub bytes: usize,
    /// What the body is, for the message ("The review draft is ...").
    pub what: &'static str,
    /// "is" or "are", as [`Self::what`] needs.
    pub verb: &'static str,
    /// The end of the refusal: what the limit is for and what became of the body.
    pub ending: &'static str,
}

/// The [`BodyLimit::ending`] of a body that is itself what is saved.
pub const ONE_SAVE: &str = "for one save. It was not saved.";
/// The [`BodyLimit::ending`] of a body a request works from (an export, a plan).
pub const ONE_REQUEST: &str = "for one request. Nothing was changed.";

/// `POST /api/onboard/draft`. The draft holds the scan and the review (two copies of every
/// finding), each row's decision state and its review-log row:
/// 20,000 x (2 x 2,048 + 512 + 256) = 97,280,000 bytes (92.8 MB), plus 1 MB for the selections,
/// custom rules and view state, rounded up to 96 MB.
pub const DRAFT: BodyLimit = BodyLimit {
    bytes: 96 * MIB,
    what: "The review draft",
    verb: "is",
    ending: ONE_SAVE,
};

/// The routes whose body is the reviewer's dispositions, one per finding (the audit report, the
/// product export, the remediation plan and create, a decision-store migration):
/// 20,000 x 512 = 10,240,000 bytes (9.8 MB), plus 1 MB for the options, rounded up to 16 MB.
pub const DISPOSITIONS: BodyLimit = BodyLimit {
    bytes: 16 * MIB,
    what: "The review decisions",
    verb: "are",
    ending: ONE_REQUEST,
};

/// `POST /api/onboard/ignore`: the findings to record as baseline suppressions, at most every
/// finding of one inspection: 20,000 x 2,048 = 40,960,000 bytes (39.1 MB), plus 1 MB for the
/// reason, rounded up to 48 MB.
pub const IGNORED_FINDINGS: BodyLimit = BodyLimit {
    bytes: 48 * MIB,
    what: "The findings to ignore",
    verb: "are",
    ending: ONE_REQUEST,
};

/// `route` with `limit` applied: axum's own limit raised to it (so the handler's `Json` reads the
/// whole body) and [`guard`] in front, which refuses a larger body by name.
pub fn limited<S>(route: MethodRouter<S>, limit: BodyLimit) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    route
        .layer(DefaultBodyLimit::max(limit.bytes))
        .layer(axum::middleware::from_fn_with_state(limit, guard))
}

/// Refuse a body over `limit` before the handler sees it. A declared `Content-Length` over the
/// limit is refused before any of the body is read. A body with no declared length is counted as
/// it arrives and refused once it passes the limit; under it, the bytes read are handed on whole.
pub async fn guard(State(limit): State<BodyLimit>, request: Request, next: Next) -> Response {
    let declared = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if let Some(size) = declared {
        if size > limit.bytes as u64 {
            return too_large(limit, Some(size));
        }
    }
    let (parts, body) = request.into_parts();
    let mut stream = body.into_data_stream();
    let mut read: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "ok": false,
                        "code": "body_unreadable",
                        "message": format!("{} could not be read ({e}).", limit.what),
                    })),
                )
                    .into_response();
            }
        };
        if read.len() + chunk.len() > limit.bytes {
            return too_large(limit, None);
        }
        read.extend_from_slice(&chunk);
    }
    next.run(Request::from_parts(parts, Body::from(read))).await
}

/// Why a body over `limit` is refused; `size` is its declared size when it had one.
pub fn refusal_message(limit: BodyLimit, size: Option<u64>) -> String {
    match size {
        Some(size) => format!(
            "{} {} {}, over the limit of {} {}",
            limit.what,
            limit.verb,
            size_words(size),
            size_words(limit.bytes as u64),
            limit.ending
        ),
        None => format!(
            "{} {} over the limit of {} {}",
            limit.what,
            limit.verb,
            size_words(limit.bytes as u64),
            limit.ending
        ),
    }
}

/// The `413` for a body over `limit`; `size` is its declared size when it had one.
fn too_large(limit: BodyLimit, size: Option<u64>) -> Response {
    let message = refusal_message(limit, size);
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({
            "ok": false,
            "code": "body_too_large",
            "message": message,
            "limit_bytes": limit.bytes,
            "size_bytes": size,
        })),
    )
        .into_response()
}

/// A size in words: whole or one-decimal MB from a tenth of a MB up, else bytes with separators.
pub fn size_words(bytes: u64) -> String {
    let mib = MIB as u64;
    if bytes >= mib / 10 {
        if bytes.is_multiple_of(mib) {
            format!("{} MB", bytes / mib)
        } else {
            format!("{:.1} MB", bytes as f64 / mib as f64)
        }
    } else {
        format!("{} bytes", thousands(bytes))
    }
}

/// `1234567` as `1,234,567`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
