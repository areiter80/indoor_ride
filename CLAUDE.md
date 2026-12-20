# CLAUDE.md

Personal indoor-trainer app, a fork of RustRide: a native Rust desktop app (egui,
btleplug) for the user's Windows PC and Mac. Read `PROJECT_BRIEF.md` for scope,
the state of the code and the build order; `HANDOFF.md` has the planning history. Work
one phase at a time; don't start the next phase until the current one is tested and the
user has ridden it.

## State of the code (until Phase 0 is done)
- Upstream HEAD does not compile, and most of its ~225k lines are features we're
  removing. Don't repair code in modules the brief marks for deletion; delete them, along
  with their tests, fixtures, docs and unused Cargo dependencies.
- Much of RustRide looks finished but isn't wired into `src/app.rs` (unused
  `_workout_engine` and `_ride_recorder` fields, "coming soon" screens). Before relying
  on code or calling it working, check that something actually calls it.
- Ignore `specs/`, `docs/specs/`, `.specify/`, `.auto-claude/` and the `speckit.*`
  commands: they're upstream's plans, not this project's.

## Hardware
- Wahoo KICKR 2018 (v4) over Bluetooth FTMS only. No ANT+. No other trainers.
- Zwift Cog: one physical gear. Virtual shifting is done in this app, not the trainer.
- Only one app may control the trainer. Remind the user to disconnect the Wahoo app,
  Zwift, or BikeControl's own trainer connection before riding.
- Rides happen on macOS. Windows is deferred: don't ask the user to test on it, but keep
  it building (CI runs on Windows). Linux is for CI only.

## Formats
- Master saved format: workout shorthand `.txt` (grammar in the brief). The builder, the
  AI and `tools/garmin_pull.py` all produce it.
- Import `.mrc`, `.erg` (convert watts to % FTP using the file's FTP; ask if it has
  none), `.fit` workouts and shorthand. Export `.mrc`.
- Ride history: `.fit`.
- The rider's fueling app reads rides from intervals.icu. Follow
  `docs/fuelplan-requirements.md`: each ride reaches intervals.icu directly (never through
  Strava), exactly once, with power every second and pauses as timer stops.
- Never add `.zwo` support.
- Import never guesses silently: a line it can't read is an error with a line number.

## Architecture rules
- Logic modules (`src/workouts/`, `src/metrics/`, `src/recording/`, the ride
  controller) don't touch egui, btleplug, the file system or the wall clock. Time comes
  in as an argument.
- Trainer control goes through the `Trainer` trait. btleplug is used only inside
  `src/sensors/` and, from Phase 1, `crates/ftms/` (copied from Fiets). Every FTMS Control Point write passes through the one command filter
  (allowed opcodes, power limits and trainer ranges, rate limit, one write in flight).
- Data-folder reads and writes go through `src/storage/`. Plain files in the data folder
  are the source of truth; there is no library database. Write to a temporary file in
  the same folder, then rename it over the target. SQLite holds only the crash-recovery
  autosave of the ride in progress, in the OS app-data folder, never in the data folder.
- New format codecs go in `src/workouts/` beside `parser_mrc.rs`, converting to and from
  the `Workout` model.
- UI lives in `src/ui/`: screens render state and return actions. Keep logic out of
  screens and `src/app.rs`.
- Config-driven: tunable values (FTP, zones, power limits, spiral threshold, gear table,
  HR-mode limits, key map) live in `settings.toml`, with defaults defined in one place,
  not as constants scattered through the code.
- AI code lives in one module (`src/ai/`) behind the AI on/off setting. With AI off, no
  AI UI renders and the module isn't created, so no network call to Anthropic is
  possible.
- The AI returns workout shorthand text only; it is always parsed and previewed by the
  normal builder before saving.
- For the Claude, intervals.icu and Strava APIs, read the current official docs before
  writing endpoint code rather than relying on memory. There is no official Anthropic
  SDK for Rust; use `reqwest`.

## Secrets and data
- **This GitHub repo is public.** Never commit TrainerRoad files, FasCat or Garmin
  workout data, ride files, `garmin_workouts/`, or anything from the user's data folder.
  Personal test fixtures go in `tests/fixtures/private/` (gitignored); tests that need
  them skip when it's missing. Check `git status` before every commit.
- API keys and tokens (Claude, intervals.icu, Strava) live in the OS keychain through
  `src/secrets.rs` (the keyring project's `keyring-core` with its native macOS and Windows
  stores; there is no in-memory fallback that would forget keys). Never commit, log or
  print them, or write them to the data folder, `settings.toml` or environment
  variables. Don't derive `Debug` on a struct holding a key without redacting it.
- Code from AGPL projects (Auuki) may be read for ideas, never copied. MIT code (Fiets,
  OsmolControl) may be copied: keep its license file and copyright line with it and note
  the source commit.
- Keep RustRide's MIT attribution (Cargo.toml, README).

## Testing
- Code that controls the trainer, reads files or writes data needs unit tests that run
  without hardware: `FakeTrainer`, time passed in by hand, and `tempfile` directories
  for data-folder code. Screen layout doesn't need tests.
- Before calling a phase done, run these and make sure they pass (`cargo deny` and
  `cargo machete` from Phase 0 on):
  ```
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --all-features -- -D warnings
  cargo test --workspace --all-features
  cargo deny check licenses
  cargo machete
  ```
- For anything that changes trainer control (ERG, spiral protection, shifting,
  resistance or simulation mode, HR mode, reconnects), give the user a short checklist to
  verify on the real KICKR.

## Safety on the bike
- Power limits (details in the brief): every target is clamped to the absolute watt
  ceiling in settings. Targets the app makes up (intensity offsets, HR mode, the
  reconnect ramp) are also capped at the steady max (default 150% FTP). Workout steps
  above the steady max are flagged in the preview; long ones are import errors.
- Any trainer-control change must fail safe, never high:
  - pause: send a low target;
  - end, app exit or an error: a low target, then Reset to release control;
  - lost connection: nothing can be sent, so stop the workout clock and tell the rider;
  - reconnect: indications, Request Control, Start, a low target, then ramp up.
- A failed control write is an error the rider sees on screen, not just a log line.
