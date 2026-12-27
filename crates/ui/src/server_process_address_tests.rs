//! What is on the server's address when the app starts. Every program here is this test binary, run
//! again under the name and in the role a test gives it, on a port of its own.

#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use camerata_test_env::net::OwnAddress;

use super::*;

const ROLE: &str = "CAMERATA_ADDRESS_ROLE";

/// The other half of these tests. It returns at once unless a test runs it.
#[test]
fn stand_in() {
    let Ok(role) = std::env::var(ROLE) else {
        return;
    };
    // Whatever becomes of the test, this process does not stay.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90));
        std::process::exit(9);
    });
    let addr = std::env::var(SERVER_ADDR_ENV).unwrap();
    if role == "client" {
        let _connected = TcpStream::connect(&addr).unwrap();
        println!("READY");
        loop {
            std::thread::park();
        }
    }
    let ms = Duration::from_millis;
    match role.as_str() {
        "second" => std::process::exit(camerata_api_types::server_lock::ALREADY_RUNNING_EXIT),
        "late" => {
            println!("READY");
            std::thread::sleep(ms(3_000));
        }
        "leaving" => {
            std::thread::spawn(move || {
                std::thread::sleep(ms(1_000));
                std::process::exit(0);
            });
        }
        _ => {}
    }
    let listener = TcpListener::bind(&addr).unwrap();
    let (silent_for, each_answer) = match role.as_str() {
        "healthy" | "late" => (ms(0), ms(0)),
        "slow" => (ms(0), ms(1_200)),
        "working" => (ms(5_000), ms(0)),
        _ => (Duration::from_secs(3_600), ms(0)),
    };
    let since = Instant::now();
    let _model_call = (role == "working").then(|| Command::new("sleep").arg("12").spawn().unwrap());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let _deaf = (role == "stubborn").then(|| {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap()
    });
    if role != "late" {
        println!("READY");
    }
    for connection in listener.incoming() {
        let mut connection = connection.unwrap();
        std::thread::spawn(move || {
            let mut request = BufReader::new(connection.try_clone().unwrap()).lines();
            while request
                .next()
                .is_some_and(|l| l.is_ok_and(|l| !l.is_empty()))
            {}
            std::thread::sleep(silent_for.saturating_sub(since.elapsed()) + each_answer);
            let body = serde_json::json!({
                "status": "ok", "service": "camerata-server", "commit": "one",
                "data_dir": "/d", "state_dir": "/s",
            })
            .to_string();
            let _ = write!(
                connection,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{body}",
                body.len()
            );
        });
    }
}

/// A program of a test, ended with it.
struct Program(Child);

impl Program {
    fn is_there(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Scene {
    addr: String,
    _own: OwnAddress,
    line: Line,
    #[cfg(not(target_os = "macos"))]
    dir: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let own = OwnAddress::take();
        Self {
            addr: own.addr().to_string(),
            _own: own,
            line: Line::new(),
            #[cfg(not(target_os = "macos"))]
            dir: tempfile::tempdir_in(std::env::current_exe().unwrap().parent().unwrap()).unwrap(),
        }
    }

    /// Start `name` in `role`.
    fn run(&self, name: &str, role: &str) -> Program {
        #[cfg(target_os = "macos")]
        let program = crate::test_program::named(name);
        #[cfg(not(target_os = "macos"))]
        let program = {
            let program = self.dir.path().join(name);
            std::fs::hard_link(std::env::current_exe().unwrap(), &program).unwrap();
            program
        };
        self.run_file(&program, role)
    }

    /// Start `program` in `role` and wait until it holds the address, or its connection to it.
    fn run_file(&self, program: &Path, role: &str) -> Program {
        let mut child = Command::new(program)
            .args(self.launch().args)
            .env(ROLE, role)
            .env(SERVER_ADDR_ENV, &self.addr)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let program = Program(child);
        let mut lines = BufReader::new(out).lines();
        while !lines
            .next()
            .expect("it says READY")
            .unwrap()
            .contains("READY")
        {}
        program
    }

    /// How the app starts its own server here.
    fn launch(&self) -> ServerLaunchConfig {
        ServerLaunchConfig {
            addr: self.addr.clone(),
            bin: std::env::current_exe().unwrap(),
            args: [
                "--exact",
                "server_process::address_tests::stand_in",
                "--nocapture",
            ]
            .map(str::to_string)
            .to_vec(),
            extra_env: vec![(ROLE.to_string(), "healthy".to_string())],
            health_timeout: Duration::from_secs(20),
            patience: Duration::from_secs(2),
            expected: ExpectedServer {
                ui_build: Some("one".to_string()),
                folders: crate::build_guard::Folders {
                    data_dir: Some("/d".to_string()),
                    state_dir: Some("/s".to_string()),
                },
            },
        }
    }

    async fn start(&self) -> anyhow::Result<ServerGuard> {
        ensure_server_running(&self.launch(), &self.line).await
    }

    fn says(&self) -> String {
        self.line.text()
    }
}

/// The old takeover ended every process with a connection to the port, this one among them.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_server_is_replaced_and_what_is_connected_to_it_survives() {
    use std::os::unix::process::ExitStatusExt;
    let scene = Scene::new();
    let mut dead = scene.run(SERVER_BIN_NAME, "dead");
    let mut client = scene.run_file(&std::env::current_exe().unwrap(), "client");
    let _of_this_process = TcpStream::connect(&scene.addr).unwrap();

