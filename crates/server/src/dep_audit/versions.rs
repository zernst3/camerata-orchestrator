//! The order of two versions of one package, by the rules of its ecosystem.
//!
//! An advisory names versions the way the package's registry writes them, and they are not all
//! semver: PyPI has `1.0rc1` and `1.0.post1`, RubyGems `7.0.0.rc1`, Maven `2.0.0.RELEASE`,
//! Packagist `1.0.0-p1`. Comparing them as semver names a wrong update, so each family has its
//! own order here. A version that cannot be read is never ordered ([`Scheme::order`] is `None`):
//! the caller then states no version instead of a guess.

use std::cmp::Ordering;

/// How the versions of an ecosystem are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Scheme {
    /// npm, crates.io, Go, Hex, Pub, Swift, GitHub Actions and NuGet.
    SemVer,
    PyPi,
    RubyGems,
    Maven,
    Packagist,
    /// Not known: only plain dotted numbers are ordered.
    #[default]
    Plain,
}

impl Scheme {
    /// The scheme of an OSV ecosystem name; a suffix (`Alpine:v3.18`) is no part of it.
    pub(crate) fn of_ecosystem(ecosystem: &str) -> Scheme {
        let name = ecosystem.split(':').next().unwrap_or(ecosystem);
        match name.trim().to_ascii_lowercase().as_str() {
            "npm" | "crates.io" | "go" | "hex" | "pub" | "swifturl" | "github actions"
            | "nuget" => Scheme::SemVer,
            "pypi" => Scheme::PyPi,
            "rubygems" => Scheme::RubyGems,
            "maven" => Scheme::Maven,
            "packagist" => Scheme::Packagist,
            _ => Scheme::Plain,
        }
    }

    /// The scheme of the packages a dependency file lists, for a row saved before the check stored
    /// the ecosystem.
    pub(crate) fn of_file(path: &str) -> Scheme {
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(path)
            .to_ascii_lowercase();
        match name.as_str() {
            "package-lock.json"
            | "npm-shrinkwrap.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "bun.lock"
            | "cargo.lock"
            | "go.mod"
            | "go.sum"
            | "mix.lock"
            | "pubspec.lock"
            | "packages.lock.json"
            | "packages.config" => Scheme::SemVer,
            "poetry.lock" | "pipfile.lock" | "pdm.lock" | "uv.lock" | "pylock.toml" => Scheme::PyPi,
            "gemfile.lock" | "gems.locked" => Scheme::RubyGems,
            "composer.lock" => Scheme::Packagist,
            "pom.xml" | "gradle.lockfile" | "buildscript-gradle.lockfile" => Scheme::Maven,
            "verification-metadata.xml" => Scheme::Maven,
            n if n.contains("requirements") && n.ends_with(".txt") => Scheme::PyPi,
            n if n.ends_with(".deps.json") => Scheme::SemVer,
            _ => Scheme::Plain,
        }
    }

    /// Which of two versions is the later one. `None` when either cannot be read.
    pub(crate) fn order(self, a: &str, b: &str) -> Option<Ordering> {
        match self {
            Scheme::SemVer => Some(semver(a)?.cmp(&semver(b)?)),
            Scheme::Plain => {
                let (a, b) = (semver(a)?, semver(b)?);
                // With a suffix of an unknown kind either could be the later one.
                (a.pre.is_none() && b.pre.is_none()).then(|| a.cmp(&b))
            }
            _ => {
                let (a_epoch, a) = self.tokens(a)?;
                let (b_epoch, b) = self.tokens(b)?;
                Some(a_epoch.cmp(&b_epoch).then_with(|| order_tokens(&a, &b)))
            }
        }
    }

