//! A client that goes into a component which is loaded later or kept (#1776): `lazy()`,
//! `React.lazy()`, `dynamic()` and `memo()` change nothing about where it comes from.

use super::*;

const START: &str = "import { createClient } from '@supabase/supabase-js';
import React, { lazy, memo } from 'react';
import dynamic from 'next/dynamic';
import { Grid as Plain } from '@acme/grid';
const db = createClient(url, key);
";

/// Why nothing is known of what the component asks for, for each place that says so.
fn said(made: &str, more: &[(&str, &str)]) -> Vec<String> {
    let page = format!(
        "{START}{made}\nexport const Page = () => <div><Grid client={{db}} table=\"a\" /></div>;"
    );
    let mut files = vec![("src/page.tsx".to_string(), page)];
    files.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    let found = read(&files, &readers()).queries_not_read;
    found.into_iter().map(|one| one.reason).collect()
}

const OWN: (&str, &str) = (
    "src/grid.tsx",
    "export function Grid({ rows }) { return <ul>{rows}</ul>; }\nexport default Grid;",
);
const PASSED_ON: (&str, &str) = (
    "src/grid.tsx",
    "export { Grid, Grid as default } from '@acme/grid';",
);

#[test]
fn a_client_for_a_package_that_is_loaded_later_is_said() {
    let plain = said("const Grid = Plain;", &[]);
    assert_eq!(plain.len(), 1, "{plain:?}");
    for made in [
        "const Grid = lazy(() => import('@acme/grid'));",
        "const Grid = React.lazy(() => import('@acme/grid'));",
        "const Grid = lazy(() => import('@acme/grid').then((m) => ({ default: m.Grid })));",
        "const Grid = lazy(async () => { const m = await import('@acme/grid'); return { default: m.Grid }; });",
        "const load = () => import('@acme/grid'); const Grid = lazy(load);",
        "const Grid = dynamic(() => import('@acme/grid'), { ssr: false });",
        "const Grid = dynamic(() => import('@acme/grid').then((m) => m.Grid));",
        "const Grid = dynamic({ loader: () => import('@acme/grid'), ssr: false });",
        "const Grid = dynamic(import('@acme/grid'));",
        "const Grid = memo(Plain);",
        "const Grid = React.memo(Plain, same);",
        "const Grid = memo(lazy(() => import('@acme/grid')));",
    ] {
        assert_eq!(said(made, &[]), plain, "{made}");
    }
    for made in [
        "const Grid = lazy(() => import('./grid'));",
        "const Grid = dynamic(() => import('./grid').then((m) => m.Grid));",
        "const Grid = lazy(() => import('./grid').then(({ Grid }) => ({ default: Grid })));",
    ] {
        assert_eq!(said(made, &[PASSED_ON]), plain, "{made}");
    }
    let two = (
        "src/grid.tsx",
        "export { Grid } from '@acme/grid';\nexport default function Page() { return null; }",
    );
    let made = "const Grid = lazy(() => import('./grid').then((m) => ({ default: m.Grid })));";
    assert_eq!(said(made, &[two]), plain);
}

#[test]
fn a_component_of_the_app_that_is_loaded_later_is_read_itself() {
    for made in [
        "const Grid = lazy(() => import('./grid'));",
        "const Grid = dynamic(() => import('./grid').then((m) => m.Grid));",
        "const Grid = memo(({ rows }) => <ul>{rows}</ul>);",
        "const Grid = memo(React.forwardRef((props, ref) => <ul ref={ref} />));",
    ] {
        assert!(said(made, &[OWN]).is_empty(), "{made}");
    }
}

#[test]
fn a_component_whose_import_is_not_found_is_said() {
    for made in [
        "const Grid = lazy(() => import(path));",
        "const Grid = lazy(loaders[kind]);",
        "const Grid = dynamic(() => load('grid'));",
        "const Grid = memo(parts[kind]);",
    ] {
        let found = said(made, &[]);
        assert_eq!(found.len(), 1, "{made} {found:?}");
        let why = "its client goes into `Grid`, and the code does not show where that comes from";
        assert_eq!(found[0], why, "{made}");
    }
}

/// Another name that the loader uses is not the component, and one of two imports is not both.
#[test]
fn every_component_that_the_loader_may_give_counts() {
    let mixed = (
        "src/grid.tsx",
        "export { Grid } from '@acme/grid';
export function track() { return 1; }
export { note } from '@acme/notes';
export default function Page() { return null; }",
    );
    let plain = said("const Grid = Plain;", &[]);
    let not_shown =
        ["its client goes into `Grid`, and the code does not show where that comes from"];
    for made in [
        "const Grid = lazy(() => import('./grid').then((m) => { m.track(); return { default: m.Grid }; }));",
        "const Grid = lazy(async () => { const { Grid } = await import('./grid'); return { default: Grid }; });",
        "const Grid = lazy(() => wide ? import('./own') : import('@acme/grid'));",
        "const Grid = lazy(() => wide ? import('@acme/grid') : import('./own'));",
        "const Grid = dynamic(() => (wide ? import('./own') : import('./grid')).then((m) => m.Grid));",
        "const Grid = lazy(() => wide ? import('./own') : import(path));",
    ] {
        let own = ("src/own.tsx", OWN.1);
        let found = said(made, &[mixed, own]);
        assert!(found == plain || found == not_shown, "{made} {found:?}");
    }
    for made in [
        "const Grid = lazy(() => wide ? import('@acme/grid') : import('@acme/other'));",
        "const Grid = dynamic(() => import('./grid').then((m) => m.note && m.Grid));",
    ] {
        assert_eq!(said(made, &[mixed]).len(), 1, "{made}");
    }
    let made = "const Grid = lazy(() => wide ? import('./own') : import('./small'));";
    let own = [("src/own.tsx", OWN.1), ("src/small.tsx", OWN.1)];
    assert!(said(made, &own).is_empty());
}
