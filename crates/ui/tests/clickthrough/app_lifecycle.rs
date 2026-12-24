//! Ending the app and opening it again over the same folders: a crash or a close (#1188) and a quit
//! from the menu (#1189). Part of [`Stack`].

use std::path::PathBuf;
use std::sync::MutexGuard;

use super::{AppServer, Mount, Seed, Server, Stack};

/// What an app that ended leaves behind (#1188): the seeded data folder with the state folder beside it
/// (the saved runs, the draft), the project and its clone, and the harness's lock, held until the
/// app is opened again so no other test runs between the crash and the reopen.
#[allow(dead_code)]
pub struct Crashed {
    pub(super) data: tempfile::TempDir,
    pub(super) project: String,
    pub(super) clone: PathBuf,
    pub(super) mount: Mount,
    pub(super) serial: MutexGuard<'static, ()>,
}

#[allow(dead_code)]
impl Crashed {
    /// The state folder the app wrote its runs under, as the end left it.
    pub fn state_dir(&self) -> PathBuf {
        self.data.path().join("state")
    }

    /// Open the app again over what the crash left: a new server, a new liveview build and a new
    /// browser context on the same data and state folders, as a person who starts the app again.
    pub fn reopen(self) -> Stack {
        let mount = self.mount;
        Stack::open_over(Seed::Base, None, |_| {}, mount, Some(self))
    }
}

#[allow(dead_code)]
impl Stack {
    /// Kill the app the way a crash does (#1188): the server process gets SIGKILL, so no destructor
    /// runs and the run it was working on keeps its lock file, its open segment and its status
    /// exactly as the kill left them. Then the page, the liveview build and the proxy go too, and
    /// the data and state folders stay as they are. Only a stack whose server is a process of its
    /// own can end ([`Stack::open_app_process`]).
    pub fn crash(self) -> Crashed {
        self.end(false)
    }

    /// Close the app the way an operator does: the server process ends on its own with a success
    /// status, the page and the rest go, and the data and state folders stay. What a run left is
    /// what it wrote before, with nothing killed in the middle (after a **Stop inspection**).
    pub fn close(self) -> Crashed {
        self.end(true)
    }

    fn end(self, clean: bool) -> Crashed {
        let Stack {
            data,
            project,
            clone,
            mount,
            tab,
            _context,
            _liveview,
            _proxy,
            _server,
            _watchdog,
            _serial,
            ..
        } = self;
        match _server {
            Server::Child(server) if clean => server.quit(),
            Server::Child(server) => server.sigkill(),
            Server::InProcess(_) | Server::Process(_) | Server::Stopped => panic!(
                "only a stack whose server is a process of its own can end \
                 (Stack::open_app_process)"
            ),
        }
        drop(tab);
        drop(_context);
        drop(_liveview);
        drop(_proxy);
        drop(_watchdog);
        Crashed {
            data,
            project,
            clone,
            mount,
            serial: _serial,
        }
    }

    /// Quit the app and open it again (#1189): the server is dropped, with everything it held in
    /// memory, and started again over the same data and state folders on the same port, so the
    /// page's proxy still reaches it; the page is then loaded afresh and settles on the Projects
    /// home. What the app shows afterwards comes from what it saved.
    pub fn quit_and_reopen_app(&mut self) {
        let Server::InProcess(old) = std::mem::replace(&mut self._server, Server::Stopped) else {
            panic!("only a whole-app stack (Stack::open_app) can quit and reopen");
        };
        let port = old.port;
        // The old server's tasks and its environment go first: the new one sets its own.
        drop(old);
        let data_dir = self.data.path().join("seed");
        let state_dir = self.data.path().join("state");
        let server = AppServer::start_on(&data_dir, &state_dir, port);
        assert_eq!(server.port, port, "the app came back on the same port");
        server.opened();
        self._server = Server::InProcess(Box::new(server));
        self.load_page();
    }
}
