//! The whole-tree check (#709): every file of a pinned tool's install is checked before each use,
//! not only the files its pin lists.
//!
//! An install records every entry under its folder in [`TREE_MANIFEST`] when it is made: the
//! folder itself and each folder under it by its permission bits, each file by its permission
//! bits and the SHA-256 of its bytes, each symbolic link by the SHA-256 of its target (a link is
//! never followed), and anything else (a pipe, a socket) by its kind alone. An install with an
//! entry that cannot be read gets no record ([`write_tree_manifest`] fails), so it is never read
//! as installed. Before the tool is used, the folder is walked again and compared with that
//! record. An entry that is missing, added or changed (contents, permission bits, link target or
//! kind), or one that cannot be read, refuses the tool with one plain sentence that names the
//! tool and the first such entry in path order ([`TreeDifference::refusal`]). The sentence never
//! holds a file's contents.
//!
//! What it does not catch: the record sits in the install folder, so a program running as the
//! same user that rewrites a tool file and the record to match is not seen, and a change made
//! after the check (between the check and the tool's start, or while the tool runs) is seen at
//! the next use.
//!
//! The threat it answers: a tool tree changed after its install (a modified module in the CPython
//! standard library, in semgrep's virtual environment or in the eslint packages) would otherwise
//! run unnoticed, because the pins hold only the downloaded archive and the entry files.
//!
//! # Cost
//!
//! The largest pinned tool, semgrep's virtual environment, is about 5,900 files and 374 MB, one
//! of them a 267 MB engine binary. The files are hashed on several threads, largest first, so the
//! large file does not wait behind the small ones. Within one process a file already hashed is
//! not hashed again while its device, inode, size, modification time and change time are all the
//! same ([`HashCache`]): a scan of several repositories, and the app's long-running server, pay
//! for the hashing once. The change time cannot be set back by an ordinary process, so a file
//! rewritten in place, even with its modification time restored, is hashed again.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use sha2::{Digest, Sha256};

use super::fetch::{INSTALLED_HASHES, INSTALL_MARKER};

/// The file an install records its whole tree in, at the install folder's top.
pub const TREE_MANIFEST: &str = ".camerata-tree.sha256";

/// The first line of [`TREE_MANIFEST`]: the format and its version.
const HEADER: &str = "camerata-tree 1";

/// The path the install folder itself is recorded under. A refusal names it as the folder.
const ROOT: &str = ".";

/// Files at the top of an install folder that the tree record leaves out: the record itself,
/// the install marker (written after the record, and checked against its pin on its own) and the
/// entry-file hashes earlier builds wrote ([`INSTALLED_HASHES`], read by nothing now).
const NOT_RECORDED: [&str; 3] = [TREE_MANIFEST, INSTALL_MARKER, INSTALLED_HASHES];

/// How a file of an install differs from its record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeChange {
    /// Recorded at install, not there now (or the record itself is missing).
    Missing,
    /// There now, not recorded at install.
    Added,
    /// There now and recorded, with other contents, another link target or another kind.
    Changed,
}

/// The first file of an install that differs from its record, in path order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDifference {
    /// The entry's path under the tooling folder (`pinned/python-3.12.16+20261110/python/lib/...`), with
    /// every byte that is not printable ASCII written as `%XX`, so a file name cannot carry a
    /// line break or a control character into a report.
    pub file: String,
    pub change: TreeChange,
}

impl TreeDifference {
    /// The one sentence `tool` is refused with: the tool and the file, never the file's
    /// contents.
    pub fn refusal(&self, tool: &str) -> String {
        let file = &self.file;
        match self.change {
            TreeChange::Missing => {
                format!("{tool} was not run because {file} is missing from its install.")
            }
            TreeChange::Added => format!(
                "{tool} was not run because {file} was added to its install after Camerata \
                 installed it."
            ),
            TreeChange::Changed => format!(
                "{tool} was not run because {file} was changed after Camerata installed it."
            ),
        }
    }
}

