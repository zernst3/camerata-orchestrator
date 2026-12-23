//! The scheduler entry text (#794): the exact launchd entry Camerata installs on the owner's Mac.
//!
//! One pure function, [`build_launchd_entry`], builds the entry's text and the full path of its
//! file. The install dialog, `camerata schedule print-launchd` (#499) and the drift check all
//! show and compare this one text, so what the owner reads before clicking **Install** is the
//! byte-for-byte text that gets written.
//!
//! This module only builds text. It reads no file, writes no file, spawns no process and never
//! calls `launchctl`. Writing, registering, reading back and removing the entry is the server's
//! `scheduler_entry` module, on the owner's click in the app; drift detection is
//! [`crate::launchd_drift`]. The command line never installs it (ruling D1, #499).
//!
//! The entry holds exactly the keys in [`ALLOWED_KEYS`]: no user or root key (it runs as the
//! logged-in owner), no API key and no client data. Its one environment value is the switch of the
//! scheduled inspections, always `true`: launchd starts the check without the environment the app
//! was started with, and `camerata schedule run-due` does nothing while that part is off. Models and
//! rules come from the project settings when the check runs, never from the entry.

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// The entry's launchd label, which also names its file (`<label>.plist`).
///
/// PO ruling 1 on #794 (2026-12-07): reverse DNS of the owned domain. `dev.camerata.*` is the
/// developer tooling namespace on the same Mac. Changing the label after the install part ships
/// strands every entry already installed under the old one, so it is a public constant that the
/// install, drift and remove code all read.
pub const LABEL: &str = "com.cantusworks.camerata.scheduler";

/// The check interval when the owner has not chosen one. The setting itself is #499's.
pub const DEFAULT_CHECK_INTERVAL_MINUTES: u32 = 60;

/// The longest check interval the entry can hold. launchd counts `StartInterval` in seconds as
/// an unsigned 32-bit number, so a longer interval would not fit it.
pub const MAX_CHECK_INTERVAL_MINUTES: u32 = u32::MAX / 60;

/// The arguments after the program path: the entry runs `<program> schedule run-due`.
pub const RUN_DUE_ARGS: [&str; 2] = ["schedule", "run-due"];

/// The one file in the log folder that receives both the standard output and the standard
/// error of each check, as the repository's existing launchd entry does.
pub const LOG_FILE_NAME: &str = "schedule-run-due.log";

/// The folder under the home folder where per-user launchd entries live.
pub const LAUNCH_AGENTS_DIR: &str = "Library/LaunchAgents";

