# AGENTS.md — golden-line

A native Rust/Bevy rewrite of the upstream Three.js ride `starknightt/golden-line`:
an endless procedural steam-train journey with five cinematic cameras, a
director mode, time of day, HUD and synthesised ambient sound. It is a
structural port with simplified vegetation, water and audio; it is not a
pixel-identical reproduction.

**Stack:** Rust 2024, Bevy 0.20 (`wav` feature only), a single binary crate and
an `assets/` tree of the exact upstream textures, audio and train models.

**Read first:** [README](README.md) for build, configuration and run, and
the [documentation](doc/README.md).

## Boundaries

- This tree stands alone and can be published as it is. It carries no
  coordination records, private journals, operator identifiers, workstation
  paths, credentials, runtime databases or file links into another
  repository. Issues, task records, declarations, maps and evidence belong to
  the wrapper that holds this repository under its `repos/`; write work
  records there, not here.
- Test fixtures are fictional or borrowed from the upstream build, and no test
  reaches a production service.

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

Use `just gate` for preparation. Only an explicit dependency refresh runs
`just deps-update`. Review the selected toolchain, releases, compatibility
and migrations before accepting the manifest and lockfile changes.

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
