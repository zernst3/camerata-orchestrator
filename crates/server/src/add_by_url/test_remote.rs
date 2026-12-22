//! A git remote the test itself serves, on a loopback port: no network, no github.com (#1186).
//!
//! It speaks the smart HTTP protocol by running `git http-backend` for each request, so the
//! clone under test goes through the same HTTP client path it uses against GitHub. In private
//! mode it answers `401` unless the request carries `Authorization: Basic` with the made-up
//! token as the password, the way GitHub answers an anonymous request for a private repository.
//! It records every request (the request line, and the `Authorization` header apart from it) so
//! a test can show where the token travelled, and that it travelled nowhere else.
//!
//! Built only for tests and for the `test-support` feature (the whole-app click-through serves a
//! remote from the test process); the product never has it.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use base64::Engine as _;

/// Who may read the repositories.
#[derive(Debug, Clone)]
pub enum Access {
    /// Anyone.
    Public,
    /// Only a request whose Basic-auth password is exactly this token.
    Token(String),
}

/// What goes wrong on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The pack request (the second one) gets no answer: the connection is closed.
    DropThePackRequest,
    /// Every request is answered with a redirect to the same path on this port of the machine.
    RedirectTo(u16),
}

/// One request the remote received.
#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    /// The path and query, exactly as sent (where a token in a URL would show).
    pub target: String,
    /// The `Authorization` header's value, kept apart from the rest.
    pub authorization: Option<String>,
    /// Every other header line.
    pub other_headers: String,
}

struct Inner {
    root: PathBuf,
    access: Access,
    log: Mutex<Vec<RecordedRequest>>,
    fault: Mutex<Fault>,
    stop: AtomicBool,
}

