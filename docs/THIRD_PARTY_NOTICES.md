# Third-party notices: in-process git (#587)

Camerata reads, clones and fetches git repositories in-process through **gitoxide**
(<https://github.com/GitoxideLabs/gitoxide>), copyright Sebastian Thiel and the gitoxide
contributors, used unmodified under the **MIT license or the Apache License 2.0**, at the user's
choice. The full texts are in each crate's published source (`LICENSE-MIT` and `LICENSE-APACHE`).
Camerata uses gitoxide so that the user's machine needs no git; see
[`TECHNICAL.md`](TECHNICAL.md#git-handling-without-a-system-git-587).

Every crate this change added to `Cargo.lock`, by licence. Each one passes the licence allow list in
`deny.toml` (an `OR` licence passes when one of its options is on the list).

| Licence | Crates |
|---|---|
| MIT OR Apache-2.0 | `gix` 0.91.0 and its 55 MIT OR Apache-2.0 `gix-*` crates (actor, attributes, bitmap, chunk, command, commitgraph, config, config-value, credentials, date, diff, dir, discover, encoding, error, filter, fs, glob, hash, hashtable, ignore, index, lock, macros, negotiate, note, object, odb, pack, packetline, parallel, path, pathspec, prompt, protocol, quote, ref, refspec, revision, revwalk, sec, shallow, status, submodule, tempfile, trace, transport, traverse, url, utils, validate, worktree, worktree-state, worktree-stream, zlib), `reqwest` 0.13.5, `rustls-platform-verifier` 0.7.1, `rustls-platform-verifier-android` 0.2.0, `sha1dc` 0.1.5, `arc-swap`, `crossbeam`, `defmt` (embedded targets only, never compiled here), `hashbrown` 0.14 and 0.16, `io-close`, `lock_api` 0.5, `parking_lot` 0.13, `parking_lot_core` 0.10, `syn` 3 (a proc macro of `gix-macros`), `system-configuration`, `windows-registry` |
| MIT | `clru`, `dashmap`, `dua-core`, `faster-hex`, `nonempty`, `prodash`, `redox_syscall` 0.9 |
| Apache-2.0 | `gix-imara-diff`, `unicode-bom` |
| Apache-2.0 OR MIT | `portable-atomic`, `portable-atomic-util` |
| Apache-2.0 OR ISC OR MIT | `rustls-native-certs` |
| Unlicense OR MIT | `jiff`, `jiff-core`, `jiff-static`, `jiff-tzdb`, `jiff-tzdb-platform` |
| Zlib | `foldhash` 0.2 |
| CDLA-Permissive-2.0 | `webpki-root-certs` |

Two crates already in the lock moved up to the minimum gitoxide requires: `libc` 0.2.186 to
0.2.191 and `memmap2` 0.9.10 to 0.9.11.
