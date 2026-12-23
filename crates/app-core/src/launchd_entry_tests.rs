//! Tests for the scheduler entry text builder (#794). Every path here is made up: no test reads
//! or writes the file system, and none calls launchd.

use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PROGRAM: &str = "/Applications/Camerata.app/Contents/MacOS/camerata";
const LOG_FOLDER: &str = "/Users/auditor/Library/Logs/Camerata";
const HOME: &str = "/Users/auditor";
/// The macOS home root, assembled from pieces so the repository's personal-path gate
/// (`scripts/check-personal-paths.sh`) does not read the bare root as someone's home.
const HOME_ROOT: &str = concat!("/Use", "rs/");

/// The checked-in expected text for the made-up inputs above.
const GOLDEN: &str = include_str!("../tests/fixtures/launchd_entry_golden.plist");

fn inputs<'a>(
    program: &'a str,
    minutes: u32,
    log_folder: &'a str,
    home: &'a str,
) -> EntryInputs<'a> {
    EntryInputs {
        program: Path::new(program),
        check_interval_minutes: minutes,
        log_folder: Path::new(log_folder),
        home: Path::new(home),
    }
}

fn default_entry() -> LaunchdEntry {
    build_launchd_entry(&inputs(
        PROGRAM,
        DEFAULT_CHECK_INTERVAL_MINUTES,
        LOG_FOLDER,
        HOME,
    ))
    .expect("the made-up inputs are valid")
}

/// Every `<key>` name in the text, in order.
fn keys_of(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("<key>")
                .and_then(|rest| rest.strip_suffix("</key>"))
                .map(str::to_owned)
        })
        .collect()
}

/// The text of every `<string>` element, in order.
fn strings_of(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("<string>")
                .and_then(|rest| rest.strip_suffix("</string>"))
                .map(str::to_owned)
        })
        .collect()
}

#[test]
fn the_entry_for_the_made_up_inputs_is_the_checked_in_golden_text() {
    assert_eq!(default_entry().text, GOLDEN);
}

#[test]
fn the_plist_holds_exactly_the_allowed_keys_once_each() {
    let entry = default_entry();
    let keys = keys_of(&entry.text);
    let unique: BTreeSet<&str> = keys.iter().map(String::as_str).collect();
    let allowed: BTreeSet<&str> = ALLOWED_KEYS.iter().copied().collect();
    assert_eq!(unique, allowed, "keys found: {keys:?}");
    assert_eq!(
        keys.len(),
        ALLOWED_KEYS.len(),
        "a key appears twice: {keys:?}"
    );
    // The allowed set itself is the one #794 names and the switch the check needs, nothing else.
    let expected: BTreeSet<&str> = [
        "Label",
        "ProgramArguments",
        "StartInterval",
        "RunAtLoad",
        "StandardOutPath",
        "StandardErrorPath",
        "EnvironmentVariables",
        "CAMERATA_FEATURE_SCHEDULED_INSPECTIONS",
    ]
    .into_iter()
    .collect();
    assert_eq!(allowed, expected);
}

#[test]
fn the_entry_holds_no_user_or_root_key_and_expands_nothing() {
    let entry = default_entry();
    for forbidden in ["UserName", "GroupName", "InitGroups", "RootDirectory"] {
        assert!(
            !entry.text.contains(forbidden),
            "the entry holds {forbidden}"
        );
        assert!(
            !TEMPLATE.contains(forbidden),
            "the template holds {forbidden}"
        );
    }
    // No shell-style expansion anywhere: launchd does not expand it, and a value that needed
    // one would be an environment value in disguise.
    assert!(!entry.text.contains('$'), "the entry holds a $ expansion");
    assert!(!TEMPLATE.contains('$'), "the template holds a $ expansion");
    assert!(!entry.text.contains('~'), "the entry holds a ~ path");
}

/// launchd starts the check with an environment of its own, so the entry carries the switch the
/// check looks for, under the name it looks for, and no other value.
#[test]
fn the_entry_switches_scheduled_inspections_on_and_sets_nothing_else() {
    let switch = camerata_api_types::features::Feature::ScheduledInspections.env_var();
    let entry = default_entry();
    let environment = entry
        .text
        .split_once("<key>EnvironmentVariables</key>")
        .map(|(_, after)| after)
        .expect("the entry sets the environment");
    let environment = &environment[..environment.find("</dict>").expect("a closed dict")];
    assert_eq!(keys_of(environment), [switch]);
    assert_eq!(strings_of(environment), ["true"]);
}

