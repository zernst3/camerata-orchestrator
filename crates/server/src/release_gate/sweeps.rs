//! What the gate's sweeps found in each file of a package, so a file is swept once and not once
//! per pass (#1715).
//!
//! The gate reads a package twice: before the PDF is compiled ([`super::held_refusal`]) and over
//! the archive that ships ([`super::release`]). Between the two only the PDF and the manifest that
//! names its hash change. Each pass still reads every member of its own archive; what it does not
//! do again is a sweep of bytes that were already swept.
//!
//! # Why this cannot let a file through
//!
//! - An answer is kept for the SHA-256 of the exact bytes read, the file's name, the sweep and what
//!   the sweep held the file against (the operator's folders, the key values of the run, the
//!   client's own names). A file that changed in any of these after the first pass has no answer
//!   and is swept.
//! - The whole answer is kept: every problem, in order. A file that was refused in the first pass
//!   is refused in the second with the same words. A file that could not be read has a problem as
//!   its answer, never an empty one.
//! - The PDF is never kept: the first pass reads a stand-in, so the PDF that ships is always swept.
//! - The answers live and die with the one package ([`super::ProductPackage`]). Nothing is shared
//!   between exports or saved, and only this module can write one.
//! - A standalone audit ([`super::audit_zip`]) starts with no answers.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use sha2::{Digest, Sha256};

use super::reading::Readings;
use super::report::Problem;
use super::text_style::{self, PdfText};

/// A sweep of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Sweep {
    Secrets,
    TextStyle,
    OperatorOnly,
    OperatorPaths,
    KeyValues,
    FrameworkClaims,
}

/// One file as a pass read it: its bytes and their digest.
pub(super) struct Member<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    sha256: [u8; 32],
}

impl<'a> Member<'a> {
    pub fn new(name: &'a str, bytes: &'a [u8]) -> Self {
        Self {
            name,
            bytes,
            sha256: Sha256::digest(bytes).into(),
        }
    }

    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// Every file of `entries`, in its order, for a test that has files and no archive.
    #[cfg(test)]
    pub fn all(entries: &'a BTreeMap<String, Vec<u8>>) -> Vec<Self> {
        entries
            .iter()
            .map(|(name, bytes)| Self::new(name, bytes))
            .collect()
    }
}

/// An archive as one pass read it. Its bytes are private to this module, so a digest is always the
/// digest of the bytes the sweeps are handed.
pub(super) struct ReadArchive {
    entries: BTreeMap<String, Vec<u8>>,
    digests: Vec<[u8; 32]>,
    /// The text of each PDF member, read once for every sweep that reads it. Empty when the caller
    /// brought its own extraction.
    pub pdf_pages: BTreeMap<String, PdfText>,
}

impl ReadArchive {
    /// Read `zip_bytes`; `has_pdf_text` says the caller extracted the PDF's text itself.
    pub fn read(zip_bytes: &[u8], has_pdf_text: bool) -> Result<Self, String> {
        let entries = super::archive::read_zip_entries(zip_bytes)?;
        let digests = entries.values().map(|b| Sha256::digest(b).into()).collect();
        let pdf_pages = entries
            .iter()
            .filter(|(name, _)| !has_pdf_text && name.ends_with(".pdf"))
            .map(|(name, bytes)| (name.clone(), text_style::pdf_text(bytes)))
            .collect();
        Ok(Self {
            entries,
            digests,
            pdf_pages,
        })
    }

    pub fn entries(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.entries
    }

    /// Every member, in the archive's order.
    pub fn members(&self) -> Vec<Member<'_>> {
        self.entries
            .iter()
            .zip(&self.digests)
            .map(|((name, bytes), sha256)| Member {
                name,
                bytes,
                sha256: *sha256,
            })
            .collect()
    }
}

/// The members of an archive; none of one that cannot be read, which every caller refuses by name.
pub(super) fn members_of(archive: &Result<ReadArchive, String>) -> Vec<Member<'_>> {
    archive
        .as_ref()
        .map(ReadArchive::members)
        .unwrap_or_default()
}

#[derive(PartialEq, Eq, Hash)]
struct Asked {
    sweep: Sweep,
    file: String,
    against: String,
    sha256: [u8; 32],
}

/// The answers kept with one package.
#[derive(Default)]
pub(super) struct Sweeps {
    kept: Mutex<HashMap<Asked, Vec<Problem>>>,
    /// What was read out of the files, kept for the next pass over the same bytes.
    pub(super) readings: Readings,
    /// Every sweep that read a file, for the tests that bound the work by a count.
    #[cfg(test)]
    pub(super) ran: Mutex<Vec<(Sweep, String)>>,
}

impl Sweeps {
    /// What `sweep` finds in `member`, held against `against`: `read` runs unless this package has
    /// the answer for these exact bytes. A PDF is always read. A sweep whose answer depends on
    /// anything beside the file and its name has to put all of it into `against`: an answer found
    /// against something else would stand for this one.
    pub fn of(
        &self,
        sweep: Sweep,
        member: &Member<'_>,
        against: &str,
        read: impl FnOnce() -> Vec<Problem>,
    ) -> Vec<Problem> {
        let read = || {
            #[cfg(test)]
            self.ran
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((sweep, member.name.to_string()));
            read()
        };
        if member.name.ends_with(".pdf") {
            return read();
        }
        let asked = Asked {
            sweep,
            file: member.name.to_string(),
            against: against.to_string(),
            sha256: member.sha256,
        };
        // The lock is not held while a file is read: a sweep that stops leaves no answer behind.
        let kept = |a: &Asked| {
            self.kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(a)
                .cloned()
        };
        if let Some(problems) = kept(&asked) {
            return problems;
        }
        let problems = read();
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(asked, problems.clone());
        problems
    }
}
