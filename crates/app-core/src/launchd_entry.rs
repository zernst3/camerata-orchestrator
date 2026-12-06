//! The scheduler entry text (#794): the exact launchd entry Camerata installs on the owner's Mac.
//!
//! One pure function, [`build_launchd_entry`], builds the entry's text and the full path of its
//! file. The install dialog, `camerata schedule print-launchd` (#499) and the drift check all
//! show and compare this one text, so what the owner reads before clicking **Install** is the
//! byte-for-byte text that gets written.
//!
//! This module only builds text. It reads no file, writes no file, spawns no process and never
//! calls `launchctl`; writing, registering, reading back and removing the entry are later parts
//! of #794, and the command line never installs it (ruling D1, #499).
//!
//! The entry holds exactly the keys in [`ALLOWED_KEYS`]: no environment value, no user or root
//! key (it runs as the logged-in owner), no API key and no client data. Models and rules come
//! from the project settings when `camerata schedule run-due` runs, never from the entry.

use std::fmt;
use std::path::{Path, PathBuf};

/// The entry's launchd label, which also names its file (`<label>.plist`).
///
/// Changing it after the install part of #794 ships strands every entry already installed under
/// the old label, so it is a public constant that the install, drift and remove code all read.
pub const LABEL: &str = "dev.camerata.schedule-run-due";

/// The check interval when the owner has not chosen one. The setting itself is #499's.
pub const DEFAULT_CHECK_INTERVAL_MINUTES: u32 = 60;

/// The arguments after the program path: the entry runs `<program> schedule run-due`.
pub const RUN_DUE_ARGS: [&str; 2] = ["schedule", "run-due"];

/// The one file in the log folder that receives both the standard output and the standard
/// error of each check, as the repository's existing launchd entry does.
pub const LOG_FILE_NAME: &str = "schedule-run-due.log";

/// The folder under the home folder where per-user launchd entries live.
pub const LAUNCH_AGENTS_DIR: &str = "Library/LaunchAgents";

/// Every key the entry holds, and the only keys it may hold.
pub const ALLOWED_KEYS: [&str; 6] = [
    "Label",
    "ProgramArguments",
    "StartInterval",
    "RunAtLoad",
    "StandardOutPath",
    "StandardErrorPath",
];

/// The entry's text with four placeholders. It holds no path of any machine: every path comes
/// from [`EntryInputs`], escaped, at build time.
///
/// - `Label`: names the entry so launchd, the drift check and **Remove** can find it.
/// - `ProgramArguments`: the absolute program path, then `schedule run-due`. No shell runs it,
///   so nothing in it is expanded.
/// - `StartInterval`: the check interval in seconds. launchd runs the check this often while the
///   owner is logged in; a check that finds nothing due starts nothing.
/// - `RunAtLoad`: one check at login, so a slot missed while the Mac was off is caught up.
/// - `StandardOutPath` and `StandardErrorPath`: the one log file in Camerata's log folder, so a
///   failed check leaves a reason the owner can read.
pub const TEMPLATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>__LABEL__</string>
  <key>ProgramArguments</key>
  <array>
    <string>__PROGRAM__</string>
    <string>schedule</string>
    <string>run-due</string>
  </array>
  <key>StartInterval</key>
  <integer>__START_INTERVAL__</integer>
  <key>RunAtLoad</key>
  <true/>
  <key>StandardOutPath</key>
  <string>__LOG_PATH__</string>
  <key>StandardErrorPath</key>
  <string>__LOG_PATH__</string>
</dict>
</plist>
"#;

const PH_LABEL: &str = "__LABEL__";
const PH_PROGRAM: &str = "__PROGRAM__";
const PH_START_INTERVAL: &str = "__START_INTERVAL__";
const PH_LOG_PATH: &str = "__LOG_PATH__";

/// What the entry is built from. The caller finds each value; this module checks and writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryInputs<'a> {
    /// The absolute path of the `camerata` program launchd runs.
    pub program: &'a Path,
    /// How often launchd runs the check, in minutes. At least 1.
    pub check_interval_minutes: u32,
    /// Camerata's log folder, absolute. The log file goes inside it.
    pub log_folder: &'a Path,
    /// The owner's home folder, absolute. It only places the file; it is never written into the
    /// text.
    pub home: &'a Path,
}

/// The built entry: its full file path and its complete text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchdEntry {
    /// `<home>/Library/LaunchAgents/<LABEL>.plist`.
    pub path: PathBuf,
    /// The plist text, exactly as it is written and shown.
    pub text: String,
}

/// Which input a refusal is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRole {
    Program,
    LogFolder,
    Home,
}

impl PathRole {
    fn name(self) -> &'static str {
        match self {
            PathRole::Program => "The Camerata program path",
            PathRole::LogFolder => "The log folder path",
            PathRole::Home => "The home folder path",
        }
    }
}

