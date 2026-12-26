//! The `app/*` gallery states: the screen shown instead of the cockpit when the app and its server
//! come from different builds, rendered from pure props through the real [`MismatchScreen`]; and the
//! Bombe behind the app, idle and running, as the one fixed frame the scene keeps for pictures.

use dioxus::prelude::*;

use crate::bombe_bg::{picture_script, BombeLayer, BombeLayerProps, Shown};
use crate::build_guard::{MismatchScreen, MismatchScreenProps, ServerBuild};
use crate::test_harness;

#[component]
fn MismatchPage(props: MismatchScreenProps) -> Element {
    rsx! { MismatchScreen { ui_build: props.ui_build, server: props.server } }
}

fn build_mismatch() -> String {
    test_harness::render_props(
        MismatchPage,
        MismatchScreenProps {
            ui_build: Some("3f9c2a1b7d4e5f60718293a4b5c6d7e8f9012345".to_string()),
            server: ServerBuild {
                commit: Some("a81d0e4c2b3f46570817263544536271809fedcb".to_string()),
                dirty: false,
                ..ServerBuild::default()
            },
            folders: Default::default(),
            mismatch: crate::build_guard::Mismatch::Build,
        },
    )
}

/// The layer as the app shows it, `running` or idle. A page photographed at more than a window's
/// height would stretch the machine, so it keeps the height of a window.
fn bombe(running: bool) -> String {
    let layer = test_harness::render_fragment(
        BombeLayer,
        BombeLayerProps {
            running,
            shown: Shown::Machine,
            start: 0,
        },
    );
    test_harness::document(
        "Camerata gallery",
        &format!(
            "<style>.bombe-bg-machine, .bombe-overlay {{ bottom: auto; height: 900px; }}</style>\n\
             {layer}\n<script>{}</script>",
            picture_script(running)
        ),
    )
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("app/build-mismatch", build_mismatch as fn() -> String),
        ("app/bombe-idle", || bombe(false)),
        ("app/bombe-running", || bombe(true)),
    ]
}
