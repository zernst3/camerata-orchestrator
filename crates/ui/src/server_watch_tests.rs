//! The watch against real processes: the servers here are this test binary run again, serving the real
//! server on a scratch data folder, and so are the other copies of the app.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use camerata_test_env::{EnvGuard, NO_KEYCHAIN_ENV, OFFLINE_ENV, TEST_SPAWN_ENV};
use serial_test::serial;

use super::*;
use crate::server_line::LINE;
use crate::server_process::ExpectedServer;

/// What the binary plays when it is run again.
const ROLE: &str = "CAMERATA_WATCH_ROLE";
/// The scratch folder it plays on.
const SCRATCH: &str = "CAMERATA_WATCH_SCRATCH";

const FAST: Pace = Pace {
    look: Duration::from_millis(150),
    pause: Duration::from_millis(100),
    steady: Duration::from_secs(60),
};

/// The other half of these tests. It returns at once unless a test runs it.
#[test]
fn stand_in() {
    let (Ok(role), Ok(scratch)) = (std::env::var(ROLE), std::env::var(SCRATCH)) else {
        return;
    };
    let place = Place {
        dir: PathBuf::from(scratch),
        addr: std::env::var(crate::server_process::SERVER_ADDR_ENV).unwrap(),
    };
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        if role == "app" {
            return keep_server_running(&place.launch(), &LINE, &FAST).await;
        }
        use std::io::Write;
        let mut log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(place.log())
            .unwrap();
        writeln!(log, "{}", std::process::id()).unwrap();
        if place.dir.join("crash").exists() {
            std::process::exit(3);
        }
        if let Err(e) = camerata_server::serve(&place.addr).await {
            eprintln!("{e}");
            std::process::exit(1);
        }
    });
}

/// A data folder and an address.
struct Place {
    dir: PathBuf,
    addr: String,
}

impl Place {
    /// Each server that was started writes its process id here.
    fn log(&self) -> PathBuf {
        self.dir.join("servers")
    }

    fn started(&self) -> Vec<u32> {
        std::fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(|l| l.parse().unwrap())
            .collect()
    }

    fn running(&self) -> Vec<u32> {
        let mut pids = self.started();
        pids.retain(|pid| process_alive::is_alive(*pid));
        pids
    }

    fn env(&self, role: &str) -> Vec<(String, String)> {
        let dir = self.dir.display().to_string();
        [
            (ROLE, role),
            (SCRATCH, &dir),
            ("HOME", &dir),
            ("CAMERATA_DATA_DIR", &format!("{dir}/data")),
            ("CAMERATA_STATE_DIR", &format!("{dir}/state")),
            ("CAMERATA_GITHUB_TOKEN", ""),
            (OFFLINE_ENV, "1"),
            (NO_KEYCHAIN_ENV, "1"),
            (TEST_SPAWN_ENV, "1"),
        ]
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .to_vec()
    }

    fn launch(&self) -> ServerLaunchConfig {
        let folder = |name: &str| Some(format!("{}/{name}/camerata", self.dir.display()));
        ServerLaunchConfig {
            addr: self.addr.clone(),
            bin: std::env::current_exe().unwrap(),
            args: ["--exact", "server_watch::tests::stand_in", "--nocapture"]
                .map(str::to_string)
                .to_vec(),
            extra_env: self.env("server"),
            health_timeout: Duration::from_secs(20),
            patience: Duration::from_secs(5),
            expected: ExpectedServer {
                ui_build: crate::build_guard::UI_COMMIT.map(str::to_string),
                folders: crate::build_guard::Folders {
                    data_dir: folder("data"),
                    state_dir: folder("state"),
                },
            },
        }
    }

    async fn answers(&self) -> bool {
        let cfg = self.launch();
        decide_reuse_or_spawn(&cfg.base_url(), &cfg.expected).await == LaunchDecision::ReuseExisting
    }
}

/// A place of its own for one test. Every process started on it is ended with it.
struct Scene {
    place: Place,
    apps: Vec<Child>,
    _data: EnvGuard,
    _dir: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let place = Place {
            // As the server reports it, without the link macOS has in the way.
            dir: dir.path().canonicalize().unwrap(),
            addr: free.local_addr().unwrap().to_string(),
        };
        Self {
            _data: EnvGuard::set("CAMERATA_DATA_DIR", place.dir.join("data")),
            place,
            apps: Vec::new(),
            _dir: dir,
        }
    }

    /// The watch in this process, with a server up that it knows of: it clears the line then.
    async fn watched(&self) -> (&'static Line, tokio::task::JoinHandle<()>) {
        let server: &'static Line = Box::leak(Box::new(Line::new()));
        server.say("not up yet");
        let cfg = self.place.launch();
        let task = tokio::spawn(async move { keep_server_running(&cfg, server, &FAST).await });
        self.until("the first server", || server.text().is_empty())
            .await;
        assert_eq!(self.place.started().len(), 1);
        (server, task)
    }

    /// Another copy of the app, a process of its own.
    fn open_a_copy(&mut self) -> u32 {
        let cfg = self.place.launch();
        let app = Command::new(&cfg.bin)
            .args(&cfg.args)
            .envs(self.place.env("app"))
            .env(crate::server_process::SERVER_ADDR_ENV, &cfg.addr)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = app.id();
        self.apps.push(app);
        pid
    }

    /// Close a copy the hard way, as a quit does: no destructor runs.
    fn close(&mut self, pid: u32) {
        let at = self.apps.iter().position(|a| a.id() == pid).unwrap();
        let mut app = self.apps.remove(at);
        app.kill().unwrap();
        app.wait().unwrap();
    }

    fn starter(&self) -> Option<u32> {
        server_lock::started_by(&server_lock::path().unwrap())
    }

    async fn server_up(&self) {
        for _ in 0..300 {
            if self.place.answers().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no server answers: {:?}", self.place.started());
    }

    async fn until(&self, what: &str, ready: impl Fn() -> bool) {
        for _ in 0..300 {
            if ready() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("never reached: {what}: {:?}", self.place.started());
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        for app in &mut self.apps {
            let _ = app.kill();
            let _ = app.wait();
        }
        for pid in self.place.running() {
            signal("-KILL", pid);
        }
    }
}

fn signal(name: &str, pid: u32) {
    let _ = Command::new("kill").args([name, &pid.to_string()]).output();
}

/// Long enough for several looks.
async fn a_while() {
    tokio::time::sleep(FAST.look * 8).await;
}

#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_that_was_killed_is_started_again_on_the_same_folder_and_address() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    let first = scene.place.running()[0];
    signal("-KILL", first);
    scene
        .until("a second server", || scene.place.started().len() == 2)
        .await;
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert_ne!(scene.place.running(), [first]);
    a_while().await;
    assert_eq!(scene.place.started().len(), 2, "one start was enough");
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_a_person_stopped_comes_back_only_when_asked() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    signal("-TERM", scene.place.running()[0]);
    scene.until("the line", || server.text() == STOPPED).await;
    a_while().await;
    assert_eq!(scene.place.started().len(), 1, "not started by itself");
    server.start.notify_one();
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    task.abort();
}

