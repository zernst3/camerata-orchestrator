//! The watch against real processes: the servers here are this test binary run again, serving the real
//! server on a scratch data folder, and so are the other copies of the app.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use camerata_test_env::net::OwnAddress;
use camerata_test_env::{EnvGuard, NO_KEYCHAIN_ENV, OFFLINE_ENV, TEST_SPAWN_ENV};
use camerata_ui::app_folder::AppFolder;
use serial_test::serial;

use super::*;
use crate::cockpit::scan::draft_save_error_tests::{
    clear_the_draft, save_until_taken, why_no_draft_was_read,
};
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
    hour: Duration::from_secs(3_600),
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
            LINE.say("not up yet");
            let is_up = async {
                while !LINE.text().is_empty() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                std::fs::write(place.copy_mark(std::process::id()), "").unwrap();
                std::future::pending::<()>().await;
            };
            let cfg = place.launch();
            tokio::select! {
                () = keep_server_running(&cfg, &LINE, &FAST) => {}
                () = is_up => {}
            }
            return;
        }
        use std::io::Write;
        let mut log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(place.log())
            .unwrap();
        // One write for the whole line: two servers that start together append to the same file.
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
        let line = format!("{} {now}\n", std::process::id());
        log.write_all(line.as_bytes()).unwrap();
        if place.dir.join(CRASH).exists() {
            std::process::exit(3);
        }
        if place.dir.join(NEWER).exists() {
            let listener = std::net::TcpListener::bind(&place.addr).unwrap();
            let _server = other_build(listener).await;
            return std::future::pending().await;
        }
        if let Err(e) = camerata_server::serve(&place.addr).await {
            eprintln!("{e}");
            std::process::exit(1);
        }
    });
}

/// With this file in the scratch folder each server that starts ends at once with an error.
const CRASH: &str = "crash";
/// With this file there each server that starts is one of another build.
const NEWER: &str = "newer";

/// A Camerata server of another build.
async fn other_build(listener: std::net::TcpListener) -> wiremock::MockServer {
    let server = wiremock::MockServer::builder()
        .listener(listener)
        .start()
        .await;
    wiremock::Mock::given(wiremock::matchers::path("/api/health"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "status": "ok", "service": "camerata-server", "commit": "newer",
            })),
        )
        .mount(&server)
        .await;
    server
}

/// A data folder and an address.
struct Place {
    dir: PathBuf,
    addr: String,
}

impl Place {
    /// Each server that was started writes its process id and the time here.
    fn log(&self) -> PathBuf {
        self.dir.join("servers")
    }

    /// A copy of the app writes this file once it uses a server.
    fn copy_mark(&self, copy: u32) -> PathBuf {
        self.dir.join(format!("copy-{copy}"))
    }

    /// The process id and the start, in milliseconds, of each server. It is read when a test is
    /// torn down too, so a line that is not whole is passed over.
    fn starts(&self) -> Vec<(u32, u64)> {
        let log = std::fs::read_to_string(self.log()).unwrap_or_default();
        let read = |line: &str| {
            let (pid, at) = line.split_once(' ')?;
            Some((pid.parse().ok()?, at.parse().ok()?))
        };
        log.lines().filter_map(read).collect()
    }

