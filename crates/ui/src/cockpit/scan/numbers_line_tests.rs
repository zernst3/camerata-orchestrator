//! The line of numbers above the rules: before an inspection it says how many files were found and
//! nothing about findings, because nothing was read for them yet.

use crate::cockpit::scan::inspection_screen_tests::{
    rules_proposed, stub_server, visible_text, Screen, Sizes,
};

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn before_an_inspection_the_numbers_line_counts_files_found_and_no_findings() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    let html = screen.html();
    let start = html.find("scan-summary").expect("the line of numbers");
    let line = &html[start..];
    let line = visible_text(&line[..line.find("</div>").unwrap_or(line.len())]);
    assert!(line.contains("files found"), "{line}");
    assert!(!line.contains("scanned"), "{line}");
    assert!(!line.contains("finding"), "{line}");
}
