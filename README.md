# Indoor Ride

A personal indoor-trainer app for one rider and one setup: a Wahoo KICKR (2018, v4) over
Bluetooth FTMS, a Zwift Cog, and a Bluetooth heart-rate strap. It runs on Windows and
macOS. It is a native Rust desktop app (egui, btleplug), forked from
[RustRide](https://github.com/ProvidenceIT/rust-ride) and cut down to what this setup
needs.

`PROJECT_BRIEF.md` has the scope and the build order. `CLAUDE.md` has the rules for
working on the code.

## Status

Phase 3 (library search: TSS, IF, NP, time in zones and tags, with filters and sorting)
is built and waiting for its check on the Mac (`docs/phase3-search.md`). Done: Phase 1
(ERG control, fixed power and structured workouts, `.fit` ride files, ridden on the
KICKR) and Phase 2 (a workout library of shorthand `.txt` files, with import from
`.mrc`, `.erg` and `.fit`, checked on the Mac). Virtual shifting, the workout builder and sync come in later phases. Rides
are tested on macOS; Windows builds but is deferred.

## Before you ride

Only one app can control the trainer. Close the Wahoo app and Zwift, and turn off
BikeControl's own trainer connection, before connecting from this app.

## Build and run

1. Install Rust with [rustup](https://rustup.rs) (stable toolchain).
2. Install the platform build tools:
   - **Windows:** Visual Studio Build Tools with the "Desktop development with C++"
     workload.
   - **macOS:** the Xcode Command Line Tools: `xcode-select --install`.
3. Build and run:

   ```bash
   cargo run --release
   ```

On macOS, the first scan asks for Bluetooth permission for the app you launched it from
(Terminal, iTerm or your editor). If you said no, turn it on in System Settings → Privacy
& Security → Bluetooth.

Linux is used only for CI. It needs `libdbus-1-dev` and `pkg-config` to build.

## Riding

1. **Sensors:** scan, connect the KICKR (and a heart-rate strap if you use one).
2. **Start a ride:** pick a fixed power in ERG or a free ride (no ERG), or **Workouts**
   to choose a workout, see its steps and ride it in ERG.
3. Space pauses and resumes. **End ride** ends it and saves it to `rides/`.

Pausing sends a low target. Ending the ride or quitting the app sends a low target and
then releases the trainer, so another app can take it. A failed control write is shown on
the ride screen. If the Bluetooth link
drops, the workout clock stops until the app reconnects, then ramps back up.

`examples/workouts/` has two short workouts to try: `ERG check.mrc` (15 minutes) and
`Library check.txt` (13 minutes plus an open-ended step).

## Workouts

The library is the shorthand `.txt` files in the data folder's `workouts/` (subfolders
allowed). The grammar is in `PROJECT_BRIEF.md` under "Workout shorthand"; for example:

```
# Over-unders, for the description
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated
- 4m 88-93% 90rpm
- 2m 55%

- lap 60%
```

On the Workouts screen, **Import files…**, **Import folder…** or dropping files on the
window imports `.mrc`, `.erg`, `.fit` and `.txt` files: each workout is written as
shorthand into `workouts/` and the file itself is kept in `workouts/originals/`. Files
put straight into `workouts/` in Finder or Explorer are listed as not imported yet, with
a button to import them. The import report lists every file that couldn't be imported
and why. `.erg` files in watts without an FTP ask which FTP they were written for.
Steps above the steady max (150% FTP by default) are flagged; one that stays above it
for longer than `power_limits.long_step_seconds` can't be imported or ridden.
**Export .mrc…** saves a workout for other apps and says what `.mrc` can't hold
(cadence, cues and repeat structure; bands become their midpoint). Workouts with an
open-ended or free-ride step can't be exported.

The list is a table of each workout's time, TSS, IF, NP and tag at your FTP. Click a
header to sort by it (again to reverse). Filter by name, by a range of minutes, TSS or
IF (leave a box empty for no limit), or by tag. The preview adds the time in each zone.
The numbers come from the targets (a band counts at its midpoint); free-ride time and
open-ended steps aren't in TSS, IF, NP or zones, and a time with `+` has an open-ended
step. Tags go by where the stress is: Endurance or Recovery unless at least a quarter of
it is tempo or harder, otherwise the hardest-working band (Tempo, Sweet Spot, Threshold,
VO2 or Anaerobic). The zones and the sweet spot are in `settings.toml` under `[zones]`.

## Data

On first start the app asks for a data folder (suggested: `Documents/Indoor Ride`). It
holds plain files, so it can live in a synced folder:

- `settings.toml`: FTP, heart rate, weight, power limits, power zones, theme. The
  Settings screen edits the rider part; edit the rest by hand. Every key has a comment.
- `workouts/`: the workout library, as shorthand `.txt` files (see "Workouts"). A file
  that can't be read is listed with the reason. `workouts/originals/` keeps imported
  files as received.
- `rides/`: one `.fit` file per ride, named by start time and workout.

The app remembers where the data folder is in `local.toml` in the app-data folder:

- macOS: `~/Library/Application Support/com.rustride.RustRide/`
- Windows: `%APPDATA%\rustride\RustRide\data\`

Delete `local.toml` to be asked again. The first `settings.toml` takes the FTP from the
old `rustride.db` in the same folder, if there is one.

The same folder holds the log: `last-run.log` for the run now (or the last one), and
`previous-run.log` for the one before, so a restart after a problem doesn't lose it.

## Checks

CI runs these on Linux, Windows and macOS for every push and pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check licenses
cargo machete
```

## Credits and license

Based on [RustRide](https://github.com/ProvidenceIT/rust-ride) by Providence IT, released
under the MIT license. This fork keeps the MIT license.
