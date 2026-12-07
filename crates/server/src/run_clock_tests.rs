//! The run clock (#780): a test can fix it, only offline, and an unreadable value is refused.

#![allow(clippy::unwrap_used)]

use super::*;
use camerata_test_env::EnvGuard;

const BEFORE_MIDNIGHT: &str = "2026-12-04T23:59:30Z";

#[test]
#[serial_test::serial(process_env)]
fn an_offline_process_reads_the_fixed_test_clock() {
    let _offline = EnvGuard::set(crate::pinned_tools::OFFLINE_ENV, "1");
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, BEFORE_MIDNIGHT);
    assert_eq!(now_rfc3339(), BEFORE_MIDNIGHT);
    assert_eq!(check(), Ok(()));
}

#[test]
#[serial_test::serial(process_env)]
fn the_fixed_test_clock_is_ignored_unless_the_process_is_offline() {
    let _offline = EnvGuard::remove(crate::pinned_tools::OFFLINE_ENV);
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, BEFORE_MIDNIGHT);
    assert_ne!(now_rfc3339(), BEFORE_MIDNIGHT);
    assert_eq!(check(), Ok(()));
}

#[test]
#[serial_test::serial(process_env)]
fn an_unreadable_test_clock_is_refused_with_a_plain_sentence() {
    let _offline = EnvGuard::set(crate::pinned_tools::OFFLINE_ENV, "1");
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, "yesterday");
    let refused = check().unwrap_err().to_string();
    assert!(refused.contains("CAMERATA_TEST_CLOCK"), "{refused}");
    assert!(refused.contains("\"yesterday\""), "{refused}");
    assert!(refused.contains("not an RFC 3339 instant"), "{refused}");
}

#[test]
#[serial_test::serial(process_env)]
fn with_no_test_clock_the_run_reads_the_system_clock() {
    let _offline = EnvGuard::set(crate::pinned_tools::OFFLINE_ENV, "1");
    let _clock = EnvGuard::remove(TEST_CLOCK_ENV);
    let before = Utc::now().timestamp();
    let read = now().timestamp();
    let after = Utc::now().timestamp();
    assert!(before <= read && read <= after);
}