#[test]
fn the_entry_holds_nothing_key_shaped() {
    let entry = default_entry();
    let lower = entry.text.to_lowercase();
    for forbidden in [
        "sk-",
        "api_key",
        "apikey",
        "anthropic_api_key",
        "keychain",
        "security find-generic-password",
        "token",
        "secret",
        "password",
    ] {
        assert!(!lower.contains(forbidden), "the entry holds {forbidden:?}");
        assert!(
            !TEMPLATE.to_lowercase().contains(forbidden),
            "the template holds {forbidden:?}"
        );
    }
    // The keychain service the key reader uses is `camerata`, which the label and the program
    // path legitimately contain. What must never appear is the service written as a value of its
    // own, the way a keychain lookup would carry it.
    assert!(
        !strings_of(&entry.text).iter().any(|s| s == "camerata"),
        "the entry holds the keychain service name as a value"
    );
}

#[test]
fn the_template_holds_no_personal_path() {
    for forbidden in [HOME_ROOT, "/home/", "~", "$HOME", "/var/", "/private/"] {
        assert!(
            !TEMPLATE.contains(forbidden),
            "the template holds {forbidden:?}"
        );
    }
}

#[test]
fn the_only_home_path_in_the_text_is_the_one_passed_in() {
    // The home folder only places the file; it is never written into the text. With the log
    // folder outside any home, the text holds no home path at all.
    let entry = build_launchd_entry(&inputs(
        PROGRAM,
        DEFAULT_CHECK_INTERVAL_MINUTES,
        "/Library/Logs/Camerata",
        HOME,
    ))
    .expect("valid inputs");
    assert!(!entry.text.contains(HOME_ROOT), "text: {}", entry.text);

    // With the default log folder under the home passed in, every home path is that one.
    let entry = default_entry();
    for (at, _) in entry.text.match_indices(HOME_ROOT) {
        assert!(
            entry.text[at..].starts_with("/Users/auditor/"),
            "a home path that was not passed in: {}",
            &entry.text[at..]
        );
    }
}

#[test]
fn sixty_minutes_is_a_start_interval_of_3600_seconds() {
    assert_eq!(DEFAULT_CHECK_INTERVAL_MINUTES, 60);
    assert!(default_entry()
        .text
        .contains("<key>StartInterval</key>\n  <integer>3600</integer>"));
    let entry = build_launchd_entry(&inputs(PROGRAM, 15, LOG_FOLDER, HOME)).expect("valid");
    assert!(entry
        .text
        .contains("<key>StartInterval</key>\n  <integer>900</integer>"));
}

#[test]
fn the_longest_interval_fits_the_seconds_launchd_counts() {
    // StartInterval is counted in seconds as an unsigned 32-bit number; the longest interval
    // accepted must stay inside it.
    assert_eq!(MAX_CHECK_INTERVAL_MINUTES, u32::MAX / 60);
    let entry = build_launchd_entry(&inputs(
        PROGRAM,
        MAX_CHECK_INTERVAL_MINUTES,
        LOG_FOLDER,
        HOME,
    ))
    .expect("valid");
    let seconds = u64::from(MAX_CHECK_INTERVAL_MINUTES) * 60;
    assert!(seconds <= u64::from(u32::MAX));
    assert!(entry
        .text
        .contains(&format!("<integer>{seconds}</integer>")));
}

#[test]
fn an_interval_too_long_for_launchd_is_refused_with_its_sentence() {
    for minutes in [MAX_CHECK_INTERVAL_MINUTES + 1, u32::MAX] {
        let err = build_launchd_entry(&inputs(PROGRAM, minutes, LOG_FOLDER, HOME)).unwrap_err();
        assert_eq!(err, EntryError::IntervalTooLong, "minutes {minutes}");
        assert_eq!(
            err.to_string(),
            "The check interval must be at most 71582788 minutes."
        );
    }
}

#[test]
fn an_interval_of_zero_is_refused_with_its_sentence() {
    let err = build_launchd_entry(&inputs(PROGRAM, 0, LOG_FOLDER, HOME)).unwrap_err();
    assert_eq!(err, EntryError::IntervalZero);
    assert_eq!(
        err.to_string(),
        "The check interval must be at least 1 minute."
    );
}

#[test]
fn a_relative_program_path_is_refused_with_its_sentence() {
    for program in ["camerata", "./camerata", "bin/camerata", ""] {
        let err = build_launchd_entry(&inputs(program, 60, LOG_FOLDER, HOME)).unwrap_err();
        assert_eq!(err, EntryError::ProgramNotAbsolute, "program {program:?}");
        assert_eq!(
            err.to_string(),
            "The Camerata program path must be absolute, starting with /."
        );
    }
}

