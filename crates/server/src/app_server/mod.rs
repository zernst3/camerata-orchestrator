//! The app compared with its server, also when they are two repositories (#1776).
//!
//! The review agents list the calls and the addresses of the code they read, code checks each
//! entry against the file it names ([`entries`]), and the lists of every repository are compared
//! when all of them are read. The saved form is [`camerata_api_types::app_server`]; the design is
//! `docs/design/2026-12-23_compare-app-and-server.md`.
//!
//! Off unless `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER=true`
//! ([`camerata_api_types::features::Feature::CompareAppAndServer`]). Off, no prompt and no saved
//! report changes.

pub mod address;
pub mod entries;