/// One entry of a tree: its encoded path under the root, and what it is. A record line is
/// `<what> <path>`, where `<what>` is `d <mode>` (a folder), `f <mode> <sha256>` (a file),
/// `l <sha256 of the target>` (a symbolic link) or `o -` (anything else). `<mode>` is the four
/// octal digits of the permission bits (`mode & 0o7777`), or `-` where there are none. A path
/// holds no space (see [`encode`]), so the path is everything after the last space.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    path: String,
    what: String,
    /// On disk only: the entry (a folder, a file's bytes, a link) could not be read. It never
    /// matches a record, and no record is written for a tree that has one.
    unreadable: bool,
}

/// An entry found on disk, before its file (if it is one) is hashed.
struct Found {
    path: String,
    kind: FoundKind,
}

enum FoundKind {
    Dir(String),
    File {
        abs: PathBuf,
        meta: std::fs::Metadata,
    },
    Link(Vec<u8>),
    Other,
    Unreadable,
}

/// Write `root`'s tree record: every entry under it, hashed now. Called once an install is
/// complete and before its marker, so an install with no record is never read as installed.
///
/// Fails, writing nothing, when any entry cannot be read: an install that cannot be read whole
/// is not an install, and a record of an unreadable entry would match it for as long as it
/// stayed unreadable.
pub fn write_tree_manifest(root: &Path) -> std::io::Result<()> {
    let records = records_on_disk(root, true);
    if let Some(r) = records.iter().find(|r| r.unreadable) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "{} could not be read, so its install cannot be recorded",
                if r.path == ROOT {
                    "the install folder"
                } else {
                    r.path.as_str()
                }
            ),
        ));
    }
    let mut text = String::with_capacity(records.len() * 100);
    text.push_str(HEADER);
    text.push('\n');
    for r in &records {
        text.push_str(&r.what);
        text.push(' ');
        text.push_str(&r.path);
        text.push('\n');
    }
    std::fs::write(root.join(TREE_MANIFEST), text)
}

/// True when `root` has a tree record in the current format. Reads one line; hashes nothing.
/// An install made before the record existed reads as not installed, so it is installed again
/// and gets one.
pub fn has_tree_manifest(root: &Path) -> bool {
    let Ok(file) = std::fs::File::open(root.join(TREE_MANIFEST)) else {
        return false;
    };
    let mut first = [0u8; HEADER.len() + 1];
    let mut reader = std::io::BufReader::new(file);
    reader.read_exact(&mut first).is_ok() && first[..HEADER.len()] == *HEADER.as_bytes()
}

/// Compare `root` with its tree record. `Ok(())` when every entry is as recorded; otherwise the
/// first entry in path order that differs, its path under the tooling folder spelled
/// `<label>/<path>`. A missing or unreadable record is the record file missing.
pub fn check_tree(root: &Path, label: &str) -> Result<(), TreeDifference> {
    check_tree_with(root, label, true)
}

/// [`check_tree`], with the in-process hash cache on or off (a test measures both).
pub(crate) fn check_tree_with(
    root: &Path,
    label: &str,
    use_cache: bool,
) -> Result<(), TreeDifference> {
    let differs = |path: &str, change| TreeDifference {
        file: if path == ROOT {
            label.to_string()
        } else {
            format!("{label}/{path}")
        },
        change,
    };
    let Ok(text) = std::fs::read_to_string(root.join(TREE_MANIFEST)) else {
        return Err(differs(TREE_MANIFEST, TreeChange::Missing));
    };
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(differs(TREE_MANIFEST, TreeChange::Changed));
    }
    let mut recorded = Vec::new();
    for line in lines {
        let Some((what, path)) = line
            .rsplit_once(' ')
            .filter(|(what, path)| !path.is_empty() && well_formed(what))
        else {
            return Err(differs(TREE_MANIFEST, TreeChange::Changed));
        };
        recorded.push(Record {
            path: path.to_string(),
            what: what.to_string(),
            unreadable: false,
        });
    }
    recorded.sort_by(|a, b| a.path.cmp(&b.path));
    let on_disk = records_on_disk(root, use_cache);

    let (mut i, mut j) = (0, 0);
    while i < recorded.len() || j < on_disk.len() {
        match (recorded.get(i), on_disk.get(j)) {
            (Some(r), Some(d)) if r.path == d.path => {
                if d.unreadable || r.what != d.what {
                    return Err(differs(&r.path, TreeChange::Changed));
                }
                i += 1;
                j += 1;
            }
            (Some(r), Some(d)) if r.path < d.path => {
                return Err(differs(&r.path, TreeChange::Missing))
            }
            (Some(_), Some(d)) | (None, Some(d)) => {
                return Err(differs(&d.path, TreeChange::Added))
            }
            (Some(r), None) => return Err(differs(&r.path, TreeChange::Missing)),
            (None, None) => unreachable!("the loop runs while either list has an entry"),
        }
    }
    Ok(())
}

