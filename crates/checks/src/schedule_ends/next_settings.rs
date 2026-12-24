//! What the settings of Next.js say about the slash at the end of an address, and which of its
//! rules are redirects. `basePath` and the rules themselves come from `client_server`.
//!
//! Without a setting, Next.js redirects an address with a slash to the one without
//! (<https://nextjs.org/docs/app/api-reference/config/next-config-js/trailingSlash>).

use super::form::{Does, Ending};
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::{is_quiet_plugin, package_behind};
use crate::client_server::server::next::is_named;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

pub(super) struct Settings {
    pub(super) ending: Ending,
    /// The lines of the functions that list the redirects and the rewrites.
    redirects: Option<Place>,
    rewrites: Option<Place>,
}

impl Settings {
    /// What the rule at `place` does, by the list it stands in.
    pub(super) fn does(&self, place: &Place) -> Does {
        let stands_in = |list: &Option<Place>| list.as_ref().is_some_and(|l| holds(l, place));
        match (stands_in(&self.redirects), stands_in(&self.rewrites)) {
            (true, false) => Does::Redirect,
            (false, true) => Does::HandOn,
            // Written elsewhere, or both lists on one line.
            _ => Does::NotShown,
        }
    }
}

fn holds(list: &Place, place: &Place) -> bool {
    list.file == place.file && list.line <= place.line && place.end_line <= list.end_line
}

pub(super) fn read(files: &[(String, String)], folder: &str) -> Settings {
    let (program, _) = Program::read(files, |path| {
        directory_of(path) == folder && is_named(path, "next.config")
    });
    let file = program.files().map(|(file, _)| file).next();
    let Some(file) = file else {
        return Settings {
            // A file that is there and too deep to read is not the same as none.
            ending: if files
                .iter()
                .any(|(p, _)| directory_of(p) == folder && is_named(p, "next.config"))
            {
                Ending::NotShown
            } else {
                Ending::WithoutSlash(None)
            },
            redirects: None,
            rewrites: None,
        };
    };
    let Some(config) = object_of(&program, program.exported(file, "default"), MAX_FOLLOW) else {
        return Settings {
            ending: Ending::NotShown,
            redirects: None,
            rewrites: None,
        };
    };
    let list = |key| match program.member_of(Value::Code(config), key) {
        Value::Code(function) if is_function(program.kind(function)) => {
            Some(Place::of(&program, function))
        }
        _ => None,
    };
    Settings {
        ending: ending(&program, config),
        redirects: list("redirects"),
        rewrites: list("rewrites"),
    }
}

fn ending(program: &Program<'_>, config: At) -> Ending {
    let shown = |key| match slot(program, config, key) {
        Slot::Absent => Some((false, None)),
        Slot::Code(at) => match program.value(at) {
            Value::Code(value) => match program.kind(value) {
                "true" => Some((true, Some(Place::of(program, at)))),
                "false" => Some((false, Some(Place::of(program, at)))),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    match (shown("skipTrailingSlashRedirect"), shown("trailingSlash")) {
        (Some((true, _)), _) => Ending::Either,
        (Some((false, _)), Some((true, at))) => Ending::WithSlash(at),
        (Some((false, _)), Some((false, at))) => Ending::WithoutSlash(at),
        _ => Ending::NotShown,
    }
}

/// The settings object itself, out of a known plugin and out of a function that gives it back.
fn object_of(program: &Program<'_>, value: Value<'_>, left: usize) -> Option<At> {
    let left = left.checked_sub(1)?;
    let Value::Code(at) = value else {
        return None;
    };
    let here = |node| At {
        file: at.file,
        node,
    };
    match program.kind(at) {
        "object" => Some(at),
        "call_expression" => {
            package_behind(program, at).filter(|o| is_quiet_plugin(o.specifier))?;
            program
                .module(at.file)?
                .arguments(at.node)
                .into_iter()
                .find_map(|node| object_of(program, program.value(here(node)), left))
        }
        kind if is_function(kind) => match program.returns(at).as_slice() {
            [only] => object_of(program, program.value(*only), left),
            _ => None,
        },
        _ => None,
    }
}
