//! What the ECMAScript half of the check reads outside the test file: the file a helper is imported
//! from, and the setup file whose hooks run around every test of a package.

use std::collections::HashMap;

use crate::dead_code_checker::manifests::Packages;
use crate::extract::ecma_walk::dialect_for;
use crate::extract::resolver::EcmaResolver;

/// Text of a module that checks a result. A `throw` is not enough: the code under test may throw.
const ASSERTING_TEXT: &[&str] = &["expect(", "assert"];

/// Text of a setup file that makes a test fail after it ran.
const FAILS_ON_CONSOLE: &str = "fail-on-console";

pub(super) struct EcmaRepo<'a> {
    resolver: EcmaResolver<'a>,
    contents: HashMap<&'a str, &'a str>,
    packages: Packages,
    /// The package folders whose setup file checks something around every test.
    guarded: Vec<String>,
}

impl<'a> EcmaRepo<'a> {
    pub(super) fn new(files: &'a [(String, String)]) -> Self {
        let packages = Packages::load(files);
        let guarded = files
            .iter()
            .filter(|(path, content)| is_setup_file(path) && checks_around_tests(content))
            .map(|(path, _)| package_dir(&packages, path))
            .collect();
        Self {
            resolver: EcmaResolver::new(files),
            contents: files
                .iter()
                .map(|(p, c)| (p.as_str(), c.as_str()))
                .collect(),
            packages,
            guarded,
        }
    }

    /// Whether a setup file of the package that holds `test` checks something around every test.
    pub(super) fn setup_checks_after_tests(&self, test: &str) -> bool {
        self.guarded.contains(&package_dir(&self.packages, test))
    }

    /// Whether the module `specifier` names in `importer` holds an assertion, or `None` when the
    /// repository has no such file.
    pub(super) fn asserts(&self, importer: &str, specifier: &str) -> Option<bool> {
        let target = self.resolver.resolve(importer, specifier)?;
        let content = self.contents.get(target.as_str())?;
        Some(ASSERTING_TEXT.iter().any(|t| content.contains(t)))
    }
}

fn package_dir(packages: &Packages, path: &str) -> String {
    packages
        .nearest(path)
        .map_or_else(String::new, |p| p.dir.clone())
}

/// `jest.setup.ts`, `setupTests.js`, `vitest-setup.ts`, `test/setup.ts`.
fn is_setup_file(path: &str) -> bool {
    dialect_for(path).is_some()
        && path
            .rsplit('/')
            .next()
            .is_some_and(|f| f.to_ascii_lowercase().contains("setup"))
}

fn checks_around_tests(content: &str) -> bool {
    content.contains(FAILS_ON_CONSOLE)
        || (["afterEach(", "beforeEach("]
            .iter()
            .any(|h| content.contains(h))
            && (content.contains("throw ") || ASSERTING_TEXT.iter().any(|t| content.contains(t))))
}
