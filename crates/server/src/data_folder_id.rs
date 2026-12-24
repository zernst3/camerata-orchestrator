//! The id of the data folder this server runs on, so that a request can say which folder it is for.
//!
//! Project ids count from `proj-1` in every data folder, so a project's id does not tell two folders
//! apart. The id is random and stays in a file in the folder; a folder from before there was one
//! gets it at the next start. Every answer carries it ([`DATA_FOLDER_HEADER`]) and never the
//! folder's path. A request that names another folder is refused before its handler runs. One that
//! names none (the command line, a script) is served as before.
//!
//! A folder that cannot keep the file (a full or read-only disk) goes by a name made from its path
//! until it can. It answers to that name afterwards too: a window opened meanwhile still has a draft
//! to save.

use std::path::Path;

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::{DATA_FOLDER_HEADER, NO_DATA_FOLDER, OTHER_DATA_FOLDER};
use sha2::{Digest, Sha256};

const FILE: &str = "folder-id";

/// What a data folder answers to: the name it gives out, then the one made from its path.
pub(crate) type Names = [HeaderValue; 2];

/// The names of `folder`. Its id is made and saved when it has none.
pub(crate) fn names_of(folder: &Path) -> Names {
    let id = of(folder);
    let path = folder.canonicalize().unwrap_or_else(|_| folder.into());
    let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let by_path = hash[..16].iter().map(|b| format!("{b:02x}")).collect();
    [id.unwrap_or_else(|| String::clone(&by_path)), by_path].map(name)
}

/// The names of a server that has no data folder.
pub(crate) fn no_folder() -> Names {
    [NO_DATA_FOLDER, NO_DATA_FOLDER].map(HeaderValue::from_static)
}

fn name(hex: String) -> HeaderValue {
    HeaderValue::try_from(hex).unwrap_or(HeaderValue::from_static(NO_DATA_FOLDER))
}

/// The id of `folder`, made and saved when it has none. `None`, with a line in the log, when it
/// can be neither read nor saved: an id that is another one after a restart would refuse the
/// folder's own drafts.
fn of(folder: &Path) -> Option<String> {
    let path = folder.join(FILE);
    let id = match std::fs::read(&path) {
        Ok(saved) => valid(&saved).map_or_else(|| make(folder, &path), Ok),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => make(folder, &path),
        Err(e) => Err(e),
    };
    id.map_err(|e| tracing::warn!("the data folder has no id ({}): {e}", path.display()))
        .ok()
}

/// What the file holds, unless it was cut off or is something else.
fn valid(saved: &[u8]) -> Option<String> {
    let id = std::str::from_utf8(saved).ok()?.trim();
    let whole = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    whole.then(|| id.to_string())
}

fn make(folder: &Path, path: &Path) -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all(folder)?;
    crate::run_store::write_atomic(path, id.as_bytes())?;
    Ok(id)
}

