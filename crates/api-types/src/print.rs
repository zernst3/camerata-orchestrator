//! Prints that never panic (#944).
//!
//! `println!` and `eprintln!` panic when the write fails: EIO once the terminal is gone (closed,
//! hung up), EPIPE once the reader of a pipe went away. Code that runs inside `camerata inspect`'s
//! pipeline panicking there ends the run with 101, no stop note and its live batches running. So
//! this crate prints through [`outln!`], [`out!`] and [`errln!`], which write the same text and
//! drop a failed write, and denies `clippy::print_stdout` and `clippy::print_stderr` (see the crate
//! root).
//!
//! A deliberate private copy (owner ruling on PR 1038: no shared crate, no shared public
//! function). The command line's `crates/cli/src/print.rs` and the copies in `camerata-server`,
//! `camerata-llm`, `camerata-checks` and `camerata-api-types` keep the same two writers, line for
//! line, from `// -- writers` on; `crates/cli/tests/print_copies_match.rs` fails when they differ.

// A crate that prints only to one stream keeps both writers, so the copies stay identical.
#![allow(dead_code)]

// -- writers (identical in every copy)

use std::fmt::Arguments;
use std::io::Write;

/// Write `args` to standard output. Never panics: a failed write is dropped. Buffered like
/// `print!` (a whole line is written at its newline).
pub(crate) fn stdout(args: Arguments<'_>) {
    let _ = std::io::stdout().lock().write_fmt(args);
}

/// Write `args` to standard error. Never panics: a failed write is dropped.
pub(crate) fn stderr(args: Arguments<'_>) {
    let _ = std::io::stderr().lock().write_fmt(args);
}

// -- end of writers

/// `print!` that never panics.
#[allow(unused_macros)]
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::print::stdout(::std::format_args!($($arg)*))
    };
}

/// `println!` that never panics.
#[allow(unused_macros)]
macro_rules! outln {
    () => {
        $crate::print::stdout(::std::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::print::stdout(::std::format_args!("{}\n", ::std::format_args!($($arg)*)))
    };
}

/// `eprintln!` that never panics.
#[allow(unused_macros)]
macro_rules! errln {
    () => {
        $crate::print::stderr(::std::format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::print::stderr(::std::format_args!("{}\n", ::std::format_args!($($arg)*)))
    };
}

#[allow(unused_imports)]
pub(crate) use {errln, out, outln};
