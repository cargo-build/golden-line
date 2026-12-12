default: help

# List the available recipes.
help:
    @just --list

# Build the workspace.
build:
    cargo build

# Type-check the workspace.
check:
    cargo check --workspace

# Run the test suite.
test:
    cargo test

# Run the application.
run *args:
    cargo run -p golden-line -- {{args}}

# Format the tree.
fmt:
    cargo fmt --all

# Verify formatting (gate).
fmt-check:
    cargo fmt --all --check

# Lint with warnings as errors (gate).
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Everything a change must pass before landing.
gate: fmt-check clippy test
    @echo "gate green"

# Explicit dependency refresh. Requires cargo-edit's cargo-upgrade.
deps-update:
    cargo upgrade --incompatible allow --pinned allow --recursive false
    cargo update
    just gate
