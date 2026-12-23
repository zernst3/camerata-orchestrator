//! #1184: in the packaged Mac app no screen tells the operator to run a command. The mismatch
//! screens name what the operator can do (quit the other copy, reinstall) instead; a `cargo run`
//! build keeps its developer command.

use super::*;

const UI_COMMIT: &str = "1111111111111111111111111111111111111111";
const OLD_COMMIT: &str = "2222222222222222222222222222222222222222";

fn render(mismatch: Mismatch, packaged: bool, server_commit: Option<&str>) -> String {
    crate::test_harness::render_fragment(
        MismatchScreen,
        MismatchScreenProps {
            ui_build: Some(UI_COMMIT.to_string()),
            folders: Folders {
                data_dir: Some("/data/app".to_string()),
                state_dir: Some("/state/app".to_string()),
            },
            server: ServerBuild {
                commit: server_commit.map(str::to_string),
                dirty: false,
                data_dir: Some("/data/other".to_string()),
                state_dir: Some("/state/other".to_string()),
            },
            mismatch,
            packaged,
        },
    )
}

/// The words of a command a packaged screen must never show.
const COMMAND_WORDS: &[&str] = &[
    "cargo",
    "CAMERATA_",
    "build-guard-command",
    "scripts/",
    "terminal",
];

fn assert_no_command(html: &str) {
    for word in COMMAND_WORDS {
        assert!(
            !html.contains(word),
            "a packaged screen shows {word:?}: {html}"
        );
    }
    assert!(!html.contains("<pre"), "no command block: {html}");
}

#[test]
fn a_packaged_app_against_another_build_names_what_to_do_and_no_command() {
    for commit in [Some(OLD_COMMIT), None] {
        let html = render(Mismatch::Build, true, commit);
        assert!(
            html.contains("This app and its server come from different builds"),
            "{html}"
        );
        assert!(html.contains("11111111"), "names the app build: {html}");
        assert!(
            html.contains("Quit every other copy of Camerata"),
            "the first thing to do: {html}"
        );
        assert!(
            html.contains("reinstall Camerata"),
            "what to do when it comes back: {html}"
        );
        assert!(html.contains("Quit"), "the Quit button: {html}");
        assert_no_command(&html);
    }
}

#[test]
fn a_packaged_app_against_another_folder_names_what_to_do_and_no_command() {
    for (mismatch, kind) in [
        (Mismatch::DataFolder, "data folders"),
        (Mismatch::StateFolder, "state folders"),
    ] {
        let html = render(mismatch, true, Some(UI_COMMIT));
        assert!(
            html.contains(&format!(
                "This app and the server on its address use different {kind}"
            )),
            "{html}"
        );
        assert!(
            html.contains("Quit every other copy of Camerata"),
            "the first thing to do: {html}"
        );
        assert_no_command(&html);
    }
}

#[test]
fn a_cargo_run_build_keeps_its_developer_commands() {
    let html = render(Mismatch::Build, false, Some(OLD_COMMIT));
    assert!(html.contains(REBUILD_COMMAND), "{html}");
    let html = render(Mismatch::DataFolder, false, Some(UI_COMMIT));
    assert!(html.contains("cargo run -p camerata-ui"), "{html}");
}
