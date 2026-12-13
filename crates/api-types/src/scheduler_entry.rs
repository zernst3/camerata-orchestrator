//! The scheduler entry row of the Schedule health view (#794): its routes, its states, the
//! words the app shows and the request and response shapes, shared by the server and the app.
//!
//! The entry is one launchd file per Mac (not one per project), so every project shows the same
//! row. Its text is built by `camerata_app_core::launchd_entry`; the server's
//! `scheduler_entry` module writes, registers, reads back and removes it, only on the owner's
//! click in the app. The command line never installs it.

use serde::{Deserialize, Serialize};

/// `GET`: the row as it is now.
pub const ROUTE: &str = "/api/schedule/scheduler-entry";
/// `POST` with [`InstallReq`]: write, register and read back the entry the dialog showed.
pub const INSTALL_ROUTE: &str = "/api/schedule/scheduler-entry/install";
/// `POST`: unregister the entry and delete its file.
pub const REMOVE_ROUTE: &str = "/api/schedule/scheduler-entry/remove";

/// The row's check name.
pub const ROW_NAME: &str = "Scheduler entry";

/// Off the Mac there is no launchd and nothing to install.
pub const NOT_MAC_SENTENCE: &str =
    "Scheduling when the app is closed is available on the Mac only.";
/// No entry file.
pub const NOT_INSTALLED_SENTENCE: &str =
    "Not installed. Scheduled inspections run only while Camerata is open.";
/// The entry's program is not on disk any more.
pub const PROGRAM_GONE_SENTENCE: &str =
    "The entry points at a Camerata program that is no longer there.";
/// The entry's text is not the text Camerata would install now.
pub const DIFFERS_SENTENCE: &str = "The entry differs from what Camerata installs.";
/// The file is what Camerata installs, but launchd does not list the job (#1002): it was booted
/// out, launchd refused it at login, or the file was copied in by hand.
pub const NOT_LOADED_SENTENCE: &str = "The entry file is there but launchd is not running it, so \
     scheduled inspections run only while Camerata is open.";
/// The file is what Camerata installs, but asking launchd whether it runs the job failed.
pub const LAUNCHD_UNANSWERED_SENTENCE: &str =
    "Camerata could not ask launchd whether it is running the entry.";

/// The detail under the row when launchd could not be asked: `launchd did not answer: <why>.`
pub fn launchd_did_not_answer(reason: &str) -> String {
    format!(
        "launchd did not answer: {}.",
        reason.trim().trim_end_matches('.')
    )
}

/// The install dialog's first line.
pub const DIALOG_INTRO: &str =
    "Camerata will add one file to this Mac and register it with launchd.";
/// The command the entry runs, shown in the dialog.
pub const DIALOG_COMMAND: &str = "camerata schedule run-due";
/// The dialog's lines after the interval (PO ruling 2 on #794: `RunAtLoad` also fires at once).
pub const DIALOG_AFTER_INTERVAL: &str = "It runs once at login and once right after you click \
     Install. It runs as you, not as an administrator. It holds no key and no client data. Its \
     output goes to Camerata's log folder.";
/// The question **Remove** asks first.
pub const REMOVE_QUESTION: &str =
    "Remove the scheduler entry? Scheduled inspections then run only while Camerata is open.";
/// An install whose dialog showed other text than Camerata would write now writes nothing.
pub const STALE_DIALOG_REASON: &str =
    "the entry Camerata would write changed after this dialog opened; close it and open it again";

/// "every 60 minutes" (or "every minute").
pub fn every(minutes: u32) -> String {
    if minutes == 1 {
        "every minute".to_string()
    } else {
        format!("every {minutes} minutes")
    }
}

/// The row's sentence when the entry is installed.
pub fn installed_sentence(minutes: u32) -> String {
    format!("Installed. Checks {} and at login.", every(minutes))
}

/// The dialog's sentence about what the entry runs, after the command.
pub fn dialog_interval(minutes: u32) -> String {
    format!(", {} while you are logged in.", every(minutes))
}

/// The sentence a failed install shows in the dialog.
pub fn not_installed_because(reason: &str) -> String {
    format!("Not installed: {}.", reason.trim().trim_end_matches('.'))
}

/// The sentence a failed removal shows in the question.
pub fn not_removed_because(reason: &str) -> String {
    format!("Not removed: {}.", reason.trim().trim_end_matches('.'))
}

/// Where the entry stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    /// Not a Mac: nothing to install, no button.
    NotMac,
    /// No entry file.
    NotInstalled,
    /// The file on disk is exactly what Camerata installs and its program is there.
    Installed,
    /// The file's program is not on disk any more.
    ProgramGone,
    /// The file's text is not what Camerata installs now.
    Differs,
    /// The file is what Camerata installs but launchd does not list the job (#1002).
    NotLoaded,
    /// The file is what Camerata installs but launchd could not be asked whether it lists the
    /// job; [`SchedulerEntryView::launchd_error`] says why.
    LaunchdUnanswered,
}

