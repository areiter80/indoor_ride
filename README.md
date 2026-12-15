# Indoor Ride

A personal indoor-trainer app for one rider and one setup: a Wahoo KICKR (2018, v4) over
Bluetooth FTMS, a Zwift Cog, and a Bluetooth heart-rate strap. It runs on Windows and
macOS. It is a native Rust desktop app (egui, btleplug), forked from
[RustRide](https://github.com/ProvidenceIT/rust-ride) and cut down to what this setup
needs.

`PROJECT_BRIEF.md` has the scope and the build order. `CLAUDE.md` has the rules for
working on the code.

## Status

Phase 1, built and waiting for its first ride on the KICKR: the app controls the trainer
in ERG, rides a fixed power or a `.mrc` workout, and saves each ride as a `.fit` file.
Virtual shifting, the workout builder and sync come in later phases. Rides are tested on
macOS; Windows builds but is deferred.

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
2. **Start a ride:** pick a fixed power in ERG, a workout, or a free ride (no ERG).
3. Space pauses and resumes. **End ride** ends it and saves it to `rides/`.

Pausing sends a low target. Ending the ride or quitting the app sends a low target and
then releases the trainer, so another app can take it. A failed control write is shown on
the ride screen. If the Bluetooth link
drops, the workout clock stops until the app reconnects, then ramps back up.

`examples/workouts/ERG check.mrc` is a 15-minute workout to try: copy it into
`workouts/`.

## Data

On first start the app asks for a data folder (suggested: `Documents/Indoor Ride`). It
holds plain files, so it can live in a synced folder:

- `settings.toml`: FTP, heart rate, weight, power limits, theme. The Settings screen edits
  the rider part; edit the rest by hand. Every key has a comment.
- `workouts/`: `.mrc` workouts (whole-number percentages for now; Phase 2 reads the
  rest). A file that can't be read is listed with the reason.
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