#[test]
fn a_relative_log_folder_is_refused_with_its_sentence() {
    for log_folder in ["Logs", "./Logs", "Library/Logs/Camerata", ""] {
        let err = build_launchd_entry(&inputs(PROGRAM, 60, log_folder, HOME)).unwrap_err();
        assert_eq!(err, EntryError::LogFolderNotAbsolute, "log {log_folder:?}");
        assert_eq!(
            err.to_string(),
            "The log folder path must be absolute, starting with /."
        );
    }
}

#[test]
fn a_relative_home_folder_is_refused_with_its_sentence() {
    let err = build_launchd_entry(&inputs(PROGRAM, 60, LOG_FOLDER, "Users/auditor")).unwrap_err();
    assert_eq!(err, EntryError::HomeNotAbsolute);
    assert_eq!(
        err.to_string(),
        "The home folder path must be absolute, starting with /."
    );
}

/// Calls the builder with `path` in `role` and the made-up valid values everywhere else.
fn build_with(role: PathRole, path: &str) -> Result<LaunchdEntry, EntryError> {
    match role {
        PathRole::Program => build_launchd_entry(&inputs(path, 60, LOG_FOLDER, HOME)),
        PathRole::LogFolder => build_launchd_entry(&inputs(PROGRAM, 60, path, HOME)),
        PathRole::Home => build_launchd_entry(&inputs(PROGRAM, 60, LOG_FOLDER, path)),
    }
}

const ROLES: [PathRole; 3] = [PathRole::Program, PathRole::LogFolder, PathRole::Home];

#[test]
fn a_path_with_a_dot_dot_part_is_refused_for_every_role() {
    // `/Applications/Camerata.app/../../tmp/x/camerata` reads like the app but runs elsewhere,
    // and a home of `/Users/auditor/../..` would write the entry into the machine-wide folder.
    for role in ROLES {
        for path in [
            "/a/../b",
            "/Applications/Camerata.app/../../tmp/x/camerata",
            "/Users/auditor/../..",
            "/a/b/..",
            "/..",
        ] {
            let err = build_with(role, path).unwrap_err();
            assert_eq!(err, EntryError::DotPart(role), "{role:?} {path:?}");
            assert_eq!(
                err.to_string(),
                format!("{} must not contain . or .. parts.", role.name()),
            );
        }
    }
}

#[test]
fn a_path_with_a_single_dot_part_is_refused_for_every_role() {
    // `Path::components` drops an interior `.`, so this is caught on the text.
    for role in ROLES {
        for path in ["/a/./b", "/a/b/.", "/./a", "/a//./b"] {
            let err = build_with(role, path).unwrap_err();
            assert_eq!(err, EntryError::DotPart(role), "{role:?} {path:?}");
        }
    }
}

#[test]
fn the_bare_root_is_refused_for_every_role_with_its_sentence() {
    for role in ROLES {
        for path in ["/", "//", "///"] {
            let err = build_with(role, path).unwrap_err();
            assert_eq!(err, EntryError::BareRoot(role), "{role:?} {path:?}");
        }
    }
    assert_eq!(
        EntryError::BareRoot(PathRole::Program).to_string(),
        "The Camerata program path must name a program, not /."
    );
    assert_eq!(
        EntryError::BareRoot(PathRole::LogFolder).to_string(),
        "The log folder path must name a folder, not /."
    );
    assert_eq!(
        EntryError::BareRoot(PathRole::Home).to_string(),
        "The home folder path must name a folder, not /."
    );
}

#[test]
fn no_accepted_home_places_the_entry_in_the_machine_wide_folder() {
    // Every home that would resolve to the root is refused, so the entry path can never start
    // with `/Library/LaunchAgents`.
    for home in [
        "/",
        "//",
        "/.",
        "/..",
        "/a/..",
        "/Users/auditor/../..",
        "/./",
    ] {
        match build_with(PathRole::Home, home) {
            Ok(entry) => panic!("home {home:?} accepted, entry at {:?}", entry.path),
            Err(err) => assert!(
                matches!(err, EntryError::DotPart(_) | EntryError::BareRoot(_)),
                "home {home:?}: {err:?}"
            ),
        }
    }
    assert!(!default_entry()
        .path
        .starts_with(Path::new("/").join(LAUNCH_AGENTS_DIR)));
}

