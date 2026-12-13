# Project Brief — Personal Indoor Trainer App

A personal replacement for PerfPRO Studio, built on a fork of RustRide
(https://github.com/ProvidenceIT/rust-ride, MIT), a native Rust desktop app (egui UI,
btleplug Bluetooth, SQLite). Single user, single trainer, not for distribution.
Upstream has been quiet since early 2026, so we treat the fork as ours and don't plan
to merge from it.

## Hardware and environment

| Item | Detail | Implication |
|---|---|---|
| Trainer | Wahoo KICKR 2018 (v4) | Bluetooth FTMS on firmware v3.5.1+. Update firmware in the Wahoo app before Phase 1. |
| Drivetrain | Zwift Cog (single cog), old bike that stays on the trainer | ERG is unaffected. Outside ERG the rider is in one fixed gear, so **the app provides virtual shifting itself** (the KICKR v4 can't do Zwift virtual shifting). |
| Computers | Windows PC and Mac | Native app built from source with `cargo` on each. Linux is used only by CI. |
| Video | Watched on a separate TV | Ride screen shows numbers only, readable from across the room. No video, no overlay. |
| Controller | BikeControl on iPhone (paid, v7.4.0) acting as a Bluetooth keyboard. No Zwift Click/Play yet. | Everything mid-ride works from keyboard shortcuts. A future Click/Play plugs into BikeControl with no app changes. |
| Fan | Wahoo KICKR Headwind | Runs on its own (heart-rate or speed mode); the app doesn't control it. If it's paired to the HR strap or the KICKR it may use one of that device's Bluetooth connections, so check this first if the app can't find a sensor. |
| Training log | intervals.icu | Push rides there; pull planned workouts from there. No deep analytics in the app. |
| Workout sources | TrainerRoad library (.mrc); FasCat plans via Garmin Connect; intervals.icu calendar | See "Workout sources" below. |

## Starting point: what RustRide gives us

Audited 2026-12-13 at upstream commit `dd6240a`. RustRide's README (and our handoff)
describe more than works: many modules look finished, but the app wires up few of them,
and the code at HEAD does not compile.

| Area | State in RustRide | Plan |
|---|---|---|
| Build | **Does not compile.** On rustc 1.97 (Linux) the library has 83 errors and its unit tests 434. Causes date from the January 2026 bulk merges: a raw-string syntax error in `src/social/export.rs`, calls to newer `keyring`/`rumqttc` APIs than `Cargo.toml` pins, non-`Send` audio futures, and duplicate struct fields in the settings UI. `Cargo.lock` is stale (a build re-resolves it). | Phase 0. Most errors are in modules we delete. |
| Size | About 225,000 lines of Rust in about 30 modules. Most of it is out of scope: 3D worlds, racing, social/LAN multiplayer, career and achievements, ML coaching, a React Native companion app, video, voice control, Stream Deck, a headless daemon, i18n, ANT+. | Delete in Phase 0. |
| Sensors | FTMS Indoor Bike Data, Cycling Power and Heart Rate parsing; discovery, reconnection and a sensor cache. | Keep. |
| ERG control | Building blocks only. `SensorManager::set_target_power` and `set_simulation_grade` exist but nothing calls them. No FTMS Request Control is sent, the Control Point isn't subscribed for indications (the trainer refuses control writes without both), responses aren't checked, and the FTMS Feature characteristic is never read. | Phase 1. |
| Workout engine | `WorkoutEngine` is a tick-driven state machine (start, pause, skip, extend, power offset, pause on trainer disconnect) with unit tests. `src/app.rs` keeps it in an unused `_workout_engine` field. | Wire it in Phase 1. |
| Workout files | `parser_mrc.rs` exists but nothing calls it; the import dialog says "File picker not yet implemented". It stores % FTP as a whole number, so a line like `5.00 62.5` fails to parse and is silently dropped; `.erg` watts are read as percentages; cue text is kept only if it lands exactly on a segment start; times are truncated rather than rounded. | Rewrite in Phase 2. |
| Workout model | A flat list of segments with whole-number % FTP and one optional cadence range and text per segment. No repeats, no open-ended steps, no multiple cues. | Extend in Phase 2. |
| Recording and FIT | `RideRecorder` (1 s samples, crash recovery) and a hand-written FIT activity exporter with tests. The app keeps the recorder in an unused `_ride_recorder` field, so nothing is recorded. | Wire in Phase 1. |
| Screens | Workout Library, Ride Summary, Ride History and Ride Detail exist in `src/ui/screens/`, but `src/app.rs` shows "coming soon" for them (and about 15 others). The ride screen (big metrics, full-screen/TV mode, zone colours) and Sensor Setup are live. | Wire the ones we need. |
| Storage | SQLite with about 80 tables, plus `config.toml`, both in the OS app-data folder. | See "Data and settings". |
| Secrets | The `keyring` crate (OS keychain) is already used for MQTT and weather keys. | Use it for the Claude, intervals.icu and Strava secrets. |
| Keyboard | A few hard-coded keys on the ride screen (Space, F, +/−, G, V) and an unused shortcut table in `src/input/keyboard.rs`. | Phase 4. |
| Integrations | Strava, TrainingPeaks and Garmin Connect upload clients (the Garmin one uses Connect's private web endpoints; untested by us), MQTT smart-fan control, weather. No intervals.icu. The Strava client keeps its tokens in the OS keychain but reads its app secret from environment variables, and no screen uses it yet. | Keep the Strava client (Phase 7). Drop TrainingPeaks, Garmin upload, MQTT fan control and weather. |
| Tests | About 5,300 test functions, none of which build today. No trainer abstraction: `SensorManager` calls btleplug directly, and `tests/integration/sensor_mock.rs` only builds byte packets. No fake trainer, no test clock. | Phase 0 adds the test seams. |
| CI | The Windows and macOS jobs wait for self-hosted runners this fork doesn't have, and workflows run only on `main`/`master`/`develop`. The fork has no Actions runs yet. | Phase 0. |
| License | `Cargo.toml` and README say MIT, author "Providence IT"; there is no LICENSE file. Fine for personal use. | Keep the attribution. |
| Repo | `areiter80/indoor_ride` is **public** (a GitHub fork of a public repo can't be made private). | No personal files in git; see "Data and settings". |

## Formats

- **Master saved format:** workout shorthand text (`.txt`, grammar below). The builder,
  the AI and `tools/garmin_pull.py` all produce it. It holds what `.mrc` can't: cadence
  targets, coaching cues and repeat structure.
- **Import:** `.mrc` (TrainerRoad), `.erg`, `.fit` workout files, shorthand `.txt`.
  `.erg` stores absolute watts: convert to % FTP using the FTP in the file header; if
  the header has none, ask which FTP to use.
- **Export:** `.mrc`, for use in other apps. It drops cadence targets and flattens
  repeats; say so when exporting.
- **Ride history:** `.fit` activity files.
- **Remove:** `.zwo` import and export (`parser_zwo.rs`, `exporter_zwo.rs`, their tests
  and fixtures) and RustRide's built-in seeded workout library.
- Import never guesses silently: a line it can't read is an error with a line number.

### Workout shorthand (v1)

Modeled on intervals.icu's workout text and matching what `tools/garmin_pull.py` writes:

```
# SST 3x15
# From Garmin Connect, scheduled 2026-12-14.
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated, smooth pedaling
- 15m 88-93% 90rpm
- 5m 55%

Cooldown
- 8m ramp 65-45%
```

| Element | Syntax | Meaning |
|---|---|---|
| Comment | `# text` | Ignored. The file name is the workout name; leading comments are its description. |
| Cue | `# cue: text` | Shown (and later spoken or beeped) at the start of the next step. Cue text never goes on the step line. |
| Block | `Warmup`, `Main Set`, `Cooldown`, any header line | Starts a block; a blank line ends it. |
| Repeat | `Main Set 3x` | Repeats the block. One level only; nested repeats are expanded on import. |
| Step | `- <duration> <target> [cadence]` | One step. |
| Duration | `1h5m`, `12m`, `30s`, `lap` | `lap` is open-ended: the step lasts until the rider skips. |
| Target | `92%`, `62.5%` | Steady, % FTP; decimals allowed. |
| | `88-93%` | Range: ERG holds the midpoint, the screen shows the band. |
| | `ramp 50-75%` | Linear change across the step. |
| | `250w`, `240-260w` | Absolute watts; doesn't scale with FTP. |
| | `Z3` | Midpoint of power zone 3 from settings. |
| | `freeride` | No ERG target; resistance or simulation mode. |
| Cadence | `90rpm`, `85-95rpm` | Shown as a target, not enforced. |

Not in v1: heart-rate targets (`Z2 HR`, `130-140bpm HR`) and distance steps (`2.00km`).
`garmin_pull.py` still writes those today; until its review fixes land (see
`HANDOFF.md`), such lines fail to parse with a clear error.

## Data and settings

- **Data folder:** chosen by the user. It can live in a synced cloud folder (OneDrive,
  iCloud Drive or Dropbox) so the Windows PC and the Mac share it. Ride on one computer
  at a time.
  ```
  <data folder>/
    settings.toml          FTP, zones, max power, spiral threshold, gear table,
                           HR-mode limits, AI on/off, intervals.icu athlete ID, key map
    workouts/              shorthand .txt (the library); subfolders allowed
    workouts/originals/    imported .mrc/.erg/.fit files, kept as received
    workouts/garmin/       garmin_pull.py --out target (its raw/ folder is ignored)
    rides/                 .fit activity files
    ftp_history.toml       FTP changes with dates
  ```
- **Plain files are the source of truth.** SQLite stays only as a local cache (library
  metrics, ride list) in the OS app-data folder, rebuilt from the files when they change
  or the cache is missing. A SQLite file inside a synced folder can be corrupted when
  the sync client and the app write at the same time.
- **Local only** (OS app-data folder, never synced): the path to the data folder, the
  cache database, logs, window state, the upload queue for intervals.icu and Strava.
- **Secrets** (Claude and intervals.icu API keys, Strava app secret and tokens): the OS
  keychain (Windows Credential Manager, macOS Keychain) through `keyring`. Never in the
  data folder or environment variables.
- **Personal files never go into git.** The repo is public. TrainerRoad test fixtures go
  in `tests/fixtures/private/` (gitignored); tests that need them skip when it's
  missing. `garmin_workouts/` is gitignored too.

## Workout sources

- **TrainerRoad:** bulk-import the `.mrc` library once (Phase 2).
- **FasCat:** FasCat (CoachCat) sends workouts to Garmin Connect and has no file export
  or API. `tools/garmin_pull.py` (python-garminconnect, MIT, unofficial) pulls the
  scheduled ones and writes shorthand into `workouts/garmin/`. It hasn't run against a
  real account yet, and five review fixes are open (see `HANDOFF.md`). Fallbacks if
  Garmin breaks it: paste FasCat's text into the builder (AI, Phase 6), or paste it into
  intervals.icu and use the sync (Phase 7).
- **intervals.icu:** today's planned workout (Phase 7).

## Features (in build order)

### Phase 0 — Clean fork, green build
No rider-visible features. Goal: a small codebase that builds and passes its tests in CI
on Windows, macOS and Linux.
- Delete out-of-scope code together with its screens, tests, fixtures, docs, assets and
  Cargo dependencies: `world/`, `racing/`, `social/`, `networking/`, `leaderboards/`,
  `career/`, `achievements/`, `goals/`, `power_profile/`, `training_plans/`, `ml/`,
  `gradient/`, `video/`, `voice/`, `companion/` and `companion-app/`, `daemon/`, `cli/`,
  `ipc/` (with the `rustride-cli` binary and `assets/rustride.service`), `hid/`,
  `accessibility/`, `i18n/`, `onboarding/`, `integrations/weather` and `streaming`, the
  TrainingPeaks and Garmin sync clients, `metrics/analytics/` (keep only what
  NP/TSS/IF need), ANT+ (`sensors/ant/`, `dual_protocol`) and any other sensor code that
  serves only removed features, `.zwo` support, the seeded workouts, and `audio/`
  (including text-to-speech), and MQTT fan control (`integrations/mqtt/`). Keep the
  Strava client.
- Delete upstream's planning tooling: `specs/`, `docs/specs/`, `.specify/`,
  `.auto-claude/`, `.auto-claude-status`, `.claude/commands/speckit.*`,
  `.claude_settings.json`.
- Fix the remaining compile errors. Commit a fresh `Cargo.lock`; CI builds with
  `--locked`.
- CI on GitHub-hosted `ubuntu-latest`, `windows-latest` and `macos-latest`, on pushes to
  any branch and on pull requests: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, `cargo test`. Drop the ARM64 cross-compile, docs and release jobs.
- Add the test seams later phases need:
  - a `Trainer` trait, with the btleplug FTMS implementation and a `FakeTrainer` that
    records control writes, simulates power and cadence, and can fail or disconnect on
    cue (modeled on VeloDrive's fake FTMS trainer, written fresh);
  - time passed in as an argument or through a `Clock` trait, with a manual test clock;
  - data-folder tests run in `tempfile` directories.
- Add `tests/fixtures/private/` and `garmin_workouts/` to `.gitignore`.
- Rewrite the README for this fork: what it is, how to build on Windows and Mac, credit
  to RustRide.
- **Done when** fmt, clippy and tests pass locally and in CI on all three systems, and
  the app starts on the Windows PC and the Mac and shows live power, cadence and heart
  rate from the KICKR.

### Phase 1 — Core ride loop on the KICKR
- **Hardware check.** Update KICKR firmware. On connect, read and log the FTMS Feature
  (0x2ACC), Supported Power Range (0x2AD8) and Supported Resistance Level Range (0x2AD6)
  characteristics. Record which control operations the KICKR supports (target power,
  target resistance, simulation parameters, wheel circumference, spin-down) in
  `docs/kickr-ftms.md`. Later phases depend on this list.
- **FTMS control done properly.** Subscribe to Control Point indications, send Request
  Control and Start/Resume, check the result code of every response, and send
  Reset/Stop when releasing the trainer.
- **Ride controller** (not UI code): owns the `WorkoutEngine`, the `Trainer` and the
  `RideRecorder`. It ticks once a second, sends ERG targets when they change, records
  samples, and handles pause, resume, skip and end. Fully tested with `FakeTrainer` and
  the test clock.
- **Safety.** Clamp every target to the configured max (default 150% FTP for steady
  targets; steps explicitly written higher are allowed) and never above an absolute
  ceiling in settings, which catches typos like `1500%`. On pause, end, error, app exit
  or lost connection, drop to low resistance first. After a reconnect, resume from a low
  target and ramp up over a few seconds; the workout clock stops while disconnected.
- Load an `.mrc` with the existing parser (enough for this phase), ride it in ERG,
  record it, and save a `.fit` to `rides/`. Upload it to intervals.icu by hand and check
  that it looks right.
- **Ride:** 10 minutes of fixed-watt ERG on each computer, then one short structured
  workout.

### Phase 2 — Formats and library
- Extend the workout model: decimal % FTP, repeat blocks, open-ended (`lap`) steps,
  ranges as well as ramps, cues per step, cadence ranges.
- In `src/workouts/`, each converting to and from the model: shorthand reader and writer
  (round-trip tests), `.mrc` reader (rewritten) and writer, `.erg` reader, `.fit` workout
  reader (`fitparser`, already a dependency).
- The library is the data folder's `workouts/`. Import keeps the original in
  `workouts/originals/` and writes shorthand next to it.
- Unit tests against 10–20 real TrainerRoad `.mrc` files in `tests/fixtures/private/`
  (never committed), plus small synthetic fixtures that are committed.
- Bulk-import the full TrainerRoad library. Report any files that fail to parse.
- Wire the Workout Library screen: list, import, start a ride.

### Phase 3 — Library search
- For each workout, calculate at the current FTP: duration, TSS, IF, NP (from the target
  profile using a 30-second rolling average), and time in each zone.
- Auto-tag by zone mix (Recovery, Endurance, Tempo, Sweet Spot, Threshold, VO2,
  Anaerobic).
- Search and filter by duration range, TSS range, IF and tag. Sort by any column.
- Keep the results in the local cache; recalculate everything when FTP changes.

### Phase 4 — Ride screen and control
- Adapt RustRide's ride screen to a big-numbers layout: power, target, interval time
  remaining, heart rate, cadence, the current cue. Background colour follows the current
  target zone. Readable from across the room.
- **ERG spiral protection:** if cadence stays below a threshold (default 60 rpm for
  3 s), switch to resistance mode until cadence recovers, then return to ERG with a ramp.
- **Keyboard shortcuts** for everything a rider needs mid-ride: pause/resume, skip
  interval, intensity ±1%/±5%, shift up/down, mode switch. One key map in
  `settings.toml`; a printable key-map page to set up BikeControl.
- **Interval beeps:** a short countdown before each interval change, on/off in settings.
  Simple tones only; RustRide's audio engine was deleted in Phase 0.
- Wire Ride Summary and a simple Ride History list (from `rides/` via the cache).

### Phase 5 — Workout builder (no AI)
- Shorthand editor with a live chart preview, live TSS/IF/duration, and parse errors
  with line numbers. Saves shorthand; `.mrc` export on request.
- **Rescaling:** "fit to N minutes" (scale recoveries and endurance blocks first, keep
  key intervals) and "intensity ±N%". Pure math, no AI.

### Phase 6 — AI features (behind an on/off switch)
- Global setting **AI features: On/Off**. When Off, every AI control is hidden and the
  AI module isn't created, so no request to Anthropic can happen. Everything else works
  normally.
- The user's own Claude API key, in the OS keychain only; never committed or logged.
- **AI builder:** a plain-English request, or pasted FasCat workout text → Claude returns
  shorthand → the normal parser and preview → the user edits or saves. The AI never
  writes files directly.
- **Ride debrief summary:** two or three sentences on planned vs. actual.
- Model: start with `claude-haiku-5-5`; move to `claude-sonnet-5-5` only if quality is
  lacking. There is no official Anthropic SDK for Rust: call the Messages API over HTTPS
  with `reqwest`, following the current API docs. Check the stop reason before using the
  text.

### Phase 7 — intervals.icu and Strava sync
- intervals.icu: API key (OS keychain) and athlete ID (settings).
- Pull today's planned workout from intervals.icu into the ride screen, in a format we
  import (never `.zwo`).
- Upload each finished `.fit` automatically to **intervals.icu and Strava**, with a retry
  queue if offline and a separate status for each. RustRide's sync service
  (`src/integrations/sync/service.rs`) has a retry queue worth reusing.
- Strava: reuse RustRide's Strava client. The user creates their own Strava API
  application and connects once in the browser. Move the app secret from environment
  variables to the keychain, keep tokens only in the keychain (drop the token columns in
  the SQLite schema), and wire a settings screen to connect and disconnect.
- If intervals.icu also imports activities from Strava, check that a ride doesn't show up
  there twice; if it does, upload to only one of them and let the link carry it.
- Use the current API docs at intervals.icu and Strava rather than assuming endpoints.

### Phase 8 — Virtual shifting and other modes
- Virtual gear table (configurable number of gears and ratios, relative to the physical
  Zwift Cog). Shift up/down from the keyboard (and therefore BikeControl).
- Resistance mode and simulation (grade) mode use the virtual gear to scale what is sent
  to the KICKR. Use whichever FTMS operations Phase 1 confirmed.
- **Heart-rate-controlled rides:** hold a target HR by adjusting ERG watts slowly (small
  steps, at most one adjustment every 15–20 s, with a power ceiling).

### Phase 9 — Planning and fitness
- **Post-ride debrief (non-AI part):** compliance per interval, HR drift across repeated
  efforts, planned vs. actual chart.
- **FTP tracking:** suggest an FTP increase when ride data supports it; the user approves.
- **Weekly planner:** given a TSS target and available days and durations, propose a
  week from the library. The user approves before anything is scheduled.

### Phase 10 — Optional extras
- **OpenBikeControl** over Bluetooth instead of BikeControl's keyboard mode.
- **Packaged builds** (a macOS `.app` with the Bluetooth permission text, a Windows
  installer) if building from source gets tiresome.

The old Phase 9 (desktop shell) is gone: the app is native, so intervals.icu calls
aren't blocked the way they would be in a browser, and the Headwind replaces the
smart-plug fan idea.

## Reference projects (study, don't copy unless MIT)
- VeloDrive (https://github.com/babymastodon/velo-drive, MIT): its fake FTMS trainer,
  fake file system and virtual clock are the model for our test seams.
- Auuki (https://github.com/dvmarinoff/Auuki, AGPL-3.0): intervals.icu sync, and
  OpenBikeControl plus virtual shifting in `src/ble/obc/`. Read for ideas only; copying
  code would bring its license into the fork.
- python-garminconnect (https://github.com/cyberjunky/python-garminconnect, MIT).

## Out of scope
Multiple riders, other trainers, ANT+, treadmills and rowers, video, 3D worlds, racing,
social and multiplayer, achievements and careers, the mobile companion app, voice
control, Stream Deck, fan control, TrainingPeaks, deep analytics (intervals.icu covers that), `.zwo`,
and Linux as a riding platform.

## Decisions
Made 2026-12-13:
1. **Shorthand is the master saved format**; `.mrc` is for import and export only.
2. **Finished rides go to intervals.icu and Strava.** Keep RustRide's Strava client;
   drop TrainingPeaks and Garmin Connect upload.
3. **Private fixtures** stay in the gitignored `tests/fixtures/private/`; the repo stays
   public.
4. **Audio:** delete RustRide's audio and text-to-speech engine in Phase 0; add simple
   interval beeps in Phase 4.
5. **Fan:** no fan control in the app. The Wahoo KICKR Headwind runs on its own, so
   RustRide's MQTT fan code is deleted in Phase 0.

Accepted as proposed (no objection raised): remove `.zwo` in Phase 0; delete
out-of-scope modules outright (git history keeps them) rather than hiding them behind
feature flags; plain files in the synced data folder with SQLite only as a local cache;
`settings.toml` instead of `settings.json`.

Open: none.
