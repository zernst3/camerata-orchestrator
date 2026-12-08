//! #780: the `camerata` binary honours the fixed test clock only offline. This file links the
//! library as the binary does (not as its own unit tests, which always honour the clock), so it
//! holds the offline half of `run_clock::honoured`.

use camerata_server::run_clock::{now_rfc3339, TEST_CLOCK_ENV};
use camerata_test_env::EnvGuard;

const FIXED: &str = "2026-12-04T23:59:30Z";

#[test]
#[serial_test::serial(process_env)]
fn outside_its_own_tests_the_library_honours_the_fixed_clock_only_offline() {
    let _clock = EnvGuard::set(TEST_CLOCK_ENV, FIXED);
    {
        let _online = EnvGuard::remove(camerata_server::pinned_tools::OFFLINE_ENV);
        assert_ne!(
            now_rfc3339(),
            FIXED,
            "a process that is not offline reads the system clock"
        );
    }
    let _offline = EnvGuard::set(camerata_server::pinned_tools::OFFLINE_ENV, "1");
    assert_eq!(now_rfc3339(), FIXED);
}
