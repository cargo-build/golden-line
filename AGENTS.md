# AGENTS.md — golden-line

<One paragraph: what this program is, what it is for, and what it is not.>

**Stack:** <languages, runtimes, key crates/libraries.>

**Read first:** [README](README.md) for build, configuration and run, and
the [documentation](doc/README.md).

## Boundaries

- This tree stands alone and can be published as it is. It carries no
  coordination records, private journals, operator identifiers, workstation
  paths, credentials, runtime databases or file links into another
  repository. Issues, task records, declarations, maps and evidence belong to
  the wrapper that holds this repository under its `repos/`; write work
  records there, not here.
- Test fixtures are fictional, and no test reaches a production service.

## Version control

`jj` only: never `git add`, `commit`, `checkout`, `push`, `pull` (a read-only
`git rev-parse` is fine). Use `jj st`, `jj log`, `jj describe`, `jj new`,
`jj bookmark set`. After `jj describe` immediately `jj new`. Read diffs with
`git diff`, never `jj diff`. Task bookmarks use `feat/` or `fix/`, never
`feature/`. `main` is the integration line; work is complete when it reaches
`main`.

## Verification

`just gate` is the minimum before landing: formatting, clippy with
`-D warnings`, tests. Reproduce a failure before fixing it, and run
`cargo build`, not `cargo check`, before launching a binary: a stale
`target/` runs old code.

## Heavy jobs

A command above roughly 1–2 GiB, or expected to run longer than about three
minutes — cold builds, the full test suite — runs in a task-owned transient
systemd user unit; the machine schedules the load itself. Never limit Cargo's
jobs (`-j`, `jobs =`): a debug build of the workspace's own crates carries no
optimization and no debug info, the dependencies are optimized.

## Workspaces

Task working copies live in the wrapper's sandbox,
`repos/jj-workspaces/<repository>_<task>/` beside this repository, created
from the wrapper with `just workspace-new <task> golden-line`. Never a sibling, a
`/tmp` copy or a directory inside this tree.

## Written artifacts

English only. Keep relative links valid.
