//! Camerata's own parts (#1078): the dependency list `build_parts.rs` wrote at build time, plus
//! the pinned tools and runtimes, and the advisory exceptions of `deny.toml`. The About screen
//! shows it and the advisory sync and the security hold are matched against it.

use std::sync::LazyLock;

use axum::Json;
use camerata_api_types::own_parts::{Ecosystem, OwnPart, OwnParts};

use crate::pinned_tools::pins::{self, ALL_ARTIFACTS, PYPI_INDEX, SEMGREP_VERSION};

const EMBEDDED: &str = include_str!(concat!(env!("OUT_DIR"), "/own_parts.json"));

/// The parts of this build.
pub fn own_parts() -> &'static OwnParts {
    static PARTS: LazyLock<OwnParts> = LazyLock::new(|| {
        let mut parts: OwnParts =
            serde_json::from_str(EMBEDDED).expect("build_parts.rs writes this file");
        parts.parts.extend(tools());
        parts
    });
    &PARTS
}

/// The tools and runtimes of [`pins`], and semgrep, which pip installs from the pinned file.
fn tools() -> impl Iterator<Item = OwnPart> {
    let tool = |name: &str, version: &str, source: &str| OwnPart {
        ecosystem: Ecosystem::Tool,
        name: name.to_string(),
        version: version.to_string(),
        source: Some(source.to_string()),
    };
    ALL_ARTIFACTS
        .into_iter()
        .map(move |a| {
            let pin = pins::pins(a);
            tool(pin.name, pin.version, pin.official_source)
        })
        .chain(std::iter::once(tool(
            "semgrep",
            SEMGREP_VERSION,
            PYPI_INDEX,
        )))
}

/// `GET /api/about/parts`.
pub(crate) async fn get_own_parts() -> Json<OwnParts> {
    Json(own_parts().clone())
}

#[cfg(test)]
#[path = "own_parts/tests.rs"]
mod tests;
