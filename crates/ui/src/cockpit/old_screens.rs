//! The screens the one table replaced (#1624), for the tests that still cover their code.
//!
//! The old findings table and the review lanes' tabs are on no screen of the product: the
//! Inspection page shows one table. Their code stays until the one table has taken over the last
//! of it (its second part), and so do its tests. A test that needs one of them asks for it here:
//! a component test with [`for_this_test`], a click-through by writing the file
//! `CAMERATA_OLD_SCREENS_FILE` names (only the click-through build, feature `liveview-review`,
//! reads that variable). Without either the answer is always no, and in the shipped build it is a
//! constant.

#[cfg(test)]
thread_local! {
    static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this page draws the old screens.
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if ASKED.with(std::cell::Cell::get) {
        return true;
    }
    asked_by_file()
}

#[cfg(feature = "liveview-review")]
fn asked_by_file() -> bool {
    std::env::var_os("CAMERATA_OLD_SCREENS_FILE")
        .is_some_and(|file| std::path::Path::new(&file).exists())
}

#[cfg(not(feature = "liveview-review"))]
fn asked_by_file() -> bool {
    false
}

/// Draws the old screens for as long as it lives.
#[cfg(test)]
pub(crate) struct OldScreens(());

/// The old screens, on this test's thread, until the answer is dropped.
#[cfg(test)]
#[must_use]
pub(crate) fn for_this_test() -> OldScreens {
    ASKED.with(|a| a.set(true));
    OldScreens(())
}

#[cfg(test)]
impl Drop for OldScreens {
    fn drop(&mut self) {
        ASKED.with(|a| a.set(false));
    }
}
