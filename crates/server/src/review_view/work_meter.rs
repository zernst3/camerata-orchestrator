//! The work meter for the speed checks of the 30,000 site tests (#629). It lives in
//! `camerata-test-env` (`camerata_test_env::work_meter`), shared with the cockpit core's 30,000 row
//! held tree test (#1021); see that module for how it measures.

pub(crate) use camerata_test_env::work_meter::metered;
