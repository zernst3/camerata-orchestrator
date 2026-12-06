//! The re-fetch's network steps on a machine with NO git (#587).
//!
//! A real remote is HTTPS, so these tests serve a gitoxide-made repository over git's smart HTTP
//! protocol from a small server inside the test (plain HTTP on 127.0.0.1: no network, no git on
//! either side). The test that matters runs again in a child process whose `PATH` is empty, so
//! not one `git` binary can be found.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

/// The marker the child process is started with, so the test knows it is the child.
const EMPTY_PATH_CHILD: &str = "CAMERATA_TEST_EMPTY_PATH_CHILD";

/// In the parent: run the test `name` again in a child whose `PATH` is empty (and whose home holds
/// no git configuration, so there is no git identity either) and require that it
/// ran exactly that one test and passed. Returns `true` in the parent (the caller returns) and
/// `false` in the child (the caller tests).
pub(crate) fn delegated_to_empty_path_child(name: &str) -> bool {
    if std::env::var_os(EMPTY_PATH_CHILD).is_some() {
        return false;
    }
    // A machine with no git has no git configuration either: no identity, no global or system
    // config. The child gets an empty home and none of the variables that would supply one.
    let home = tempfile::TempDir::new().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env("PATH", "")
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // The child's own state folder, so it can never resolve the real one of the machine.
        .env("CAMERATA_STATE_DIR", home.path().join("state"))
        .env(EMPTY_PATH_CHILD, "1");
    for (key, _) in std::env::vars_os() {
        let key_text = key.to_string_lossy();
        if key_text.starts_with("GIT_CONFIG")
            || key_text.starts_with("GIT_AUTHOR_")
            || key_text.starts_with("GIT_COMMITTER_")
            || key_text == "EMAIL"
        {
            child.env_remove(&key);
        }
    }
    child.env("GIT_CONFIG_NOSYSTEM", "1");
    let out = child.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the empty PATH child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    true
}

/// In the child: prove there is no git to start.
pub(crate) fn assert_no_git_on_path() {
    assert!(
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err(),
        "the child must not be able to start git"
    );
}

fn signature() -> gix::actor::Signature {
    gix::actor::Signature {
        name: "acme".into(),
        email: "acme@example.com".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    }
}

/// A bare repository made with gitoxide: `main` has `commits` commits (each changes `a.txt`) and
/// `side-branch` points at the first. Returns every commit id, oldest first.
pub(crate) fn gix_remote(dir: &Path, commits: usize) -> Vec<gix::ObjectId> {
    let repo = gix::init_bare(dir).unwrap();
    let mut ids: Vec<gix::ObjectId> = Vec::new();
    for i in 1..=commits {
        let blob = repo.write_blob(format!("{i}\n")).unwrap().detach();
        let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
        editor
            .upsert("a.txt", gix::objs::tree::EntryKind::Blob, blob)
            .unwrap();
        let tree = editor.write().unwrap().detach();
        let (mut t1, mut t2) = (
            gix::date::parse::TimeBuf::default(),
            gix::date::parse::TimeBuf::default(),
        );
        let sig = signature();
        let id = repo
            .commit_as(
                sig.to_ref(&mut t1),
                sig.to_ref(&mut t2),
                "refs/heads/main",
                format!("commit {i}"),
                tree,
                ids.last().copied(),
            )
            .unwrap()
            .detach();
        ids.push(id);
    }
    repo.reference(
        "refs/heads/side-branch",
        ids[0],
        gix::refs::transaction::PreviousValue::Any,
        "acme side",
    )
    .unwrap();
    ids
}

/// A bare repository made with gitoxide holding `files` in one commit on `main`. Returns the
/// commit id.
pub(crate) fn gix_remote_with_files(dir: &Path, files: &[(&str, &str)]) -> gix::ObjectId {
    let repo = gix::init_bare(dir).unwrap();
    let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
    for (path, text) in files {
        let blob = repo.write_blob(*text).unwrap().detach();
        editor
            .upsert(*path, gix::objs::tree::EntryKind::Blob, blob)
            .unwrap();
    }
    let tree = editor.write().unwrap().detach();
    let (mut t1, mut t2) = (
        gix::date::parse::TimeBuf::default(),
        gix::date::parse::TimeBuf::default(),
    );
    let sig = signature();
    repo.commit_as(
        sig.to_ref(&mut t1),
        sig.to_ref(&mut t2),
        "refs/heads/main",
        "acme files",
        tree,
        None::<gix::ObjectId>,
    )
    .unwrap()
    .detach()
}