    /// The parts of a version that is not semver, with its epoch (PyPI only, 0 otherwise).
    fn tokens(self, version: &str) -> Option<(Number, Vec<Token>)> {
        let mut v = version.trim().to_ascii_lowercase();
        if let Some(rest) = v.strip_prefix('v') {
            v = rest.to_string();
        }
        // A local or build part says which build it is, not which release.
        if let Some((public, _)) = v.split_once('+') {
            v = public.to_string();
        }
        let mut epoch = Number::of("0")?;
        if self == Scheme::PyPi {
            if let Some((e, rest)) = v.split_once('!') {
                epoch = Number::of(e)?;
                v = rest.to_string();
            }
            // `1.0-1` is the first post release of 1.0.
            if let Some((head, tail)) = v.rsplit_once('-') {
                if Number::of(tail).is_some() {
                    v = format!("{head}.post{tail}");
                }
            }
        }
        if self == Scheme::RubyGems {
            if let Some((head, platform)) = v.split_once('-') {
                if is_gem_platform(platform) {
                    v = head.to_string();
                }
            }
        }
        if !v.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let mut out: Vec<Token> = Vec::new();
        for part in parts(&v)? {
            let token = match Number::of(&part) {
                Some(n) => Token::Number(n),
                None => match self.rank(&part)? {
                    // A word for the release itself (`1.0.Final`).
                    0 => continue,
                    rank => Token::Word(rank, part),
                },
            };
            // 1.0-rc1 and 1.0.0-rc1 are one version.
            if matches!(token, Token::Word(..)) {
                drop_zeros(&mut out);
            }
            out.push(token);
        }
        drop_zeros(&mut out);
        Some((epoch, out))
    }

    /// Where a word stands beside the release it follows: below 0 before it, above 0 after it, 0
    /// the release itself. `None` for a word the ecosystem does not know.
    fn rank(self, word: &str) -> Option<i8> {
        Some(match self {
            Scheme::PyPi => match word {
                "dev" => -5,
                "a" | "alpha" => -4,
                "b" | "beta" => -3,
                "c" | "rc" | "pre" | "preview" => -2,
                "post" | "rev" | "r" => 1,
                _ => return None,
            },
            Scheme::RubyGems => -1,
            Scheme::Maven => match word {
                "a" | "alpha" => -5,
                "b" | "beta" => -4,
                "m" | "milestone" => -3,
                "rc" | "cr" => -2,
                "snapshot" => -1,
                "ga" | "final" | "release" => 0,
                "sp" => 1,
                _ => 2,
            },
            Scheme::Packagist => match word {
                "dev" => -5,
                "a" | "alpha" => -4,
                "b" | "beta" => -3,
                "rc" => -2,
                "stable" => 0,
                "p" | "pl" | "patch" => 1,
                _ => return None,
            },
            Scheme::SemVer | Scheme::Plain => return None,
        })
    }
}

/// The platform part of a gem built for one platform (`1.13.3-x86_64-linux`).
fn is_gem_platform(s: &str) -> bool {
    [
        "x86",
        "x64",
        "arm",
        "aarch64",
        "java",
        "universal",
        "mingw",
        "mswin",
        "ruby",
    ]
    .iter()
    .any(|p| s.starts_with(p))
}

/// A number of any length, ordered by its value: a version part can be a date and a time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Number(usize, String);

impl Number {
    fn of(s: &str) -> Option<Number> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let digits = s.trim_start_matches('0');
        Some(Number(digits.len(), digits.to_string()))
    }

    fn is_zero(&self) -> bool {
        self.0 == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Number(Number),
    Word(i8, String),
}

/// The runs of digits and of letters in a version. `None` when it holds anything else.
fn parts(v: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<bool> = None;
    for c in v.chars() {
        if matches!(c, '.' | '-' | '_') {
            last = None;
            continue;
        }
        if !c.is_ascii_alphanumeric() {
            return None;
        }
        let digit = c.is_ascii_digit();
        match out.last_mut() {
            Some(part) if last == Some(digit) => part.push(c),
            _ => out.push(c.to_string()),
        }
        last = Some(digit);
    }
    Some(out)
}

fn drop_zeros(tokens: &mut Vec<Token>) {
    while matches!(tokens.last(), Some(Token::Number(n)) if n.is_zero()) {
        tokens.pop();
    }
}

