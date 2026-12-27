//! Addresses and proxies for tests that use the network of this machine.
//!
//! Two faults made tests fail at random here:
//!
//! * A test took a free port from the system, let it go and used it a moment later. The system
//!   gives a free port to whoever asks next, and another test asks all the time. [`OwnAddress`] is
//!   an address the system gives to nobody.
//! * A test sent everything to a proxy that is not there, so that nothing leaves the machine. The
//!   variables count for the whole test program, so every other test that asked its own server at
//!   that moment went to that proxy too. [`no_way_out`] leaves this machine's own addresses out.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};

use crate::EnvGuard;

/// The ports an [`OwnAddress`] comes from. They lie below the ones that Linux (from 32768) and
/// macOS (from 49152) hand out by themselves, to a listener on port 0 and to each connection.
const FIRST: u16 = 20_000;
const HOW_MANY: u16 = 12_000;

/// A loopback address that nothing listens on until its test does. No other test gets it, in this
/// process or another one, for as long as this value lives, however often the test's servers on it
/// come and go.
///
/// It is held by a UDP socket on the same number, which is in no TCP listener's way and is gone
/// with the process.
pub struct OwnAddress {
    held: UdpSocket,
}

impl OwnAddress {
    /// Take one that is free now.
    ///
    /// # Panics
    /// When none is.
    #[must_use]
    pub fn take() -> Self {
        static TAKEN: AtomicU16 = AtomicU16::new(0);
        // Processes that start together begin at different places, so they rarely meet.
        let first = (std::process::id() % u32::from(HOW_MANY)) as u16;
        for _ in 0..HOW_MANY {
            let next = TAKEN.fetch_add(1, Ordering::Relaxed) % HOW_MANY;
            let port = FIRST + (first.wrapping_mul(37) % HOW_MANY + next) % HOW_MANY;
            let at = (Ipv4Addr::LOCALHOST, port);
            if let Ok(held) = UdpSocket::bind(at) {
                // A program of this machine may listen there. It is asked, not tried with a listener:
                // a program another test starts at that moment has a copy of every open socket until
                // it runs, and the address would stay taken for as long.
                let answer = TcpStream::connect(at);
                if answer.is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused) {
                    return Self { held };
                }
            }
        }
        panic!("no free port from {FIRST} on");
    }

    /// `127.0.0.1` and the port.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.held.local_addr().expect("a bound socket has one")
    }
}

/// Every request that would leave this machine goes to a closed port of it and fails at once.
/// Requests to this machine itself are not touched: the other tests of the program run at the same
/// time and ask servers of their own.
///
/// The caller carries the `process_env` key, as for every [`EnvGuard`], and may put the guards into
/// a list with others.
#[must_use = "the way out is open again as soon as they are dropped; bind them with `let _env = ...`"]
pub fn no_way_out() -> Vec<EnvGuard> {
    let this_machine =
        ["NO_PROXY", "no_proxy"].map(|name| EnvGuard::set(name, "127.0.0.1,localhost,::1"));
    let proxies = [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .map(|name| EnvGuard::set(name, "http://127.0.0.1:9"));
    // A list is dropped from its front: the exception for this machine is there from before the
    // first proxy until after the last one.
    proxies.into_iter().chain(this_machine).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn an_own_address_is_nobodys_until_its_test_listens_on_it() {
        let mut all: Vec<OwnAddress> = (0..50).map(|_| OwnAddress::take()).collect();
        let mut ports: Vec<u16> = all.iter().map(|own| own.addr().port()).collect();
        ports.sort_unstable();
        ports.dedup();
        assert_eq!(ports.len(), all.len(), "each has its own");
        let handed_out = FIRST..FIRST + HOW_MANY;
        assert!(ports.iter().all(|port| handed_out.contains(port)));

        // Its servers come and go; the address stays its test's.
        let own = all.pop().unwrap();
        for _ in 0..3 {
            drop(TcpListener::bind(own.addr()).expect("free for its test"));
        }
        assert!(
            UdpSocket::bind(own.addr()).is_err(),
            "another test that looks there goes on to the next"
        );
    }

    #[test]
    fn a_port_a_program_listens_on_is_passed_over() {
        let first = OwnAddress::take();
        let at = first.addr();
        let _program = TcpListener::bind(at).unwrap();
        drop(first);
        assert!((0..200).all(|_| OwnAddress::take().addr() != at));
    }

    /// What another test of the program sees at any moment: never a proxy without the exception.
    #[test]
    fn this_machine_is_left_out_for_as_long_as_there_is_a_proxy() {
        let read = |name: &str| std::env::var(name).unwrap_or_default();
        let before = [read("ALL_PROXY"), read("NO_PROXY")];
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            let looks = scope.spawn(|| {
                let mut seen = 0_u32;
                while !done.load(Ordering::Relaxed) {
                    // One look at all of it: read one after the other, a pause in between shows
                    // the time before and the time after as one.
                    let all: BTreeMap<_, _> = std::env::vars_os().collect();
                    let has = |name: &str, value: &str| {
                        all.get(std::ffi::OsStr::new(name))
                            .is_some_and(|v| v.to_string_lossy().contains(value))
                    };
                    let dead = has("ALL_PROXY", "127.0.0.1:9");
                    assert!(!dead || has("NO_PROXY", "127.0.0.1"));
                    seen += u32::from(dead);
                }
                seen
            });
            for _ in 0..2_000 {
                let _none = no_way_out();
                std::thread::yield_now();
            }
            done.store(true, Ordering::Relaxed);
            looks.join().unwrap();
        });
        assert_eq!([read("ALL_PROXY"), read("NO_PROXY")], before);
    }
}
