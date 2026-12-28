//! A second DevTools connection, to the browser itself (#608 review, round 4). `headless_chrome`
//! keeps its own browser-level calls private, and Chrome refuses browser contexts to a page's
//! session ("Not allowed"), so the capture opens this one for exactly that: making a browser
//! context for each shot, listing the contexts, and disposing of one.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// The connection and the id of the last call made on it.
type Socket = (WebSocket<MaybeTlsStream<TcpStream>>, u64);

pub struct BrowserLink {
    socket: Mutex<Socket>,
    /// How long one call may wait for Chrome's answer.
    patience: Duration,
}

impl BrowserLink {
    /// Connect to the browser's DevTools at `ws_url` (`ws://127.0.0.1:PORT/devtools/browser/ID`).
    pub fn open(ws_url: &str, patience: Duration) -> Result<Self, String> {
        let (socket, _) = tungstenite::connect(ws_url)
            .map_err(|e| format!("could not open a second DevTools connection to Chrome: {e}"))?;
        if let MaybeTlsStream::Plain(tcp) = socket.get_ref() {
            tcp.set_read_timeout(Some(patience))
                .map_err(|e| format!("could not bound the DevTools connection's reads: {e}"))?;
        }
        Ok(Self {
            socket: Mutex::new((socket, 0)),
            patience,
        })
    }

    /// Call `method` with `params` on the browser and return its result. Events and answers to
    /// other calls are skipped; an error answer is an error, in Chrome's words.
    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut guard = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        let (socket, last) = &mut *guard;
        *last += 1;
        let id = *last;
        let request = json!({ "id": id, "method": method, "params": params }).to_string();
        socket
            .send(Message::text(request))
            .map_err(|e| format!("{method} could not be sent: {e}"))?;
        let start = Instant::now();
        loop {
            if start.elapsed() > self.patience {
                return Err(format!(
                    "Chrome did not answer {method} within {:?}",
                    self.patience
                ));
            }
            let message = match socket.read() {
                Ok(message) => message,
                // Cut short by a signal of the program (`chrome_process::connect` says when):
                // the connection is as it was, and the answer is still to come.
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("{method} got no answer: {e}")),
            };
            let Message::Text(text) = message else {
                continue;
            };
            let reply: Value = serde_json::from_str(text.as_str())
                .map_err(|e| format!("{method}: Chrome's answer is not JSON: {e}"))?;
            if reply["id"] != json!(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Err(format!("{method} failed: {}", error["message"]));
            }
            return Ok(reply["result"].clone());
        }
    }

    /// A new browser context: its own storage, history (so its own `:visited` links) and cache,
    /// shared with no other context. Returns its id.
    pub fn create_context(&self) -> Result<String, String> {
        let result = self.call("Target.createBrowserContext", json!({}))?;
        result["browserContextId"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("Target.createBrowserContext gave no id: {result}"))
    }

    /// Dispose of the browser context `id`, closing any page still open in it.
    pub fn dispose_context(&self, id: &str) -> Result<(), String> {
        self.call(
            "Target.disposeBrowserContext",
            json!({ "browserContextId": id }),
        )
        .map(|_| ())
    }

    /// The browser contexts that exist now, apart from the default one.
    pub fn contexts(&self) -> Result<Vec<String>, String> {
        let result = self.call("Target.getBrowserContexts", json!({}))?;
        Ok(result["browserContextIds"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }
}