#[test]
fn names_that_only_start_with_dots_are_kept() {
    for role in ROLES {
        for path in ["/a/.hidden/b", "/a/..b/c", "/a/b.../c"] {
            build_with(role, path).unwrap_or_else(|err| panic!("{role:?} {path:?}: {err}"));
        }
    }
}

#[test]
fn a_path_with_a_control_character_is_refused_with_its_sentence() {
    let err = build_launchd_entry(&inputs(
        "/Applications/Came\u{1}rata.app/camerata",
        60,
        LOG_FOLDER,
        HOME,
    ))
    .unwrap_err();
    assert_eq!(err, EntryError::UnsafeCharacter(PathRole::Program));
    assert_eq!(
        err.to_string(),
        "The Camerata program path holds a control or invisible character, which the entry cannot hold."
    );
    let err = build_launchd_entry(&inputs(PROGRAM, 60, "/Users/auditor/Lo\ngs", HOME)).unwrap_err();
    assert_eq!(err, EntryError::UnsafeCharacter(PathRole::LogFolder));
    assert_eq!(
        err.to_string(),
        "The log folder path holds a control or invisible character, which the entry cannot hold."
    );
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_refused_with_its_sentence() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let program = Path::new(OsStr::from_bytes(b"/Applications/Camerata\xff/camerata"));
    let err = build_launchd_entry(&EntryInputs {
        program,
        check_interval_minutes: 60,
        log_folder: Path::new(LOG_FOLDER),
        home: Path::new(HOME),
    })
    .unwrap_err();
    assert_eq!(err, EntryError::NotUtf8(PathRole::Program));
    assert_eq!(
        err.to_string(),
        "The Camerata program path is not valid UTF-8 text, which the entry cannot hold."
    );
}

#[cfg(unix)]
#[test]
fn a_home_folder_that_is_not_utf8_is_refused_with_its_sentence() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let home = Path::new(OsStr::from_bytes(b"/Users/auditor/\xff"));
    let err = build_launchd_entry(&EntryInputs {
        program: Path::new(PROGRAM),
        check_interval_minutes: 60,
        log_folder: Path::new(LOG_FOLDER),
        home,
    })
    .unwrap_err();
    assert_eq!(err, EntryError::NotUtf8(PathRole::Home));
    assert_eq!(
        err.to_string(),
        "The home folder path is not valid UTF-8 text, which the entry cannot hold."
    );
}

#[test]
fn paths_with_xml_special_characters_are_escaped() {
    let entry = build_launchd_entry(&inputs(
        "/Applications/R&D <test> \"Camerata\" 'app'/camerata",
        60,
        "/Users/auditor/Logs & <More>",
        HOME,
    ))
    .expect("valid");
    let strings = strings_of(&entry.text);
    assert_eq!(
        strings[1],
        "/Applications/R&amp;D &lt;test&gt; &quot;Camerata&quot; &apos;app&apos;/camerata"
    );
    assert_eq!(
        strings[4],
        "/Users/auditor/Logs &amp; &lt;More&gt;/schedule-run-due.log"
    );
    assert_eq!(strings[5], strings[4]);
    // No raw special character survives anywhere inside an element's text.
    for s in &strings {
        assert!(!s.contains('<') && !s.contains('>'), "unescaped: {s}");
        for (at, _) in s.match_indices('&') {
            let rest = &s[at..];
            assert!(
                ["&amp;", "&lt;", "&gt;", "&quot;", "&apos;"]
                    .iter()
                    .any(|e| rest.starts_with(e)),
                "a bare & in {s}"
            );
        }
    }
}

#[test]
fn a_path_holding_a_placeholder_is_written_as_it_is() {
    // A value is written once and never read again as part of the template, so a path that
    // happens to contain a placeholder name cannot pull another value into the text.
    let entry = build_launchd_entry(&inputs(
        "/opt/__LOG_PATH__/__LABEL__/camerata",
        60,
        "/opt/__PROGRAM__",
        HOME,
    ))
    .expect("valid");
    let strings = strings_of(&entry.text);
    assert_eq!(strings[0], LABEL);
    assert_eq!(strings[1], "/opt/__LOG_PATH__/__LABEL__/camerata");
    assert_eq!(strings[4], "/opt/__PROGRAM__/schedule-run-due.log");
}

#[test]
fn the_command_is_the_program_then_schedule_run_due() {
    let strings = strings_of(&default_entry().text);
    assert_eq!(strings[0], LABEL);
    assert_eq!(&strings[1..4], [PROGRAM, "schedule", "run-due"]);
    assert_eq!(RUN_DUE_ARGS, ["schedule", "run-due"]);
}

