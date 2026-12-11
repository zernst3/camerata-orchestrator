//! Where Camerata keeps its per-user stores, with one seam for tests and sandboxes.
//!
//! The one implementation lives in `camerata_api_types::data_dir` (#566), so the app can work out
//! the folder a server it starts or attaches to should report; it is re-exported here so every
//! `crate::app_dirs::X` call site is unchanged. See that module for the resolution rules.

pub use camerata_api_types::data_dir::{camerata_dir, data_dir, DATA_DIR_ENV};

#[cfg(test)]
mod tests {
    use super::*;

    /// #985 review: a cargo test binary with no `CAMERATA_DATA_DIR` never reaches this machine's
    /// real app data folder. In process code such as the `vuln-intel` cache reads
    /// `camerata_dir()`, so it must resolve under the temp dir.
    #[test]
    #[serial_test::serial(process_env)]
    fn a_cargo_test_binary_without_the_variable_resolves_under_the_temp_dir() {
        let _env = camerata_test_env::EnvGuard::remove(DATA_DIR_ENV);
        let dir = camerata_dir().expect("a test binary always has a data folder");
        let temp = std::env::temp_dir();
        assert!(
            dir.starts_with(&temp),
            "camerata_dir() is {} with {DATA_DIR_ENV} removed, outside the temp dir {}",
            dir.display(),
            temp.display()
        );
    }
}
