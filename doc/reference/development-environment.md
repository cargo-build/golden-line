# Development environment

- **Environment:** this repository carries no flake and no `.envrc`; the
  wrapper's `flake.nix` is the one devShell. It does not install
  `cargo`/`rustc`: a rustup toolchain stays authoritative, so `clippy` and
  `rustc` are always the same build.
- **Missing dependency:** the wrapper's `flake.nix` carries the usual ones;
  a build that lacks something gets it added there — never a `shell.nix`.
- **Builds:** no `jobs =` and no `-j`: Cargo takes every thread. A debug build
  of the workspace's own crates carries no optimization and no debug info
  (`[profile.dev]`), the dependencies are optimized (`[profile.dev.package."*"]`).
- **direnv:** the wrapper writes an ignored `.envrc` that loads its flake —
  `just source-env <repository>` for this primary copy, `just workspace-new`
  for a task copy, which also selects this repository's `target/` through
  `CARGO_TARGET_DIR` there.
- **Gates:** `just fmt-check`, `just clippy`, `just test`; `just gate` runs
  all three.
- **Heavy jobs:** what exceeds ~1–2 GiB or three minutes runs in a task-owned
  `systemd-run --user` unit with `nice`/`ionice`; the machine schedules the load
  itself.
- **Version control:** `jj`; read diffs with `git diff`. `main` is the
  integration line.
