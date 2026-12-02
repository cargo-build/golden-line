# golden-line

A native Rust/Bevy rewrite of the [Golden Line][upstream] endless steam-train
ride: a deterministic procedural railway through wheat fields, villages, a
viaduct and a tunnel, seen through five cinematic cameras.

The upstream Three.js original is MIT-licensed. This port generates the whole
world in code — there are no runtime image, model or audio files. Terrain,
track, towns, vegetation, sky, steam and the ambient loop are built from
primitives and synthesised at startup from the same seed.

[upstream]: https://github.com/starknightt/golden-line

## Controls

| Input | Action |
|---|---|
| `W` / `S` | speed up / slow down |
| `1`–`5` | drone, trackside, bridge, interior, tunnel camera |
| `C` | toggle the driver's cab |
| `D` | director: cut between cameras every 7–10 seconds |
| `H` | photo mode: hides the HUD and holds the camera still |
| drag with the left mouse button | look around (outside director and photo mode) |
| `Esc` | leave photo mode |
| `M` | mute or resume sound; the first input also starts audio |

## Build and run

```sh
just build       # cargo comes from rustup
just test
just gate        # cargo fmt --check, clippy -D warnings, tests
just run
```

This repository carries no flake: the devShell is the wrapper's, reached
through the ignored `.envrc` the wrapper writes.

### Debug capture

```sh
GOLDEN_LINE_SHOT=/absolute/frame.png GOLDEN_LINE_MODE=drone just run
```

The application saves one frame after the opening seconds, then exits.
`GOLDEN_LINE_MODE` accepts `drone`, `trackside`, `bridge`, `interior`, `tunnel`
and `cab`.

## Tests

`just test` includes parity checks against values produced by the upstream
JavaScript world: the RNG, the layout opening, track frames at a reference
point, and terrain heights and field colours around the lake.

## Scope

This is a structural port, not a pixel-identical one. Known gaps: no GPU grass
or impostor vegetation, no planar water reflection, no volumetric clouds and no
cast shadows; the steam plume and audio are simplified. The world model,
motion, cameras, time of day and HUD follow upstream.

## Documentation

- [Agent router](AGENTS.md) — boundaries, version control, verification.
- [Documentation](doc/README.md) — the development environment.

Work records — issues, task records, decisions, evidence — are kept in the
wrapper that holds this repository under its `repos/`. This tree is published
alone: it links to nothing outside itself.
