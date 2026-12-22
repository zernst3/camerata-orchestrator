# Lockfiles written by the package managers

The dependency scope reader (`crates/server/src/dep_scope`) reads only shapes seen in a lockfile the
tool wrote itself (#1346). These are those files. Never edit a lockfile here by hand: change the
manifest, run the command and commit what the tool writes.

Every command ran in the fixture's own folder, on Linux, against the public registry.

| Folder | Tool | Command | Lockfile |
|---|---|---|---|
| `pnpm` | pnpm 10.28.0 | `npx -y pnpm@10.28.0 install --lockfile-only` | version 9.0 |
| `pnpm_workspace` | pnpm 10.28.0 | `npx -y pnpm@10.28.0 install --lockfile-only` | version 9.0 |
| `bun` | Bun 1.4.5 | `bun install --lockfile-only` | version 2 |
| `bun_workspace` | Bun 1.4.5 | `bun install --lockfile-only` | version 2 |
| `bun_lockfile_v1` | Bun 1.2.23 | `npx -y bun@1.2.23 install --lockfile-only` | version 1 |
| `poetry` | Poetry 2.4.3 | `poetry lock` | lock version 2.1 |
| `pipenv` | Pipenv 2026.14.3 | `pipenv lock` | Pipfile specification 6 |

What each holds:

- `pnpm`, `bun`, `bun_lockfile_v1`: production `debug`, which brings in `ms`, and development
  `chalk`, which brings in `color-name` two levels down.
- `pnpm_workspace`, `bun_workspace`: a root and two projects, with `ms` at three versions, an alias
  (`strip` for `strip-ansi`), a peer (`react`), an optional package that runs an install script
  (`fsevents`) and one project that depends on the other.
- `poetry`, `pipenv`: production `jinja2` and development `beautifulsoup4` and `mako`. `toml` is in
  a group (a category for Pipenv) named `docs`. `markupsafe` is needed by `jinja2` and by `mako`.