/// The layer: refuse a request for another data folder, and put the first of `own` on every answer.
pub(crate) async fn guard(own: Names, req: Request, next: Next) -> Response {
    let named = req.headers().get(DATA_FOLDER_HEADER);
    let mut answer = if named.is_some_and(|named| !own.contains(named)) {
        let refusal = serde_json::json!({
            "ok": false,
            "code": OTHER_DATA_FOLDER,
            "message": "This server uses another data folder than the one this window was opened \
                        on. Nothing was changed. If this stays, close the window and open it again.",
        });
        (StatusCode::CONFLICT, Json(refusal)).into_response()
    } else {
        next.run(req).await
    };
    let [id, _] = own;
    answer.headers_mut().insert(DATA_FOLDER_HEADER, id);
    answer
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    use super::*;
    use crate::AppState;

    const OURS: &str = "0123456789abcdef0123456789abcdef";
    const THEIRS: &str = "ffffffffffffffffffffffffffffffff";
    const BY_PATH: &str = "dddddddddddddddddddddddddddddddd";

    #[test]
    fn a_folder_from_before_there_was_an_id_gets_one_and_keeps_it_and_everything_else() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("projects.json"), "[]").unwrap();
        let id = of(folder.path()).expect("an id");
        assert_eq!(of(folder.path()).as_ref(), Some(&id), "after a restart");
        let projects = std::fs::read_to_string(folder.path().join("projects.json")).unwrap();
        assert_eq!(projects, "[]");
        let mut names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, [FILE, "projects.json"]);
        let other = tempfile::tempdir().unwrap();
        assert_ne!(of(other.path()), Some(id));
    }

    #[test]
    fn a_file_that_was_cut_off_is_written_again() {
        let folder = tempfile::tempdir().unwrap();
        for broken in ["", "0123", "32 letters that are not an id, x"] {
            std::fs::write(folder.path().join(FILE), broken).unwrap();
            let id = of(folder.path()).expect("an id");
            assert_eq!(id.len(), 32, "{broken}");
            assert_ne!(id, broken);
            assert_eq!(of(folder.path()), Some(id), "{broken}");
        }
    }

    #[test]
    fn a_folder_that_cannot_keep_an_id_has_none() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(FILE)).unwrap();
        assert_eq!(of(folder.path()), None);
    }

    /// A window opened while the disk was full has a draft to save after the disk is free again.
    #[test]
    fn a_folder_that_could_not_keep_an_id_answers_to_its_first_name_afterwards() {
        let folder = tempfile::tempdir().unwrap();
        let in_the_way = folder.path().join(FILE);
        std::fs::create_dir(&in_the_way).unwrap();
        let [first, _] = names_of(folder.path());
        assert_ne!(first, NO_DATA_FOLDER);
        let path = folder.path().to_str().unwrap();
        assert!(!path.contains(first.to_str().unwrap()));
        assert_eq!(names_of(folder.path())[0], first, "after a restart");

        std::fs::remove_dir(&in_the_way).unwrap();
        let names = names_of(folder.path());
        assert_ne!(names[0], first, "it has an id of its own now");
        assert!(names.contains(&first));
        let other = tempfile::tempdir().unwrap();
        assert!(!names_of(other.path()).contains(&first));
    }

    /// `body` posted to `uri` for the folder `named`, on the server of the folder `own`.
    async fn post(
        state: &AppState,
        own: Option<&str>,
        named: Option<&str>,
        uri: &str,
        body: &Value,
    ) -> (StatusCode, Option<String>, Value) {
        let mut request = Request::post(uri)
            .header("host", "127.0.0.1")
            .header("content-type", "application/json");
        if let Some(named) = named {
            request = request.header(DATA_FOLDER_HEADER, named);
        }
        let request = request.body(Body::from(body.to_string())).unwrap();
        let own = own.map_or_else(no_folder, |id| {
            [id, BY_PATH].map(|name| HeaderValue::from_str(name).unwrap())
        });
        let answer = crate::router_listening_on(state.clone(), None, own)
            .oneshot(request)
            .await
            .unwrap();
        let status = answer.status();
        let id = answer.headers().get(DATA_FOLDER_HEADER);
        let id = id.map(|id| id.to_str().unwrap().to_string());
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or_default();
        (status, id, body)
    }

    /// Both folders have this project, and it is open in both.
    #[tokio::test]
    async fn a_write_for_another_folder_is_refused_and_changes_nothing() {
        let state = AppState::seeded();
        let id = state.projects.create("Acme", vec![]).unwrap().id;
        state.projects.set_active(&id);
        let kept = json!({ "viewed_repo": "ours" });
        state.draft.save(&id, kept.clone());
        let theirs = json!({ "viewed_repo": "theirs" });
        for uri in [
            format!("/api/onboard/draft?project_id={id}"),
            format!("/api/onboard/draft/clear?project_id={id}"),
            format!("/api/projects/{id}/decisions"),
            format!("/api/projects/{id}/decisions/d1/revoke"),
            format!("/api/projects/{id}/standards"),
            format!("/api/projects/{id}/reset-onboarding"),
            "/api/onboard/complete".to_string(),
        ] {
            // Neither a server without a folder nor a window that was given no id is a way round.
            for (own, named) in [
                (Some(OURS), THEIRS),
                (None, THEIRS),
                (Some(OURS), NO_DATA_FOLDER),
            ] {
                let (status, given, answer) = post(&state, own, Some(named), &uri, &theirs).await;
                assert_eq!(status, StatusCode::CONFLICT, "{uri}");
                assert_eq!(answer["code"], OTHER_DATA_FOLDER, "{uri}");
                assert_eq!(answer["ok"], false);
                let said = answer["message"].as_str().unwrap();
                assert!(said.contains("Nothing was changed. If this stays, close the window"));
                assert_eq!(given.as_deref(), own.or(Some(NO_DATA_FOLDER)));
                assert_eq!(state.draft.load(&id), Some(kept.clone()), "{uri}");
            }
            // The app's own window, and a caller that names no folder, reach the route.
            for named in [Some(OURS), Some(BY_PATH), None] {
                let (_, given, answer) = post(&state, Some(OURS), named, &uri, &theirs).await;
                assert_ne!(answer["code"], OTHER_DATA_FOLDER, "{uri}");
                assert_eq!(given.as_deref(), Some(OURS));
                if uri.contains("/draft") || uri.contains("onboarding") {
                    assert_eq!(answer["ok"], true, "{uri}: {answer}");
                    assert_ne!(state.draft.load(&id), Some(kept.clone()), "{uri}");
                }
                state.draft.save(&id, kept.clone());
            }
        }
    }
}