/// True for the `<what>` of a record line this format writes (see [`Record`]).
fn well_formed(what: &str) -> bool {
    let fields: Vec<&str> = what.split(' ').collect();
    match fields.as_slice() {
        ["d", mode] => is_mode(mode),
        ["f", mode, hash] => is_mode(mode) && is_sha256(hash),
        ["l", hash] => is_sha256(hash),
        ["o", "-"] => true,
        _ => false,
    }
}

fn is_mode(field: &str) -> bool {
    field == "-" || (field.len() == 4 && field.bytes().all(|b| (b'0'..=b'7').contains(&b)))
}

fn is_sha256(field: &str) -> bool {
    field.len() == 64
        && field
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// The permission bits of `meta` as record text: four octal digits on unix, `-` elsewhere.
#[cfg(unix)]
fn mode(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    format!("{:04o}", meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode(_meta: &std::fs::Metadata) -> String {
    "-".to_string()
}

/// Every entry under `root` (the top-level files of [`NOT_RECORDED`] left out) and `root`
/// itself, sorted by path, with each file hashed. `root` may be a symbolic link to the folder
/// (the eslint workspace): the folder it names is what is recorded.
fn records_on_disk(root: &Path, use_cache: bool) -> Vec<Record> {
    let mut found = Vec::new();
    match std::fs::metadata(root) {
        Ok(meta) if meta.is_dir() => found.push(Found {
            path: ROOT.to_string(),
            kind: FoundKind::Dir(mode(&meta)),
        }),
        _ => found.push(Found {
            path: ROOT.to_string(),
            kind: FoundKind::Unreadable,
        }),
    }
    walk(root, "", &mut found);
    found.sort_by(|a, b| a.path.cmp(&b.path));
    let files: Vec<(usize, &PathBuf, &std::fs::Metadata)> = found
        .iter()
        .enumerate()
        .filter_map(|(i, f)| match &f.kind {
            FoundKind::File { abs, meta } => Some((i, abs, meta)),
            _ => None,
        })
        .collect();
    let mut hashes = hash_files(&files, use_cache);
    found
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let (what, unreadable) = match &f.kind {
                FoundKind::Dir(mode) => (format!("d {mode}"), false),
                FoundKind::File { meta, .. } => match hashes.remove(&i).flatten() {
                    Some(hash) => (format!("f {} {hash}", mode(meta)), false),
                    None => (format!("f {} -", mode(meta)), true),
                },
                FoundKind::Link(target) => (format!("l {}", hex(&Sha256::digest(target))), false),
                FoundKind::Other => ("o -".to_string(), false),
                FoundKind::Unreadable => ("u -".to_string(), true),
            };
            Record {
                path: f.path.clone(),
                what,
                unreadable,
            }
        })
        .collect()
}

/// Collect every entry under `dir` (whose encoded path under the root is `prefix`), following no
/// link. `dir`'s own entry is the last one in `out` when this is called; a folder that cannot be
/// listed turns it `Unreadable`, so the tree never matches a record and no record is written for
/// it.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<Found>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        if let Some(own) = out.last_mut() {
            own.kind = FoundKind::Unreadable;
        }
        return;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            // An entry the listing could not return: the folder is not read whole.
            if let Some(own) = out.iter_mut().rev().find(|f| {
                f.path == prefix.trim_end_matches('/') || (prefix.is_empty() && f.path == ROOT)
            }) {
                own.kind = FoundKind::Unreadable;
            }
            continue;
        };
        let name = encode(&entry.file_name());
        if prefix.is_empty() && NOT_RECORDED.contains(&name.as_str()) {
            continue;
        }
        let path = format!("{prefix}{name}");
        let abs = entry.path();
        let kind = match std::fs::symlink_metadata(&abs) {
            Err(_) => FoundKind::Unreadable,
            Ok(meta) if meta.file_type().is_symlink() => match std::fs::read_link(&abs) {
                Ok(target) => FoundKind::Link(os_bytes(target.as_os_str())),
                Err(_) => FoundKind::Unreadable,
            },
            Ok(meta) if meta.is_dir() => {
                out.push(Found {
                    path: path.clone(),
                    kind: FoundKind::Dir(mode(&meta)),
                });
                walk(&abs, &format!("{path}/"), out);
                continue;
            }
            Ok(meta) if meta.is_file() => FoundKind::File { abs, meta },
            Ok(_) => FoundKind::Other,
        };
        out.push(Found { path, kind });
    }
}