    fn started(&self) -> Vec<u32> {
        self.starts().into_iter().map(|(pid, _)| pid).collect()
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

    /// The same address with another folder.
    fn elsewhere(&self, folder: &std::path::Path) -> Self {
        Self {
            dir: folder.canonicalize().unwrap(),
            addr: self.addr.clone(),
        }
    }

    /// Start its server by hand and wait until it answers.
    async fn start(&self) -> ByHand {
        let cfg = self.launch();
        let mut command = Command::new(&cfg.bin);
        command.args(&cfg.args).envs(cfg.extra_env.clone());
        command.env(crate::server_process::SERVER_ADDR_ENV, &cfg.addr);
        let server = ByHand(command.spawn().unwrap());
        let since = Instant::now();
        while !self.answers().await {
            assert!(since.elapsed() < Duration::from_secs(30), "never up");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        server
    }

    fn launch(&self) -> ServerLaunchConfig {
        let folder = |name: &str| Some(format!("{}/{name}/camerata", self.dir.display()));
        // `server_program` put one there when the test is about what the app stops.
        let named = self.dir.join(crate::server_process::SERVER_BIN_NAME);
        ServerLaunchConfig {
            addr: self.addr.clone(),
            bin: if named.exists() {
                named
            } else {
                std::env::current_exe().unwrap()
            },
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

/// A server no watch started, ended with its test.
struct ByHand(Child);

#[cfg(target_os = "macos")]
impl ByHand {
    fn is_there(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl ByHand {
    /// End it as a person does.
    fn stop(&mut self) {
        signal("-TERM", self.0.id());
        self.0.wait().unwrap();
    }
}

impl Drop for ByHand {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A place of its own for one test. Every process started on it is ended with it.
struct Scene {
    place: Place,
    apps: Vec<Child>,
    _own: OwnAddress,
    _data: EnvGuard,
    _dir: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let own = OwnAddress::take();
        let place = Place {
            // As the server reports it, without the link macOS has in the way.
            dir: dir.path().canonicalize().unwrap(),
            addr: own.addr().to_string(),
        };
        Self {
            _data: EnvGuard::set("CAMERATA_DATA_DIR", place.dir.join("data")),
            place,
            apps: Vec::new(),
            _own: own,
            _dir: dir,
        }
    }

    /// The watch in this process, with a server up that it knows of: it clears the line then.
    async fn watched(&self) -> (&'static Line, tokio::task::JoinHandle<()>) {
        self.watched_at(FAST).await
    }

    async fn watched_at(&self, pace: Pace) -> (&'static Line, tokio::task::JoinHandle<()>) {
        let server: &'static Line = Box::leak(Box::new(Line::new()));
        server.say("not up yet");
        let cfg = self.place.launch();
        let task = tokio::spawn(async move { keep_server_running(&cfg, server, &pace).await });
        self.until("the first server", || server.text().is_empty())
            .await;
        assert_eq!(self.place.started().len(), 1);
        (server, task)
    }

    /// A server this process starts as a person does, or as an app does that names itself.
    async fn by_hand(&self, bin: &std::path::Path, as_an_app: bool) -> ByHand {
        let cfg = self.place.launch();
        let mut command = Command::new(bin);
        command
            .args(&cfg.args)
            .envs(cfg.extra_env.clone())
            .env(crate::server_process::SERVER_ADDR_ENV, &cfg.addr);
        if as_an_app {
            command.env(server_lock::APP_PID_ENV, std::process::id().to_string());
        }
        let server = ByHand(command.spawn().unwrap());
        self.server_up().await;
        server
    }

    /// Kill the watch's server and take its address before the next one is there. Servers that
    /// start in between end at once, so it does not matter how fast the watch is.
    fn take_the_address(&self) -> std::net::TcpListener {
        self.mark(CRASH);
        signal("-KILL", self.place.running()[0]);
        loop {
            if let Ok(listener) = std::net::TcpListener::bind(&self.place.addr) {
                return listener;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn mark(&self, name: &str) {
        std::fs::write(self.place.dir.join(name), "").unwrap();
    }

    fn unmark(&self, name: &str) {
        std::fs::remove_file(self.place.dir.join(name)).unwrap();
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

    /// Wait until each of `copies` uses the server.
    async fn copies_up(&self, copies: &[u32]) {
        self.until("the copies", || {
            copies.iter().all(|c| self.place.copy_mark(*c).exists())
        })
        .await;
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
    assert!(server.holds(), "the next one there may be anybody's");
    a_while().await;
    assert_eq!(scene.place.started().len(), 1, "not started by itself");
    server.start.notify_one();
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert!(!server.holds());
    task.abort();
}

/// The same for a server a person started, which this app only used.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_a_person_started_is_not_started_again_by_itself() {
    let scene = Scene::new();
    let by_hand = scene.by_hand(&scene.place.launch().bin, false).await;
    let (server, task) = scene.watched().await;
    drop(by_hand);
    scene.until("the line", || server.text() == STOPPED).await;
    a_while().await;
    assert_eq!(scene.place.started().len(), 1);

    // Once asked, the app goes on after a start that failed, whoever started the last server.
    scene.mark(CRASH);
    server.start.notify_one();
    scene.until("the line", || server.text() == GAVE_UP).await;
    assert_eq!(scene.place.started().len(), 1 + STARTS as usize);
    task.abort();
}

/// It is only slow, however long: another start would end the inspection it may be in.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn the_apps_own_server_that_does_not_answer_is_left_alone_and_the_line_says_so() {
    let scene = Scene::new();
    // Under its real name it is one the app could stop.
    #[cfg(target_os = "macos")]
    server_program(&scene);
    let (server, task) = scene.watched().await;
    let own = scene.place.running()[0];
    signal("-STOP", own);
    scene
        .until("the line", || server.text().contains("does not answer"))
        .await;
    assert!(
        server.text().contains(&own.to_string()),
        "{}",
        server.text()
    );
    tokio::time::sleep(scene.place.launch().patience * 2).await;
    assert_eq!(scene.place.running(), [own]);
    assert_eq!(scene.place.started(), [own], "nothing was started");
    assert!(
        server.text().contains("does not stop it"),
        "{}",
        server.text()
    );
    signal("-CONT", own);
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert_eq!(scene.place.running(), [own]);
    task.abort();
}

/// The test binary under the server's name: what is stopped goes by the program file. The link is of
/// this test, and the system shows the shared copy it leads to.
#[cfg(target_os = "macos")]
fn server_program(scene: &Scene) -> PathBuf {
    let bin = scene.place.dir.join(crate::server_process::SERVER_BIN_NAME);
    let copy = crate::test_program::named(crate::server_process::SERVER_BIN_NAME);
    std::os::unix::fs::symlink(copy, &bin).unwrap();
    bin
}

/// A person holds it in a debugger or stopped it with Ctrl-Z.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_silent_server_a_person_started_is_never_stopped() {
    let scene = Scene::new();
    let mut by_hand = scene.by_hand(&server_program(&scene), false).await;
    let (server, task) = scene.watched().await;
    signal("-STOP", by_hand.0.id());
    scene.until("the button", || server.asks()).await;
    let says = server.text();
    assert!(says.contains(&by_hand.0.id().to_string()), "{says}");
    tokio::time::sleep(scene.place.launch().patience * 2).await;
    assert!(by_hand.is_there(), "it was stopped");
    assert_eq!(server.text(), says, "the line stays");
    assert_eq!(scene.place.started().len(), 1);
    signal("-CONT", by_hand.0.id());
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert!(by_hand.is_there(), "nor was it told to stop meanwhile");
    task.abort();
}

/// An app started it and nobody waits for it any more: it is replaced.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_silent_server_an_app_started_is_replaced() {
    let scene = Scene::new();
    let mut other = scene.by_hand(&server_program(&scene), true).await;
    let (server, task) = scene.watched().await;
    signal("-STOP", other.0.id());
    scene
        .until("the next server", || scene.place.started().len() == 2)
        .await;
    scene.server_up().await;
    assert!(!other.is_there());
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    task.abort();
}

/// Something else takes the address: it is named, it is left alone (it is this very process), and
/// the server is back once it is gone.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_program_that_took_the_address_is_left_alone() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    let squatter = scene.take_the_address();
    scene
        .until("the line", || server.text().contains("uses the address"))
        .await;
    let before = scene.place.started();
    a_while().await;
    assert_eq!(scene.place.started(), before, "no server without a place");
    scene.unmark(CRASH);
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
    let _newer = other_build(scene.take_the_address()).await;
    scene
        .until("the line", || server.text() == OTHER_SERVER)
        .await;
    assert!(server.holds(), "no decision goes to it");
    let before = scene.place.started();
    a_while().await;
    assert_eq!(scene.place.started(), before);
    task.abort();
}

/// The server program was replaced while the app is open, as by an update, and then the server
/// dies. The app does not keep a server it must not use, nor tell the person to quit it.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_replaced_server_program_is_stopped_again_and_said() {
    let scene = Scene::new();
    let (server, task) = scene.watched().await;
    scene.mark(NEWER);
    signal("-KILL", scene.place.running()[0]);
    for starts in [2, 3] {
        scene
            .until("the line", || {
                server.text() == REPLACED && scene.place.started().len() == starts
            })
            .await;
        assert!(server.asks());
        assert!(server.holds(), "no decision goes to it");
        scene
            .until("it is stopped", || scene.place.running().is_empty())
            .await;
        a_while().await;
        assert_eq!(scene.place.started().len(), starts, "not tried again");
        server.start.notify_one();
    }
    scene
        .until("the third try", || scene.place.started().len() == 4)
        .await;
    scene.until("the line", || server.asks()).await;
    assert!(server.holds());

    scene.unmark(NEWER);
    server.start.notify_one();
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert!(!server.holds(), "what waits is sent");
    task.abort();
}

/// At launch the screen in place of the cockpit says it, so the server stays for it to ask and no
/// line and no button stand beside it.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_program_of_another_build_at_launch_is_left_to_the_mismatch_screen() {
    let scene = Scene::new();
    scene.mark(NEWER);
    let (server, task) = scene.watched().await;
    for _ in 0..20 {
        tokio::time::sleep(FAST.look).await;
        assert_eq!(server.text(), "");
    }
    assert_eq!(scene.place.started().len(), 1);
    assert_eq!(scene.place.running().len(), 1);
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_that_keeps_crashing_is_given_up_until_asked() {
    let scene = Scene::new();
    // Far longer than a start takes, so that only the pause explains the time between two.
    let pause = Duration::from_millis(500);
    let (server, task) = scene.watched_at(Pace { pause, ..FAST }).await;
    scene.mark(CRASH);
    signal("-KILL", scene.place.running()[0]);
    scene.until("the line", || server.text() == GAVE_UP).await;
    a_while().await;
    let starts = scene.place.starts();
    assert_eq!(starts.len(), 1 + STARTS as usize);
    // The first new one comes at once, and each pause after it is twice the last.
    for (n, two) in starts[1..].windows(2).enumerate() {
        let between = Duration::from_millis(two[1].1 - two[0].1);
        let pause = pause * 2_u32.pow(u32::try_from(n).unwrap());
        assert!(between >= pause, "start {n}: {between:?} of {pause:?}");
    }

    scene.unmark(CRASH);
    server.start.notify_one();
    scene.server_up().await;
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    task.abort();
}

/// Each server lives long enough to count as steady and then dies. That does not go on forever.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_server_that_dies_after_each_steady_run_is_given_up_within_the_hour() {
    let scene = Scene::new();
    let steady = Duration::ZERO;
    let (server, task) = scene.watched_at(Pace { steady, ..FAST }).await;
    for n in 1..=STARTS_AN_HOUR {
        signal("-KILL", scene.place.running()[0]);
        scene
            .until("the next server", || scene.place.started().len() == n + 1)
            .await;
        scene
            .until("the line leaves", || server.text().is_empty())
            .await;
        // It is seen to run, so the count of starts in a row begins again.
        a_while().await;
    }
    signal("-KILL", scene.place.running()[0]);
    scene
        .until("the line", || server.text() == KEEPS_STOPPING)
        .await;
    a_while().await;
    assert_eq!(server.text(), KEEPS_STOPPING, "the line stays");
    assert_eq!(scene.place.started().len(), STARTS_AN_HOUR + 1);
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
    scene.copies_up(&copies).await;
    // When both start one, the second ends by itself.
    scene
        .until("one server for both", || scene.place.running().len() == 1)
        .await;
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

/// The copy that started the server is still open: it starts the next one, however long it takes.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn the_server_of_another_open_copy_is_left_to_that_copy() {
    let mut scene = Scene::new();
    let copy = scene.open_a_copy();
    scene.copies_up(&[copy]).await;
    let (server, task) = scene.watched().await;
    signal("-STOP", copy);
    signal("-KILL", scene.place.running()[0]);
    scene
        .until("the line", || server.text() == OTHER_COPY)
        .await;
    assert!(server.holds());
    a_while().await;
    assert_eq!(scene.place.started().len(), 1, "it is not this app's turn");
    signal("-CONT", copy);
    scene
        .until("the line leaves", || server.text().is_empty())
        .await;
    assert_eq!(scene.starter(), Some(copy));
    assert_eq!(scene.place.started().len(), 2);
    task.abort();
}

/// What lets the open app stop a silent server. One detail that differs makes it somebody else's.
#[test]
#[serial(process_env)]
fn only_the_very_server_in_the_lock_counts_as_started_by_an_app() {
    let scene = Scene::new();
    let expected = scene.place.launch().expected;
    let ours = server_lock::Holder {
        app: Some(1),
        server: 7,
        commit: expected.ui_build.clone(),
        state_dir: expected.folders.state_dir.clone(),
    };
    let counts = |holder: &server_lock::Holder| {
        let lock = server_lock::take(&server_lock::path().unwrap(), holder).unwrap();
        assert!(lock.is_some());
        crate::server_process::an_app_started(7, &expected)
    };
    assert!(!crate::server_process::an_app_started(7, &expected));
    assert!(counts(&ours));
    let other = || Some("other".to_string());
    for theirs in [
        server_lock::Holder {
            app: None,
            ..ours.clone()
        },
        server_lock::Holder {
            server: 8,
            ..ours.clone()
        },
        server_lock::Holder {
            commit: other(),
            ..ours.clone()
        },
        server_lock::Holder {
            state_dir: other(),
            ..ours.clone()
        },
    ] {
        assert!(!counts(&theirs), "{theirs:?}");
    }
}

async fn ask(url: String, body: Option<serde_json::Value>) -> serde_json::Value {
    let http = reqwest::Client::new();
    let request = match body {
        Some(body) => http.post(url).json(&body),
        None => http.get(url),
    };
    let answer = request.send().await.unwrap();
    assert!(answer.status().is_success(), "{answer:?}");
    answer.json().await.unwrap()
}

/// Make a project on the server at `base` and open it.
async fn open_a_project(base: &str) -> String {
    let body = serde_json::json!({ "name": "Acme", "repos": ["me/api"] });
    let made = ask(format!("{base}/api/projects"), Some(body)).await;
    let id = made["project"]["id"].as_str().unwrap().to_string();
    let body = serde_json::json!({ "id": id });
    ask(format!("{base}/api/projects/active"), Some(body)).await;
    id
}

/// The same with nothing held: nobody has noticed yet that the server is another one. Both folders
/// have a `proj-1`, open in both, with a draft. Each keeps its own.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_draft_of_one_folder_never_lands_in_the_same_project_of_another() {
    let scene = Scene::new();
    let base = scene.place.launch().base_url();
    let _bff = EnvGuard::set("CAMERATA_BFF_URL", &base);
    let draft = format!("{base}/api/onboard/draft");
    let folder = tempfile::tempdir().unwrap();
    let other = scene.place.elsewhere(folder.path());

    let mut theirs = other.start().await;
    assert_eq!(open_a_project(&base).await, "proj-1");
    let body = serde_json::json!({ "viewed_repo": "theirs" });
    ask(format!("{draft}?project_id=proj-1"), Some(body)).await;
    theirs.stop();

    let mut ours = scene.place.start().await;
    assert_eq!(open_a_project(&base).await, "proj-1");
    let window = AppFolder::default();
    window.learn(&base).await.unwrap();
    let first = save_until_taken(&window, "proj-1", "ours").await;
    assert_eq!(first, [Ok(())]);
    assert_eq!(why_no_draft_was_read(&window).await, None);
    ours.stop();

    let mut theirs = other.start().await;
    assert!(!LINE.holds());
    let saves = save_until_taken(&window, "proj-1", "ours again");
    let (heard, mut ours) = tokio::join!(saves, async {
        a_while().await;
        let cleared = clear_the_draft(&window, "proj-1").await;
        assert!(cleared.unwrap_err().contains("another data folder"));
        let unread = why_no_draft_was_read(&window).await;
        assert!(unread.unwrap().contains("another data folder"));
        assert_eq!(ask(draft.clone(), None).await["viewed_repo"], "theirs");
        theirs.stop();
        scene.place.start().await
    });
    assert!(heard.len() > 1, "{heard:?}");
    assert_eq!(heard.last(), Some(&Ok(())), "{heard:?}");
    assert_eq!(ask(draft.clone(), None).await["viewed_repo"], "ours again");
    let cleared = clear_the_draft(&window, "proj-1").await;
    assert_eq!(cleared, Ok(()), "the folder kept its id over a restart");
    assert!(ask(draft, None).await.is_null());
    ours.stop();
}

/// The server was stopped while a draft waits, and a server of the same build on another data folder
/// comes up on the address. It keeps its own draft, and this one goes to the app's own server.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn a_waiting_draft_does_not_replace_the_draft_of_another_folder() {
    let scene = Scene::new();
    let base = scene.place.launch().base_url();
    let _bff = EnvGuard::set("CAMERATA_BFF_URL", &base);
    let draft = format!("{base}/api/onboard/draft");
    let folder = tempfile::tempdir().unwrap();
    let other = scene.place.elsewhere(folder.path());
    let mut first = other.start().await;
    let theirs = open_a_project(&base).await;
    let body = serde_json::json!({ "viewed_repo": "theirs" });
    ask(format!("{draft}?project_id={theirs}"), Some(body)).await;
    first.stop();

    // Far fewer looks than tries to save, as in the app.
    let look = Duration::from_secs(2);
    LINE.say("not up yet");
    let cfg = scene.place.launch();
    let task = tokio::spawn(async move {
        keep_server_running(&cfg, &LINE, &Pace { look, ..FAST }).await;
    });
    scene.until("the server", || LINE.text().is_empty()).await;
    let ours = open_a_project(&base).await;
    signal("-TERM", scene.place.running()[0]);
    scene.until("the line", || LINE.text() == STOPPED).await;

    let window = AppFolder::default();
    let saves = save_until_taken(&window, &ours, "ours");
    let (heard, ()) = tokio::join!(saves, async {
        let mut second = other.start().await;
        scene
            .until("the line", || LINE.text() == OTHER_SERVER)
            .await;
        a_while().await;
        assert_eq!(ask(draft.clone(), None).await["viewed_repo"], "theirs");
        second.stop();
        scene.until("the line", || LINE.text() == STOPPED).await;
        LINE.start.notify_one();
    });
    assert_eq!(heard.last(), Some(&Ok(())), "{heard:?}");
    assert_eq!(ask(draft, None).await["viewed_repo"], "ours");
    task.abort();
    let _ = task.await;
    LINE.hold(false);
    LINE.clear();
}

/// Two copies are left when the one with the server is closed, and both notice at the same time.
#[tokio::test(flavor = "multi_thread")]
#[serial(process_env)]
async fn two_copies_that_notice_together_get_one_server() {
    let mut scene = Scene::new();
    let first = scene.open_a_copy();
    scene.server_up().await;
    let left = [scene.open_a_copy(), scene.open_a_copy()];
    scene.copies_up(&left).await;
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