/// Why the entry was not built. Each displays as one plain sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryError {
    /// A relative program path would depend on how launchd resolves it, not on where Camerata
    /// is, so the entry could run some other program of that name.
    ProgramNotAbsolute,
    /// A relative log path would be resolved by launchd, not by Camerata, so the log could land
    /// anywhere.
    LogFolderNotAbsolute,
    /// The entry file must land in the owner's own `Library/LaunchAgents`.
    HomeNotAbsolute,
    /// A check every 0 minutes is not an interval.
    IntervalZero,
    /// The text is UTF-8, so a path that is not cannot be written into it faithfully.
    NotUtf8(PathRole),
    /// XML 1.0 cannot hold most control characters even escaped, so the file would not be valid
    /// XML, and a line break would change the path the owner reads in the dialog.
    ControlCharacter(PathRole),
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntryError::ProgramNotAbsolute => {
                f.write_str("The Camerata program path must be absolute, starting with /.")
            }
            EntryError::LogFolderNotAbsolute => {
                f.write_str("The log folder path must be absolute, starting with /.")
            }
            EntryError::HomeNotAbsolute => {
                f.write_str("The home folder path must be absolute, starting with /.")
            }
            EntryError::IntervalZero => {
                f.write_str("The check interval must be at least 1 minute.")
            }
            EntryError::NotUtf8(role) => write!(
                f,
                "{} is not valid UTF-8 text, which the entry cannot hold.",
                role.name()
            ),
            EntryError::ControlCharacter(role) => write!(
                f,
                "{} holds a control character, which the entry cannot hold.",
                role.name()
            ),
        }
    }
}

impl std::error::Error for EntryError {}

/// Builds the entry's text and file path from `inputs`, or says in one sentence why not.
///
/// Pure: the same inputs always give the same bytes, and nothing outside the return value is
/// read or changed.
pub fn build_launchd_entry(inputs: &EntryInputs<'_>) -> Result<LaunchdEntry, EntryError> {
    let program = checked_path(inputs.program, PathRole::Program)?;
    let log_folder = checked_path(inputs.log_folder, PathRole::LogFolder)?;
    checked_path(inputs.home, PathRole::Home)?;
    if inputs.check_interval_minutes == 0 {
        return Err(EntryError::IntervalZero);
    }

    // u64, so the largest u32 minute count cannot overflow when turned into seconds.
    let start_interval_seconds = u64::from(inputs.check_interval_minutes) * 60;
    let log_path = Path::new(log_folder).join(LOG_FILE_NAME);
    // `log_folder` is checked UTF-8 and the file name is ASCII, so the joined path is UTF-8.
    let log_path = log_path
        .to_str()
        .ok_or(EntryError::NotUtf8(PathRole::LogFolder))?;

    let text = fill_template(&[
        (PH_LABEL, xml_escape(LABEL)),
        (PH_PROGRAM, xml_escape(program)),
        (PH_START_INTERVAL, start_interval_seconds.to_string()),
        (PH_LOG_PATH, xml_escape(log_path)),
    ]);

    Ok(LaunchdEntry {
        path: entry_path(inputs.home),
        text,
    })
}

/// `<home>/Library/LaunchAgents/<LABEL>.plist`.
fn entry_path(home: &Path) -> PathBuf {
    home.join(LAUNCH_AGENTS_DIR).join(format!("{LABEL}.plist"))
}

/// Refuses a path that is not absolute, not UTF-8 or holds a control character; returns its
/// text otherwise. The absolute check comes first so its sentence is the one a relative path
/// gets, whatever else is wrong with it.
fn checked_path(path: &Path, role: PathRole) -> Result<&str, EntryError> {
    if !path.is_absolute() {
        return Err(match role {
            PathRole::Program => EntryError::ProgramNotAbsolute,
            PathRole::LogFolder => EntryError::LogFolderNotAbsolute,
            PathRole::Home => EntryError::HomeNotAbsolute,
        });
    }
    let text = path.to_str().ok_or(EntryError::NotUtf8(role))?;
    if text.chars().any(char::is_control) {
        return Err(EntryError::ControlCharacter(role));
    }
    Ok(text)
}

/// Writes [`TEMPLATE`] with each placeholder replaced by its value, in one pass.
///
/// A value is written once and never scanned again, so a path that happens to contain a
/// placeholder name (say `/opt/__LOG_PATH__/camerata`) is written as it is and cannot pull another
/// value into the text, which a chain of `str::replace` calls would allow.
fn fill_template(values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(TEMPLATE.len() + 256);
    let mut rest = TEMPLATE;
    loop {
        let next = values
            .iter()
            .filter_map(|(name, value)| rest.find(name).map(|at| (at, *name, value)))
            .min_by_key(|(at, _, _)| *at);
        match next {
            Some((at, name, value)) => {
                out.push_str(&rest[..at]);
                out.push_str(value);
                rest = &rest[at + name.len()..];
            }
            None => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

/// Escapes the five XML special characters, so any path is written as text, never as markup.
fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
#[path = "launchd_entry_tests.rs"]
mod tests;