/// The same for a server a person started, which this app only used.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_a_person_started_is_not_started_again_by_itself() {
    let scene = Scene::new();
    let cfg = scene.place.launch();
    let mut by_hand = Command::new(&cfg.bin)
        .args(&cfg.args)
        .envs(cfg.extra_env.clone())
        .env(crate::server_process::SERVER_ADDR_ENV, &cfg.addr)
        .spawn()
        .unwrap();
    scene.server_up().await;
    let (server, task) = scene.watched().await;
    by_hand.kill().unwrap();
    by_hand.wait().unwrap();
    scene.until("the line", || server.text() == STOPPED).await;
    a_while().await;
    assert_eq!(scene.place.started().len(), 1);
    task.abort();
}

/// Something else takes the address: it is named, it is left alone (it is this very process), and
/// the server is back once it is gone.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_program_that_took_the_address_is_left_alone() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    signal("-KILL", scene.place.running()[0]);
    let squatter = loop {
        if let Ok(listener) = std::net::TcpListener::bind(&scene.place.addr) {
            break listener;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    scene
        .until("the line", || server.text().contains("uses the address"))
        .await;
    a_while().await;
    assert_eq!(scene.place.started().len(), 1, "no server without a place");
    drop(squatter);
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    task.abort();
}

/// A server of another build took the address: it is not competed with and not ended.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_of_another_build_is_not_competed_with() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    signal("-KILL", scene.place.running()[0]);
    let listener = loop {
        if let Ok(listener) = std::net::TcpListener::bind(&scene.place.addr) {
            break listener;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let newer = wiremock::MockServer::builder()
        .listener(listener)
        .start()
        .await;
    wiremock::Mock::given(wiremock::matchers::path("/api/health"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "status": "ok", "service": "camerata-server", "commit": "newer",
            })),
        )
        .mount(&newer)
        .await;
    scene
        .until("the line", || server.text() == OTHER_SERVER)
        .await;
    a_while().await;
    assert_eq!(scene.place.started().len(), 1);
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_that_keeps_crashing_is_given_up_until_asked() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    let crash = scene.place.dir.join("crash");
    std::fs::write(&crash, "").unwrap();
    signal("-KILL", scene.place.running()[0]);
    let since = Instant::now();
    scene.until("the line", || server.text() == GAVE_UP).await;
    // 1 + 2 + 4 + 8 pauses lie between five starts.
    assert!(since.elapsed() >= FAST.pause * 15, "{:?}", since.elapsed());
    a_while().await;
    assert_eq!(scene.place.started().len(), 1 + STARTS as usize);

    std::fs::remove_file(&crash).unwrap();
    server.start.notify_one();
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    task.abort();
}

/// Two copies opened together share one server. The copy that started it is closed, which ends the
/// server too, and the other copy starts the next one.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn the_other_copy_goes_on_when_the_one_with_the_server_is_closed() {
    let mut scene = Scene::new();
    let copies = [scene.open_a_copy(), scene.open_a_copy()];
    scene.server_up().await;
    a_while().await;
    assert_eq!(scene.place.running().len(), 1, "one server for both");
    let first = scene.starter().expect("a copy started it");
    let other = copies[usize::from(first == copies[0])];

    scene.close(first);
    scene
        .until("the other copy's server", || {
            scene.starter() == Some(other) && scene.place.running().len() == 1
        })
        .await;
    scene.server_up().await;
}

/// Two copies are left when the one with the server is closed, and both notice at the same time.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn two_copies_that_notice_together_get_one_server() {
    let mut scene = Scene::new();
    let first = scene.open_a_copy();
    scene.server_up().await;
    let left = [scene.open_a_copy(), scene.open_a_copy()];
    // Both have looked at the server and use it.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(scene.place.started().len(), 1);

    scene.close(first);
    scene
        .until("the next server", || {
            scene.starter().is_some_and(|app| left.contains(&app))
        })
        .await;
    scene.server_up().await;
    let next = scene.starter();
    for _ in 0..20 {
        tokio::time::sleep(FAST.look).await;
        assert!(scene.place.answers().await, "it stays up");
    }
    assert_eq!(scene.place.running().len(), 1);
    assert_eq!(scene.starter(), next, "nobody replaced it");
}
