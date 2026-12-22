//! The address an operator types to add a repository by GitHub URL (#1186).
//!
//! Only the https form of a GitHub repository is accepted: `https://github.com/<owner>/<repo>`,
//! with an optional `.git` and an optional trailing `/`. Everything else is refused with a plain
//! sentence that says what to type instead.
//!
//! No message here ever contains the text that was typed. An operator can paste a clone address
//! that has a token in it (`https://user:token@github.com/...`); echoing it back would put the
//! token on screen, in the toast and in the log.

use crate::workspace::is_owner_repo_spec;

/// A GitHub repository named by its owner and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepo {
    pub owner: String,
    pub name: String,
}

impl GithubRepo {
    /// `owner/name`, the form the project records for a repository.
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Why an address cannot be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// Nothing typed.
    Empty,
    /// Not an address at all (no `https://`).
    NotAnAddress,
    /// `http://` (or another scheme such as `ssh` or `git`).
    NotHttps,
    /// A host other than github.com.
    NotGithub,
    /// A user name, password or token in the address.
    HasCredentials,
    /// A GitHub address that does not name exactly one repository.
    NotARepository,
}

impl AddressError {
    /// What the operator reads. Never contains the typed text.
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => {
                "Type the repository address, for example https://github.com/acme/portal."
            }
            Self::NotAnAddress => {
                "That is not a web address. Type it the way GitHub shows it, for example \
                 https://github.com/acme/portal."
            }
            Self::NotHttps => {
                "Only https addresses can be added. Use the https address of the repository, \
                 for example https://github.com/acme/portal."
            }
            Self::NotGithub => {
                "Only repositories on github.com can be cloned here. For any other host, clone \
                 the repository yourself and choose its folder instead."
            }
            Self::HasCredentials => {
                "The address has a user name or a token in it. Remove that part: Camerata uses \
                 the GitHub token saved in Settings."
            }
            Self::NotARepository => {
                "That address does not name one repository. Use the form \
                 https://github.com/<owner>/<repository>."
            }
        }
    }
}

impl std::fmt::Display for AddressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for AddressError {}

/// Read `input` as the https address of one GitHub repository.
pub fn parse_github_address(input: &str) -> Result<GithubRepo, AddressError> {
    let text = input.trim();
    if text.is_empty() {
        return Err(AddressError::Empty);
    }
    let Some((scheme, rest)) = text.split_once("://") else {
        return Err(AddressError::NotAnAddress);
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(AddressError::NotHttps);
    }
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, path),
        None => (rest, ""),
    };
    // Credentials are refused before the host is compared, so a pasted token is never accepted
    // just because the host after it is right.
    if authority.contains('@') {
        return Err(AddressError::HasCredentials);
    }
    let host = authority.to_ascii_lowercase();
    if host != "github.com" && host != "www.github.com" {
        return Err(AddressError::NotGithub);
    }
    if path.contains(['?', '#']) {
        return Err(AddressError::NotARepository);
    }
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    if !is_owner_repo_spec(path) {
        return Err(AddressError::NotARepository);
    }
    let (owner, name) = path.split_once('/').ok_or(AddressError::NotARepository)?;
    Ok(GithubRepo {
        owner: owner.to_string(),
        name: name.to_string(),
    })
}