    let guard = scene.start().await.expect("a new server");
    assert!(guard.owns_child(), "the app started its own");
    let ended = dead.0.try_wait().unwrap().expect("the dead one is gone");
    assert_eq!(ended.signal(), Some(15), "it was asked to end");
    assert!(client.is_there());
    assert_eq!(scene.says(), "");
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_server_that_ignores_the_request_is_ended() {
    use std::os::unix::process::ExitStatusExt;
    let scene = Scene::new();
    let mut dead = scene.run(SERVER_BIN_NAME, "stubborn");
    let since = Instant::now();
    let guard = scene.start().await.expect("a new server");
    assert!(guard.owns_child());
    assert_eq!(dead.0.wait().unwrap().signal(), Some(9));
    assert!(since.elapsed() > SERVER_STOP_WAIT, "it had its time first");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_program_on_the_address_is_named_and_left_alone() {
    let scene = Scene::new();
    // A folder or an argument with the server's name does not make it one.
    let mut other = scene.run("camerata-server-notes", "dead");
    let error = scene.start().await.expect_err("no place for the server");
    assert!(other.is_there());
    let says = scene.says();
    assert!(error.to_string().contains(&says), "{error}");
    assert!(
        says.contains(&scene.addr) && says.contains("Quit that program"),
        "{says}"
    );
    #[cfg(target_os = "macos")]
    assert!(
        says.starts_with(&format!("camerata-server-notes (process {})", other.0.id())),
        "{says}"
    );
}

/// The program was found and leaves before the app says so, as a server on its way out does: the
/// address is free in the end and nothing is said. This process holds the address here, so no copy
/// is needed.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_left_after_it_was_found_is_not_in_the_way() {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    // How many looks find it, whether it still holds the address right after the last of them, and
    // whether the system tells its program.
    for (found_by, lingers, has_a_name) in [
        (1, false, true),
        (1, true, true),
        (3, true, false),
        (u32::MAX, true, true),
        (u32::MAX, true, false),
    ] {
        let scene = Scene::new();
        let held = std::sync::Mutex::new(Some(TcpListener::bind(&scene.addr).unwrap()));
        let leaves = || drop(held.lock().unwrap().take());
        let looks = AtomicU32::new(0);
        let look = |addr: &str| {
            let look = 1 + looks.fetch_add(1, Relaxed);
            if look > found_by {
                leaves();
            }
            let mut found = port_holder::listeners(addr);
            if !has_a_name {
                found = found.into_iter().map(Listener::ending).collect();
            }
            if look == found_by && !lingers {
                leaves();
            }
            found
        };
        let mut cfg = scene.launch();
        cfg.patience = Duration::from_millis(1_500);
        let room = make_room(&cfg, &scene.line, When::AtLaunch, look).await;
        if found_by < u32::MAX {
            let case = (found_by, lingers, has_a_name);
            assert_eq!(room, Ok(LaunchDecision::SpawnNew), "{case:?}");
            continue;
        }
        assert!(looks.load(Relaxed) >= 2, "one look is not enough");
        let found = port_holder::listeners(&scene.addr);
        let holder = found.into_iter().find(|l| l.on_our_address);
        let holder = holder.map(|l| if has_a_name { l } else { l.ending() });
        assert_eq!(room, Err(address_is_taken(&scene.addr, holder.as_ref())));
    }
}

/// Each answer takes longer than the first look waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_server_is_used() {
    let scene = Scene::new();
    let mut slow = scene.run(SERVER_BIN_NAME, "slow");
    let guard = scene.start().await.expect("the slow one");
    assert!(!guard.owns_child(), "nothing was started beside it");
    assert!(slow.is_there());
}

/// It is silent for longer than the app's patience while a model call of it runs.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_silent_server_that_works_is_waited_for() {
    let scene = Scene::new();
    let mut working = scene.run(SERVER_BIN_NAME, "working");
    let since = Instant::now();
    let looked = tokio::join!(scene.start(), async {
        tokio::time::sleep(Duration::from_millis(3_500)).await;
        scene.says()
    });
    assert!(looked.1.contains("busy with an inspection"), "{}", looked.1);
    assert!(!looked.0.expect("the working one").owns_child());
    assert!(since.elapsed() > scene.launch().patience * 2);
    assert!(working.is_there());
    assert_eq!(scene.says(), "", "the line leaves");
}

/// The app was closed and opened again at once: the old server is still on its way out.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_leaves_by_itself_is_not_waited_for_any_longer() {
    let scene = Scene::new();
    let mut leaving = scene.run(SERVER_BIN_NAME, "leaving");
    let mut cfg = scene.launch();
    cfg.patience = Duration::from_secs(10);
    let since = Instant::now();
    let guard = ensure_server_running(&cfg, &scene.line)
        .await
        .expect("a new server");
    assert!(guard.owns_child());
    assert!(since.elapsed() < cfg.patience / 2, "{:?}", since.elapsed());
    let ended = leaving.0.wait().unwrap();
    assert_eq!(ended.code(), Some(0), "it was not signalled: {ended}");
    assert_eq!(scene.says(), "");
}

/// Two copies of the app were opened together: this one's server found the data folder taken, and
/// the other one's does not listen yet.
#[tokio::test(flavor = "multi_thread")]
async fn the_other_copys_server_is_waited_for_while_the_address_is_still_free() {
    let scene = Scene::new();
    let mut late = scene.run(SERVER_BIN_NAME, "late");
    let mut cfg = scene.launch();
    cfg.patience = Duration::from_secs(20);
    cfg.extra_env = vec![(ROLE.to_string(), "second".to_string())];
    let guard = ensure_server_running(&cfg, &scene.line)
        .await
        .expect("the other copy's server");
    assert!(!guard.owns_child());
    assert!(late.is_there());
    assert_eq!(scene.says(), "");
}
