//! Prints that never panic (#944).
//!
//! `println!` and `eprintln!` panic when the write fails: EIO once the terminal is gone (closed,
//! hung up), EPIPE once the reader of a pipe went away. A run that panics there exits 101 with no
//! stop note and its live batches left running. Every progress and status print of the command
//! line's run paths goes through [`outln!`], [`out!`] and [`errln!`] instead, which write the same
//! text and drop a failed write.
//!
//! The crate denies `clippy::print_stdout` and `clippy::print_stderr` (see `lib.rs`), so a new
//! bare `println!` or `eprintln!` on those paths fails the clippy gate.

use std::fmt::Arguments;
use std::io::Write;

/// Write `args` to standard output. Never panics: a failed write is dropped. Buffered like
/// `print!` (a whole line is written at its newline).
pub fn stdout(args: Arguments<'_>) {
    let _ = std::io::stdout().lock().write_fmt(args);
}

/// Write `args` to standard error. Never panics: a failed write is dropped.
pub fn stderr(args: Arguments<'_>) {
    let _ = std::io::stderr().lock().write_fmt(args);
}

/// `print!` that never panics.
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::print::stdout(::std::format_args!($($arg)*))
    };
}

/// `println!` that never panics.
#[macro_export]
macro_rules! outln {
    () => {
        $crate::print::stdout(::std::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::print::stdout(::std::format_args!("{}\n", ::std::format_args!($($arg)*)))
    };
}

/// `eprintln!` that never panics.
#[macro_export]
macro_rules! errln {
    () => {
        $crate::print::stderr(::std::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::print::stderr(::std::format_args!("{}\n", ::std::format_args!($($arg)*)))
    };
}
