//! The run clock (#780): a test can fix it (the binary only offline), and an unreadable value is
//! refused.

#![allow(clippy::unwrap_used)]

use super::*;
use camerata_test_env::EnvGuard;

const BEFORE_MIDNIGHT: &str = "2026-12-04T23:59:30Z";

#[test]
#[serial_test::serial(process_env)]
fn a_unit_test_reads_the_fixed_test_clock() {
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, BEFORE_MIDNIGHT);
    assert_eq!(now_rfc3339(), BEFORE_MIDNIGHT);
    assert_eq!(check(), Ok(()));
}

/// The `camerata` binary honours the fixed clock only offline: a process that is not offline
/// reads the system clock whatever the variable says.
#[test]
fn the_fixed_test_clock_is_ignored_where_it_is_not_honoured() {
    let raw = Some(std::ffi::OsString::from(BEFORE_MIDNIGHT));
    assert_eq!(read_fixed(false, raw.clone()), Ok(None));
    assert_eq!(
        read_fixed(true, raw).unwrap().map(|t| t.to_rfc3339()),
        Some("2026-12-04T23:59:30+00:00".to_string())
    );
    assert_eq!(read_fixed(true, None), Ok(None));
    assert_eq!(read_fixed(true, Some("  ".into())), Ok(None));
    assert!(read_fixed(false, Some("yesterday".into())).is_ok());
    assert!(read_fixed(true, Some("yesterday".into())).is_err());
}

#[test]
#[serial_test::serial(process_env)]
fn an_unreadable_test_clock_is_refused_with_a_plain_sentence() {
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, "yesterday");
    let refused = check().unwrap_err().to_string();
    assert!(refused.contains("CAMERATA_TEST_CLOCK"), "{refused}");
    assert!(refused.contains("\"yesterday\""), "{refused}");
    assert!(refused.contains("not an RFC 3339 instant"), "{refused}");
}

#[test]
#[serial_test::serial(process_env)]
fn with_no_test_clock_the_run_reads_the_system_clock() {
    let _clock = EnvGuard::remove(TEST_CLOCK_ENV);
    let before = Utc::now().timestamp();
    let read = now().timestamp();
    let after = Utc::now().timestamp();
    assert!(before <= read && read <= after);
}
