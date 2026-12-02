# golden-line

<One sentence about the program.>

## Build and test

```sh
just build       # cargo comes from rustup
just test
just gate        # cargo fmt --check, clippy -D warnings, tests
just run <args>
```

This repository carries no flake: the devShell is the wrapper's, reached
through the ignored `.envrc` the wrapper writes.

## Documentation

- [Agent router](AGENTS.md) — boundaries, version control, verification.
- [Documentation](doc/README.md) — the development environment.

Work records — issues, task records, decisions, evidence — are kept in the
wrapper that holds this repository under its `repos/`. This tree is published
alone: it links to nothing outside itself.