fn pkt(data: &[u8]) -> Vec<u8> {
    let mut v = format!("{:04x}", data.len() + 4).into_bytes();
    v.extend_from_slice(data);
    v
}

/// A zlib stream with stored (uncompressed) deflate blocks: what a pack entry needs, no codec.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![&[][..]]
    } else {
        data.chunks(65_535).collect()
    };
    for (i, chunk) in chunks.iter().enumerate() {
        out.push(u8::from(i + 1 == chunks.len()));
        let n = u16::try_from(chunk.len()).unwrap();
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&(!n).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// A version 2 pack of every object in `repo`, none of them deltified.
fn pack_of_everything(repo: &gix::Repository) -> Vec<u8> {
    let ids: Vec<gix::ObjectId> = repo
        .objects
        .iter()
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    let mut out = b"PACK".to_vec();
    out.extend_from_slice(&2u32.to_be_bytes());
    out.extend_from_slice(&u32::try_from(ids.len()).unwrap().to_be_bytes());
    for id in ids {
        let object = repo.find_object(id).unwrap();
        let kind: u8 = match object.kind {
            gix::objs::Kind::Commit => 1,
            gix::objs::Kind::Tree => 2,
            gix::objs::Kind::Blob => 3,
            gix::objs::Kind::Tag => 4,
        };
        let mut size = object.data.len();
        let mut byte = (kind << 4) | u8::try_from(size & 0x0f).unwrap();
        size >>= 4;
        while size > 0 {
            out.push(byte | 0x80);
            byte = u8::try_from(size & 0x7f).unwrap();
            size >>= 7;
        }
        out.push(byte);
        out.extend(zlib_stored(&object.data));
    }
    let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha1);
    hasher.update(&out);
    out.extend_from_slice(hasher.try_finalize().unwrap().as_slice());
    out
}

/// Read one HTTP/1.1 request: the target and the body (plain or chunked).
fn read_request(stream: &std::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let target = line.split_whitespace().nth(1)?.to_string();
    let (mut length, mut chunked) = (0usize, false);
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(v) = header.strip_prefix("content-length:") {
            length = v.trim().parse().ok()?;
        }
        if header.starts_with("transfer-encoding:") && header.contains("chunked") {
            chunked = true;
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size).ok()?;
            let n = usize::from_str_radix(size.trim(), 16).ok()?;
            let mut chunk = vec![0; n + 2];
            reader.read_exact(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
    } else {
        body.resize(length, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some((target, body))
}

/// Serve the bare repository at `repo_dir` over git's smart HTTP protocol (version 1, which every
/// client still speaks), or answer every request with `status` when it is not 200. Returns the
/// clone URL. The server thread lives until the test process ends.
pub(crate) fn serve_smart_http(repo_dir: PathBuf, status: u16) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((target, body)) = read_request(&stream) else {
                continue;
            };
            let repo = gix::open(&repo_dir).unwrap();
            let (code, content_type, payload) = if status != 200 {
                (status, "text/plain", b"refused".to_vec())
            } else if target.contains("/info/refs") {
                let head = repo
                    .find_reference("refs/heads/main")
                    .unwrap()
                    .id()
                    .detach();
                let mut v = pkt(b"# service=git-upload-pack\n");
                v.extend_from_slice(b"0000");
                v.extend(pkt(format!(
                    "{head} HEAD\0multi_ack_detailed side-band-64k symref=HEAD:refs/heads/main \
                     allow-tip-sha1-in-want allow-reachable-sha1-in-want agent=acme-fake/1\n"
                )
                .as_bytes()));
                for r in repo.references().unwrap().all().unwrap() {
                    let r = r.unwrap();
                    v.extend(pkt(
                        format!("{} {}\n", r.id(), r.name().as_bstr()).as_bytes()
                    ));
                }
                v.extend_from_slice(b"0000");
                (200, "application/x-git-upload-pack-advertisement", v)
            } else {
                let mut v = pkt(b"NAK\n");
                if body.windows(9).any(|w| w == b"0009done\n") {
                    for chunk in pack_of_everything(&repo).chunks(65_000) {
                        let mut band = vec![1u8];
                        band.extend_from_slice(chunk);
                        v.extend(pkt(&band));
                    }
                    v.extend_from_slice(b"0000");
                }
                (200, "application/x-git-upload-pack-result", v)
            };
            let reason = match code {
                200 => "OK",
                401 => "Unauthorized",
                403 => "Forbidden",
                _ => "Not Found",
            };
            let auth = if code == 401 {
                "WWW-Authenticate: Basic realm=\"acme\"\r\n"
            } else {
                ""
            };
            let head = format!(
                "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n{auth}\r\n",
                payload.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&payload);
            let _ = stream.flush();
        }
    });
    format!("http://127.0.0.1:{port}/acme/app.git")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn the_refetch_clones_probes_and_fetches_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "client_source::remote::no_git_tests::the_refetch_clones_probes_and_fetches_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let ids = gix_remote(&tmp.path().join("remote.git"), 4);
    let url = serve_smart_http(tmp.path().join("remote.git"), 200);
    let rt = runtime();

    // The probe: the remote's default branch and its head.
    let head = rt.block_on(probe_remote_from(&url, "acme/app", ""));
    assert_eq!(
        head,
        Ok(RemoteHead {
            default_branch: Some("main".to_string()),
            head_sha: ids[3].to_string(),
        })
    );

    // The full clone: every commit, every branch, a checkout, and origin is the clean URL.
    let dest = tmp.path().join("clone");
    assert_eq!(
        rt.block_on(clone_full_from(&url, "acme/app", &dest, "")),
        Ok(())
    );
    let clone = gix::open(&dest).unwrap();
    let walked = clone
        .rev_walk([clone.head_id().unwrap().detach()])
        .all()
        .unwrap()
        .count();
    assert_eq!(walked, 4, "the whole history, not a shallow copy");
    assert!(!dest.join(".git").join("shallow").exists());
    assert!(clone
        .try_find_reference("refs/remotes/origin/side-branch")
        .unwrap()
        .is_some());
    assert_eq!(std::fs::read_to_string(dest.join("a.txt")).unwrap(), "4\n");
    let config = std::fs::read_to_string(dest.join(".git").join("config")).unwrap();
    assert!(
        config.contains("url = https://github.com/acme/app.git"),
        "{config}"
    );
    assert!(
        config.contains("fetch = +refs/heads/*:refs/remotes/origin/*"),
        "{config}"
    );

    // One commit by id, into a repository that does not have it.
    let lone = tmp.path().join("lone");
    gix::init(&lone).unwrap();
    let wanted = ids[3].to_string();
    assert!(rt.block_on(fetch_commit_from(&lone, &url, &wanted, "acme/app", "")));
    assert!(gix::open(&lone).unwrap().has_object(ids[3]));
}