fn order_tokens(a: &[Token], b: &[Token]) -> Ordering {
    // A part the other version does not have is compared with the release itself.
    let beside_nothing = |t: &Token| match t {
        Token::Number(n) if n.is_zero() => Ordering::Equal,
        Token::Number(_) => Ordering::Greater,
        Token::Word(rank, _) => rank.cmp(&0),
    };
    for i in 0..a.len().max(b.len()) {
        let found = match (a.get(i), b.get(i)) {
            (Some(Token::Number(x)), Some(Token::Number(y))) => x.cmp(y),
            (Some(Token::Word(r, x)), Some(Token::Word(s, y))) => {
                // Two names of one rank (`c1`, `rc1`) are one word, except where only the text
                // tells them apart.
                r.cmp(s).then_with(|| match r {
                    -1 | 2 => x.cmp(y),
                    _ => Ordering::Equal,
                })
            }
            (Some(Token::Number(_)), Some(Token::Word(..))) => Ordering::Greater,
            (Some(Token::Word(..)), Some(Token::Number(_))) => Ordering::Less,
            (Some(x), None) => beside_nothing(x),
            (None, Some(y)) => beside_nothing(y).reverse(),
            (None, None) => Ordering::Equal,
        };
        if found != Ordering::Equal {
            return found;
        }
    }
    Ordering::Equal
}

/// A semver version. More than three numbers are read too (NuGet has four).
#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    /// Without the zeros at the end: 1.2 and 1.2.0 are one version.
    numbers: Vec<Number>,
    pre: Option<Vec<String>>,
}