/// The row's status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    Pass,
    Warning,
    Blocked,
    /// Off the Mac: the check does not apply.
    NotAvailable,
}

impl RowStatus {
    /// The word the row shows.
    pub fn label(self) -> &'static str {
        match self {
            RowStatus::Pass => "Pass",
            RowStatus::Warning => "Warning",
            RowStatus::Blocked => "Blocked",
            RowStatus::NotAvailable => "Not available",
        }
    }
}

/// A button on the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowButton {
    Install,
    Show,
    Reinstall,
    Remove,
}

impl RowButton {
    pub fn label(self) -> &'static str {
        match self {
            RowButton::Install => "Install scheduler entry",
            RowButton::Show => "Show entry",
            RowButton::Reinstall => "Reinstall",
            RowButton::Remove => "Remove",
        }
    }
}

impl EntryState {
    pub fn status(self) -> RowStatus {
        match self {
            EntryState::NotMac => RowStatus::NotAvailable,
            EntryState::NotInstalled => RowStatus::Warning,
            EntryState::Installed => RowStatus::Pass,
            EntryState::ProgramGone
            | EntryState::Differs
            | EntryState::NotLoaded
            | EntryState::LaunchdUnanswered => RowStatus::Blocked,
        }
    }

    /// The row's sentence.
    pub fn sentence(self, check_interval_minutes: u32) -> String {
        match self {
            EntryState::NotMac => NOT_MAC_SENTENCE.to_string(),
            EntryState::NotInstalled => NOT_INSTALLED_SENTENCE.to_string(),
            EntryState::Installed => installed_sentence(check_interval_minutes),
            EntryState::ProgramGone => PROGRAM_GONE_SENTENCE.to_string(),
            EntryState::Differs => DIFFERS_SENTENCE.to_string(),
            EntryState::NotLoaded => NOT_LOADED_SENTENCE.to_string(),
            EntryState::LaunchdUnanswered => LAUNCHD_UNANSWERED_SENTENCE.to_string(),
        }
    }

    /// The row's buttons, in order.
    pub fn buttons(self) -> &'static [RowButton] {
        match self {
            EntryState::NotMac => &[],
            EntryState::NotInstalled => &[RowButton::Install],
            EntryState::Installed => &[RowButton::Show, RowButton::Remove],
            EntryState::ProgramGone
            | EntryState::Differs
            | EntryState::NotLoaded
            | EntryState::LaunchdUnanswered => {
                &[RowButton::Show, RowButton::Reinstall, RowButton::Remove]
            }
        }
    }
}

/// `GET` [`ROUTE`], and the answer of a successful install or removal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulerEntryView {
    pub state: EntryState,
    /// The row's sentence, [`EntryState::sentence`].
    pub sentence: String,
    /// The entry's launchd label.
    pub label: String,
    /// The entry file's full path, under `~/Library/LaunchAgents`. `None` off the Mac or when the
    /// home folder is not known.
    pub path: Option<String>,
    /// The complete text **Install** writes now. `None` when it cannot be built; then
    /// [`Self::cannot_build`] says why and no install is offered.
    pub install_text: Option<String>,
    /// Why the entry cannot be built here, as a sentence.
    pub cannot_build: Option<String>,
    /// The file as it is on disk, for **Show entry**. `None` when there is no file.
    pub on_disk_text: Option<String>,
    /// Why the file on disk could not be read, as a sentence.
    pub read_error: Option<String>,
    /// Why launchd could not be asked whether it runs the entry, as a sentence
    /// ([`launchd_did_not_answer`]). Set only with [`EntryState::LaunchdUnanswered`].
    #[serde(default)]
    pub launchd_error: Option<String>,
    /// The check interval the entry runs at.
    pub check_interval_minutes: u32,
    /// The log file the entry's output goes to.
    pub log_path: Option<String>,
}

impl SchedulerEntryView {
    pub fn status(&self) -> RowStatus {
        self.state.status()
    }
}

/// `POST` [`INSTALL_ROUTE`]: the exact text the dialog showed. The server writes only that text,
/// and refuses when what it would write now is different.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallReq {
    pub shown_text: String,
}

/// `POST` [`REMOVE_ROUTE`]: the owner confirmed the removal in the question. A JSON body, so a
/// page elsewhere in the owner's browser cannot send it as a plain form post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveReq {
    pub confirmed: bool,
}

/// Why an unconfirmed removal removes nothing.
pub const NOT_CONFIRMED_REASON: &str = "the removal was not confirmed";

/// The body of a refused install or removal: the sentence to show, and the row as it is after
/// the refusal (nothing half done).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub error: String,
    pub view: SchedulerEntryView,
}