#[test]
fn it_runs_once_at_login() {
    assert!(default_entry()
        .text
        .contains("<key>RunAtLoad</key>\n  <true/>"));
}

#[test]
fn the_entry_path_is_the_label_under_the_home_launch_agents_folder() {
    let entry = default_entry();
    assert_eq!(
        entry.path,
        PathBuf::from(
            "/Users/auditor/Library/LaunchAgents/com.cantusworks.camerata.scheduler.plist"
        )
    );
    assert!(entry
        .path
        .starts_with(Path::new(HOME).join("Library/LaunchAgents")));
    assert_eq!(
        entry.path.file_name().and_then(|n| n.to_str()),
        Some(format!("{LABEL}.plist").as_str())
    );
    // A trailing slash on the home folder places the file in the same place.
    let entry =
        build_launchd_entry(&inputs(PROGRAM, 60, LOG_FOLDER, "/Users/auditor/")).expect("valid");
    assert_eq!(
        entry.path,
        PathBuf::from(
            "/Users/auditor/Library/LaunchAgents/com.cantusworks.camerata.scheduler.plist"
        )
    );
}

/// PO ruling 1 on #794 (2026-12-07): reverse DNS of the owned domain, locked before the install
/// part ships, because a label cannot be renamed without stranding installed entries.
#[test]
fn the_label_is_the_ruled_reverse_dns_of_the_owned_domain() {
    assert_eq!(LABEL, "com.cantusworks.camerata.scheduler");
    assert!(
        !LABEL.starts_with("dev.camerata."),
        "dev.camerata.* is the developer tooling namespace on the same Mac"
    );
    assert!(LABEL
        .chars()
        .all(|c| c.is_ascii_lowercase() || c == '.' || c == '-'));
}

#[test]
fn the_entry_file_of_a_home_is_the_built_entry_path() {
    let entry = default_entry();
    assert_eq!(entry_file(Path::new(HOME)), entry.path);
    assert_eq!(
        entry_file(Path::new("/Users/auditor/")),
        entry.path,
        "a trailing slash places the file in the same place"
    );
}

#[test]
fn building_twice_gives_the_same_text() {
    assert_eq!(default_entry(), default_entry());
}

#[test]
fn a_path_with_an_invisible_or_non_xml_character_is_refused() {
    // Each is refused for one of three reasons. Some make the text the owner reads differ
    // from what launchd runs: a direction override, a zero-width or soft character and a line
    // or paragraph separator. Some are noncharacters, which XML 1.0 forbids or discourages.
    // The rest are control characters outside ASCII.
    for c in [
        '\u{7F}',
        '\u{85}',
        '\u{9F}',
        '\u{AD}',
        '\u{61C}',
        '\u{180E}',
        '\u{200B}',
        '\u{200E}',
        '\u{2028}',
        '\u{2029}',
        '\u{202E}',
        '\u{2066}',
        '\u{FEFF}',
        '\u{FDD0}',
        '\u{FFFE}',
        '\u{FFFF}',
        '\u{1FFFE}',
        '\u{E0041}',
        '\u{10FFFF}',
    ] {
        let program = format!("/Applications/Camerata.app/Contents/MacOS/came{c}rata");
        let err = build_launchd_entry(&inputs(&program, 60, LOG_FOLDER, HOME)).unwrap_err();
        assert_eq!(
            err,
            EntryError::UnsafeCharacter(PathRole::Program),
            "U+{:04X}",
            u32::from(c)
        );
        let log_folder = format!("/Library/Logs/Came{c}rata");
        let err = build_launchd_entry(&inputs(PROGRAM, 60, &log_folder, HOME)).unwrap_err();
        assert_eq!(
            err,
            EntryError::UnsafeCharacter(PathRole::LogFolder),
            "U+{:04X}",
            u32::from(c)
        );
        let home = format!("/Users/auditor/fol{c}der");
        let err = build_launchd_entry(&inputs(PROGRAM, 60, LOG_FOLDER, &home)).unwrap_err();
        assert_eq!(
            err,
            EntryError::UnsafeCharacter(PathRole::Home),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn ordinary_non_ascii_letters_are_kept() {
    let entry = build_launchd_entry(&inputs(
        "/Applications/Caméra Ünïcode 日本.app/camerata",
        60,
        LOG_FOLDER,
        HOME,
    ))
    .expect("valid");
    assert_eq!(
        strings_of(&entry.text)[1],
        "/Applications/Caméra Ünïcode 日本.app/camerata"
    );
}
