//! The whole-tree check (#709): every file of a pinned tool's install is checked before each use,
//! not only the files its pin lists.
//!
//! An install records every entry under its folder in [`TREE_MANIFEST`] when it is made: each
//! file by the SHA-256 of its bytes, each symbolic link by the SHA-256 of its target (a link is
//! never followed), and anything else (a pipe, a socket) by its kind alone. Before the tool is
//! used, the folder is walked again and compared with that record. A file that is missing, added
//! or changed, a link that points elsewhere, or a folder that cannot be read refuses the tool
//! with one plain sentence that names the tool and the first such file in path order
//! ([`TreeDifference::refusal`]). The sentence never holds a file's contents.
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

/// Files at the top of an install folder that the tree record leaves out: the record itself,
/// the install marker (written after the record, and checked against its pin on its own) and the
/// entry-file hashes ([`super::fetch::installed_files_verified`]).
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
    /// The file's path under the tooling folder (`pinned/python-3.12.16/python/lib/...`), with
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

/// One entry of a tree: its encoded path under the root, and what it is (`f <sha256>`,
/// `l <sha256 of the target>`, `o -`, or `u -` for a folder or file that could not be read).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    path: String,
    what: String,
}

/// An entry found on disk, before its file (if it is one) is hashed.
struct Found {
    path: String,
    kind: FoundKind,
}

enum FoundKind {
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
pub fn write_tree_manifest(root: &Path) -> std::io::Result<()> {
    let records = records_on_disk(root, true);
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
        file: format!("{label}/{path}"),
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
            .split_once(' ')
            .and_then(|(kind, rest)| rest.split_once(' ').map(|(hash, path)| (kind, hash, path)))
            .map(|(kind, hash, path)| (format!("{kind} {hash}"), path.to_string()))
        else {
            return Err(differs(TREE_MANIFEST, TreeChange::Changed));
        };
        recorded.push(Record { path, what });
    }
    recorded.sort_by(|a, b| a.path.cmp(&b.path));
    let on_disk = records_on_disk(root, use_cache);

    let (mut i, mut j) = (0, 0);
    while i < recorded.len() || j < on_disk.len() {
        match (recorded.get(i), on_disk.get(j)) {
            (Some(r), Some(d)) if r.path == d.path => {
                if r.what != d.what {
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

/// Every entry under `root` (the top-level files of [`NOT_RECORDED`] left out), sorted by path,
/// with each file hashed.
fn records_on_disk(root: &Path, use_cache: bool) -> Vec<Record> {
    let mut found = Vec::new();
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
        .map(|(i, f)| Record {
            path: f.path.clone(),
            what: match &f.kind {
                FoundKind::File { .. } => format!("f {}", hashes.remove(&i).unwrap_or_default()),
                FoundKind::Link(target) => format!("l {}", hex(&Sha256::digest(target))),
                FoundKind::Other => "o -".to_string(),
                FoundKind::Unreadable => "u -".to_string(),
            },
        })
        .collect()
}

/// Collect every entry under `dir` (whose encoded path under the root is `prefix`), following no
/// link. A folder that cannot be read is one `Unreadable` entry, so it never matches a record.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<Found>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        out.push(Found {
            path: prefix.trim_end_matches('/').to_string(),
            kind: FoundKind::Unreadable,
        });
        return;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            out.push(Found {
                path: format!("{prefix}%00unreadable"),
                kind: FoundKind::Unreadable,
            });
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
/// the walk; a file that cannot be read gets a value no record holds.
fn hash_files(
    files: &[(usize, &PathBuf, &std::fs::Metadata)],
    use_cache: bool,
) -> HashMap<usize, String> {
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
/// [`HashCache`] when its identity is unchanged.
fn hash_file(abs: &Path, meta: &std::fs::Metadata, use_cache: bool) -> String {
    let key = use_cache.then(|| FileIdentity::of(meta)).flatten();
    if let Some((inode, stamp)) = &key {
        if let Some(hash) = HashCache::get(inode, stamp) {
            return hash;
        }
    }
    let Ok(mut file) = std::fs::File::open(abs) else {
        return "unreadable".to_string();
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return "unreadable".to_string(),
        }
    }
    let hash = hex(&hasher.finalize());
    if let Some((inode, stamp)) = key {
        HashCache::put(inode, stamp, hash.clone());
    }
    hash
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
