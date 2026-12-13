//! The one read of SIGHUP's current setting (PR 918, owner ruling of round 3).
//!
//! `camerata inspect` takes SIGHUP over so that a closed terminal stops a run cleanly, but not
//! when the run was started with SIGHUP ignored (`nohup`, a shell's `trap '' HUP`): that operator
//! meant the run to outlive the terminal. No safe call in std, tokio or rustix reads a signal's
//! setting, so this crate makes one read-only `sigaction` call.
//!
//! It is the workspace's only unsafe code. The workspace forbids `unsafe_code`; this crate denies
//! it and allows it on its one block, and `tests/unsafe_pin.rs` fails if a second block appears
//! here or `unsafe` appears in any other crate.

/// Whether SIGHUP is set to ignored in this process now: `Some(true)` when it is ignored,
/// `Some(false)` when it is at its default or handled, `None` when it cannot be read (the call
/// failed, or the target is not Unix). Installs nothing.
#[cfg(unix)]
pub fn sighup_ignored() -> Option<bool> {
    let mut old = std::mem::MaybeUninit::<libc::sigaction>::zeroed();
    #[allow(unsafe_code)]
    // SAFETY: `sigaction` with a null new action only reads: it installs nothing and writes the
    // current SIGHUP action into `old`, which is a valid, aligned and writable `sigaction` owned by
    // this frame for the whole call. `old` starts as all zeroes, a valid `sigaction` (integers, a
    // signal set and, on Linux, an optional function pointer, for which zero is `None`), so
    // reading its handler afterwards is sound whether or not the call wrote it.
    let (status, handler) = unsafe {
        let status = libc::sigaction(libc::SIGHUP, std::ptr::null(), old.as_mut_ptr());
        (status, old.assume_init_ref().sa_sigaction)
    };
    (status == 0).then_some(handler == libc::SIG_IGN)
}

/// Not Unix: there is no SIGHUP to read.
#[cfg(not(unix))]
pub fn sighup_ignored() -> Option<bool> {
    None
}