/// The running remote. Dropping it stops it.
pub struct TestRemote {
    inner: Arc<Inner>,
    addr: SocketAddr,
    thread: Option<JoinHandle<()>>,
    _root: tempfile::TempDir,
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

impl TestRemote {
    pub fn start(access: Access) -> Self {
        let root = tempfile::tempdir().expect("a folder for the test remote");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let addr = listener.local_addr().expect("its address");
        let inner = Arc::new(Inner {
            root: root.path().join("repos"),
            access,
            log: Mutex::new(Vec::new()),
            fault: Mutex::new(Fault::None),
            stop: AtomicBool::new(false),
        });
        std::fs::create_dir_all(&inner.root).expect("the repos folder");
        let served = Arc::clone(&inner);
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if served.stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let conn = Arc::clone(&served);
                std::thread::spawn(move || {
                    let _ = serve(&conn, stream);
                });
            }
        });
        Self {
            inner,
            addr,
            thread: Some(thread),
            _root: root,
        }
    }

    /// Serve `owner/name` with one commit holding `files`, on `main`.
    pub fn add_repo(&self, owner: &str, name: &str, files: &[(&str, &str)]) {
        let work = tempfile::tempdir().expect("a work folder");
        git(work.path(), &["init", "-q", "-b", "main"]);
        for (path, text) in files {
            let file = work.path().join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).expect("a folder");
            }
            std::fs::write(&file, text).expect("a file");
        }
        git(work.path(), &["add", "-A"]);
        git(
            work.path(),
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "first",
            ],
        );
        let bare = self.inner.root.join(owner).join(format!("{name}.git"));
        std::fs::create_dir_all(bare.parent().expect("an owner folder")).expect("owner folder");
        git(
            work.path(),
            &["clone", "-q", "--bare", ".", &bare.to_string_lossy()],
        );
    }

    /// Add one more commit to the served `owner/name`: `path` now holds `text` on `main`. For a
    /// test that updates a clone it already has.
    pub fn add_commit(&self, owner: &str, name: &str, path: &str, text: &str) {
        let bare = self.inner.root.join(owner).join(format!("{name}.git"));
        let work = tempfile::tempdir().expect("a work folder");
        git(
            work.path(),
            &["clone", "-q", &bare.to_string_lossy(), "work"],
        );
        let tree = work.path().join("work");
        let file = tree.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).expect("a folder");
        }
        std::fs::write(&file, text).expect("a file");
        git(&tree, &["add", "-A"]);
        git(
            &tree,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-q",
                "-m",
                "next",
            ],
        );
        git(&tree, &["push", "-q", "origin", "main"]);
    }

    /// Serve `owner/name` with no commits.
    pub fn add_empty_repo(&self, owner: &str, name: &str) {
        let bare = self.inner.root.join(owner).join(format!("{name}.git"));
        std::fs::create_dir_all(&bare).expect("a repo folder");
        git(&bare, &["init", "-q", "--bare", "-b", "main"]);
    }

    /// The tokenless address of `owner/name` on this remote.
    pub fn url(&self, owner: &str, name: &str) -> String {
        format!("http://{}/{owner}/{name}.git", self.addr)
    }

    /// The port this remote listens on.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn set_fault(&self, fault: Fault) {
        *self.inner.fault.lock().expect("fault lock") = fault;
    }

    /// Every request received so far, oldest first.
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.inner.log.lock().expect("log lock").clone()
    }

    /// Stop serving: the port refuses connections afterwards (a network failure).
    pub fn stop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        // Wake the accept loop so it sees the flag and drops the listener.
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for TestRemote {
    fn drop(&mut self) {
        self.stop();
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// The request line, the headers and the body of one request.
type ParsedRequest = (String, Vec<(String, String)>, Vec<u8>);

fn read_request(stream: &mut TcpStream) -> std::io::Result<ParsedRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            break i;
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut body = buf[head_end + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    if header("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        // Read until the terminating zero-size chunk, then decode.
        while find(&body, b"0\r\n\r\n").is_none() {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body = dechunk(&body);
    } else if let Some(length) = header("content-length").and_then(|v| v.parse::<usize>().ok()) {
        while body.len() < length {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(length);
    }
    Ok((request_line, headers, body))
}

fn dechunk(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(i) = find(rest, b"\r\n") {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&rest[..i]).trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = i + 2;
        if rest.len() < start + size {
            break;
        }
        out.extend_from_slice(&rest[start..start + size]);
        rest = rest.get(start + size + 2..).unwrap_or(&[]);
    }
    out
}

fn respond(stream: &mut TcpStream, status: &str, headers: &[(String, String)], body: &[u8]) {
    let mut head = format!("HTTP/1.1 {status}\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn authorized(access: &Access, authorization: Option<&str>) -> bool {
    match access {
        Access::Public => true,
        Access::Token(token) => authorization
            .and_then(|v| v.strip_prefix("Basic "))
            .and_then(|b| {
                base64::engine::general_purpose::STANDARD
                    .decode(b.trim())
                    .ok()
            })
            .and_then(|b| String::from_utf8(b).ok())
            .is_some_and(|pair| {
                pair.split_once(':')
                    .is_some_and(|(_, password)| password == token)
            }),
    }
}

fn serve(inner: &Inner, mut stream: TcpStream) -> std::io::Result<()> {
    let (request_line, headers, body) = read_request(&mut stream)?;
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let authorization = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .map(|(_, v)| v.clone());
    inner.log.lock().expect("log lock").push(RecordedRequest {
        method: method.clone(),
        target: target.clone(),
        authorization: authorization.clone(),
        other_headers: headers
            .iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("authorization"))
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n"),
    });
    let fault = *inner.fault.lock().expect("fault lock");
    if let Fault::RedirectTo(port) = fault {
        let there = format!("http://127.0.0.1:{port}{target}");
        respond(&mut stream, "302 Found", &[("Location".into(), there)], b"");
        return Ok(());
    }
    if !authorized(&inner.access, authorization.as_deref()) {
        respond(
            &mut stream,
            "401 Unauthorized",
            &[(
                "WWW-Authenticate".into(),
                "Basic realm=\"test remote\"".into(),
            )],
            b"Authentication required",
        );
        return Ok(());
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    // `/owner/name.git/<rest>`: the repository must be one this remote serves.
    let repo_end = path.find(".git/").map(|i| i + 4);
    let served = repo_end.is_some_and(|end| {
        inner
            .root
            .join(path[1..end].trim_start_matches('/'))
            .is_dir()
    });
    if !served {
        respond(&mut stream, "404 Not Found", &[], b"Repository not found.");
        return Ok(());
    }
    if fault == Fault::DropThePackRequest && method == "POST" {
        let _ = stream.shutdown(Shutdown::Both);
        return Ok(());
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let mut child = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .arg("http-backend")
        .env("GIT_PROJECT_ROOT", &inner.root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("REQUEST_METHOD", &method)
        .env("PATH_INFO", path)
        .env("QUERY_STRING", query)
        .env("CONTENT_TYPE", header("content-type"))
        .env("CONTENT_LENGTH", body.len().to_string())
        .env("HTTP_GIT_PROTOCOL", header("git-protocol"))
        .env("HTTP_CONTENT_ENCODING", header("content-encoding"))
        .env("REMOTE_ADDR", "127.0.0.1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&body);
    });
    let mut cgi = Vec::new();
    child
        .stdout
        .take()
        .expect("piped stdout")
        .read_to_end(&mut cgi)?;
    let _ = child.wait();
    let _ = writer.join();
    let split = find(&cgi, b"\r\n\r\n")
        .map(|i| (i, 4))
        .or_else(|| find(&cgi, b"\n\n").map(|i| (i, 2)));
    let (head, payload) = match split {
        Some((i, gap)) => (
            String::from_utf8_lossy(&cgi[..i]).to_string(),
            cgi[i + gap..].to_vec(),
        ),
        None => (String::new(), cgi),
    };
    let mut status = "200 OK".to_string();
    let mut out_headers = Vec::new();
    for line in head.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("status") {
                status = v.trim().to_string();
            } else {
                out_headers.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    respond(&mut stream, &status, &out_headers, &payload);
    Ok(())
}
