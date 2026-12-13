# Indoor Ride

A personal indoor-trainer app for one rider and one setup: a Wahoo KICKR (2018, v4) over
Bluetooth FTMS, a Zwift Cog, and a Bluetooth heart-rate strap. It runs on Windows and
macOS. It is a native Rust desktop app (egui, btleplug), forked from
[RustRide](https://github.com/ProvidenceIT/rust-ride) and cut down to what this setup
needs.

`PROJECT_BRIEF.md` has the scope and the build order. `CLAUDE.md` has the rules for
working on the code.

## Status

Phase 0: a clean fork with a green build. The app finds and connects to the KICKR and a
heart-rate strap and shows live power, cadence and heart rate. It does not control the
trainer yet: ERG mode, workouts and virtual shifting come in later phases. Tested on
macOS; it builds on Windows but hasn't been tested there with the trainer.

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

## Data

For now the rider profile (FTP, heart rate, weight) is stored in `rustride.db` in the
app-data folder:

- Windows: `%APPDATA%\rustride\RustRide\data\`
- macOS: `~/Library/Application Support/com.rustride.RustRide/`

Phase 1 moves settings to `settings.toml` in a data folder you choose.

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
