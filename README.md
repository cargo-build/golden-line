# golden-line

A native Rust/Bevy rewrite of the [Golden Line][upstream] endless steam-train
ride: a deterministic procedural railway through wheat fields, villages, a
viaduct and a tunnel, seen through five cinematic cameras.

The upstream Three.js original is MIT-licensed. This port generates the
deterministic world — terrain, track, towns, vegetation, sky and steam — in
code from the same seed. The exact upstream textures, audio and train models
are kept under `assets/` and loaded relative to the executable: `../../assets`
from `target/<profile>/`, or `assets/` beside an installed binary.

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
| `M` | start, mute or resume sound; the sound is off until `M` presses |

## Build and run

```sh
just build       # cargo comes from rustup
just test
just gate        # cargo fmt --check, clippy -D warnings, tests
just run
```

Use `just gate` for routine preparation. To refresh dependencies explicitly,
install `cargo-upgrade` from cargo-edit and run `just deps-update`. It can
change major versions, updates the lockfile and runs the gate. Review the
toolchain and release notes, migrate affected APIs and check the resulting
diff even when the gate passes.

This repository carries no flake: the devShell is the wrapper's, reached
through the ignored `.envrc` the wrapper writes.

### Debug capture

```sh
GOLDEN_LINE_SHOT=/absolute/frame.png GOLDEN_LINE_MODE=drone just run
```

The application saves one frame after the opening seconds, then exits.
`GOLDEN_LINE_MODE` accepts `drone`, `trackside`, `bridge`, `interior`, `tunnel`
and `cab`. `GOLDEN_LINE_PHOTO=1` hides the HUD, `GOLDEN_LINE_TOD=<0..1>` picks
the time of day, `GOLDEN_LINE_CAPTURE_AFTER=<seconds>` changes the delay, and
`GOLDEN_LINE_BRIDGE_CLOSE=1` places the bridge camera nearer the masonry.
`GOLDEN_LINE_PRESET=sunset` composes the opening again at sunset,
`GOLDEN_LINE_FREEZE=<seconds>` holds the ride and crop wind at that moment.
`GOLDEN_LINE_START_Z=<metres>` opens the ride at another world depth, for
captures elsewhere on the line; `GOLDEN_LINE_FREEZE=0` holds the train
there.
Capture waits for both the delay and the requested simulation time, then
checks the terrain 600 m behind and 1,500 m ahead. The steam replays at
60 Hz for a held take. For the
sunset reference use `GOLDEN_LINE_FREEZE=3.0` and leave `GOLDEN_LINE_TOD` unset.

For the two central-bay references use `GOLDEN_LINE_MODE=interior` and
`GOLDEN_LINE_FREEZE=2.5`. The window seat uses `GOLDEN_LINE_TOD=0.135106383`
to reach 0.14. For the view across the aisle, set
`GOLDEN_LINE_PRESET=dusk-interior` and `GOLDEN_LINE_TOD=0.735151515` to reach 0.74.

`GOLDEN_LINE_DEBUG_CAM=d,up,back,fov,td,tup,tback` puts the lens at metres
behind the front buffer, sideways and up, looking at a point given the same
way. Runs use the Intel Vulkan device headless when the NVIDIA driver is held
by another job.

## Tests

`just test` includes parity checks against values produced by the upstream
JavaScript world: the RNG, the layout opening, track frames at a reference
point, and terrain heights and field colours around the lake. The steam
fixtures under `crates/golden-line/tests/fixtures/` come from the upstream
build. The opening and crawl replay checks the emitter streams and two
views. The tunnel replay checks all nine counts at five times across
228 steps, including light and draw indices for 33 sampled puffs. The
portal tests check both facades against the train clearance, the floor
under the ballast, the cut on a chunk boundary and the wing walls.

## Scope

The world model, motion, cameras, time of day and HUD follow upstream.
The track has a textured ballast shoulder, timber sleepers, profiled rails
and bolted fishplates. A contact shadow follows the bodies and 28 axles.
The train reads paint, lining, baked occlusion, lettering and window data
from the exported models. Wheels and rods follow distance along the rail,
and each coach bogie follows the track independently of the body.
The camera coach switches between clear windows and a shaded view into a
distant saloon. The furnished coach combines baked light channels, window
sun, lamplight, wood, velvet and inlay. Reflections use a mapped room.
The cab and saloon lamps are visible to their respective cameras.
The track and nearby crops receive cascaded sun shadows.
Wheat, grass and wildflowers stand as instanced clumps in three rings around the lens, with atlas cards
beyond 150 m; trees mix layered near crowns with distant cards. Water mirrors
the sky gradient. Ambient audio is simplified. Steam rises from the chimney,
the drain cocks and the safety valves. A tunnel retains a rolling cloud after
the locomotive leaves. The renderer combines the upstream puff atlases with
a 64³ noise volume, a camera-space density field and opacity maps facing the
sun and sky. The sun map also casts the trail's shadow.

The tunnel follows the curve of the track. Both mouths have stone arches,
wing walls, ivy and planted cuttings. Light from the mouths, the engine and
oil lamps reaches the brick lining. Camera cuts clear the telegraph line
for the exit shot. The viaduct has
arches, corbels, buttress refuges and cutwaters, but not every upstream
masonry course.

## Assets and license

The upstream Three.js original and its generated assets are MIT-licensed,
Copyright (c) 2026 Prasenjit (StarKnightt). The Rust/Bevy port is MIT-licensed
as well. See [LICENSE](LICENSE). The models under `assets/models/` include
the upstream coach bogie and wheelset exported together as
`train-coach-gear.glb`. The tender stores its three wheel transforms as
ordinary nodes because the loader does not support `EXT_mesh_gpu_instancing`.

## Documentation

- [Agent router](AGENTS.md) — boundaries, version control, verification.
- [Documentation](doc/README.md) — the development environment.

Work records — issues, task records, decisions, evidence — are kept in the
wrapper that holds this repository under its `repos/`. This tree is published
alone: it links to nothing outside itself.