fn semver(version: &str) -> Option<SemVer> {
    let v = version.trim();
    let v = v.strip_prefix('=').unwrap_or(v);
    let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
    let v = v.split('+').next().unwrap_or(v);
    let (core, pre) = match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    };
    let mut numbers = core
        .split('.')
        .map(Number::of)
        .collect::<Option<Vec<Number>>>()?;
    while numbers.last().is_some_and(Number::is_zero) {
        numbers.pop();
    }
    let pre = match pre {
        Some(p) => {
            let ids: Vec<String> = p.split('.').map(str::to_ascii_lowercase).collect();
            if ids.iter().any(String::is_empty) {
                return None;
            }
            Some(ids)
        }
        None => None,
    };
    Some(SemVer { numbers, pre })
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        let pre = || match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            // A pre-release comes before its release.
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => a
                .iter()
                .zip(b)
                .map(|(x, y)| match (Number::of(x), Number::of(y)) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => x.cmp(y),
                })
                .find(|o| *o != Ordering::Equal)
                .unwrap_or_else(|| a.len().cmp(&b.len())),
        };
        self.numbers.cmp(&other.numbers).then_with(pre)
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each list is in ascending order.
    #[test]
    fn versions_are_ordered_by_the_rules_of_their_ecosystem() {
        let lists: [(Scheme, &[&str]); 7] = [
            (
                Scheme::SemVer,
                &[
                    "0.0.0-20210921155107-089bfa567519",
                    "0.0.0-20211209193657-4570a0811e8b",
                    "1.0.0-alpha",
                    "1.0.0-alpha.1",
                    "1.0.0-alpha.beta",
                    "1.0.0-beta.2",
                    "1.0.0-beta.11",
                    "1.0.0-rc.1",
                    "1.0.0",
                    "1.0.0.1",
                    "1.4.2",
                    "1.10.0",
                    "v2.0.0",
                ],
            ),
            (
                Scheme::PyPi,
                &[
                    "1.0.dev1",
                    "1.0a1.dev1",
                    "1.0a1",
                    "1.0b2",
                    "1.0rc1",
                    "1.0",
                    "1.0.post1.dev1",
                    "1.0.post1",
                    "1.0.1",
                    "1.10",
                    "2.0",
                    "1!0.1",
                ],
            ),
            (
                Scheme::RubyGems,
                &[
                    "7.0.0.beta1",
                    "7.0.0.rc1",
                    "7.0.0",
                    "7.0.0.1",
                    "7.0.10",
                    "10.0.0",
                ],
            ),
            (
                Scheme::Maven,
                &[
                    "1.0-alpha-1",
                    "1.0-beta-1",
                    "1.0-M2",
                    "1.0-rc1",
                    "1.0-SNAPSHOT",
                    "1.0",
                    "1.0-sp1",
                    "1.0-jre",
                    "1.0.1",
                    "2.0",
                ],
            ),
            (
                Scheme::Packagist,
                &[
                    "1.0.0-dev",
                    "1.0.0-alpha1",
                    "1.0.0-beta2",
                    "1.0.0-RC1",
                    "1.0.0",
                    "1.0.0-p1",
                    "1.0.1",
                    "2.0.0",
                ],
            ),
            (Scheme::Plain, &["1.2", "1.2.1", "1.10"]),
            (Scheme::SemVer, &["5.4.19", "5.4.21", "6.0.0-rc.1", "6.0.0"]),
        ];
        for (scheme, list) in lists {
            for (i, a) in list.iter().enumerate() {
                for (j, b) in list.iter().enumerate() {
                    assert_eq!(
                        scheme.order(a, b),
                        Some(i.cmp(&j)),
                        "{scheme:?}: {a} and {b}"
                    );
                }
            }
        }
    }

    /// The platform a gem was built for is no part of its version, and a pre-release is.
    #[test]
    fn a_word_after_a_dash_of_a_gem_is_its_platform_only_when_it_names_one() {
        let order = |a, b| Scheme::RubyGems.order(a, b);
        assert_eq!(order("7.0.0-rc1", "7.0.0"), Some(Ordering::Less));
        assert_eq!(order("7.0.0-java", "7.0.0"), Some(Ordering::Equal));
    }

    /// A saved row without the ecosystem has its order from the file alone.
    #[test]
    fn a_file_name_tells_the_order_of_its_versions() {
        for (path, scheme) in [
            ("requirements.txt", Scheme::PyPi),
            ("api/requirements-dev.txt", Scheme::PyPi),
            ("api\\Dev-Requirements.TXT", Scheme::PyPi),
            ("bin/App.deps.json", Scheme::SemVer),
            ("web/package-lock.json", Scheme::SemVer),
            ("Gemfile.lock", Scheme::RubyGems),
            ("composer.lock", Scheme::Packagist),
            ("pom.xml", Scheme::Maven),
            ("requirements.in", Scheme::Plain),
            ("notes.txt", Scheme::Plain),
            ("requirements/list.json", Scheme::Plain),
        ] {
            assert_eq!(Scheme::of_file(path), scheme, "{path}");
        }
    }

    #[test]
    fn two_spellings_of_one_version_are_equal() {
        for (scheme, a, b) in [
            (Scheme::SemVer, "1.2", "v1.2.0+build.7"),
            (Scheme::PyPi, "1.0c1", "1.0.0rc1"),
            (Scheme::PyPi, "1.0-1", "1.0.post1"),
            (Scheme::PyPi, "2.0.1+cu118", "2.0.1"),
            (Scheme::RubyGems, "1.13.3-x86_64-linux", "1.13.3"),
            (Scheme::Maven, "5.3.0.RELEASE", "5.3"),
            (Scheme::Packagist, "1.0.0-stable", "v1.0"),
        ] {
            assert_eq!(scheme.order(a, b), Some(Ordering::Equal), "{a} and {b}");
        }
    }

    #[test]
    fn a_version_that_cannot_be_read_has_no_order() {
        for (scheme, a) in [
            (Scheme::SemVer, "latest"),
            (Scheme::SemVer, ""),
            (Scheme::SemVer, "(unknown)"),
            (Scheme::SemVer, "089bfa567519"),
            (Scheme::Packagist, "dev-main"),
            (Scheme::PyPi, "1.0-custom"),
            (Scheme::Plain, "1.0-r3"),
        ] {
            assert_eq!(scheme.order(a, "1.0.0"), None, "{a}");
        }
    }
}