/// Hash `files` on up to eight threads, largest first. Returns each file's hash by its index in
/// the walk; `None` for a file that cannot be read.
fn hash_files(
    files: &[(usize, &PathBuf, &std::fs::Metadata)],
    use_cache: bool,
) -> HashMap<usize, Option<String>> {
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&k| std::cmp::Reverse(files[k].2.len()));
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
        .min(files.len().max(1));
    let next = AtomicUsize::new(0);
    let results = Mutex::new(HashMap::with_capacity(files.len()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(&k) = order.get(at) else {
                    break;
                };
                let (index, abs, meta) = files[k];
                let hash = hash_file(abs, meta, use_cache);
                results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(index, hash);
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// The SHA-256 of one file, read in 1 MiB pieces (the largest pinned file is 267 MB), from
/// [`HashCache`] when its identity is unchanged. `None` when it cannot be read.
fn hash_file(abs: &Path, meta: &std::fs::Metadata, use_cache: bool) -> Option<String> {
    let key = use_cache.then(|| FileIdentity::of(meta)).flatten();
    if let Some((inode, stamp)) = &key {
        if let Some(hash) = HashCache::get(inode, stamp) {
            return Some(hash);
        }
    }
    let Ok(mut file) = std::fs::File::open(abs) else {
        return None;
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let hash = hex(&hasher.finalize());
    if let Some((inode, stamp)) = key {
        HashCache::put(inode, stamp, hash.clone());
    }
    Some(hash)
}

/// A file's identity for [`HashCache`]: `(device, inode)` and `(size, modification time, change
/// time)`, each time to the nanosecond. `None` off unix, where nothing is cached.
struct FileIdentity;

type Inode = (u64, u64);
type Stamp = (u64, i64, i64, i64, i64);

impl FileIdentity {
    #[cfg(unix)]
    fn of(meta: &std::fs::Metadata) -> Option<(Inode, Stamp)> {
        use std::os::unix::fs::MetadataExt;
        Some((
            (meta.dev(), meta.ino()),
            (
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec(),
                meta.ctime(),
                meta.ctime_nsec(),
            ),
        ))
    }

    #[cfg(not(unix))]
    fn of(_meta: &std::fs::Metadata) -> Option<(Inode, Stamp)> {
        None
    }
}

/// Hashes already computed in this process, by inode. The threat it answers is cost: a semgrep
/// run checks the CPython and semgrep trees (about 600 MB together) before every repository of a
/// scan, and the app's server runs for days. A rename keeps the inode, so the hashes taken when
/// an install's record is written in its staging folder still serve once it is moved into place.
struct HashCache;

impl HashCache {
    fn map() -> &'static Mutex<HashMap<Inode, (Stamp, String)>> {
        static MAP: OnceLock<Mutex<HashMap<Inode, (Stamp, String)>>> = OnceLock::new();
        MAP.get_or_init(Default::default)
    }

    fn get(inode: &Inode, stamp: &Stamp) -> Option<String> {
        let map = Self::map().lock().unwrap_or_else(|e| e.into_inner());
        map.get(inode)
            .filter(|(seen, _)| seen == stamp)
            .map(|(_, hash)| hash.clone())
    }

    fn put(inode: Inode, stamp: Stamp, hash: String) {
        Self::map()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(inode, (stamp, hash));
    }
}

/// A path component as record text: printable ASCII as it is, every other byte (and `%`) as
/// `%XX`. Compared as text, never decoded.
fn encode(name: &std::ffi::OsStr) -> String {
    let mut out = String::new();
    for b in os_bytes(name) {
        if (0x21..=0x7e).contains(&b) && b != b'%' {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(unix)]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    s.to_string_lossy().as_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}