/// Every key the entry holds, and the only keys it may hold.
pub const ALLOWED_KEYS: [&str; 8] = [
    "Label",
    "ProgramArguments",
    "StartInterval",
    "RunAtLoad",
    "StandardOutPath",
    "StandardErrorPath",
    "EnvironmentVariables",
    "CAMERATA_FEATURE_SCHEDULED_INSPECTIONS",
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
/// - `EnvironmentVariables`: the switch of the scheduled inspections and nothing else, so the
///   check runs with that part on.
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
  <key>EnvironmentVariables</key>
  <dict>
    <key>CAMERATA_FEATURE_SCHEDULED_INSPECTIONS</key>
    <string>true</string>
  </dict>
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
    /// Longer than [`MAX_CHECK_INTERVAL_MINUTES`]: the seconds would not fit the number launchd
    /// reads.
    IntervalTooLong,
    /// A `.` or `..` part makes the path read like one place and resolve to another: a program
    /// path that starts like the app could run something elsewhere, and a home folder of
    /// `/Users/auditor/../..` would place the entry in the machine-wide folder for every user.
    DotPart(PathRole),
    /// The path is only `/`. A home folder of `/` would place the entry in the machine-wide
    /// `/Library/LaunchAgents`, not the owner's own, and `/` is neither a program nor a log
    /// folder.
    BareRoot(PathRole),
    /// The text is UTF-8, so a path that is not cannot be written into it faithfully.
    NotUtf8(PathRole),
    /// A control character, an invisible formatting character (a direction override, a
    /// zero-width or soft character), a line or paragraph separator or a Unicode noncharacter.
    /// XML 1.0 cannot hold most control characters or U+FFFE and U+FFFF even escaped, and it
    /// discourages the other noncharacters, so the file might not be valid XML. The others
    /// would make the path the owner reads in the dialog differ from the path launchd runs.
    UnsafeCharacter(PathRole),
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
            EntryError::IntervalTooLong => write!(
                f,
                "The check interval must be at most {MAX_CHECK_INTERVAL_MINUTES} minutes."
            ),
            EntryError::DotPart(role) => {
                write!(f, "{} must not contain . or .. parts.", role.name())
            }
            EntryError::BareRoot(role) => write!(
                f,
                "{} must name {}, not /.",
                role.name(),
                match role {
                    PathRole::Program => "a program",
                    PathRole::LogFolder | PathRole::Home => "a folder",
                }
            ),
            EntryError::NotUtf8(role) => write!(
                f,
                "{} is not valid UTF-8 text, which the entry cannot hold.",
                role.name()
            ),
            EntryError::UnsafeCharacter(role) => write!(
                f,
                "{} holds a control or invisible character, which the entry cannot hold.",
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
    if inputs.check_interval_minutes > MAX_CHECK_INTERVAL_MINUTES {
        return Err(EntryError::IntervalTooLong);
    }

    // At most `u32::MAX / 60` minutes, so the seconds fit in u32; u64 keeps the product exact.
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

/// The entry file of `home`: where [`build_launchd_entry`] places it. Removing and reading the
/// entry need only this, not a buildable entry.
pub fn entry_file(home: &Path) -> PathBuf {
    entry_path(home)
}

/// Refuses a path that is not absolute, holds a `.` or `..` part, is only `/`, is not UTF-8 or
/// holds an unsafe character; returns its text otherwise. The absolute check comes first so its
/// sentence is the one a relative path gets, whatever else is wrong with it.
///
/// An accepted path is the root followed by one or more plain names, so it reads as exactly
/// the place it resolves to.
fn checked_path(path: &Path, role: PathRole) -> Result<&str, EntryError> {
    if !path.is_absolute() {
        return Err(match role {
            PathRole::Program => EntryError::ProgramNotAbsolute,
            PathRole::LogFolder => EntryError::LogFolderNotAbsolute,
            PathRole::Home => EntryError::HomeNotAbsolute,
        });
    }
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return Err(EntryError::DotPart(role));
    }
    let mut names = 0usize;
    for component in components {
        match component {
            Component::Normal(_) => names += 1,
            Component::ParentDir
            | Component::CurDir
            | Component::RootDir
            | Component::Prefix(_) => return Err(EntryError::DotPart(role)),
        }
    }
    let text = path.to_str().ok_or(EntryError::NotUtf8(role))?;
    // `components()` drops a `.` that is not the first part, so the text is checked as well.
    if text.split('/').any(|part| part == "." || part == "..") {
        return Err(EntryError::DotPart(role));
    }
    if names == 0 {
        return Err(EntryError::BareRoot(role));
    }
    if text.chars().any(is_unsafe_char) {
        return Err(EntryError::UnsafeCharacter(role));
    }
    Ok(text)
}

/// A character the entry refuses in a path: one XML 1.0 cannot hold, or one that makes the text
/// the owner reads differ from the path launchd runs.
///
/// - Control characters (Unicode Cc: C0, DEL and C1).
/// - Invisible formatting characters (Unicode Cf), listed by range from the Unicode character
///   database, among them the soft hyphen, the zero-width characters, the direction marks,
///   embeddings, overrides and isolates and the byte order mark.
/// - The line and paragraph separators U+2028 and U+2029.
/// - Unicode noncharacters (U+FDD0 to U+FDEF and the last two code points of every plane).
fn is_unsafe_char(c: char) -> bool {
    const FORMAT_RANGES: &[(u32, u32)] = &[
        (0x00AD, 0x00AD),
        (0x0600, 0x0605),
        (0x061C, 0x061C),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x180E, 0x180E),
        (0x200B, 0x200F),
        (0x2028, 0x202E),
        (0x2060, 0x2064),
        (0x2066, 0x206F),
        (0xFEFF, 0xFEFF),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0001, 0xE0001),
        (0xE0020, 0xE007F),
    ];
    let code = u32::from(c);
    c.is_control()
        || FORMAT_RANGES
            .iter()
            .any(|&(low, high)| (low..=high).contains(&code))
        || (0xFDD0..=0xFDEF).contains(&code)
        || code & 0xFFFE == 0xFFFE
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