#[test]
fn a_refused_remote_is_classified_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "client_source::remote::no_git_tests::a_refused_remote_is_classified_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    gix_remote(&tmp.path().join("remote.git"), 1);
    let rt = runtime();

    let unauthorized = serve_smart_http(tmp.path().join("remote.git"), 401);
    assert_eq!(
        rt.block_on(probe_remote_from(&unauthorized, "acme/app", "")),
        Err(RefetchError::AuthFailed)
    );
    let missing = serve_smart_http(tmp.path().join("remote.git"), 404);
    assert_eq!(
        rt.block_on(probe_remote_from(&missing, "acme/app", "")),
        Err(RefetchError::RepoNotFound)
    );
    let dest = tmp.path().join("clone");
    assert_eq!(
        rt.block_on(clone_full_from(&missing, "acme/app", &dest, "")),
        Err(RefetchError::RepoNotFound)
    );
    assert!(!rt.block_on(fetch_commit_from(
        &tmp.path().join("remote.git"),
        &missing,
        &"a".repeat(40),
        "acme/app",
        ""
    )));
}

#[test]
fn a_gitoxide_failure_never_echoes_the_token() {
    // A URL that carries the token, as the authed GitHub URL does. Whatever gitoxide says about
    // it is redacted before it is classified or shown.
    let tmp = tempfile::TempDir::new().unwrap();
    gix_remote(&tmp.path().join("remote.git"), 1);
    let plain = serve_smart_http(tmp.path().join("remote.git"), 404);
    let secret = "ghp_SECRETSECRETSECRETSECRETSECRET123456";
    let authed = plain.replace("http://", &format!("http://x-access-token:{secret}@"));
    let rt = runtime();
    let probe = rt.block_on(probe_remote_from(&authed, "acme/app", secret));
    assert!(probe.is_err(), "{probe:?}");
    assert!(!format!("{probe:?}").contains(secret), "{probe:?}");
    let clone = rt.block_on(clone_full_from(
        &authed,
        "acme/app",
        &tmp.path().join("clone"),
        secret,
    ));
    assert!(clone.is_err(), "{clone:?}");
    assert!(!format!("{clone:?}").contains(secret), "{clone:?}");
}
