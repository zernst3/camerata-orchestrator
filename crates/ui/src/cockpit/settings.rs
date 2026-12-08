//! Settings sections kept in files of their own. The page itself is `settings_view.rs`.

/// This project's Limits section (#673).
pub(crate) mod limits;

#[cfg(test)]
#[path = "settings/limits_tests.rs"]
mod limits_tests;

#[cfg(test)]
#[path = "settings/limits_click_tests.rs"]
mod limits_click_tests;
